type DisplayModel = { provider: string; id: string; api?: string };

const providers: Record<string, string> = {
  "openai-codex": "OpenAI",
  openai: "OpenAI",
  "github-copilot": "GitHub Copilot",
  anthropic: "Anthropic",
  opencode: "OpenCode Zen",
  "opencode-go": "OpenCode Go",
  openrouter: "OpenRouter",
  "kimi-coding": "Kimi Code",
  deepseek: "DeepSeek",
  google: "Google",
  "google-ai-ultra": "Google AI Ultra",
  meridian: "Meridian",
};

export function modelDisplayName(model: DisplayModel, withProvider = true): string {
  const id = model.id.replace(/^(?:models|openai|anthropic|google)\//, "");
  const named = /^gpt-(\d+(?:\.\d+)?)-(astra|sol|luna|terra|codex)$/.exec(id);
  const claude = /^claude-(opus|sonnet|haiku)-(\d+)[.-](\d+)$/.exec(id);
  const gemini = /^gemini-(?:4-)?(helium|neon|hydrogen|carbon|argon)$/.exec(id);
  const shortName = named ? `${capitalize(named[2])} ${named[1]}`
    : claude ? `${capitalize(claude[1])} ${claude[2]}.${claude[3]}`
    : gemini ? "Gemini " + capitalize(gemini[1])
    : id === "gemini-3.5-flash-lite" ? "Gemini 3.5 Flash-Lite"
    : id.replace(/^gpt-([\d.]+)$/, "GPT $1");
  return withProvider ? `${providers[model.provider] ?? model.provider} - ${shortName}` : shortName;
}

function capitalize(value: string) {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

// Only opt in on known Codex models. A gateway can expose the same model ID.
export function codexModes(model?: DisplayModel) {
  const codex = model?.provider === "openai-codex" && model.api === "openai-codex-responses";
  const persistent = codex && model.id === "gpt-6.3-astra";
  return { persistent, fast: persistent || (codex && model.id === "gpt-6.2-sol") };
}
