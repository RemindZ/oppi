import { Buffer } from "node:buffer";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { ExtensionAPI, ExtensionCommandContext, ExtensionContext, Theme } from "@earendil-works/pi-coding-agent";
import { DynamicBorder, getAgentDir, readStoredCredential } from "@earendil-works/pi-coding-agent";
import { Container, matchesKey, Text, truncateToWidth, visibleWidth, type KeyId } from "@earendil-works/pi-tui";
import { BACKGROUND_TASKS_SHORTCUT_LABEL } from "./background-tasks";
import { codexModes, modelDisplayName } from "./model-modes";
import { fastUsage } from "./lib/fast-usage.mjs";
import { keyPlan, turnUsage } from "./lib/turn-usage.mjs";

const OPENAI_CODEX_BASE_URL = "https://chatgpt.com/backend-api";
const USAGE_REFRESH_MS = 60_000;
const FIVE_HOURS_MS = 5 * 60 * 60 * 1_000;
const SEVEN_DAYS_MS = 7 * 24 * 60 * 60 * 1_000;
export const FOOTER_HELP_SHORTCUT = "alt+k" satisfies KeyId;
export const FOOTER_HELP_SHORTCUT_LABEL = "Alt+K";
export const FOOTER_CONFIG_CHANGED_EVENT = "oppi.footer.configChanged";
const FOOTER_HELP_SHORTCUT_ALIASES = ["ctrl+alt+k"] satisfies KeyId[];
const FOOTER_HELP_SHORTCUTS = [FOOTER_HELP_SHORTCUT, ...FOOTER_HELP_SHORTCUT_ALIASES] satisfies KeyId[];

type ModelLike = {
  id: string;
  name?: string;
  provider: string;
  baseUrl?: string;
  reasoning?: boolean;
  contextWindow?: number;
};

type UsageWindow = {
  label: string;
  usedPercent: number | null;
  windowMinutes?: number;
  resetsAt?: number;
  usedTokens?: number | null;
  limitTokens?: number;
  source: "live" | "local" | "headers" | "unknown";
  note?: string;
};

type UsageSnapshot = {
  key: string;
  provider: string;
  modelId: string;
  modelName?: string;
  auth: "subscription" | "Claude account" | "api-key" | "unknown";
  planType?: string;
  source: "openai-codex" | "local" | "headers" | "unknown";
  fetchedAt: number;
  session: SessionUsage;
  fiveHour: UsageWindow;
  weekly: UsageWindow;
  additionalWindows?: UsageWindow[];
  notes: string[];
};

type SessionUsage = {
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite: number;
  totalTokens: number;
  cost: number;
  turns: number;
};

type UsageReport = {
  snapshots: UsageSnapshot[];
  active: UsageSnapshot;
  context: UsageWindow;
  generatedAt: number;
};

export type FooterUsageDisplay = "session-weekly" | "session" | "weekly" | "off";

export type FooterConfig = {
  showPath: boolean;
  showHelpBar: boolean;
  usageDisplay: FooterUsageDisplay;
  showModel: boolean;
  showPermission: boolean;
  showMemory: boolean;
  showContext: boolean;
};

export const FOOTER_USAGE_DISPLAY_VALUES: FooterUsageDisplay[] = ["session-weekly", "session", "weekly", "off"];
const FOOTER_CONFIG_KEYS = ["showPath", "showHelpBar", "usageDisplay", "showModel", "showPermission", "showMemory", "showContext"] satisfies (keyof FooterConfig)[];

const DEFAULT_FOOTER_CONFIG: FooterConfig = {
  showPath: true,
  showHelpBar: true,
  usageDisplay: "session-weekly",
  showModel: true,
  showPermission: true,
  showMemory: true,
  showContext: true,
};

type OppiSettingsFile = Record<string, any> & {
  oppi?: {
    footer?: Partial<FooterConfig>;
  };
};

type OpenAIRateLimitWindow = {
  usedPercent: number | null;
  windowMinutes?: number;
  resetsAt?: number;
};

type OpenAIRateLimitSnapshot = {
  limitId?: string;
  limitName?: string;
  planType?: string;
  primary?: OpenAIRateLimitWindow;
  secondary?: OpenAIRateLimitWindow;
};

type HeaderLimit = {
  usedPercent: number;
  resetsAt?: number;
  label: string;
};

let requestRender: ((force?: boolean) => void) | undefined;
let permissionMode = "auto-review";
const footerContexts = new Set<ExtensionContext>();
const footerInputUnsubscribers = new WeakMap<ExtensionContext, () => void>();
const remoteUsageCache = new Map<string, UsageSnapshot>();
const headerLimitCache = new Map<string, HeaderLimit>();
const refreshTimes = new Map<string, number>();

function globalSettingsPath(): string {
  return join(getAgentDir(), "settings.json");
}

function projectSettingsPath(cwd: string): string {
  return join(cwd, ".pi", "settings.json");
}

function readJson(path: string): OppiSettingsFile {
  try {
    if (!existsSync(path)) return {};
    return JSON.parse(readFileSync(path, "utf8"));
  } catch {
    return {};
  }
}

function writeJson(path: string, data: OppiSettingsFile): void {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, `${JSON.stringify(data, null, 2)}\n`, "utf8");
}

export function coerceFooterUsageDisplay(value: unknown): FooterUsageDisplay {
  return FOOTER_USAGE_DISPLAY_VALUES.includes(value as FooterUsageDisplay) ? value as FooterUsageDisplay : DEFAULT_FOOTER_CONFIG.usageDisplay;
}

export function footerUsageDisplayLabel(value: FooterUsageDisplay): string {
  switch (value) {
    case "session-weekly": return "session + weekly";
    case "session": return "session";
    case "weekly": return "weekly";
    default: return "off";
  }
}

function normalizeFooterConfig(raw: unknown): FooterConfig {
  const config = raw && typeof raw === "object" ? raw as Partial<FooterConfig> : {};
  return {
    showPath: typeof config.showPath === "boolean" ? config.showPath : DEFAULT_FOOTER_CONFIG.showPath,
    showHelpBar: typeof config.showHelpBar === "boolean" ? config.showHelpBar : DEFAULT_FOOTER_CONFIG.showHelpBar,
    usageDisplay: coerceFooterUsageDisplay(config.usageDisplay),
    showModel: typeof config.showModel === "boolean" ? config.showModel : DEFAULT_FOOTER_CONFIG.showModel,
    showPermission: typeof config.showPermission === "boolean" ? config.showPermission : DEFAULT_FOOTER_CONFIG.showPermission,
    showMemory: typeof config.showMemory === "boolean" ? config.showMemory : DEFAULT_FOOTER_CONFIG.showMemory,
    showContext: typeof config.showContext === "boolean" ? config.showContext : DEFAULT_FOOTER_CONFIG.showContext,
  };
}

function readGlobalFooterConfig(): FooterConfig {
  // Deliberately do not cache: memory.ts can import this module through a
  // different jiti resolution path than the active footer extension. Reading
  // the tiny settings file on render keeps live settings changes visible
  // without requiring /reload.
  return normalizeFooterConfig(readJson(globalSettingsPath()).oppi?.footer);
}

export function readFooterConfig(cwd?: string): FooterConfig {
  const global = readGlobalFooterConfig();
  const project = cwd ? readJson(projectSettingsPath(cwd)).oppi?.footer : undefined;
  return normalizeFooterConfig({ ...global, ...(project ?? {}) });
}

export function writeGlobalFooterConfig(config: FooterConfig): void {
  const path = globalSettingsPath();
  const data = readJson(path);
  data.oppi ??= {};
  data.oppi.footer = normalizeFooterConfig(config);
  writeJson(path, data);
  requestRender?.(true);
}

export function writeFooterConfig(cwd: string | undefined, config: FooterConfig): void {
  const normalized = normalizeFooterConfig(config);
  writeGlobalFooterConfig(normalized);

  // If this project has explicit footer overrides, update those keys too;
  // otherwise the newly-written global value can be masked and appear stale.
  if (!cwd) return;
  const path = projectSettingsPath(cwd);
  const data = readJson(path);
  const projectFooter = data.oppi?.footer;
  if (!projectFooter || typeof projectFooter !== "object") return;

  let changed = false;
  const nextProjectFooter: Partial<FooterConfig> = { ...projectFooter };
  for (const key of FOOTER_CONFIG_KEYS) {
    if (Object.prototype.hasOwnProperty.call(projectFooter, key) && nextProjectFooter[key] !== normalized[key]) {
      (nextProjectFooter as Record<keyof FooterConfig, FooterConfig[keyof FooterConfig]>)[key] = normalized[key];
      changed = true;
    }
  }
  if (!changed) return;

  data.oppi ??= {};
  data.oppi.footer = nextProjectFooter;
  writeJson(path, data);
  requestRender?.(true);
}

function modelKeyFor(model: ModelLike | undefined): string {
  return `${model?.provider ?? "unknown"}/${model?.id ?? "unknown"}`;
}

function modelKey(ctx: ExtensionContext): string {
  return modelKeyFor(ctx.model as ModelLike | undefined);
}

function providerFamily(provider: string | undefined): "openai-codex" | "openai" | "anthropic" | "copilot" | "other" {
  if (!provider) return "other";
  if (provider === "openai-codex") return "openai-codex";
  if (provider === "github-copilot" || provider.includes("copilot")) return "copilot";
  if (provider === "meridian") return "anthropic";
  if (provider.includes("openai")) return "openai";
  if (provider === "anthropic" || provider.includes("anthropic")) return "anthropic";
  return "other";
}

function usageGroupKey(model: ModelLike | undefined): string {
  if (!model) return "unknown";
  if (model.provider === "github-copilot" || model.provider.includes("copilot")) return "github-copilot";
  if (model.provider === "meridian") return "meridian";
  const family = providerFamily(model.provider);
  if (family === "openai-codex") return "openai-codex";
  if (family === "anthropic") return "anthropic";
  return model.provider;
}

function isSameModel(a: ModelLike | undefined, b: ModelLike | undefined): boolean {
  return Boolean(a && b && a.provider === b.provider && a.id === b.id);
}

function clampPercent(value: number | null | undefined): number | null {
  if (value === null || value === undefined || Number.isNaN(value)) return null;
  return Math.max(0, Math.min(100, value));
}

function formatTokens(tokens: number | null | undefined): string {
  if (tokens === null || tokens === undefined) return "";
  if (tokens < 1_000) return String(tokens);
  if (tokens < 10_000) return `${(tokens / 1_000).toFixed(1)}k`;
  if (tokens < 1_000_000) return `${Math.round(tokens / 1_000)}k`;
  return `${(tokens / 1_000_000).toFixed(tokens < 10_000_000 ? 1 : 0)}M`;
}

function formatWindowLabel(windowMinutes: number | undefined, fallback: string): string {
  if (!windowMinutes) return fallback;
  if (Math.abs(windowMinutes - 300) <= 5) return "5h";
  if (Math.abs(windowMinutes - 10_080) <= 30) return "7d";
  if (windowMinutes < 60) return `${Math.round(windowMinutes)}m`;
  if (windowMinutes < 24 * 60) return `${Math.round(windowMinutes / 60)}h`;
  return `${Math.round(windowMinutes / 1440)}d`;
}

function displayWindowLabel(label: string): string {
  const normalized = label.toLowerCase();
  if (normalized.startsWith("7d") || normalized.includes("week")) return "week";
  if (normalized.startsWith("5h")) return "5h";
  return label;
}

function formatDuration(ms: number, preferHours = false): string {
  if (ms <= 0) return "now";
  const minutes = ms / 60_000;
  if (minutes < 60) return `${Math.max(1, Math.ceil(minutes))}m`;
  const hours = ms / 3_600_000;
  if (preferHours || hours < 36) return `${hours < 10 ? hours.toFixed(1) : Math.round(hours)}h`;
  const days = ms / 86_400_000;
  return `${days < 10 ? days.toFixed(1) : Math.round(days)}d`;
}

function formatTimeLeft(resetsAt: number | undefined, preferHours = false): string {
  if (!resetsAt) return "";
  return formatDuration(resetsAt * 1_000 - Date.now(), preferHours);
}

function formatReset(resetsAt: number | undefined, compact = false): string {
  if (!resetsAt) return "";
  const ms = resetsAt * 1_000 - Date.now();
  if (ms <= 0) return "now";

  const date = new Date(resetsAt * 1_000);
  const sameDay = date.toDateString() === new Date().toDateString();
  const time = date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  if (compact || sameDay) return time;
  const day = date.toLocaleDateString([], { weekday: "short" });
  return `${day} ${time}`;
}

function bar(percent: number | null, width: number, theme: Theme, polarity: "used" | "remaining" = "used"): string {
  const empty = "░".repeat(width);
  if (percent === null) return theme.fg("dim", empty);
  const filled = Math.max(0, Math.min(width, Math.round((percent / 100) * width)));
  const color = polarity === "remaining"
    ? percent <= 10 ? "error" : percent <= 30 ? "warning" : "success"
    : percent >= 90 ? "error" : percent >= 70 ? "warning" : "success";
  return theme.fg(color, "█".repeat(filled)) + theme.fg("dim", "░".repeat(width - filled));
}

function remainingPercent(window: UsageWindow): number | null {
  return window.usedPercent === null ? null : clampPercent(100 - window.usedPercent);
}

function footerLimitWindow(window: UsageWindow, theme: Theme, width = 7, labelOverride?: string): string {
  const originalLabel = displayWindowLabel(window.label);
  const label = labelOverride ?? originalLabel;
  const remaining = remainingPercent(window);
  const pct = remaining === null ? "?" : `${Math.round(remaining)}% left`;
  const left = formatTimeLeft(window.resetsAt, originalLabel === "5h" || label === "session");
  const leftPart = left ? `${theme.fg("dim", `${left} left`)} ` : "";
  return `${theme.fg("muted", label)} ${leftPart}${bar(remaining, width, theme, "remaining")} ${theme.fg("dim", pct)}`;
}

function footerContextWindow(window: UsageWindow, theme: Theme, width = 7): string {
  const pct = window.usedPercent === null ? "?" : `${Math.round(window.usedPercent)}%`;
  const tokens = window.limitTokens
    ? `${formatTokens(window.usedTokens) || "?"}/${formatTokens(window.limitTokens)}`
    : formatTokens(window.usedTokens) || "?";
  return `${theme.fg("muted", "ctx")} ${theme.fg("dim", tokens)} ${bar(window.usedPercent, width, theme)} ${theme.fg("dim", pct)}`;
}

function sessionUsageParts(session: SessionUsage, auth: UsageSnapshot["auth"], theme: Theme, includeTurns: boolean): string[] {
  const parts: string[] = [];
  if (session.input) parts.push(`↑${formatTokens(session.input)}`);
  if (session.output) parts.push(`↓${formatTokens(session.output)}`);
  if (session.cacheRead) parts.push(`R${formatTokens(session.cacheRead)}`);
  if (session.cacheWrite) parts.push(`W${formatTokens(session.cacheWrite)}`);
  if (auth === "subscription") parts.push("plan");
  else if (session.cost) parts.push(`$${session.cost.toFixed(3)} est.`);
  if (includeTurns && session.turns) parts.push(theme.fg("dim", `${session.turns} turn${session.turns === 1 ? "" : "s"}`));
  return parts;
}

function footerSessionUsage(snapshot: UsageSnapshot, theme: Theme): string {
  const text = sessionUsageParts(snapshot.session, snapshot.auth, theme, false).join(" ") || "no provider tokens";
  return `${theme.fg("muted", "session")} ${theme.fg("dim", text)}`;
}

function hasProviderLimitWindow(window: UsageWindow): boolean {
  return window.source === "live" || window.source === "headers" || window.usedPercent !== null;
}

function contextWindow(ctx: ExtensionContext): UsageWindow {
  const usage = ctx.getContextUsage();
  const fallbackWindow = (ctx.model as ModelLike | undefined)?.contextWindow;
  const limitTokens = usage?.contextWindow ?? fallbackWindow;
  const tokens = usage?.tokens ?? null;
  const percent = usage?.percent ?? (tokens !== null && limitTokens ? (tokens / limitTokens) * 100 : null);
  return {
    label: "ctx",
    usedPercent: clampPercent(percent),
    usedTokens: tokens,
    limitTokens,
    source: "local",
  };
}

function authKindFor(ctx: ExtensionContext, model: ModelLike | undefined): UsageSnapshot["auth"] {
  if (!model) return "unknown";
  if (keyPlan(model.provider)) return "subscription";
  try {
    if (ctx.modelRegistry.isUsingOAuth(model as any)) {
      if (model.provider === "anthropic") return "Claude account";
      if (model.provider !== "openrouter") return "subscription";
    }
    if (ctx.modelRegistry.hasConfiguredAuth(model as any)) return "api-key";
  } catch {
    return "unknown";
  }
  return "unknown";
}

function totalUsageTokens(usage: any): number {
  if (!usage) return 0;
  return Number(usage.totalTokens ?? usage.total ?? 0) ||
    (Number(usage.input ?? 0) || 0) +
      (Number(usage.output ?? 0) || 0) +
      (Number(usage.cacheRead ?? 0) || 0) +
      (Number(usage.cacheWrite ?? 0) || 0);
}

function usageCost(usage: any): number {
  const cost = Number(usage?.cost?.total ?? usage?.cost ?? 0);
  return Number.isFinite(cost) ? cost : 0;
}

function usageMatchesModel(message: any, model: ModelLike | undefined): boolean {
  if (model?.provider && message.provider && message.provider !== model.provider) return false;
  if (model?.id && message.model && message.model !== model.id) return false;
  return true;
}

function collectSessionUsage(ctx: ExtensionContext, model: ModelLike | undefined): SessionUsage {
  const session: SessionUsage = {
    input: 0,
    output: 0,
    cacheRead: 0,
    cacheWrite: 0,
    totalTokens: 0,
    cost: 0,
    turns: 0,
  };

  for (const entry of ctx.sessionManager.getEntries()) {
    if (entry.type !== "message") continue;
    const message: any = entry.message;
    if (message.role !== "assistant" || !usageMatchesModel(message, model)) continue;
    const usage = message.usage;
    if (!usage) continue;

    session.input += Number(usage.input ?? 0) || 0;
    session.output += Number(usage.output ?? 0) || 0;
    session.cacheRead += Number(usage.cacheRead ?? 0) || 0;
    session.cacheWrite += Number(usage.cacheWrite ?? 0) || 0;
    session.totalTokens += totalUsageTokens(usage);
    session.cost += usageCost(usage);
    session.turns += 1;
  }

  return session;
}

function collectLocalTokens(ctx: ExtensionContext, model: ModelLike | undefined, windowMs: number): { usedTokens: number; resetAt?: number } {
  const now = Date.now();
  const cutoff = now - windowMs;
  let usedTokens = 0;
  let oldest: number | undefined;

  for (const entry of ctx.sessionManager.getEntries()) {
    if (entry.type !== "message") continue;
    const message: any = entry.message;
    if (message.role !== "assistant") continue;
    if (!usageMatchesModel(message, model)) continue;

    const timestamp = typeof message.timestamp === "number" ? message.timestamp : Date.parse(entry.timestamp);
    if (!timestamp || timestamp < cutoff) continue;
    const tokens = totalUsageTokens(message.usage);
    if (!tokens) continue;
    usedTokens += tokens;
    oldest = oldest === undefined ? timestamp : Math.min(oldest, timestamp);
  }

  return { usedTokens, resetAt: oldest ? Math.floor((oldest + windowMs) / 1_000) : undefined };
}

function envLimit(provider: string | undefined, modelId: string | undefined, kind: "5h" | "weekly"): number | undefined {
  const normalizedProvider = (provider ?? "unknown").toUpperCase().replace(/[^A-Z0-9]+/g, "_");
  const normalizedModel = (modelId ?? "unknown").toUpperCase().replace(/[^A-Z0-9]+/g, "_");
  const suffix = kind === "5h" ? "5H_TOKENS" : "WEEKLY_TOKENS";
  const candidates = [
    `OPPI_USAGE_${normalizedProvider}_${normalizedModel}_${suffix}`,
    `OPPI_USAGE_${normalizedProvider}_${suffix}`,
    `OPPI_USAGE_${providerFamily(provider).toUpperCase().replace(/[^A-Z0-9]+/g, "_")}_${suffix}`,
  ];
  for (const name of candidates) {
    const raw = process.env[name];
    if (!raw) continue;
    const value = Number(raw.replace(/_/g, ""));
    if (Number.isFinite(value) && value > 0) return value;
  }
  return undefined;
}

function localWindow(ctx: ExtensionContext, model: ModelLike | undefined, label: string, windowMs: number, limitKind: "5h" | "weekly"): UsageWindow {
  const { usedTokens, resetAt } = collectLocalTokens(ctx, model, windowMs);
  const limitTokens = envLimit(model?.provider, model?.id, limitKind);
  return {
    label,
    usedPercent: limitTokens ? clampPercent((usedTokens / limitTokens) * 100) : null,
    resetsAt: resetAt,
    usedTokens,
    limitTokens,
    source: "local",
  };
}

function localSnapshot(ctx: ExtensionContext, model: ModelLike | undefined = ctx.model as ModelLike | undefined, notes: string[] = []): UsageSnapshot {
  return {
    key: modelKeyFor(model),
    provider: model?.provider ?? "unknown",
    modelId: model?.id ?? "unknown",
    modelName: model?.name,
    auth: authKindFor(ctx, model),
    source: "local",
    fetchedAt: Date.now(),
    session: collectSessionUsage(ctx, model),
    fiveHour: localWindow(ctx, model, "5h", FIVE_HOURS_MS, "5h"),
    weekly: localWindow(ctx, model, "7d", SEVEN_DAYS_MS, "weekly"),
    notes,
  };
}

function decodeJwtPayload(token: string): any | undefined {
  try {
    const payload = token.split(".")[1];
    if (!payload) return undefined;
    const normalized = payload.replace(/-/g, "+").replace(/_/g, "/");
    const padded = normalized + "=".repeat((4 - (normalized.length % 4)) % 4);
    return JSON.parse(Buffer.from(padded, "base64").toString("utf8"));
  } catch {
    return undefined;
  }
}

function openAIAccountId(model: ModelLike, token: string): string | undefined {
  const credential = readStoredCredential(model.provider);
  const fromCredential = (credential as any)?.accountId;
  if (typeof fromCredential === "string" && fromCredential) return fromCredential;
  const payload = decodeJwtPayload(token);
  const accountId = payload?.["https://api.openai.com/auth"]?.chatgpt_account_id;
  return typeof accountId === "string" && accountId ? accountId : undefined;
}

function normalizeBaseUrl(value: string | undefined): string {
  return (value && value.trim() ? value : OPENAI_CODEX_BASE_URL).replace(/\/+$/, "");
}

function parseOpenAIWindow(raw: any): OpenAIRateLimitWindow | undefined {
  if (!raw || typeof raw !== "object") return undefined;
  const seconds = Number(raw.limit_window_seconds);
  const usedPercent = Number(raw.used_percent);
  const resetAt = Number(raw.reset_at);
  const resetAfterSeconds = Number(raw.reset_after_seconds);
  return {
    usedPercent: Number.isFinite(usedPercent) ? clampPercent(usedPercent) : null,
    windowMinutes: Number.isFinite(seconds) && seconds > 0 ? seconds / 60 : undefined,
    resetsAt: Number.isFinite(resetAt) && resetAt > 0
      ? resetAt
      : Number.isFinite(resetAfterSeconds) && resetAfterSeconds >= 0
        ? Math.floor(Date.now() / 1_000 + resetAfterSeconds)
        : undefined,
  };
}

function parseOpenAISnapshot(limitId: string | undefined, limitName: string | undefined, rateLimit: any, planType: string | undefined): OpenAIRateLimitSnapshot {
  return {
    limitId,
    limitName,
    planType,
    primary: parseOpenAIWindow(rateLimit?.primary_window),
    secondary: parseOpenAIWindow(rateLimit?.secondary_window),
  };
}

function openAISnapshotsFromPayload(payload: any): OpenAIRateLimitSnapshot[] {
  const planType = typeof payload?.plan_type === "string" ? payload.plan_type.trim() || undefined : undefined;
  const snapshots: OpenAIRateLimitSnapshot[] = [parseOpenAISnapshot("codex", undefined, payload?.rate_limit, planType)];

  const additional = Array.isArray(payload?.additional_rate_limits) ? payload.additional_rate_limits : [];
  for (const item of additional) {
    snapshots.push(
      parseOpenAISnapshot(
        typeof item?.metered_feature === "string" ? item.metered_feature : undefined,
        typeof item?.limit_name === "string" ? item.limit_name : undefined,
        item?.rate_limit,
        planType,
      ),
    );
  }

  const limits = snapshots.filter(snapshot => snapshot.primary || snapshot.secondary);
  // A plan can be reported independently of any remaining usage windows.
  return limits.length || !planType ? limits : [snapshots[0]];
}

function normalizeSearch(value: string | undefined): string {
  return (value ?? "").toLowerCase().replace(/[^a-z0-9]+/g, "");
}

function chooseOpenAISnapshot(snapshots: OpenAIRateLimitSnapshot[], modelId: string): OpenAIRateLimitSnapshot | undefined {
  const modelNeedle = normalizeSearch(modelId);
  const modelMatch = snapshots.find((snapshot) => {
    const haystack = normalizeSearch(`${snapshot.limitId ?? ""} ${snapshot.limitName ?? ""}`);
    return haystack && (haystack.includes(modelNeedle) || modelNeedle.includes(haystack));
  });
  return modelMatch ?? snapshots.find((snapshot) => snapshot.limitId === "codex") ?? snapshots[0];
}

function windowsFromOpenAISnapshot(snapshot: OpenAIRateLimitSnapshot): Pick<UsageSnapshot, "fiveHour" | "weekly"> {
  const windows = [snapshot.primary, snapshot.secondary].filter((window): window is OpenAIRateLimitWindow => Boolean(window));
  const week = windows.find(window => Math.abs((window.windowMinutes ?? 0) - 10_080) <= 30);
  const shorter = windows.filter(window => window !== week);
  const fiveHour =
    shorter.find(window => Math.abs((window.windowMinutes ?? 0) - 300) <= 5) ??
    shorter.sort((a, b) => (a.windowMinutes ?? Infinity) - (b.windowMinutes ?? Infinity))[0];
  const weekly = week ?? shorter.find(window => window !== fiveHour);

  return {
    fiveHour: {
      label: formatWindowLabel(fiveHour?.windowMinutes, "5h"),
      usedPercent: clampPercent(fiveHour?.usedPercent),
      windowMinutes: fiveHour?.windowMinutes,
      resetsAt: fiveHour?.resetsAt,
      source: fiveHour ? "live" : "unknown",
    },
    weekly: {
      label: formatWindowLabel(weekly?.windowMinutes, "7d"),
      usedPercent: clampPercent(weekly?.usedPercent),
      windowMinutes: weekly?.windowMinutes,
      resetsAt: weekly?.resetsAt,
      source: weekly ? "live" : "unknown",
    },
  };
}

async function fetchOpenAICodexUsage(ctx: ExtensionContext, model: ModelLike): Promise<UsageSnapshot> {
  const auth = await ctx.modelRegistry.getApiKeyAndHeaders(model as any);
  if (auth.ok === false) throw new Error(auth.error);
  if (!auth.apiKey) throw new Error("No OpenAI Codex OAuth token available");

  const accountId = openAIAccountId(model, auth.apiKey);
  if (!accountId) throw new Error("Could not resolve ChatGPT account id from OAuth token");

  const base = normalizeBaseUrl(model.baseUrl);
  const headers: Record<string, string> = {
    authorization: `Bearer ${auth.apiKey}`,
    "chatgpt-account-id": accountId,
    originator: "pi",
    accept: "application/json",
    "user-agent": "oppi-pi-package-usage/0.0.0",
  };

  const urls = [`${base}/wham/usage`, `${base}/api/codex/usage`];
  let lastError: string | undefined;
  for (const url of urls) {
    const response = await fetch(url, { headers, signal: ctx.signal }).catch((error) => {
      lastError = error instanceof Error ? error.message : String(error);
      return undefined;
    });
    if (!response) continue;
    const text = await response.text();
    if (!response.ok) {
      lastError = `${response.status} ${response.statusText}: ${text.slice(0, 300)}`;
      continue;
    }

    const payload = JSON.parse(text);
    const snapshots = openAISnapshotsFromPayload(payload);
    const selected = chooseOpenAISnapshot(snapshots, model.id);
    if (!selected) throw new Error("ChatGPT usage response did not include rate limits");
    const windows = windowsFromOpenAISnapshot(selected);
    return {
      key: modelKeyFor(model),
      provider: model.provider,
      modelId: model.id,
      modelName: model.name,
      auth: "subscription",
      planType: selected.planType,
      source: "openai-codex",
      fetchedAt: Date.now(),
      session: collectSessionUsage(ctx, model),
      ...windows,
      notes: [
        `Live ChatGPT Codex usage from ${url.replace(base, "")}`,
        selected.limitName ? `Matched limit: ${selected.limitName}` : `Matched limit: ${selected.limitId ?? "codex"}`,
      ],
    };
  }
  throw new Error(lastError ?? "Could not fetch ChatGPT usage");
}

function compactProviderError(error: unknown): string {
  const raw = error instanceof Error ? error.message : String(error);
  const status = raw.match(/\b(\d{3})\s+([^:]{2,80})(?::|$)/);
  const hasHtmlChallenge = /<!doctype html|<html|just a moment|cloudflare/i.test(raw);
  if (status && hasHtmlChallenge) return `${status[1]} ${status[2].trim()} (provider returned an HTML challenge)`;
  if (status) return `${status[1]} ${status[2].trim()}`;
  return raw
    .replace(/<[^>]*>/g, " ")
    .replace(/[\r\n\t]+/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 220);
}

function parseResetHeader(value: string | undefined): number | undefined {
  if (!value) return undefined;
  const asDate = Date.parse(value);
  if (!Number.isNaN(asDate)) return Math.floor(asDate / 1_000);

  const match = value.match(/(?:(\d+)h)?(?:(\d+)m)?(?:(\d+(?:\.\d+)?)s)?/i);
  if (!match) return undefined;
  const hours = Number(match[1] ?? 0);
  const mins = Number(match[2] ?? 0);
  const secs = Number(match[3] ?? 0);
  const total = hours * 3600 + mins * 60 + secs;
  return total > 0 ? Math.floor(Date.now() / 1_000 + total) : undefined;
}

function parseHeaderLimit(provider: string, headers: Record<string, string>): HeaderLimit | undefined {
  const lower = Object.fromEntries(Object.entries(headers).map(([key, value]) => [key.toLowerCase(), value]));
  const anthropicLimit = Number(lower["anthropic-ratelimit-tokens-limit"] ?? lower["anthropic-ratelimit-requests-limit"]);
  const anthropicRemaining = Number(lower["anthropic-ratelimit-tokens-remaining"] ?? lower["anthropic-ratelimit-requests-remaining"]);
  if (Number.isFinite(anthropicLimit) && anthropicLimit > 0 && Number.isFinite(anthropicRemaining)) {
    return {
      usedPercent: clampPercent(((anthropicLimit - anthropicRemaining) / anthropicLimit) * 100) ?? 0,
      resetsAt: parseResetHeader(lower["anthropic-ratelimit-tokens-reset"] ?? lower["anthropic-ratelimit-requests-reset"]),
      label: "API",
    };
  }

  const limit = Number(lower["x-ratelimit-limit-tokens"] ?? lower["x-ratelimit-limit-requests"]);
  const remaining = Number(lower["x-ratelimit-remaining-tokens"] ?? lower["x-ratelimit-remaining-requests"]);
  if (Number.isFinite(limit) && limit > 0 && Number.isFinite(remaining)) {
    return {
      usedPercent: clampPercent(((limit - remaining) / limit) * 100) ?? 0,
      resetsAt: parseResetHeader(lower["x-ratelimit-reset-tokens"] ?? lower["x-ratelimit-reset-requests"]),
      label: "API",
    };
  }

  return undefined;
}

function hasConfiguredAuth(ctx: ExtensionContext, model: ModelLike): boolean {
  try {
    return ctx.modelRegistry.hasConfiguredAuth(model as any);
  } catch {
    return false;
  }
}

function isOAuthModel(ctx: ExtensionContext, model: ModelLike | undefined): boolean {
  if (!model) return false;
  try {
    return ctx.modelRegistry.isUsingOAuth(model as any);
  } catch {
    return false;
  }
}

function preferRepresentative(ctx: ExtensionContext, candidate: ModelLike, existing: ModelLike): boolean {
  const current = ctx.model as ModelLike | undefined;
  if (isSameModel(candidate, current)) return true;
  if (isSameModel(existing, current)) return false;

  const candidateOAuth = isOAuthModel(ctx, candidate);
  const existingOAuth = isOAuthModel(ctx, existing);
  if (candidateOAuth !== existingOAuth) return candidateOAuth;

  return candidate.id.length < existing.id.length;
}

function shouldShowInUsage(model: ModelLike | undefined): boolean {
  return Boolean(model?.provider && model.id);
}

function connectedUsageModels(ctx: ExtensionContext): ModelLike[] {
  const current = shouldShowInUsage(ctx.model as ModelLike | undefined) ? (ctx.model as ModelLike | undefined) : undefined;
  const all = ctx.modelRegistry.getAll() as ModelLike[];
  const available = all.filter((model) => shouldShowInUsage(model) && hasConfiguredAuth(ctx, model));
  const candidates = current ? [current, ...available] : available;
  const representatives = new Map<string, ModelLike>();

  for (const model of candidates) {
    if (!model?.provider || !model.id || !shouldShowInUsage(model)) continue;
    if (!isSameModel(model, current) && !hasConfiguredAuth(ctx, model)) continue;
    const group = usageGroupKey(model);
    const existing = representatives.get(group);
    if (!existing || preferRepresentative(ctx, model, existing)) representatives.set(group, model);
  }

  const priority = (model: ModelLike) => {
    if (isSameModel(model, current)) return -10;
    const group = usageGroupKey(model);
    if (group === "openai-codex") return 0;
    if (group === "github-copilot") return 1;
    if (group === "openai") return 2;
    if (group === "anthropic") return 3;
    if (group === "meridian") return 4;
    return 10;
  };

  return Array.from(representatives.values()).sort((a, b) => priority(a) - priority(b) || a.provider.localeCompare(b.provider) || a.id.localeCompare(b.id));
}

async function refreshUsageForModel(ctx: ExtensionContext, model: ModelLike | undefined, force = false): Promise<UsageSnapshot> {
  const key = modelKeyFor(model);
  const last = refreshTimes.get(key) ?? 0;
  if (!force && Date.now() - last < USAGE_REFRESH_MS) {
    return currentUsageForModel(ctx, model);
  }

  refreshTimes.set(key, Date.now());
  if (model && providerFamily(model.provider) === "openai-codex" && isOAuthModel(ctx, model)) {
    try {
      const snapshot = await fetchOpenAICodexUsage(ctx, model);
      remoteUsageCache.set(key, snapshot);
      requestRender?.();
      return snapshot;
    } catch (error) {
      const fallback = localSnapshot(ctx, model, [`Could not fetch live ChatGPT usage: ${compactProviderError(error)}`]);
      remoteUsageCache.set(key, fallback);
      requestRender?.();
      return fallback;
    }
  }

  const fallback = localSnapshot(ctx, model, ["Pi-style session usage plus latest provider rate-limit headers when available."]);
  remoteUsageCache.set(key, fallback);
  requestRender?.();
  return fallback;
}

function currentUsageForModel(ctx: ExtensionContext, model: ModelLike | undefined = ctx.model as ModelLike | undefined): UsageSnapshot {
  const key = modelKeyFor(model);
  const cached = remoteUsageCache.get(key);
  if (cached) return cached;

  const header = headerLimitCache.get(key);
  if (header) {
    const local = localSnapshot(ctx, model);
    return {
      ...local,
      source: "headers",
      notes: ["Using latest provider rate-limit headers plus local rolling usage."],
      fiveHour: {
        label: header.label,
        usedPercent: clampPercent(header.usedPercent),
        resetsAt: header.resetsAt,
        source: "headers",
      },
    };
  }

  return localSnapshot(ctx, model);
}

function currentUsageReport(ctx: ExtensionContext): UsageReport {
  const models = connectedUsageModels(ctx);
  const selected = ctx.model as ModelLike | undefined;
  const activeModel = shouldShowInUsage(selected) ? selected : models[0];
  const active = currentUsageForModel(ctx, activeModel);
  const snapshots = models.length > 0 ? models.map((model) => currentUsageForModel(ctx, model)) : [active];
  if (!snapshots.some((snapshot) => snapshot.key === active.key)) snapshots.unshift(active);
  return { snapshots, active, context: contextWindow(ctx), generatedAt: Date.now() };
}

async function refreshUsageReport(pi: ExtensionAPI, ctx: ExtensionContext, force = false): Promise<UsageReport> {
  const models = connectedUsageModels(ctx);
  const selected = ctx.model as ModelLike | undefined;
  const activeModel = shouldShowInUsage(selected) ? selected : models[0];
  const uniqueModels = new Map<string, ModelLike | undefined>();
  if (activeModel) uniqueModels.set(modelKeyFor(activeModel), activeModel);
  for (const model of models) uniqueModels.set(modelKeyFor(model), model);
  if (uniqueModels.size === 0) uniqueModels.set("unknown/unknown", undefined);

  const snapshots = await Promise.all(Array.from(uniqueModels.values()).map((model) => refreshUsageForModel(ctx, model, force)));
  const active = snapshots.find((snapshot) => snapshot.key === modelKeyFor(activeModel)) ?? snapshots[0];
  if (active.provider === "openai-codex" && active.key === modelKey(ctx)) {
    pi.events.emit("oppi.usage.fast", { modelId: active.modelId, planType: active.planType });
  }
  return { snapshots, active, context: contextWindow(ctx), generatedAt: Date.now() };
}

function backgroundRefresh(pi: ExtensionAPI, ctx: ExtensionContext, force = false): void {
  if (!ctx.hasUI || process.env.PI_OFFLINE === "1") return;
  void refreshUsageReport(pi, ctx, force).catch(() => undefined);
}

function pwdLine(ctx: ExtensionContext, footerData: any, theme: Theme, width: number): string {
  let pwd = ctx.cwd;
  const home = process.env.HOME || process.env.USERPROFILE;
  if (home && pwd.startsWith(home)) pwd = `~${pwd.slice(home.length)}`;

  const branch = footerData.getGitBranch?.();
  if (branch) pwd = `${pwd} (${branch})`;

  const sessionName = ctx.sessionManager.getSessionName();
  if (sessionName) pwd = `${pwd} • ${sessionName}`;

  return truncateToWidth(theme.fg("dim", pwd), width, theme.fg("dim", "…"));
}


function thinkingToken(thinking: string): any {
  return `thinking${thinking[0]?.toUpperCase() ?? ""}${thinking.slice(1)}` as any;
}

function modelLabel(pi: ExtensionAPI, ctx: ExtensionContext, theme: Theme, footerData: any, includeProvider = true): string {
  const model = ctx.model;
  if (!model) return theme.fg("muted", "No model");
  const statuses = footerData?.getExtensionStatuses?.();
  const modes = codexModes(model);
  const parts = [theme.bold(theme.fg("accent", modelDisplayName(model, includeProvider)))];
  const base = model.reasoning ? String(pi.getThinkingLevel() ?? "") : "";
  const advanced = base === "high" && modes.fast ? statuses?.get("oppi.effort") : undefined;
  const level = advanced || base;
  if (level) {
    const token = level === "persistent" ? "warning" : level === "max" ? "thinkingXhigh" : thinkingToken(level);
    const label = level === "xhigh" ? "XHigh" : level[0].toUpperCase() + level.slice(1);
    parts.push(theme.bold(theme.fg(token, label)));
  }
  if (modes.fast) {
    const fast = statuses?.get("oppi.speed") === "Fast";
    parts.push(theme.fg(fast ? "warning" : "success", fast ? "Fast" : "Standard"));
  }
  return parts.join(theme.fg("muted", " · "));
}

function joinFooterParts(parts: string[], theme: Theme): string {
  return parts.join(theme.fg("dim", "  ·  "));
}

function alignRight(line: string, width: number): string {
  const lineWidth = visibleWidth(line);
  if (lineWidth >= width) return truncateToWidth(line, width, "…");
  return " ".repeat(width - lineWidth) + line;
}

function permissionLabel(theme: Theme): string {
  const color = permissionMode === "read-only"
    ? "success"
    : permissionMode === "default"
      ? "warning"
      : permissionMode === "full-access"
        ? "error"
        : "accent";
  return `${theme.fg("dim", "perm ")}${theme.fg(color as any, permissionMode)}`;
}

function footerHelpTogglePart(theme: Theme, config: FooterConfig): string {
  return `${theme.fg("accent", FOOTER_HELP_SHORTCUT_LABEL)} ${theme.fg("dim", config.showHelpBar ? "hide help" : "help")}`;
}

function keybindingHintsLine(theme: Theme, width: number, footerData?: any): string {
  const hasSuggestion = Boolean(footerData?.getExtensionStatuses?.()?.get?.("oppi.suggestNext"));
  if (hasSuggestion) {
    const suggestionParts = [
      `${theme.fg("accent", "Enter")} ${theme.fg("dim", "send suggestion")}`,
      `${theme.fg("accent", "→")} ${theme.fg("dim", "accept")}`,
      `${theme.fg("accent", "type")} ${theme.fg("dim", "replace")}`,
    ];
    return truncateToWidth(joinFooterParts(suggestionParts, theme), width, theme.fg("dim", "…"));
  }

  const fullParts = [
    `${theme.fg("accent", "Enter")} ${theme.fg("dim", "follow-up")}`,
    `${theme.fg("accent", "Ctrl+Enter")} ${theme.fg("dim", "steer")}`,
    `${theme.fg("accent", "Shift+Enter")} ${theme.fg("dim", "newline")}`,
    `${theme.fg("accent", "Alt+Up")} ${theme.fg("dim", "edit queued")}`,
    `${theme.fg("accent", BACKGROUND_TASKS_SHORTCUT_LABEL)} ${theme.fg("dim", "background")}`,
  ];
  const compactParts = [
    `${theme.fg("accent", "Enter")} ${theme.fg("dim", "follow-up")}`,
    `${theme.fg("accent", "Ctrl+Enter")} ${theme.fg("dim", "steer")}`,
    `${theme.fg("accent", "Shift+Enter")} ${theme.fg("dim", "newline")}`,
  ];
  const full = joinFooterParts(fullParts, theme);
  const compact = joinFooterParts(compactParts, theme);
  return truncateToWidth(visibleWidth(full) <= width ? full : compact, width, theme.fg("dim", "…"));
}

function usageFooterParts(snapshot: UsageSnapshot | undefined, theme: Theme, width: number, display: FooterUsageDisplay): string[] {
  if (!snapshot || display === "off") return [];
  const parts: string[] = [];
  if (display === "session-weekly" || display === "session") {
    parts.push(hasProviderLimitWindow(snapshot.fiveHour) ? footerLimitWindow(snapshot.fiveHour, theme, width) : footerSessionUsage(snapshot, theme));
  }
  if ((display === "session-weekly" || display === "weekly") && hasProviderLimitWindow(snapshot.weekly)) {
    parts.push(footerLimitWindow(snapshot.weekly, theme, width));
  }
  return parts;
}

export const __testUsageMath = {
  modelLabel,
  currentUsageReport,
  openAISnapshotsFromPayload,
  parseHeaderLimit,
  usageFooterParts,
  usageLines,
  windowsFromOpenAISnapshot,
};

function footerStatsLine(pi: ExtensionAPI, ctx: ExtensionContext, theme: Theme, width: number, footerData: any | undefined, config: FooterConfig): string {
  const report = currentUsageReport(ctx);
  const selected = ctx.model as ModelLike | undefined;
  const selectedHasUsage = shouldShowInUsage(selected);
  const active = selectedHasUsage ? currentUsageForModel(ctx, selected) : undefined;
  const memoryStatus = footerData?.getExtensionStatuses?.()?.get?.("oppi.memory");
  const memoryPart = typeof memoryStatus === "string" && memoryStatus.trim()
    ? theme.fg("accent", memoryStatus.trim())
    : undefined;

  const buildParts = (compact: boolean): string[] => {
    const barWidth = compact ? 5 : 8;
    return [
      config.showModel ? modelLabel(pi, ctx, theme, footerData, !compact || width >= 62) : undefined,
      footerHelpTogglePart(theme, config),
      ...usageFooterParts(active, theme, barWidth, config.usageDisplay),
      config.showPermission ? permissionLabel(theme) : undefined,
      config.showMemory ? memoryPart : undefined,
      config.showContext ? footerContextWindow(report.context, theme, barWidth) : undefined,
    ].filter((part): part is string => Boolean(part));
  };

  let line = joinFooterParts(buildParts(false), theme);
  if (visibleWidth(line) <= width) return alignRight(line, width);

  line = joinFooterParts(buildParts(true), theme);
  return alignRight(line, width);
}

class OppiFooter {
  constructor(
    private readonly pi: ExtensionAPI,
    private readonly ctx: ExtensionContext,
    private readonly theme: Theme,
    private readonly footerData: any,
  ) {}

  invalidate(): void {}
  dispose(): void {}

  render(width: number): string[] {
    // Keep OPPi's footer intentionally tight. Do not append extension status
    // passthrough lines here: token/cost meter extensions commonly publish
    // verbose status strings ("sess ... ($...) | week ..."), which recreates
    // the clutter this footer is meant to replace.
    const config = readFooterConfig(this.ctx.cwd);
    const lines = [footerStatsLine(this.pi, this.ctx, this.theme, width, this.footerData, config)];
    if (config.showPath) lines.unshift(pwdLine(this.ctx, this.footerData, this.theme, width));
    if (config.showHelpBar) lines.push(keybindingHintsLine(this.theme, width, this.footerData));
    return lines;
  }
}

function installFooter(pi: ExtensionAPI, ctx: ExtensionContext): void {
  if (!ctx.hasUI) return;
  ctx.ui.setFooter((tui, theme, footerData) => {
    requestRender = (force = false) => tui.requestRender(force);
    return new OppiFooter(pi, ctx, theme, footerData);
  });
}

function reinstallKnownFooters(pi: ExtensionAPI): void {
  for (const ctx of footerContexts) installFooter(pi, ctx);
  requestRender?.(true);
}

function isFooterHelpShortcut(data: string): boolean {
  return FOOTER_HELP_SHORTCUTS.some((shortcut) => matchesKey(data, shortcut));
}

function refreshFooterNow(pi: ExtensionAPI, ctx: ExtensionContext): void {
  installFooter(pi, ctx);
  reinstallKnownFooters(pi);
  requestRender?.(true);
}

function toggleFooterHelp(pi: ExtensionAPI, ctx: ExtensionContext): void {
  const config = readFooterConfig(ctx.cwd);
  const next = { ...config, showHelpBar: !config.showHelpBar };
  writeFooterConfig(ctx.cwd, next);
  pi.events.emit(FOOTER_CONFIG_CHANGED_EVENT, { cwd: ctx.cwd, config: next });
  refreshFooterNow(pi, ctx);
  ctx.ui.notify(`OPPi hotkey help bar ${next.showHelpBar ? "shown" : "hidden"}.`, "info");
}

function installFooterHelpInputListener(pi: ExtensionAPI, ctx: ExtensionContext): void {
  if (!ctx.hasUI || footerInputUnsubscribers.has(ctx)) return;
  const unsubscribe = ctx.ui.onTerminalInput((data) => {
    if (!isFooterHelpShortcut(data)) return undefined;
    toggleFooterHelp(pi, ctx);
    return { consume: true };
  });
  footerInputUnsubscribers.set(ctx, unsubscribe);
}

function installFooterAfterSessionHandlers(pi: ExtensionAPI, ctx: ExtensionContext): void {
  footerContexts.add(ctx);
  installFooter(pi, ctx);
  installFooterHelpInputListener(pi, ctx);
  // Re-assert once after the current session_start dispatch finishes. This
  // makes the OPPi footer win over any other package that also calls setFooter
  // during startup without requiring a Pi fork.
  setTimeout(() => {
    try {
      installFooter(pi, ctx);
      requestRender?.();
    } catch {
      // Session may already be stale in short print-mode runs.
    }
  }, 0);
}

function usageWindowLine(window: UsageWindow, theme: Theme): string {
  const remaining = remainingPercent(window);
  const pct = window.usedPercent === null || remaining === null
    ? "remaining unknown"
    : `${remaining.toFixed(1)}% remaining (${window.usedPercent.toFixed(1)}% used)`;
  const left = formatTimeLeft(window.resetsAt, displayWindowLabel(window.label) === "5h");
  const reset = formatReset(window.resetsAt);
  const tokens = window.limitTokens
    ? ` • ${formatTokens(window.usedTokens) || "?"}/${formatTokens(window.limitTokens)}`
    : window.usedTokens !== undefined && window.usedTokens !== null
      ? ` • ${formatTokens(window.usedTokens)} observed`
      : "";
  const note = window.note ? theme.fg("dim", ` • ${window.note}`) : "";
  const resetText = left ? ` • ${left} left${reset ? ` (resets ${reset})` : ""}` : reset ? ` • resets ${reset}` : "";
  return `${window.label.padEnd(12)} ${bar(remaining, 20, theme, "remaining")}  ${pct}${resetText}${tokens}${note}`;
}

function sessionUsageLine(snapshot: UsageSnapshot, theme: Theme): string {
  const parts = sessionUsageParts(snapshot.session, snapshot.auth, theme, true);
  return `${"Session".padEnd(12)} ${parts.length ? parts.join(" ") : theme.fg("dim", "no provider tokens observed")}`;
}

function snapshotHeader(snapshot: UsageSnapshot, activeKey: string, theme: Theme): string {
  const active = snapshot.key === activeKey ? theme.fg("success", " active") : "";
  const plan = snapshot.planType ? ` • ${snapshot.planType}` : "";
  return `${theme.fg("accent", theme.bold(`${snapshot.provider}/${snapshot.modelId}`))}${active}${theme.fg("dim", ` • ${snapshot.auth} • ${snapshot.source}${plan}`)}`;
}

function usageLines(ctx: ExtensionContext, report: UsageReport, theme: Theme): string[] {
  const lines: string[] = [];
  lines.push(theme.fg("accent", theme.bold("OPPi Usage")));
  lines.push("");

  for (const [index, snapshot] of report.snapshots.entries()) {
    if (index > 0) lines.push("");
    lines.push(snapshotHeader(snapshot, report.active.key, theme));
    lines.push(sessionUsageLine(snapshot, theme));
    lines.push(usageWindowLine(snapshot.fiveHour, theme));
    lines.push(usageWindowLine(snapshot.weekly, theme));
    if (snapshot.key === report.active.key && ctx.model && snapshot.key === modelKeyFor(ctx.model) && codexModes(ctx.model).fast) {
      lines.push(theme.fg("accent", fastUsage(ctx.model.id, snapshot.planType)));
    }

    if (snapshot.additionalWindows?.length) {
      lines.push(theme.fg("muted", "Provider buckets:"));
      for (const window of snapshot.additionalWindows) lines.push(usageWindowLine(window, theme));
    }

    if (snapshot.notes.length > 0) {
      for (const note of snapshot.notes) lines.push(theme.fg("dim", `• ${note}`));
    }
  }

  lines.push("");
  lines.push(theme.fg("muted", "Active context:"));
  lines.push(usageWindowLine(report.context, theme));

  const localOnly = report.snapshots.some((snapshot) => snapshot.source === "local" || snapshot.source === "headers");
  if (localOnly) {
    lines.push("");
    lines.push(theme.fg("dim", "Tip: set OPPI_USAGE_<PROVIDER>_5H_TOKENS and OPPI_USAGE_<PROVIDER>_WEEKLY_TOKENS for calibrated local bars."));
  }

  lines.push("");
  lines.push(theme.fg("dim", "Enter/Esc closes • /usage refreshes connected providers"));
  return lines;
}

async function showUsage(ctx: ExtensionCommandContext, report: UsageReport): Promise<void> {
  if (!ctx.hasUI) {
    const summary = report.snapshots
      .map((snapshot) => {
        const fiveHour = remainingPercent(snapshot.fiveHour);
        const weekly = remainingPercent(snapshot.weekly);
        return `${snapshot.provider}/${snapshot.modelId}: ${snapshot.fiveHour.label} ${fiveHour === null ? "?" : Math.round(fiveHour)}% left • ${snapshot.weekly.label} ${weekly === null ? "?" : Math.round(weekly)}% left`;
      })
      .join(" | ");
    ctx.ui.notify(summary, "info");
    return;
  }

  await ctx.ui.custom<void>((_tui, theme, _kb, done) => {
    const container = new Container();
    const rebuild = () => {
      container.clear();
      container.addChild(new DynamicBorder((s: string) => theme.fg("accent", s)));
      for (const line of usageLines(ctx, report, theme)) container.addChild(new Text(line, 1, 0));
      container.addChild(new DynamicBorder((s: string) => theme.fg("accent", s)));
    };
    rebuild();
    return {
      render: (width: number) => container.render(width),
      invalidate: () => {
        container.invalidate();
        rebuild();
      },
      handleInput: (data: string) => {
        if (matchesKey(data, "enter") || matchesKey(data, "escape") || matchesKey(data, "ctrl+c")) done();
      },
    };
  });
}

export default function usageExtension(pi: ExtensionAPI) {
  for (const shortcut of FOOTER_HELP_SHORTCUTS) {
    pi.registerShortcut(shortcut, {
      description: "Toggle OPPi hotkey help footer",
      handler: async (ctx) => toggleFooterHelp(pi, ctx),
    });
  }

  pi.events.on(FOOTER_CONFIG_CHANGED_EVENT, () => {
    reinstallKnownFooters(pi);
  });

  pi.events.on("oppi.permissions.mode", (data) => {
    const mode = (data as { mode?: string } | undefined)?.mode;
    if (mode) {
      permissionMode = mode;
      requestRender?.();
    }
  });

  pi.on("session_start", async (_event, ctx) => {
    installFooterAfterSessionHandlers(pi, ctx);
    backgroundRefresh(pi, ctx);
  });

  pi.on("model_select", async (_event, ctx) => {
    footerContexts.add(ctx);
    installFooter(pi, ctx);
    backgroundRefresh(pi, ctx, true);
  });

  pi.on("after_provider_response", async (event, ctx) => {
    const model = ctx.model as ModelLike | undefined;
    if (!model || !shouldShowInUsage(model)) return;
    const headerLimit = parseHeaderLimit(model.provider, event.headers);
    if (headerLimit) {
      headerLimitCache.set(modelKey(ctx), headerLimit);
      requestRender?.();
    }
  });

  pi.on("agent_end", async (event, ctx) => {
    if (ctx.hasUI) {
      const auth = authKindFor(ctx, ctx.model);
      const line = turnUsage(event.messages, auth === "subscription" || auth === "Claude account");
      if (line) ctx.ui.notify(line, "info");
    }
    installFooter(pi, ctx);
    backgroundRefresh(pi, ctx);
    requestRender?.();
  });

  pi.on("session_shutdown", async (_event, ctx) => {
    footerContexts.delete(ctx);
    footerInputUnsubscribers.get(ctx)?.();
    footerInputUnsubscribers.delete(ctx);
    requestRender = undefined;
  });

  pi.registerCommand("usage", {
    description: "Show unified usage for connected non-Claude providers plus active context.",
    handler: async (_args, ctx) => {
      ctx.ui.notify("Refreshing connected provider usage…", "info");
      const report = await refreshUsageReport(pi, ctx, true);
      await showUsage(ctx, report);
    },
  });

  pi.registerCommand("stats", {
    description: "Alias for /usage. OPPi replaces Pi's token/cost stats with subscription-aware usage.",
    handler: async (_args, ctx) => {
      ctx.ui.notify("/stats is now /usage in OPPi.", "info");
      const report = await refreshUsageReport(pi, ctx, true);
      await showUsage(ctx, report);
    },
  });
}
