import type { ExtensionCommandContext, ExtensionContext } from "@earendil-works/pi-coding-agent";
import { Key, matchesKey, truncateToWidth, visibleWidth, wrapTextWithAnsi } from "@earendil-works/pi-tui";
import { readPermissionConfig } from "../permissions";
import { HindsightSession, connectionId, endpointLabel, manageHindsight, memoryBackend } from "./hindsight.mjs";

type Preferences = {
  enabled: boolean;
  hindsightConnection?: string;
  hindsightCapture: boolean;
  startupRecall: boolean;
  taskStartRecall: boolean;
};

const unsupported = "Use OPPI_MEMORY_BACKEND=hindsight or open the native app for embedded memory.";
const help = "Use /memory setup, check, start, model [provider] [id], extraction [facts|chunks], update, rollback, connect, disconnect, on, off, remember [#tag] <note>, recall <query>, list, map, dashboard, pin, unpin, edit, forget or capture on/off.";
const privacy = "When related recall is on, new prompts are queried against this service. Matching notes can reach your model. Saving turn notes is optional.";
export const commands = ["setup", "check", "start", "model", "model chatgpt", "model openai", "model anthropic", "model gemini", "model copilot", "model ollama", "model off", "extraction", "extraction facts", "extraction chunks", "update", "rollback", "status", "connect", "disconnect", "on", "off", "remember ", "recall ", "list", "map", "dashboard", "pin ", "unpin ", "edit ", "forget ", "capture on", "capture off", "help"];

export function connected(config: Preferences): boolean {
  return memoryBackend() === "hindsight" && config.hindsightConnection === connectionId();
}

function split(text: string): [string, string] {
  const match = text.trim().match(/^(\S+)(?:\s+([\s\S]*))?$/);
  return [match?.[1] || "", match?.[2] || ""];
}

function safe(text: string): string {
  return text.replace(/[\x00-\x09\x0b-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g, " ");
}
function reviewSetup(ctx: ExtensionCommandContext, summary: string): Promise<boolean> {
  return ctx.ui.custom<boolean>((tui, theme, _keys, done) => {
    let offset = 0, last = 0, page = 1;
    return {
      invalidate() {},
      render(width) {
        const inner = Math.max(1, width - 4);
        const lines = wrapTextWithAnsi(safe(summary), inner);
        page = Math.max(1, tui.terminal.rows - 4);
        last = Math.max(0, lines.length - page);
        offset = Math.min(offset, last);
        const row = (text: string, bar = false) => {
          const label = truncateToWidth(text, inner, "…");
          const pad = " ".repeat(Math.max(0, width - 2 - visibleWidth(label)));
          return theme.bg(bar ? "selectedBg" : "customMessageBg", "  " + theme.fg(bar ? "accent" : "text", label) + pad);
        };
        const hint = offset < last ? "Enter more" : "Enter confirm";
        return [
          row("4/4 · Review Hindsight", true),
          ...lines.slice(offset, offset + page).map(line => row(line)),
          row(hint + " · Esc cancel" + (last ? " · ↑↓ scroll" : ""), true),
        ];
      },
      handleInput(data) {
        if (matchesKey(data, Key.escape) || matchesKey(data, Key.ctrl("c"))) return done(false);
        if (matchesKey(data, Key.enter) && offset === last) return done(true);
        if (matchesKey(data, Key.enter)) offset = Math.min(last, offset + page);
        if (matchesKey(data, Key.up)) offset = Math.max(0, offset - 1);
        if (matchesKey(data, Key.down)) offset = Math.min(last, offset + 1);
        tui.requestRender();
      },
    };
  }, { overlay: true, overlayOptions: { width: 86, margin: 1 }, blocked: { kind: "permission", message: "Review Hindsight settings" } });
}

export class HindsightControls<T extends Preferences> {
  private session?: HindsightSession;
  private identity?: string;
  private startup = true;
  private maintenance = false;
  private retryAfter = 0;

  constructor(
    private readonly read: (cwd: string) => T,
    private readonly write: (config: T) => void,
    private readonly publish: (ctx: ExtensionContext, text: string) => void,
    private readonly open: (url: string) => void,
  ) {}

  close() {
    const closed = this.session?.close();
    this.session = undefined;
    this.startup = true;
    this.retryAfter = 0;
    return closed;
  }

  private bank(ctx: ExtensionContext) {
    if (memoryBackend() !== "hindsight") throw new Error(unsupported);
    const identity = connectionId() + "\n" + ctx.cwd;
    if (this.session && this.identity !== identity) this.close();
    this.identity = identity;
    return this.session ??= new HindsightSession(ctx.cwd);
  }

  refresh(ctx: ExtensionContext) {
    const config = this.read(ctx.cwd);
    if (!config.enabled || !connected(config)) this.close();
    this.publish(ctx, !config.enabled ? "mem:off" : connected(config) ? "mem:on" : "mem:setup");
  }

  async recall(ctx: ExtensionContext, prompt: string) {
    const config = this.read(ctx.cwd);
    if (this.maintenance || Date.now() < this.retryAfter || !config.enabled || !connected(config)) return;
    const includeStartup = this.startup && config.startupRecall;
    const includeTask = config.taskStartRecall && !!prompt.trim();
    if (!includeStartup && !includeTask) return;
    try {
      const result = await this.bank(ctx).run("recall", {
        prompt: includeTask ? prompt : "", includeStartup, includeTask, automatic: true,
      });
      this.startup = false;
      this.publish(ctx, "mem:" + result.status.memoryCount);
      if (result.omittedReason?.startsWith("Related search unavailable")) {
        ctx.ui.notify(result.omittedReason, "warning");
      }
      return result.contextMarkdown;
    } catch (error) {
      this.retryAfter = Date.now() + 30_000;
      this.warn(ctx, error);
    }
  }

  async capture(ctx: ExtensionContext, summary: () => string | undefined) {
    const config = this.read(ctx.cwd);
    if (this.maintenance || Date.now() < this.retryAfter || !config.enabled || !connected(config) || !config.hindsightCapture) return;
    const content = summary();
    if (!content) return;
    try {
      const { status } = await this.bank(ctx).run("remember", {
        content, tags: ["oppi-turn-summary"], source: "Pi turn", layer: "buffer", automatic: true,
      });
      this.publish(ctx, "mem:" + status.memoryCount);
    } catch (error) {
      this.retryAfter = Date.now() + 30_000;
      this.warn(ctx, error);
    }
  }

  private warn(ctx: ExtensionContext, error: unknown) {
    this.publish(ctx, "mem:error");
    const detail = error instanceof Error ? safe(error.message) : "Run /memory check.";
    ctx.ui.notify("Hindsight · " + detail, "warning");
  }

  async command(ctx: ExtensionCommandContext, args: string) {
    try {
      const message = await this.execute(ctx, args);
      this.retryAfter = 0;
      this.refresh(ctx);
      if (message) ctx.ui.notify(safe(message), "info");
    } catch (error) {
      this.warn(ctx, error);
    }
  }

  private async setup(ctx: ExtensionCommandContext, cfg: T): Promise<string | undefined> {
    const id = connectionId();
    const origin = endpointLabel();
    const linked = connected(cfg);
    const local = ["http://127.0.0.1:8888", "http://localhost:8888"].includes(origin);
    const docker = "Install or start locally · Docker, several GB";
    const running = "Use an existing service · " + origin;
    const services = local ? [docker, running] : [running];
    const service = await ctx.ui.select("1/4 · Where should project memories live?", linked ? services.reverse() : services);
    if (!service) return;
    const install = service === docker;
    const choices = new Map<string, string>([
      ["Searchable text · embeddings only", "chunks"],
    ]);
    if (install) {
      const result = await manageHindsight(ctx.cwd, "model", ["--json"], {
        ...process.env, OPPI_HINDSIGHT_HINT_PROVIDER: ctx.model?.provider,
      });
      const { models = [] } = JSON.parse(result);
      for (const { provider, id, suggested } of models) {
        choices.set(provider + " · " + id + (suggested ? " · suggested" : ""), "model " + provider + " " + id);
      }
    } else {
      choices.set("Use the service’s model · extract facts", "facts");
      choices.set("Keep project settings", "keep");
    }
    const labels = [...choices.keys()];
    if (!install) labels.reverse();
    const label = await ctx.ui.select("2/4 · How should Hindsight process new notes?", labels);
    const model = label && choices.get(label);
    if (!model) return;
    const automatic = "Automatic · save excerpts of new tasks and replies";
    const saving = [automatic, "Manual · only /memory remember"];
    const selection = await ctx.ui.select("3/4 · What should this profile save per project?",
      linked && !cfg.hindsightCapture ? saving.reverse() : saving);
    if (!selection) return;
    const capture = selection === automatic;
    const operation = install ? (model.startsWith("model ") ? model : "start") : undefined;
    const mode = model.startsWith("model ") ? "facts" : model;
    const preview = operation === "start" ? "Install or start Hindsight in Docker. Several GB, persistent local storage."
      : operation ? (await this.execute(ctx, operation))?.replace(/\nRun \/memory model .*$/, "")
        .replace("Project extraction settings stay unchanged.", "Only this project switches to fact extraction.") : "";
    const effect = mode === "chunks" ? "Text only. Observations off."
      : mode === "facts" ? "Extract facts for this project. Observations off. Model usage may cost extra."
      : "Retain the service’s settings. Notes may reach a model and use credits.";
    const recall = cfg.taskStartRecall ? "Related recall sends new prompts to Hindsight and matches to your coding model."
      : "Related recall is off.";
    if (!await reviewSetup(ctx, [`Connect Hindsight at ${origin}`, label, selection, "", effect, recall, preview].join("\n"))) return;

    const check = () => {
      const current = this.read(ctx.cwd);
      if (connectionId() !== id || current.hindsightConnection !== cfg.hindsightConnection ||
          current.hindsightCapture !== cfg.hindsightCapture || current.enabled !== cfg.enabled) {
        throw new Error("The service or memory settings changed. Run /memory setup again.");
      }
    };
    check();
    if (operation) await this.execute(ctx, operation + " --yes");
    check();
    const bank = this.bank(ctx);
    const status = await bank.run("status");
    check();
    if (mode !== "keep") {
      if (readPermissionConfig(ctx.cwd).mode === "read-only") throw new Error("Extraction changes are unavailable in read-only mode.");
      await bank.run("extraction", { mode, confirmed: true });
    }
    check();
    this.write({ ...this.read(ctx.cwd), enabled: true, hindsightConnection: id, hindsightCapture: capture });
    return "Hindsight connected · " + status.memoryCount + " project notes · " + selection;
  }

  private async execute(ctx: ExtensionCommandContext, args: string): Promise<string | undefined> {
    const [action, rest] = split(args);
    const cfg = this.read(ctx.cwd);
    if (memoryBackend() !== "hindsight") throw new Error(unsupported);
    const update = (patch: Partial<Preferences>, text: string) => {
      this.write({ ...this.read(ctx.cwd), ...patch });
      return text;
    };
    if (!action || action === "help") return help;
    if (this.maintenance) throw new Error("Wait for local Hindsight maintenance to finish.");
    if (action === "setup" && !rest && ctx.mode === "tui") return this.setup(ctx, cfg);
    if (action === "start" || action === "model" || action === "update" || action === "rollback") {
      const parts = rest ? rest.split(/\s+/) : [];
      if (parts.includes("--yes")) {
        if (readPermissionConfig(ctx.cwd).mode === "read-only") throw new Error("Local Hindsight changes are unavailable in read-only mode.");
        this.maintenance = true;
        this.publish(ctx, "mem:maintenance");
      }
      try {
        const env = action === "model" && !parts.length
          ? { ...process.env, OPPI_HINDSIGHT_HINT_PROVIDER: ctx.model?.provider }
          : process.env;
        const result = await manageHindsight(ctx.cwd, action, parts, env);
        return result.replace(/oppi --(start|update|rollback)-hindsight/g, "/memory $1").replaceAll("oppi mem model", "/memory model");
      } finally {
        this.maintenance = false;
      }
    }
    if (action === "disconnect" && !rest) {
      return update({ hindsightConnection: undefined, hindsightCapture: false }, "Disconnected. Saved notes stay in Hindsight.");
    }
    if ((action === "on" || action === "off") && !rest) {
      return update({ enabled: action === "on" }, "Project memory " + action + (action === "on" && !connected(cfg) ? ". Use /memory setup to connect." : "."));
    }
    if (action === "capture" && rest === "off") return update({ hindsightCapture: false }, "Only manual notes will be saved.");
    if (action === "status" && (!cfg.enabled || !connected(cfg))) return "Hindsight · " + (!cfg.enabled ? "Off" : "Set up with /memory setup");
    if (["setup", "status", "connect", "check"].includes(action) && !rest) {
      const id = connectionId();
      const status = await this.bank(ctx).run("status", { includeVersion: action !== "connect" });
      const counts = status.memoryCount + " project notes · " + status.pinnedCount + " pinned";
      if (action === "connect") {
        if (id !== connectionId()) throw new Error("The endpoint changed. Check /memory setup again.");
        return update({ enabled: true, hindsightConnection: id, hindsightCapture: connected(cfg) && cfg.hindsightCapture },
          "Connected to Hindsight · " + counts + "\n" + privacy);
      }
      return `Hindsight${status.backendVersion ? " " + status.backendVersion : ""} · ` + endpointLabel() + " · " + counts + "\n" + privacy +
        (connected(cfg) ? "\n/memory remember <note> · /memory dashboard" : "\nUse /memory setup for guided saving or /memory connect for manual notes only.");
    }
    if (!cfg.enabled) throw new Error("Memory is off. Use /memory on.");
    if (!connected(cfg)) throw new Error("Use /memory setup to connect Hindsight first.");
    const bank = this.bank(ctx);
    if (action === "extraction") {
      if (rest && !/^(facts|chunks)( --yes)?$/.test(rest)) throw new Error("Use /memory extraction facts or chunks. Add --yes to apply.");
      const [mode, flag] = split(rest);
      const confirmed = flag === "--yes";
      if (confirmed && readPermissionConfig(ctx.cwd).mode === "read-only") throw new Error("Extraction changes are unavailable in read-only mode.");
      const result = await bank.run("extraction", { mode: mode || undefined, confirmed });
      return result.message;
    }
    if (action === "capture" && rest === "on") return update({ hindsightCapture: true }, "New completed turns will save brief notes to Hindsight.");
    if (action === "remember") {
      let content = rest;
      const tags: string[] = [];
      while (/^#\S/.test(content)) {
        const [tag, next] = split(content);
        tags.push(tag.slice(1));
        content = next;
      }
      if (!content || Array.from(content).length > 16000) throw new Error("Use /memory remember [#tag] <note> with up to 16,000 characters.");
      const result = await bank.run("remember", { content, tags, source: "Manual note", layer: "semantic" });
      return "Saved project note · " + result.record.id;
    }
    if (action === "recall" && rest) {
      const result = await bank.run("recall", { prompt: rest, includeStartup: false, includeTask: true });
      return result.contextMarkdown || result.omittedReason || "No matching notes.";
    }
    if (action === "list" && !rest) {
      const { items, status } = await bank.run("list", { limit: 20 });
      if (!items.length) return "No notes yet. Use /memory remember <note>.";
      return items.length + " of " + status.memoryCount + " notes\n" + items.map(note =>
        (note.pinned ? "◆ " : "○ ") + note.id + "  " + note.content.replace(/\s+/g, " ").slice(0, 130)).join("\n");
    }
    if (action === "map" && !rest) {
      const { nodes, edges } = await bank.run("map");
      return "Hoppi · " + nodes.length + " memories · " + edges.length + " connections\n" +
        nodes.slice(0, 12).map(node => "∙ " + node.content?.slice(0, 100)).join("\n") + "\n/memory dashboard opens the interactive map";
    }
    if (action === "dashboard" && !rest) {
      const { url } = await bank.run("dashboard");
      if (!/^http:\/\/127\.0\.0\.1:\d+\/#[a-f0-9]{64}$/.test(url)) throw new Error("Unexpected dashboard address.");
      this.open(url);
      return "Opened Hoppi. Keep OPPi running while you use the map.";
    }
    const [id, value] = split(rest);
    if ((action === "pin" || action === "unpin") && id && !value) {
      await bank.run("pin", { id, pinned: action === "pin" });
      return action === "pin" ? "Pinned project note." : "Unpinned project note.";
    }
    if (action === "forget" && id) {
      if (value !== "--yes") return "To delete this note, use /memory forget " + id + " --yes";
      await bank.run("forget", { id });
      return "Deleted project note.";
    }
    if (action === "edit" && id && value) {
      if (!/\s+--yes$/.test(value)) return "Use /memory edit <id> <new text> --yes to replace this note.";
      await bank.run("update", { id, patch: { content: value.replace(/\s+--yes$/, "") } });
      return "Updated project note.";
    }
    return help;
  }
}
