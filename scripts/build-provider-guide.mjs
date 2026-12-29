import fs from "node:fs";
import assert from "node:assert/strict";
const read = (f) => fs.readFileSync(f, "utf8").replace(/\r/g, "").trimEnd();
const proto = (f) => read("crates/oppi-protocol/src/" + f);
const data = (f) => JSON.parse(proto(f + ".json"));
const catalog = {
  ...data("pi-providers"),
  ...data("omp-providers"),
  google: { name: "Google Gemini", models: data("google-models") },
  kiro: { name: "Kiro CLI", discovery: true, models: {} },
  "github-copilot": { name: "GitHub Copilot", models: data("copilot-models") },
  "openai-codex": {
    name: "ChatGPT · Codex",
    models: Object.fromEntries(
      [
        ...proto("account-models.rs")
          .split("OPENAI_CODEX_MODEL_CATALOG")[1]
          .matchAll(/"([^"]+)"/g),
      ].map(([, id]) => [id, {}]),
    ),
  },
};
for (const [id, rows] of Object.entries(data("omp-models"))) Object.assign(catalog[id].models, rows);
const keyPages = data("key-pages");
const core = read("crates/oppi-core/src/core_parts/accounts.rs");
const set = (k) =>
  new Set(
    [
      ...core
        .split("pub const " + k + ":")[1]
        .split("];")[0]
        .matchAll(/"(.+?)"/g),
    ].map(([, id]) => id),
  );
const cloud = set("CLOUD_PROVIDERS"),
  device = set("DEVICE_ACCOUNTS"),
  browser = set("BROWSER_ACCOUNTS");
const escape = (v) =>
  v.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
const href = (url, label) => {
  const u = new URL(url);
  assert.equal(u.protocol, "https:");
  return '<a rel="noopener noreferrer" target="_blank" href="' + escape(u.href) + '">' + label + "</a>";
};
const md = (s) =>
  escape(s)
    .replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, label, url) => (url.startsWith("https:") ? href(url, label) : label))
    .replace(/\x60([^\x60]+)\x60/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>");
const plain = (s) => s.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replaceAll(/[\x60*]/g, "");
const guide = read("docs/providers.md");
const parity = read("docs/provider-parity.md");
const requirements = {};
for (const line of guide
  .split("## Account requirements")[1]
  .split("### Keys")[0]
  .split("\n")
  .filter((l) => l.startsWith("| "))) {
  const [, names, req] = line.split("|");
  for (const [, id] of names.matchAll(/\x60([^\x60]+)\x60/g)) requirements[id] = md(req.trim());
}
const routes = {
  anthropic: ["Claude.ai", "claude", "claude-subscription"],
  google: ["Antigravity", "google", "gemini-subscription"],
  meta: ["Muse Code", "meta", "muse-code"],
  "kimi-code-global": ["Kimi Global", "kimi", "kimi-subscription"],
  "kimi-coding": ["Kimi China", "kimi-cn", "kimi-cn-subscription"],
  xai: ["Grok Build", "grok", "grok-subscription"],
  "github-copilot": ["Copilot CLI", "copilot-cli", "copilot-cli"],
  mistral: ["Vibe", "vibe", "mistral-vibe"],
  kiro: ["Kiro CLI", "kiro", "kiro-cli"],
  "gitlab-duo": ["GitLab CLI", "gitlab", "glab"],
};
const routeHelp = Object.fromEntries(
  Object.keys(routes).map((id) => {
    const [name, plan, worker] = routes[id];
    const row = guide
      .split("\n")
      .find(
        (l) =>
          l.startsWith("| [") && l.includes("`/login subscription " + plan + "`") && l.includes("`" + worker + "`"),
      );
    assert.ok(row, id);
    const info = row.slice(2, -2).split(" | ");
    return [
      id,
      "Install " +
        md(info[0]) +
        " separately. " +
        md(info[3]) +
        " Use <code>--provider " +
        worker +
        "</code> for this connection. The client handles sign-in. OPPi handles project tools and permissions. Check paid overages in your account.",
    ];
  }),
);
const notes = {
  anthropic:
    "On Windows, use /login claude check to inspect Claude Code. OPPi recognizes a verified Any Buddy pet change. Review other digest mismatches and cancel if unsure. Revoke a file approval with /login claude forget. " +
    "For another Claude.ai plan use Add Claude.ai profile in /login claude. Claude Code keeps the logins separate. Open /usage to check available plan limits, resets and usage credits without a model prompt. For API billing, use a Claude Console workspace. A developer profile requires a configured SDK profile, or a trusted ant executable for browser or code sign-in. Organization keys require a workspace ID. " +
    href("https://code.claude.com/docs/en/legal-and-compliance", "Review Claude.ai plan terms") +
    ".",
  google:
    "Choose a personal Google plan in the client. Enter manual codes only there. OPPi checks for plan quota first. For project billing, use a separate API key or Cloud account.",
  "github-copilot":
    "Replace studio.ghe.com with your GitHub Enterprise Cloud host. CLI login switches the active account. Direct profiles require a device app registration and keep each host separate.",
  "opencode-go": "Check overages before enabling “Use balance” in OpenCode. The Zen endpoint is separate.",
  opencode: "Zen charges its own balance. Use opencode-go for a Go subscription.",
  "muse-code":
    "For separate Model API billing, see " +
    href("https://dev.meta.ai/help/subscriptions/what-is-a-muse-code-subscription", "Meta’s subscription rules") +
    ".",
  "anthropic-long-lived": href(
    "https://code.claude.com/docs/en/legal-and-compliance",
    "Anthropic authentication rules",
  ),
  "xai-oauth": "Use the xai connection for an approved device client. A managed token is another explicit option.",
  perplexity: "Pro and Max subscriptions do not include API credits.",
};
const token = {
  "anthropic-google": "ANTHROPIC_GOOGLE_CLOUD_ACCESS_TOKEN",
  anthropic: "ANTHROPIC_AUTH_TOKEN",
  "github-copilot": "COPILOT_GITHUB_TOKEN",
  xai: "XAI_OAUTH_TOKEN",
  "qwen-portal": "QWEN_OAUTH_TOKEN",
};
const priority = [
  "anthropic",
  "openai",
  "github-copilot",
  "google",
  "kimi-coding",
  "kimi-code-global",
  "meta",
  "xai",
  "openrouter",
  "opencode",
  "opencode-go",
  "openai-codex",
];
const rows = parity
  .split("\n")
  .filter((l) => /^\| \[?\x60/.test(l))
  .map((line) => {
    const cells = line.slice(2, -2).split(" | "),
      [tag, pi, omp, rust] = cells;
    const id = plain(tag),
      c = catalog[id],
      tool = cells.length === 5,
      diff = cells.length === 4;
    assert.match(id, /^[a-z0-9._-]+$/);
    assert.equal(!!c, cells.length === 6, id);
    const name =
      c?.name ||
      {
        "google-ai-ultra": "Google AI Ultra",
        "muse-code": "Muse Code",
        "anthropic-long-lived": "Claude OAuth",
        liquid: "Liquid",
        nace: "Nace",
        exa: "Exa",
        typesafe: "TypeSafe",
        parallel: "Parallel",
        kagi: "Kagi",
        tavily: "Tavily",
      }[id] ||
      id.replaceAll("-", " ").replace(/\b[a-z]/g, (t) => t.toUpperCase());
    const list = c?.discovery,
      models = c && (!list || id === "fireworks-nexus") ? Object.keys(c.models) : [];
    const refresh = !!c && cells[4].endsWith(" ↻"),
      restricted = models.filter((key) => c.models[key].requiresAccount);
    if (c) assert.equal(list ? "List" : String(models.length), cells[4].replace(/ ↻$/, ""), id);
    const route = routes[id];
    const cmd = route
      ? [
          [route[0], "/login subscription " + route[1]],
          ["Check plan", "/login subscription " + route[1] + " status"],
        ]
      : [];
    if (id === "anthropic")
      cmd.push(
        ["Work plan", "/login subscription claude --name work"],
        ["Work SSO", "/login subscription claude login --sso --name work"],
        ["Plan worker", "oppi-rs --provider anthropic --auth bridge:work --model sonnet"],
        ["All options", "/login claude"],
        ["Check file", "/login claude check"],
        ["Console profile", "/login account anthropic work"],
        ["New browser", "/login account anthropic work --browser"],
        ["By code", "/login account anthropic work --no-browser"],
        ["Organization key", "/login key anthropic workspace"],
      );
    if (id === "google") cmd.push(["Manual login", "/login subscription google login --no-browser"]);
    if (id === "github-copilot")
      cmd.push(
        ["All options", "/login copilot"],
        ["CLI browser", "/login subscription copilot-cli login --browser"],
        ["CLI enterprise", "/login subscription copilot-cli login --enterprise studio.ghe.com"],
        ["Direct profile", "/login account github-copilot work --enterprise studio.ghe.com"],
        ["Select profile", "/login account github-copilot work"],
        ["Work profile", "oppi-rs --provider github-copilot --auth account:work"],
      );
    if (id === "openrouter") cmd.push(["By code", "/login account openrouter --no-browser"]);
    if (id === "kiro") cmd.push(["Headless key", 'oppi-rs --provider kiro --auth token "Check the tests"']);
    if (id === "openai-codex")
      cmd.push(["Browser", "/login subscription codex"], ["Device", "/login subscription codex --device"]);
    if (browser.has(id)) cmd.push(["Browser", "/login account " + id]);
    if (browser.has(id) && id !== "openrouter") cmd.push(["Open link yourself", "/login account " + id + " --no-browser"]);
    if (device.has(id)) cmd.push(["Device", "/login account " + id + (browser.has(id) ? " --device" : "")]);
    if (cloud.has(id)) cmd.push(["Cloud", "/login cloud " + id]);
    if (
      ["google", "google-vertex", "amazon-bedrock", "bedrock-mantle", "anthropic-google", "anthropic-aws"].includes(
        id,
      )
    )
      cmd.push(["Link profile", "/login cloud " + id + " studio"]);
    if (token[id]) cmd.push(["Managed", "/login token " + id]);
    if (c?.loopback) cmd.push(["Local", "/login local " + id]);
    if (!diff && id !== "kiro" && id !== "openai-codex" && id !== "anthropic-google") {
      cmd.push(["Private key", "/login key " + id], ["Named key", "/login key " + id + " --name studio"]);
      if (id !== "github-copilot") cmd.push(["Environment", "/login api " + id]);
    }
    const env = diff
      ? []
      : [...new Set([...cells.at(-1).matchAll(/\x60([A-Z0-9_]+)\x60/g)].map(([, k]) => k).concat(token[id] || []))];
    const note = [
      routeHelp[id] ? '<div class="plan">' + routeHelp[id] + "</div>" : "",
      notes[id],
      requirements[id],
      c?.loopback ? "Use a running loopback server. A local proxy can forward requests to a paid upstream." : "",
      tool ? "Connect explicitly to enable this tool. Its billing is separate from the model." : "",
      keyPages[id] ? href(keyPages[id], "Open provider console ↗") : "",
    ]
      .filter(Boolean)
      .join(" ");
    return {
      id,
      name,
      pi: plain(pi),
      omp: plain(omp),
      status: plain(rust),
      info: md(rust),
      env,
      cmd,
      models,
      restricted,
      refresh,
      note,
      list,
      tool,
      diff,
      local: !!c?.loopback,
      bridge: !!route,
      account: !!route || browser.has(id) || device.has(id) || id === "openai-codex" || id === "anthropic",
      cloud: cloud.has(id),
    };
  });
assert.equal(rows.filter((row) => !row.tool && !row.diff).length, Object.keys(catalog).length);
assert.equal(new Set(rows.map((r) => r.id)).size, rows.length);
for (const id of [...browser, ...device, ...cloud, ...Object.keys(routes)]) assert.ok(catalog[id], id);
const rank = (id) => (priority.includes(id) ? priority.indexOf(id) : priority.length);
rows.sort((a, b) => rank(a.id) - rank(b.id));

const snapshot = parity.split("\n")[2];
const fields = {
  VERSION: escape(JSON.parse(read("package.json")).version),
  COUNT: Object.keys(catalog).length,
  BRIDGES: rows.filter((r) => r.bridge).length,
  LOCAL: rows.filter((r) => r.local).length,
  TOOLS: rows.filter((r) => r.tool).length,
  PI: snapshot.match(/\[Pi ([\d.]+)\]/)[1],
  OMP: snapshot.match(/\[Oh My Pi ((?:after )?[\d.]+)\]/)[1],
  SOURCE: md(snapshot),
  LICENSES: escape(proto("pi-providers.LICENSE") + "\n\n" + proto("omp-providers.LICENSE")),
  ROWS: JSON.stringify(rows).replaceAll("<", "\\u003c"),
};
const html = read("scripts/provider-guide.html").replace(/\{\{([A-Z]+)\}\}/g, (_, field) => {
  assert.ok(Object.hasOwn(fields, field), field);
  return fields[field];
});
assert.ok(html.includes("const providers = [") && html.endsWith("</html>"));
fs.writeFileSync(process.argv[2], html + "\n");
console.log("Built provider guide with", rows.length, "entries");
