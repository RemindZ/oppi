// Compiled with the provider catalog. Labels distinguish methods in source from issued credentials.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const aliases = { "kimi-coding":"kimi-code", moonshotai:"moonshot", opencode:"opencode-zen" };
const outsideOmp = new Set(["anthropic-aws","anthropic-google","ant-ling","radius","moonshotai-cn","zai-coding-cn","qwen-token-plan","qwen-token-plan-cn","qwen-token-plan-individual","qwen-token-plan-individual-cn"]);
// Pi also stores delegated AWS profiles and Google application credentials under apiKey.
const piMethods = {
  "amazon-bedrock":"Key / AWS",
  anthropic:"Key / Claude OAuth / [bridge](https://github.com/earendil-works/pi-claude-code)",
  "github-copilot":"Token / device",
  "google-vertex":"Key / ADC",
  "kimi-coding":"Key / device",
  meta:"Key / Muse device",
  openai:"Key / ChatGPT",
  "openai-codex":"Browser / device",
  openrouter:"Key / browser",
  radius:"Key / browser / device",
  xai:"Key / device",
};
const ompMethods = {
  kiro:"Kiro login / CLI key",
  "amazon-bedrock": "Key / AWS",
  "bedrock-mantle":"Key / AWS",
  anthropic:"Key / Claude OAuth",
  "anthropic-foundry":"Foundry via `anthropic`",
  "fireworks-nexus":"Nexus CLI OAuth / key",
  "github-copilot":"GitHub login",
  "gitlab-duo":"PKCE / token",
  "google-vertex":"Key / ADC",
  kilo:"Kilo login",
  "kimi-code-global":"Device / key",
  "kimi-coding":"Device / key",
  mistral:"Key / Vibe",
  "openai-codex":"Browser / device",
  openrouter:"Key / browser",
  otari:"Key / browser",
  perplexity:"Key / account",
  "qwen-portal":"Key / token",
  snowflake:"Snowflake login",
  stencil:"Key / browser",
};
const managed = { anthropic:"ANTHROPIC_AUTH_TOKEN", "github-copilot":"COPILOT_GITHUB_TOKEN", xai:"XAI_OAUTH_TOKEN", "qwen-portal":"QWEN_OAUTH_TOKEN" };
const access = {
  kiro:"[Kiro CLI bridge](providers.md#subscription-clients) · browser login or explicit [headless key](https://kiro.dev/docs/cli/authentication/)",
  "alibaba-coding-plan":"Plan key + region",
  "alibaba-token-plan":"Plan key + region",
  "amazon-bedrock":"AWS chain, named profile or bearer key",
  anthropic:"[Claude Code bridge with named plans and SSO](providers.md#claude) · Console profile (browser or code via ant), managed API token, WIF or developer key",
  azure:"Key, Entra device¹ or service principal",
  "anthropic-aws":"[Claude Platform on AWS](https://platform.claude.com/docs/en/build-with-claude/claude-platform-on-aws) key or AWS IAM · workspace and region",
  "anthropic-google":"[Google Cloud](https://platform.claude.com/docs/en/build-with-claude/claude-models-on-google-cloud/anthropic-managed) browser¹, ADC or managed token. No API keys",
  "anthropic-foundry":"[Foundry](https://platform.claude.com/docs/en/build-with-claude/claude-in-microsoft-foundry) key or Entra device¹ / app. Mythos requires Entra",
  "bedrock-mantle":"AWS chain, named profile or bearer key · [Claude Messages](https://platform.claude.com/docs/en/build-with-claude/claude-in-amazon-bedrock) and Responses",
  "cloudflare-ai-gateway":"Key + account and gateway",
  "cloudflare-workers-ai":"Key + account ID",
  coreweave:"Key + team/project",
  "fireworks-nexus":"[Nexus key](https://docs.fireworks.ai/nexus/manual-setup) · Auto or open model, serverless charges can apply. No CLI sign-in",
  firepass:"[Existing passes](https://docs.fireworks.ai/firepass) · limited availability",
  "cline-pass":"[Pass API](https://docs.cline.bot/getting-started/clinepass) through 15 Jan 2027. No client-only free models",
  "minimax-code":"[M Plan or Token Plan](https://platform.minimax.io/docs/m-plan/usage-rules)",
  "minimax-code-cn":"Plan key · China",
  "coralbricks-subscription":"Subscription key",
  stepfun:"Pay-as-you-go key · global",
  "stepfun-cn":"Pay-as-you-go key · China",
  "stepfun-plan":"[Step Plan](https://platform.stepfun.ai/docs/en/step-plan/overview) key · global",
  "stepfun-plan-cn":"Step Plan key · China",
  umans:"Coding plan key",
  "github-copilot":"[Copilot CLI bridge](providers.md#github-copilot) · browser or device, [personal and enterprise profiles](providers.md#github-copilot)¹, saved fine-grained PAT or managed token",
  "gitlab-duo":"[GitLab CLI](providers.md#subscription-clients), browser¹ or PAT, then gateway exchange",
  google:"[Antigravity bridge with browser or manual login](providers.md#subscription-clients) · separate Gemini API via browser¹, ADC profiles or key",
  "google-vertex":"Browser¹ or ADC profiles including partner models. Express key for Gemini",
  kilo:"Key, browser with dynamic registration or device¹. Optional balance with `--usage`",
  "kimi-coding":"[Kimi Code bridge](providers.md#subscription-clients), device¹ or membership key · China",
  "kimi-code-global":"[Kimi Code bridge](providers.md#subscription-clients), device¹ or membership key · global",
  modal:"Proxy token · US West, EU West or dedicated endpoint",
  xiaomi:"Pay-as-you-go key",
  meta:"[Muse Code bridge](providers.md#subscription-clients) · separate Model API key",
  mistral:"[Vibe bridge](providers.md#subscription-clients) · separate [API allowance](https://docs.mistral.ai/vibe/code/cli/api-keys-profiles)",
  openai:"Sign in with ChatGPT or explicit API key",
  "openai-codex":"Existing login or registered browser/device¹",
  opencode:"Zen key and balance",
  "opencode-go":"Go plan key",
  openrouter:"Browser or one-time code issues a key, or use your own",
  otari:"Key or browser where open apps or registration permit it. Regional budget with `usage:read`",
  perplexity:"[Agent API](https://docs.perplexity.ai/docs/agent-api/openai-compatibility) key · [Pro and Max exclude API credits](https://docs.perplexity.ai/docs/getting-started/projects)",
  "qwen-portal":"Key or managed token",
  radius:"Browser, device or key",
  snowflake:"Local application OAuth or programmatic token",
  stencil:"Browser¹ or key",
  xai:"[Grok bridge](providers.md#subscription-clients), device¹, managed token or API key. Grok Build requires an account",
  zai:"Coding endpoint with a plan key",
};
// Other upstream IDs include aliases and services outside the turn loop.
const separate = {
  "anthropic-long-lived":["Long-lived OAuth","Use the [Claude Code bridge](providers.md#claude). OPPi never imports Claude.ai tokens."],
  "antigravity-cli":["CLI via ACP","`/login subscription google` uses [headless Antigravity](https://antigravity.google/docs/faq/) with OPPi tools over MCP."],
  apple:["On device","Apple Foundation Models requires supported Apple hardware."],
  cursor:["Cursor account","Use `/login subscription grok` for eligible [Grok Build](https://docs.grok.com/x-subscription/sign-in-domains) accounts. Legacy Cursor sessions are separate."],
  devin:["Browser","[Devin CLI permissions](https://docs.devin.ai/cli/reference/permissions) allow automatic tool execution. No verified OPPi-only tool mode."],
  "devin-cli":["CLI","[Devin hooks](https://docs.devin.ai/cli/extensibility/hooks/overview) can fail open on errors or timeouts."],
  "devin-windsurf":["Windsurf","[Windsurf sign-in](https://docs.devin.ai/cli/enterprise/devin-auth) belongs to its client. No supported model-only connection verified."],
  "gitlab-duo-agent":["OAuth","Use `/login subscription gitlab` for Duo models with OPPi tools. [Headless Duo CLI](https://docs.gitlab.com/editor_extensions/security_considerations/) can auto-approve tools."],
  "google-ai-ultra":["Plan login","[Direct login requires an eligible app](https://aistudio.google.com/docs/google-ai-plan-in-other-apps). Use the Antigravity bridge with its own allowances."],
  local:["Local classifiers","No remote login. See loopback models above. The local classifier is separate."],
  "muse-code":["Device","`/login subscription meta` uses the official [Muse Code client](https://dev.meta.ai/docs/muse-code/subscriptions)."],
  "openai-codex-device":["Device","Use `/login subscription codex --device` with your own registration."],
  web:["Search engines","No general web login. See the explicit search connections above."],
  "xai-oauth":["Device","Use `/login account xai` with your own registration or `/login subscription grok` through the official CLI."],
  "zai-coding-plan":["OAuth","Upstream identifies as ZCode. Use `zai` with a [coding key](https://docs.z.ai/api-reference/introduction)."],
};
const services = {
  exa:"EXA_API_KEY", kagi:"KAGI_API_KEY", parallel:"PARALLEL_API_KEY", tavily:"TAVILY_API_KEY",
  liquid:"LIQUID_API_KEY", nace:"NACE_API_KEY", typesafe:"TYPESAFE_API_KEY",
};
const code = v => "`"+v+"`";
const row = (...cells) => "| "+cells.join(" | ")+" |";

export function providerParity(providers, catalog, engines, checkout, geminiCount) {
  const pi = new Map(providers.map(p => [p.id,p]));
  const keys = JSON.parse(readFileSync(new URL("../../../crates/oppi-protocol/src/key-pages.json",import.meta.url),"utf8"));
  const label = id => keys[id] ? "["+code(id)+"]("+keys[id]+")" : code(id);
  const routes = {
    ...catalog,
    kiro:{discovery:true,env:"KIRO_API_KEY"},
    "github-copilot": {refresh:true,count:pi.get("github-copilot").getModels().length},
    "openai-codex": {refresh:true,count:pi.get("openai-codex").getModels().length},
    google:{refresh:true,env:"GEMINI_API_KEY",aliases:["GOOGLE_API_KEY"],count:geminiCount},
  };
  const ids = Object.keys(routes).sort();
  const omp = ids.filter(id=>id!=="anthropic-foundry" && !outsideOmp.has(id) && !engines.has(id)).map(id=>aliases[id] ?? id);
  omp.push(...Object.keys(services),...Object.keys(separate));
  assert.deepEqual([...pi.keys()].filter(id=>!Object.hasOwn(routes,id) && !Object.hasOwn(services,id)),[]);
  assert.equal(omp.length,new Set(omp).size);
  if (checkout) {
    const dir=join(checkout,"packages/catalog/src/compat/rules/auth");
    const upstream=readdirSync(dir).filter(p=>p.endsWith(".kdl") && p!=="_order.kdl").map(p=>p.slice(0,-4));
    assert.deepEqual(omp.sort(),upstream.sort(),"Review changes to the Oh My Pi sign-in list");
  }
  for(const [id,page] of Object.entries(keys)){
    const u=new URL(page);
    assert.ok((Object.hasOwn(routes,id)||Object.hasOwn(services,id)) && u.protocol==="https:" && !u.username && !u.password);
  }
  const lines=[
    "# Provider and account comparison",
    "",
    "Source snapshot · 28 December 2026 · [Pi 1.12.0](https://github.com/earendil-works/pi/tree/d5c6ac060b2949b62a0ff274da7e27fb10ed0cbb/packages/ai/src) · [Oh My Pi after 19.8.15](https://github.com/can1357/oh-my-pi/tree/022f05f52cfd3a3806e356b32be47909061ff249/packages/catalog/src/compat/rules/auth)",
    "",
    "The table covers "+pi.size+" Pi built-ins and "+omp.length+" Oh My Pi authentication entries. Rust OPPi has "+ids.length+" model connections including "+ids.filter(id=>routes[id].loopback).length+" selectable loopback servers. Tool-only services are listed separately. [Setup and billing](providers.md) explains what is needed for each sign-in.",
    "",
    "- **Bridge** runs the installed official client behind OPPi. The client owns its sign-in and renewal. OPPi handles project tools and approvals. Counts cover the bundled catalog. Client-specific choices can differ. For GitLab Duo the CLI handles sign-in and OPPi sends the model request. [Connect a subscription](providers.md#subscription-clients).",
    "- **Key** means the provider’s credential, including plan keys and tokens. Use `/login key <id>` to store it privately, add `--name studio` to save a separate key or use `/login api <id>` to read the listed environment variable. Linked IDs open provider dashboards.",
    "- **¹** requires your own registered client and provider approval where applicable. **Managed token** (use `/login token <id>`) reads a dedicated environment variable and leaves rotation to its owner. No other application's client identity is bundled.",
    "- **Models** counts bundled choices or fallbacks. **List** discovers models on connection. **↻** marks the "+ids.filter(id=>routes[id].refresh||routes[id].discovery).length+" providers with `/model refresh`. An entry in a list does not guarantee access or a price.",
    "- **—** means absent from that upstream registry. **Compatibility** means an engine rule without a dedicated Oh My Pi login. Upstream entries describe source behavior, including restricted methods. Rust coverage is based on local protocol fixtures. No live entitlement was checked.",
    "",
    "## Native model connections",
    "",
    row("Rust ID","Pi","Oh My Pi","Rust OPPi","Models","Environment"),
    "| --- | --- | --- | --- | ---: | --- |",
  ];
  for (const id of ids) {
    const p=routes[id], a=pi.get(id)?.auth;
    if (a?.oauth) assert.ok(piMethods[id], "Review Pi OAuth for "+id);
    const piLabel=a ? piMethods[id] ?? "Key" : "—";
    const ompLabel=outsideOmp.has(id) ? "—" : engines.has(id) ? "Compatibility" : (ompMethods[id] ?? "Key")+(aliases[id] ? " "+code(aliases[id]) : "");
    const modes=access[id] ?? (p.loopback ? "Loopback or key" : id.startsWith("xiaomi-token-plan-") ? "Regional Token Plan key" : "Key");
    const names=p.env ? [p.env,...(p.aliases ?? [])].map(code) : [];
    if (managed[id]) names.push(code(managed[id])+" (managed)");
    if (id==="anthropic") names.push(code("ANTHROPIC_WORKSPACE_ID")+" (organization keys)");
    const env=names.join("<br>") || "—";
    const models=p.discovery?"List":p.count??Object.keys(p.models).length;
    lines.push(row(label(id),piLabel,ompLabel,modes,models+(p.refresh||p.discovery?" ↻":""),env));
  }
  lines.push("","## Optional tools","","Enable a service explicitly. Its requests can have separate costs. These connections leave the coding model unchanged.","",
    row("Service","Pi","Oh My Pi","OPPi tool","Environment key"),"| --- | --- | --- | --- | --- |");
  for (const [id,env] of Object.entries(services)){
    lines.push(row(label(id),pi.has(id)?"Key":"—","Key",["liquid","nace","typesafe"].includes(id)?"Decision":"Search",code(env)));
  }
  lines.push("","## Aliases and remaining differences","",
    row("Upstream ID","Pi","Oh My Pi","Rust OPPi"),"| --- | --- | --- | --- |");
  for (const [id,[method,status]] of Object.entries(separate)){
    lines.push(row(code(id),id==="google-ai-ultra"?"Opt-in login":"—",method,status));
  }
  lines.push("","Generated by `packages/pi-package/scripts/sync-pi-providers.mjs`. Run with `--check` and optionally `--omp <checkout>` to check the pinned upstream login IDs too.","");
  return lines.join("\n");
}
