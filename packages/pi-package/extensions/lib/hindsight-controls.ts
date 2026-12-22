import type { ExtensionCommandContext, ExtensionContext } from "@earendil-works/pi-coding-agent";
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
const help = "Use /memory setup, start, model [provider] [id], extraction [facts|chunks], update, rollback, connect, disconnect, on, off, remember [#tag] <note>, recall <query>, list, map, dashboard, pin, unpin, edit, forget or capture on/off.";
const privacy = "When related recall is on, new prompts are queried against this service. Matching notes can reach your model. Saving turn notes is optional.";
export const commands = ["setup", "start", "model", "model chatgpt", "model openai", "model anthropic", "model gemini", "model copilot", "model ollama", "model off", "extraction", "extraction facts", "extraction chunks", "update", "rollback", "status", "connect", "disconnect", "on", "off", "remember ", "recall ", "list", "map", "dashboard", "pin ", "unpin ", "edit ", "forget ", "capture on", "capture off", "help"];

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
    const detail = error instanceof Error ? safe(error.message) : "Check /memory setup.";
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
    if (["setup", "status", "connect"].includes(action) && !rest) {
      const id = connectionId();
      const status = await this.bank(ctx).run("status", { includeVersion: action !== "connect" });
      const counts = status.memoryCount + " project notes · " + status.pinnedCount + " pinned";
      if (action === "connect") {
        if (id !== connectionId()) throw new Error("The endpoint changed. Check /memory setup again.");
        return update({ enabled: true, hindsightConnection: id, hindsightCapture: connected(cfg) && cfg.hindsightCapture },
          "Connected to Hindsight · " + counts + "\n" + privacy);
      }
      return `Hindsight${status.backendVersion ? " " + status.backendVersion : ""} · ` + endpointLabel() + " · " + counts + "\n" + privacy +
        (connected(cfg) ? "\n/memory remember <note> · /memory dashboard" : "\nUse /memory connect to enable.");
    }
    if (!cfg.enabled) throw new Error("Memory is off. Use /memory on.");
    if (!connected(cfg)) throw new Error("Check /memory setup and use /memory connect first.");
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
