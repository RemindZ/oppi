import type { ExtensionAPI, ExtensionContext } from "@earendil-works/pi-coding-agent";
import { codexModes, modelDisplayName } from "./model-modes";
import { fastPricing, fastUsage } from "./lib/fast-usage.mjs";
import { readPromptCatalogPath } from "./prompt-variant";
import { Key, matchesKey, truncateToWidth, visibleWidth } from "@earendil-works/pi-tui";

type ThinkingLevel = "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "persistent";

const ALL_LEVELS: ThinkingLevel[] = ["off", "minimal", "low", "medium", "high", "xhigh"];
const INITIAL_SUBMIT_ECHO_GRACE_MS = 250;

const LEVEL_LABELS: Record<ThinkingLevel, string> = {
  off: "Off",
  minimal: "Minimal",
  low: "Low",
  medium: "Medium",
  high: "High",
  xhigh: "XHigh",
  max: "Max",
  persistent: "Persistent",
};

const LEVEL_DESCRIPTIONS: Record<ThinkingLevel, string> = {
  off: "No explicit reasoning effort.",
  minimal: "Fastest reasoning-capable setting.",
  low: "Light reasoning for simple edits and quick answers.",
  medium: "Balanced reasoning for normal coding work.",
  high: "Deep reasoning for complex debugging, architecture, and multi-step work.",
  xhigh: "Extra reasoning for demanding tasks.",
  max: "Maximum fixed reasoning effort.",
  persistent: "Long turns with a deadline. Can use substantially more quota.",
};

function modelName(model: any): string {
  if (!model) return "unknown model";
  return modelDisplayName(model);
}

function supportsXhigh(model: any): boolean {
  const id = String(model?.id ?? "").toLowerCase();

  // Keep this intentionally conservative. Pi will still clamp if a provider/model rejects xhigh.
  return (
    id.includes("gpt-5.2") ||
    id.includes("gpt-5.3") ||
    id.includes("gpt-5.4") ||
    id.includes("gpt-5.5") ||
    id.includes("gpt-5.1-codex-max") ||
    id.includes("opus-4-6") ||
    id.includes("opus-4.6") ||
    id.includes("opus-4-7") ||
    id.includes("opus-4.7")
  );
}

function isAnthropicLike(model: any): boolean {
  const provider = String(model?.provider ?? "").toLowerCase();
  const id = String(model?.id ?? "").toLowerCase();
  return provider.includes("anthropic") || provider === "meridian" || id.includes("claude") || id.includes("opus") || id.includes("sonnet");
}

function levelLabelForModel(model: any, level: ThinkingLevel): string {
  if (level === "xhigh" && isAnthropicLike(model)) return "Max";
  return LEVEL_LABELS[level];
}

function isReasoningCapable(model: any): boolean {
  if (model?.reasoning) return true;

  const id = String(model?.id ?? "").toLowerCase();
  const provider = String(model?.provider ?? "").toLowerCase();

  // Some subscription providers, especially GitHub Copilot, expose reasoning-capable
  // model IDs without setting Pi's `reasoning` metadata. Infer conservatively so the
  // slider does not collapse to Off and immediately feel self-confirming.
  return (
    provider.includes("copilot") && (
      id.includes("gpt-5") ||
      id.includes("o3") ||
      id.includes("o4") ||
      id.includes("claude") ||
      id.includes("sonnet") ||
      id.includes("opus") ||
      id.includes("gemini")
    )
  ) ||
    id.includes("gpt-5") ||
    id.includes("o3") ||
    id.includes("o4") ||
    isAnthropicLike(model) ||
    id.includes("gemini-2.5") ||
    id.includes("gemini-3");
}

function allowedLevelsForModel(model: any): ThinkingLevel[] {
  const modes = codexModes(model);
  if (modes.fast) {
    const levels: ThinkingLevel[] = ["low","medium","high","xhigh","max"];
    if (modes.persistent) levels.push("persistent");
    return levels;
  }
  if (!isReasoningCapable(model)) return ["off"];
  return supportsXhigh(model) ? ALL_LEVELS : ALL_LEVELS.filter((level) => level !== "xhigh");
}

function recommendedLevelForModel(model: any): ThinkingLevel {
  if (!isReasoningCapable(model)) return "off";

  const provider = String(model.provider ?? "").toLowerCase();
  const id = String(model.id ?? "").toLowerCase();

  if (provider === "openai" || provider.includes("copilot") || id.includes("gpt-5") || id.includes("o3") || id.includes("o4")) {
    return supportsXhigh(model) ? "high" : "medium";
  }

  if (isAnthropicLike(model)) {
    return supportsXhigh(model) ? "high" : "medium";
  }

  if (provider.includes("google") || id.includes("gemini")) return "medium";

  return "medium";
}

function normalizeLevel(input: string | undefined): ThinkingLevel | undefined {
  const value = input?.trim().toLowerCase();
  if (!value) return undefined;
  if (value === "min") return "minimal";
  if (value === "med") return "medium";
  if (value === "max" || value === "persistent") return value;
  if (value === "none") return "off";
  if ((ALL_LEVELS as string[]).includes(value)) return value as ThinkingLevel;
  return undefined;
}

function normalizeCurrentLevel(value: unknown): ThinkingLevel {
  return (ALL_LEVELS as unknown[]).includes(value) ? (value as ThinkingLevel) : "off";
}

function fitLine(line: string, width: number): string {
  return truncateToWidth(line, Math.max(1, width));
}

function padVisible(line: string, width: number, fill = " "): string {
  const pad = Math.max(0, width - visibleWidth(line));
  return line + fill.repeat(pad);
}

function levelToken(level: ThinkingLevel): any {
  if (level === "max") return "thinkingXhigh";
  if (level === "persistent") return "warning";
  return `thinking${level[0].toUpperCase()}${level.slice(1)}` as any;
}

function levelColor(theme: any, level: ThinkingLevel, text: string): string {
  return theme.fg(levelToken(level), text);
}

function topBorder(theme: any, width: number, title: string): string {
  if (width <= 1) return theme.fg("accent", "╭");
  const inner = Math.max(0, width - 2);
  const label = fitLine(`─ ${title} `, inner);
  return theme.fg("accent", `╭${padVisible(label, inner, "─")}╮`);
}

function bottomBorder(theme: any, width: number): string {
  if (width <= 1) return theme.fg("accent", "╰");
  return theme.fg("accent", `╰${"─".repeat(Math.max(0, width - 2))}╯`);
}

function panelLine(theme: any, content: string, width: number): string {
  if (width <= 1) return fitLine(content, width);
  const inner = Math.max(0, width - 2);
  return `${theme.fg("accent", "│")}${padVisible(fitLine(content, inner), inner)}${theme.fg("accent", "│")}`;
}

function levelPositions(count: number, width: number): number[] {
  const size = Math.max(1, width);
  if (count <= 1) return [0];
  return Array.from({ length: count }, (_unused, index) => Math.round((index * (size - 1)) / (count - 1)));
}

function progressLabels(theme: any, model: any, allowed: ThinkingLevel[], selected: number, width: number): string {
  const positions = levelPositions(allowed.length, width);
  let cursor = 0;
  let output = "";

  allowed.forEach((level, index) => {
    const label = levelLabelForModel(model, level);
    const labelWidth = visibleWidth(label);
    const centered = positions[index] - Math.floor(labelWidth / 2);
    const clamped = Math.max(0, Math.min(width - labelWidth, centered));
    const target = Math.max(clamped, cursor + (index === 0 ? 0 : 1));
    if (target >= width) return;

    output += " ".repeat(Math.max(0, target - cursor));
    const colored = levelColor(theme, level, label);
    output += index === selected ? theme.bold(colored) : colored;
    cursor = target + labelWidth;
  });

  return padVisible(output, width);
}

function levelForRailPosition(allowed: ThinkingLevel[], positions: number[], index: number): ThinkingLevel {
  const next = positions.findIndex((position) => index <= position);
  if (next <= 0) return allowed[0] ?? "off";
  return allowed[next] ?? allowed[allowed.length - 1] ?? "off";
}

function progressRail(theme: any, allowed: ThinkingLevel[], selected: number, width: number): string {
  const size = Math.max(1, width);
  const positions = levelPositions(allowed.length, size);
  let output = "";

  for (let index = 0; index < size; index++) {
    const tickIndex = positions.indexOf(index);
    const level = tickIndex !== -1 ? allowed[tickIndex] ?? "off" : levelForRailPosition(allowed, positions, index);
    if (tickIndex !== -1) {
      if (tickIndex === selected) output += theme.bold(levelColor(theme, level, "◆"));
      else output += levelColor(theme, level, tickIndex < selected ? "●" : "○");
    } else {
      output += levelColor(theme, level, index < (positions[selected] ?? 0) ? "━" : "─");
    }
  }

  return output;
}

function isSubmitKey(data: string): boolean {
  return matchesKey(data, Key.enter) || matchesKey(data, Key.ctrl("enter")) || data === "\r" || data === "\n" || data === "\r\n";
}

function renderDockedSlider(theme: any, width: number, model: any, allowed: ThinkingLevel[], current: ThinkingLevel, selected: number): string[] {
  const panelWidth = Math.max(1, width);
  const inner = Math.max(1, panelWidth - 2);
  const level = allowed[selected] ?? "off";
  const recommended = recommendedLevelForModel(model);
  const percent = allowed.length <= 1 ? 0 : selected / (allowed.length - 1);
  const barWidth = Math.max(10, Math.min(52, inner - 18));

  const railPrefix = "Effort ";
  const labelsLine = `${" ".repeat(visibleWidth(railPrefix))}${progressLabels(theme, model, allowed, selected, barWidth)}`;

  const currentLine = [
    theme.fg("muted", "Current effort "),
    levelColor(theme, current, levelLabelForModel(model, current)),
  ].join("");

  const barLine = [
    theme.fg("muted", railPrefix),
    progressRail(theme, allowed, selected, barWidth),
    " ",
    levelColor(theme, level, levelLabelForModel(model, level)),
    theme.fg("dim", `  ${Math.round(percent * 100)}%`),
    level === recommended ? theme.fg("accent", "  ★") : "",
  ].join("");

  const maxLevel = allowed[allowed.length - 1] ?? "off";
  const maxLabel = levelLabelForModel(model, maxLevel);
  const support = isReasoningCapable(model)
    ? `Current model's rail caps at ${maxLabel}. Switch models with /model.`
    : "Current model is not marked reasoning-capable, so the rail is locked to Off.";

  const help = `${theme.fg("dim", "◀/▶ or h/l adjust")}  ${theme.fg("accent", "a")} ${theme.fg("dim", "auto")}  ${theme.fg("accent", "enter")} ${theme.fg("dim", "apply")}  ${theme.fg("accent", "esc")} ${theme.fg("dim", "cancel")}`;

  return [
    topBorder(theme, panelWidth, `Effort · ${modelName(model)}`),
    panelLine(theme, currentLine, panelWidth),
    panelLine(theme, labelsLine, panelWidth),
    panelLine(theme, barLine, panelWidth),
    panelLine(theme, levelColor(theme, level, LEVEL_DESCRIPTIONS[level]), panelWidth),
    panelLine(theme, theme.fg("muted", support), panelWidth),
    panelLine(theme, help, panelWidth),
    bottomBorder(theme, panelWidth),
  ];
}

export default function effortExtension(pi: ExtensionAPI) {
  // Keep the new levels local to this Pi session. Pi's own enum ends at xhigh.
  let fast = false;
  let advanced: "persistent" | "max" | "xhigh" | undefined;
  let lastPlan: { modelId: string; planType?: string } | undefined;
  // Reuse the active usage report. Looking at /fast never fetches account data.
  pi.events.on("oppi.usage.fast", data => {
    const plan = data as { modelId?: unknown; planType?: unknown } | undefined;
    lastPlan = typeof plan?.modelId === "string" && typeof plan.planType === "string"
      ? { modelId: plan.modelId, planType: plan.planType } : undefined;
  });
  let prompt = "";
  let deadline = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const clearTimer = () => {
    if (timer) clearTimeout(timer);
    timer = undefined;
    deadline = 0;
  };
  const publish = (ctx: ExtensionContext) => {
    ctx.ui.setStatus("oppi.speed", fast ? "Fast" : undefined);
    ctx.ui.setStatus("oppi.effort", advanced);
  };
  const reset = (ctx: ExtensionContext) => {
    clearTimer();
    lastPlan = undefined;
    if (!advanced && !fast) return;
    advanced = undefined;
    fast = false;
    publish(ctx);
  };
  const currentLevel = (ctx: ExtensionContext) => {
    const current = normalizeCurrentLevel(pi.getThinkingLevel());
    if (advanced && (current !== "high" || !codexModes(ctx.model).fast)) {
      advanced = undefined;
      publish(ctx);
    }
    return advanced ?? current;
  };
  const applyLevel = (ctx: ExtensionContext, level: ThinkingLevel) => {
    if (!ctx.isIdle()) {
      ctx.ui.notify("Finish the current turn before changing effort.", "warning");
      return;
    }
    if (level === "persistent") {
      const instructions = readPromptCatalogPath("systemprompts/main/oppi-native-persistent.md");
      if (!instructions.text) {
        ctx.ui.notify(instructions.error ?? "Persistent instructions are missing.", "error");
        return;
      }
      prompt = instructions.text;
    }
    if (level === "persistent" || level === "max" || (level === "xhigh" && codexModes(ctx.model).fast)) {
      pi.setThinkingLevel("high");
      advanced = level;
    } else {
      advanced = undefined;
      pi.setThinkingLevel(level);
    }
    publish(ctx);
    const notice = level === "persistent" ? " Long turns can use substantially more quota." : "";
    ctx.ui.notify(`Effort set to ${levelLabelForModel(ctx.model, level)} for ${modelName(ctx.model)}.${notice}`, "info");
  };

  pi.on("session_start", (_event, ctx) => reset(ctx));
  pi.on("model_select", (_event, ctx) => reset(ctx));
  pi.on("agent_end", clearTimer);
  pi.on("session_shutdown", clearTimer);
  pi.on("agent_start", (_event, ctx) => {
    clearTimer();
    if (currentLevel(ctx) !== "persistent" || !codexModes(ctx.model).persistent) return;
    const duration = 24 * 60 * 60 * 1000;
    deadline = Date.now() + duration;
    timer = setTimeout(() => {
      ctx.ui.notify("Persistent turn reached its deadline.", "warning");
      ctx.abort();
    }, duration);
    timer.unref?.();
  });
  pi.on("before_provider_request", (event, ctx) => {
    const original = event.payload as { model?: string; input?: unknown[]; instructions?: string };
    if (!original || original.model !== ctx.model?.id || !codexModes(ctx.model).fast || (!fast && !advanced)) return;
    const payload: Record<string, unknown> = { ...original };
    if (fast) payload.service_tier = "priority";
    if (advanced === "persistent" && deadline && codexModes(ctx.model).persistent && Array.isArray(original.input)) {
      const now = Math.floor(Date.now() / 1000);
      const end = Math.floor(deadline / 1000);
      payload.reasoning = { effort: "disabled", summary: "auto" };
      payload.instructions = `${original.instructions ?? ""}\n\n${prompt}\nTask deadline (Unix seconds, UTC) ${end}`;
      payload.input = [...original.input, { role:"developer", content:[{ type:"input_text",
        text:`Current time (Unix seconds, UTC) ${now}. Up to ${Math.max(0, end - now)} seconds remain in this turn.` }] }];
    } else if (advanced && advanced !== "persistent") {
      payload.reasoning = { effort: advanced, summary: "auto" };
    }
    return payload;
  });

  pi.registerCommand("fast", {
    description: "Compare plan usage and credits at Fast and Standard speed. /fast on|off|status",
    getArgumentCompletions: prefix => ["on", "off", "status"].filter(value => value.startsWith(prefix))
      .map(value => ({ value, label: value, description: value === "status" ? "Compare usage without changing speed" : undefined })),
    handler: async (args, ctx) => {
      const requested = args.trim().toLowerCase();
      if (requested === "on" || requested === "off") {
        if (requested === "on" && !codexModes(ctx.model).fast) {
          ctx.ui.notify("Fast mode is unavailable on this model.", "warning");
          return;
        }
        if (!ctx.isIdle()) {
          ctx.ui.notify("Finish the current turn before changing speed.", "warning");
          return;
        }
        fast = requested === "on";
        publish(ctx);
      } else if (requested && requested !== "status") {
        ctx.ui.notify("Use /fast on, /fast off or /fast status.", "warning");
        return;
      }
      if (!ctx.model || !codexModes(ctx.model).fast) {
        ctx.ui.notify("Standard speed. Fast mode is unavailable here. OPPi supports it on eligible ChatGPT models.", "info");
        return;
      }
      const speed = fast ? "Fast" : "Standard";
      const next = fast ? "/fast off restores Standard." : "/fast on requests priority.";
      const source = requested === "status" ? `\n${fastPricing}` : "";
      const plan = lastPlan?.modelId === ctx.model.id ? lastPlan.planType : undefined;
      ctx.ui.notify(`${modelDisplayName(ctx.model)} · ${speed}\n${fastUsage(ctx.model.id, plan)}\n${next}${source}`, "info");
    },
  });

  pi.registerCommand("effort", {
    description: "Choose model-specific reasoning effort, including Max and Persistent on supported models.",
    getArgumentCompletions: (prefix: string) => {
      const values = ["auto", ...ALL_LEVELS, "max", "persistent"];
      const filtered = values.filter((value) => value.startsWith(prefix.toLowerCase()));
      return filtered.map((value) => ({ value, label: value }));
    },
    handler: async (args, ctx) => {
      const model = (ctx as any).model;
      const allowed = allowedLevelsForModel(model);
      const current = currentLevel(ctx);
      const requested = args.trim().toLowerCase();

      if (requested) {
        const next = requested === "auto" ? recommendedLevelForModel(model)
          : requested === "max" && !allowed.includes("max") ? "xhigh" : normalizeLevel(requested);
        if (!next) {
          ctx.ui.notify(`Choose an effort level from ${allowed.join(", ")} or auto.`, "error");
          return;
        }
        if (!allowed.includes(next)) {
          ctx.ui.notify(`${modelName(model)} does not expose '${next}' effort in this slider. Allowed: ${allowed.join(", ")}.`, "warning");
          return;
        }
        applyLevel(ctx, next);
        return;
      }

      if (!ctx.hasUI) {
        ctx.ui.notify(`Current effort: ${current}. Non-interactive mode: use /effort high, /effort xhigh, etc.`, "info");
        return;
      }

      const initial = allowed.includes(current) ? current : recommendedLevelForModel(model);
      let selected = Math.max(0, allowed.indexOf(initial));

      const result = await ctx.ui.custom<ThinkingLevel | null>((tui, theme, _keybindings, done) => {
        const openedAt = Date.now();

        const setSelected = (level: ThinkingLevel) => {
          const index = allowed.indexOf(level);
          selected = index >= 0 ? index : 0;
        };

        const redraw = () => tui.requestRender();

        return {
          render: (width: number) => renderDockedSlider(theme, width, model, allowed, current, selected),
          invalidate: () => {},
          handleInput: (data: string) => {
            if (isSubmitKey(data) && Date.now() - openedAt < INITIAL_SUBMIT_ECHO_GRACE_MS) {
              return;
            }

            if ((matchesKey(data, Key.left) || matchesKey(data, Key.up) || data === "h" || data === "k") && selected > 0) {
              selected--;
              redraw();
              return;
            }

            if ((matchesKey(data, Key.right) || matchesKey(data, Key.down) || data === "l" || data === "j") && selected < allowed.length - 1) {
              selected++;
              redraw();
              return;
            }

            if (data === "a") {
              setSelected(recommendedLevelForModel(model));
              redraw();
              return;
            }

            if (matchesKey(data, Key.home) || data === "0") {
              selected = 0;
              redraw();
              return;
            }

            if (matchesKey(data, Key.end)) {
              selected = Math.max(0, allowed.length - 1);
              redraw();
              return;
            }

            const quickPick = Number(data);
            if (Number.isInteger(quickPick) && quickPick >= 1 && quickPick <= allowed.length) {
              selected = quickPick - 1;
              redraw();
              return;
            }

            if (isSubmitKey(data)) {
              done(allowed[selected] ?? "off");
              return;
            }

            if (matchesKey(data, Key.escape) || matchesKey(data, Key.ctrl("c"))) {
              done(null);
            }
          },
        };
      }, undefined);

      if (!result) {
        ctx.ui.notify("Effort unchanged.", "info");
        return;
      }

      applyLevel(ctx, result);
    },
  });
}
