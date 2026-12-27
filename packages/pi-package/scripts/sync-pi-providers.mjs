// Run from the repo root with pnpm dependencies installed. No login, extensions or network.
import assert from "node:assert/strict";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { builtinProviders } from "@earendil-works/pi-ai/providers/all";
import { getSupportedThinkingLevels } from "@earendil-works/pi-ai";

import { engines, ompCatalog, refreshable } from "./sync-omp-providers.mjs";
import { providerParity } from "./provider-parity.mjs";
const providers = builtinProviders();
// Accepted key names share a provider and a billing method. Account tokens are separate.
const aliases = {
  "cloudflare-ai-gateway": ["CLOUDFLARE_AI_GATEWAY_API_KEY"],
  "cloudflare-workers-ai": ["CLOUDFLARE_API_TOKEN","CLOUDFLARE_AUTH_TOKEN"],
  "huggingface": ["HUGGINGFACE_HUB_TOKEN"],
  "meta": ["MODEL_API_KEY"],
  "abliteration": ["ABLIT_KEY"],
  "alibaba-token-plan": ["BAILIAN_TOKEN_PLAN_API_KEY"],
  "charm-hyper": ["HYPER_API_KEY"],
  "commandcode": ["COMMANDCODE_API_KEY","CMD_API_KEY"],
  "coralbricks": ["CORALBRICKS_API_KEY"],
  "coralbricks-subscription": ["CORALBRICKS_SUBSCRIPTION_KEY"],
  "coreweave": ["WANDB_API_KEY"],
  "neuralwatt": ["NW_API_KEY"],
  "sakana": ["FUGU_API_KEY"],
  "scaleway": ["SCW_API_KEY"],
};

// Pin the credential name and destination independently of model metadata and user settings.
const routes = {
  "amazon-bedrock": ["AWS_BEARER_TOKEN_BEDROCK", "amazon.nova-lite-v1:0", "bedrock-runtime.us-east-1.amazonaws.com"],
  "azure": ["AZURE_OPENAI_API_KEY", "gpt-6-luna", "azure.com"],
  "cloudflare-ai-gateway": ["CLOUDFLARE_API_KEY", "claude-haiku-5-5", "gateway.ai.cloudflare.com"],
  "cloudflare-workers-ai": ["CLOUDFLARE_API_KEY", "@cf/deepseek-ai/deepseek-v4.1-flash-1214", "api.cloudflare.com"],
  "google-vertex": ["GOOGLE_CLOUD_API_KEY", "gemini-3.5-flash-lite", "aiplatform.googleapis.com"],
  "openai": ["OPENAI_API_KEY", "gpt-6-luna", "api.openai.com"],
  "radius": ["RADIUS_API_KEY", "claude-haiku-5-5", "radius.pi.dev"],
  "ant-ling": ["ANT_LING_API_KEY", "Ling-3.0-flash", "api.ant-ling.com"],
  "anthropic": ["ANTHROPIC_API_KEY", "claude-haiku-5-5", "api.anthropic.com"],
  "baseten": ["BASETEN_API_KEY", "openai/gpt-oss-120b", "inference.baseten.co"],
  "cerebras": ["CEREBRAS_API_KEY", "gpt-oss-120b", "api.cerebras.ai"],
  "deepseek": ["DEEPSEEK_API_KEY", "deepseek-flash", "api.deepseek.com"],
  "fireworks": ["FIREWORKS_API_KEY", "accounts/fireworks/models/deepseek-v4p1-flash", "api.fireworks.ai"],
  "groq": ["GROQ_API_KEY", "openai/gpt-oss-120b", "api.groq.com"],
  "huggingface": ["HF_TOKEN", "moonshotai/Kimi-K2.6", "router.huggingface.co"],
  "kimi-coding": ["KIMI_API_KEY", "k3", "api.kimi.com"],
  "meta": ["META_API_KEY", "muse-ember-1.0", "api.meta.ai"],
  "minimax": ["MINIMAX_API_KEY", "MiniMax-M3.1-Flash", "api.minimax.io"],
  "minimax-cn": ["MINIMAX_CN_API_KEY", "MiniMax-M3.1-Flash", "api.minimaxi.com"],
  "mistral": ["MISTRAL_API_KEY", "mistral-small-latest", "api.mistral.ai"],
  "moonshotai": ["MOONSHOT_API_KEY", "kimi-k2.6", "api.moonshot.ai"],
  "moonshotai-cn": ["MOONSHOT_API_KEY", "kimi-k2.6", "api.moonshot.cn"],
  "nvidia": ["NVIDIA_API_KEY", "minimaxai/minimax-m3.1-flash", "integrate.api.nvidia.com"],
  "opencode": ["OPENCODE_API_KEY", "gpt-6-luna", "opencode.ai"],
  "opencode-go": ["OPENCODE_API_KEY", "gpt-6-luna", "opencode.ai"],
  "openrouter": ["OPENROUTER_API_KEY", "openai/gpt-6-luna", "openrouter.ai"],
  "qwen-token-plan": ["QWEN_TOKEN_PLAN_TEAM_API_KEY", "deepseek-v4.1-flash", "token-plan.maas.qwencloudapi.com"],
  "qwen-token-plan-cn": ["QWEN_TOKEN_PLAN_TEAM_CN_API_KEY", "deepseek-v4.1-flash", "token-plan.maas.qianwenaiapi.com"],
  "qwen-token-plan-individual": ["QWEN_TOKEN_PLAN_INDIVIDUAL_API_KEY", "deepseek-v4.1-flash", "token-plan.maas.qwencloudapi.com"],
  "qwen-token-plan-individual-cn": ["QWEN_TOKEN_PLAN_INDIVIDUAL_CN_API_KEY", "deepseek-v4.1-flash", "token-plan.maas.qianwenaiapi.com"],
  "together": ["TOGETHER_API_KEY", "Qwen/Qwen3.5-9B", "api.together.ai"],
  "vercel-ai-gateway": ["AI_GATEWAY_API_KEY", "openai/gpt-6-luna", "ai-gateway.vercel.sh"],
  "xai": ["XAI_API_KEY", "grok-4.3", "api.x.ai"],
  "xiaomi": ["XIAOMI_API_KEY", "mimo-v2.6-flash", "api.xiaomimimo.com"],
  "xiaomi-token-plan-ams": ["XIAOMI_TOKEN_PLAN_AMS_API_KEY", "mimo-v2.6-flash", "token-plan-ams.xiaomimimo.com"],
  "xiaomi-token-plan-cn": ["XIAOMI_TOKEN_PLAN_CN_API_KEY", "mimo-v2.6-flash", "token-plan-cn.xiaomimimo.com"],
  "xiaomi-token-plan-sgp": ["XIAOMI_TOKEN_PLAN_SGP_API_KEY", "mimo-v2.6-flash", "token-plan-sgp.xiaomimimo.com"],
  "zai": ["ZAI_API_KEY", "glm-5.3", "api.z.ai"],
  "zai-coding-cn": ["ZAI_CODING_CN_API_KEY", "glm-5.3", "open.bigmodel.cn"],
};

function nativeRoute(provider, m) {
  if (provider === "azure") return [m.api === "azure-openai-responses" ? "responses" : "chat", "https://azure.com"];
  if (provider === "google") return ["vertex", m.baseUrl];
  if (provider === "google-vertex") return ["vertex", "https://aiplatform.googleapis.com"];
  if (provider === "amazon-bedrock") return ["bedrock", "https://bedrock-runtime.us-east-1.amazonaws.com"];
  if (provider === "radius") return ["radius", m.baseUrl];
  // Console translates Gemini via Chat Completions. These gateways expose a single compatible chat API.
  if (m.api === "google-generative-ai" && provider.startsWith("opencode")) {
    return ["chat", m.baseUrl.replace(/google\/v1beta$/, "openai/v1")];
  }
  if (provider === "openrouter") return ["chat", "https://openrouter.ai/api/v1"];
  if (provider === "vercel-ai-gateway" || provider === "mistral") return ["chat", m.baseUrl + "/v1"];
  const api = {"openai-completions":"chat", "openai-responses":"responses", "anthropic-messages":"messages"}[m.api];
  assert.ok(api, `Unsupported API for ${provider}/${m.id}`);
  return [api, m.baseUrl];
}

function nativeModel(provider, m) {
  const [api, base] = nativeRoute(provider, m);
  const c = m.compat ?? {};
  const levelMap = m.thinkingLevelMap ?? {};
  let levels = getSupportedThinkingLevels(m);
  let style = api === "messages" ? (c.forceAdaptiveThinking ? "adaptive" : "budget")
    : provider === "openrouter" ? "openrouter" : c.thinkingFormat;
  if (c.supportsReasoningEffort === false || style === "baseten") {
    if (["deepseek","zai","qwen","together"].includes(style)) {
      levels = levels.filter(l => l === "off" || l === (levels.includes("high") ? "high" : levels.at(-1)));
      style += "-toggle";
    } else levels = ["off"];
  }
  if (api === "messages" && style === "adaptive") levels = levels.filter(l => l !== "minimal");
  if (provider === "mistral") levels = ["off"];
  const map = Object.fromEntries(levels.filter(l => levelMap[l] && levelMap[l] !== l).map(l => [l, levelMap[l]]));
  const price = t => [t.input, t.cacheRead, t.cacheWrite, t.output];
  const rate = m.cost.input || m.cost.output ? price(m.cost) : [];
  for (const tier of m.cost.tiers ?? []) rate.push(tier.inputTokensAbove, ...price(tier));
  assert.ok(levels.length && m.contextWindow > 0 && m.maxTokens > 0 && /^[^\s\x00-\x1f]+$/.test(m.id));
  return {api, base, context:m.contextWindow, max:m.maxTokens, levels, ...(Object.keys(map).length && {map}),
    ...(style && style !== "openai" && {style}), ...(c.requiresReasoningContentOnAssistantMessages && {replay:true}),
    ...(c.maxTokensField === "max_completion_tokens" && {completionLimit:true}), ...(rate.length && {rate})};
}

const lines = [];
for (const [id, [env, initial, host]] of Object.entries(routes)) {
  const provider = providers.find(p => p.id === id);
  assert.ok(provider?.auth.apiKey, `Missing key-based provider ${id}`);
  const models = new Map();
  for (const m of provider.getModels()) {
    // OpenCode's zero-price chat models require its own client.
    if (id.startsWith("opencode") && !m.cost.input && !m.cost.output) continue;
    if (/(?:-|:)batch$/.test(m.id)) continue;
    const model = nativeModel(id, m);
    assert.equal(new URL(model.base).origin, "https://" + host);
    assert.ok(!models.has(m.id), `Duplicated ${id}/${m.id}`);
    models.set(m.id, model);
  }
  assert.ok(models.has(initial), `Invalid default model for ${id}`);
  const header = JSON.stringify({name:provider.name, env, initial, aliases:aliases[id], refresh:refreshable.has(id) || undefined}).slice(0,-1);
  const rows = [...models].map(([key, data]) => `    ${JSON.stringify(key)}:${JSON.stringify(data)}`);
  lines.push(`  "${id}": ${header},"models":{\n${rows.join(",\n")}\n  }}`);
}
const output = "{\n" + lines.join(",\n") + "\n}\n";
function sync(relative, text) {
  const path = new URL(relative, import.meta.url);
  if (existsSync(path) && readFileSync(path,"utf8").replaceAll("\r\n","\n") === text) return;
  assert.ok(!process.argv.includes("--check"), "Run node packages/pi-package/scripts/sync-pi-providers.mjs to update "+relative);
  writeFileSync(path, text);
}
sync("../../../crates/oppi-protocol/src/pi-providers.json", output);
// Deep Research agents require the separate Interactions API and cannot serve as coding models.
const google = providers.find(p => p.id === "google").getModels().filter(m => !m.id.startsWith("deep-research-"));
const gemini = google.map(m => {
  const spec = nativeModel("google", m);
  assert.equal(spec.base, "https://generativelanguage.googleapis.com/v1beta");
  return `  ${JSON.stringify(m.id)}:${JSON.stringify(spec)}`;
});
sync("../../../crates/oppi-protocol/src/google-models.json", "{\n" + gemini.join(",\n") + "\n}\n");
const copilot = providers.find(p => p.id === "github-copilot").getModels();
const copilotData = copilot.map(m => {
  const spec = nativeModel("github-copilot",m);
  assert.equal(spec.base, "https://api.individual.githubcopilot.com");
  return `  ${JSON.stringify(m.id)}:${JSON.stringify(spec)}`;
});
sync("../../../crates/oppi-protocol/src/copilot-models.json", "{\n" + copilotData.join(",\n") + "\n}\n");
function fallback(id, initial) {
  const ids = providers.find(p => p.id === id).getModels().map(m => m.id);
  assert.ok(ids.includes(initial) && ids.every(v => /^[a-z0-9._-]+$/.test(v)));
  return [
    `pub const ${id.replaceAll("-","_").toUpperCase()}_MODEL_CATALOG: &[&str] = &[`,
    ...[initial, ...ids.filter(v => v !== initial)].map(v => `    "${v}",`),
    "];",
  ];
}
sync("../../../crates/oppi-protocol/src/account-models.rs", [
  "// Picker fallbacks generated by packages/pi-package/scripts/sync-pi-providers.mjs.",
  ...fallback("github-copilot","gpt-5.3-codex"),
  ...fallback("openai-codex","gpt-6.2-sol"), "",
].join("\n"));
const extraFile = "../../../crates/oppi-protocol/src/omp-providers.json";
const opt = process.argv.indexOf("--omp");
const modelsFile = "../../../crates/oppi-protocol/src/omp-models.json";
const catalog = JSON.parse(output);
if (opt >= 0) {
  const snapshot = ompCatalog(process.argv[opt+1],aliases,catalog);
  sync(extraFile,snapshot.providers);
  sync(modelsFile,snapshot.models);
}
const extras = JSON.parse(readFileSync(new URL(extraFile,import.meta.url),"utf8"));
const additions = JSON.parse(readFileSync(new URL(modelsFile,import.meta.url),"utf8"));
for (const [id,models] of Object.entries(additions)) {
  for (const [model,spec] of Object.entries(models)) {
    const expected="https://"+routes[id][2]+(id==="xai"?"/v1":"");
    assert.ok(!Object.hasOwn(catalog[id].models,model) && spec.base===expected,id+"/"+model);
    catalog[id].models[model]=spec;
  }
}
for (const [id,p] of Object.entries(extras)) {
  assert.ok(!Object.hasOwn(routes,id) && p.models[p.initial] && /^[A-Z0-9_]+$/.test(p.env));
  routes[id] = [p.env,p.initial];
}
for (const [id,names] of Object.entries(aliases)) {
  assert.ok(routes[id] && names.every(name => /^[A-Z0-9_]+$/.test(name) && routes[id][0] !== name));
  if (Object.hasOwn(extras,id)) assert.deepEqual(extras[id].aliases,names);
}
for (const id of refreshable) assert.ok((catalog[id] ?? extras[id])?.refresh,"Check the model list route for "+id);
sync("../../../docs/provider-parity.md", providerParity(providers, {...catalog,...extras}, new Set(Object.keys(engines)), opt >= 0 ? process.argv[opt+1] : undefined, gemini.length));
const defaults = Object.entries(routes).map(([id,[env, initial]]) =>
  `  "${id}": ${JSON.stringify({env, initial,aliases:aliases[id],loopback:extras[id]?.loopback})},`);
sync("../../cli/src/provider-defaults.ts", [
  "// Generated by packages/pi-package/scripts/sync-pi-providers.mjs",
  "export const providerDefaults = {", ...defaults, "} as const;", "",
].join("\n"));
console.log(`${lines.length} Pi and ${Object.keys(extras).length} additional providers · ${Object.values({...catalog,...extras}).reduce((n,p) => n + Object.keys(p.models).length, 0)} catalog routes + ${gemini.length} Gemini and ${copilot.length} Copilot models`);
