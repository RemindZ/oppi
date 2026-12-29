// Stand-ins for the official CLIs, launched only by subscription-bridge.test.mjs.
import assert from "node:assert/strict";
import {
  appendFileSync,
  readFileSync,
  writeFileSync,
  realpathSync,
  mkdirSync,
  statSync,
} from "node:fs";
import { basename, dirname, join, relative } from "node:path";
import { createInterface } from "node:readline";
import { spawnSync } from "node:child_process";

const [exe, ...args] = process.argv.slice(2);
const root = realpathSync.native(dirname(exe));
const state = join(root, "fixture-state");
const mode = readFileSync(state, "utf8");
const log = (message) => appendFileSync(join(root, "calls"), message + "\n");
process.on("uncaughtExceptionMonitor", (error) => log("fixture failure " + error.stack));
const emit = (item) => console.log(JSON.stringify(item));
const flag = (name) => args[args.indexOf(name) + 1];
const claude = basename(exe).startsWith("claude");
if (claude && process.env.CLAUDE_CONFIG_DIR) {
  log("profile " + basename(process.env.CLAUDE_CONFIG_DIR));
}
const muse = basename(exe).startsWith("muse");
const kimi = basename(exe).startsWith("kimi");
const grok = basename(exe).startsWith("grok");
const vibe = basename(exe).startsWith("vibe-acp");
const copilot = basename(exe).startsWith("copilot");
const kiro = basename(exe).startsWith("kiro-cli");
const glab = basename(exe).startsWith("glab");
const kiroKey = kiro && mode.startsWith("key-");
const profile = basename(process.env.HOME);
const model = flag("--model");
const send = (kind, body) => emit({ event: kind, [kind]: body });
const input = createInterface({ input: process.stdin });
const usage = { input_tokens: 12, output_tokens: 7 };
assert.match(basename(process.cwd()), /^oppi-bridge-/);
for (const name of [
  "OPPI_HOME",
  "OPPI_TEST_TOKEN",
  "OPPI_CLAUDE_CODE_CLI",
  "OPPI_CLAUDE_CODE_SHA256",
  "ANTHROPIC_API_KEY",
  "ANTHROPIC_AUTH_TOKEN",
  "GEMINI_API_KEY",
  "GOOGLE_APPLICATION_CREDENTIALS",
  "GOOGLE_GEMINI_BASE_URL",
  "ANTHROPIC_BASE_URL",
  "ANTHROPIC_MODEL",
  "GITHUB_TOKEN",
  "GITLAB_TOKEN",
  "GITLAB_ACCESS_TOKEN",
  "OAUTH_TOKEN",
  "CI_JOB_TOKEN",
  "NODE_OPTIONS",
  "META_API_KEY",
  "MUSE_BASE_URL",
  "KIMI_API_KEY",
  ...(kiroKey ? [] : ["KIRO_API_KEY"]),
  "XAI_API_KEY",
  "MISTRAL_API_KEY",
  "GH_TOKEN",
  "COPILOT_GITHUB_TOKEN",
  "COPILOT_PROVIDER_BASE_URL",
  "COPILOT_PROVIDER_API_KEY",
])
  assert.equal(process.env[name], undefined, name);
assert.equal(
  relative(root, process.env.HOME),
  kiroKey
    ? relative(root, join(process.cwd(), "key-profile"))
    : claude || glab
      ? ""
      : join(
          ".oppi",
          kiro
            ? "kiro-cli"
            : vibe
              ? "vibe-acp"
              : copilot
                ? "copilot"
                : muse
                  ? "muse-code"
                  : grok
                    ? "grok"
                    : kimi
                      ? profile === "kimi-coding"
                        ? profile
                        : "kimi-code-global"
                      : "antigravity",
        ),
);
async function stall() {
  log("stalled " + process.pid);
  await new Promise((resolve) => setTimeout(resolve, 24000));
}
const writing = ["approve", "deny", "read-only"].includes(mode);
const read = writing ? "oppi__write_file" : "oppi__read_file";
const file = writing
  ? { path: mode + ".txt", content: "only-if-authorized" }
  : { path: "note.txt" };
function answer(prompt) {
  const marker = prompt.match(/OPPI_CALLS [\w-]+/)[0];
  return prompt.includes("only-the-project-knows") ||
    prompt.includes('"role":"tool"')
    ? "Verified reply"
    : marker + "\n" + JSON.stringify([{ name: read, arguments: file }]);
}
function probeMcp(command, argv) {
  const probe = spawnSync(command, argv, {
    input:
      ["tools/list", "tools/call"]
        .map((method, id) =>
          JSON.stringify({
            jsonrpc: "2.0",
            method,
            id,
            params: { name: read, arguments: file },
          }),
        )
        .join("\n") + "\n",
    encoding: "utf8",
    timeout: 14000,
    windowsHide: true,
  });
  assert.ifError(probe.error);
  // /deny interrupts the turn and closes the agent channel before a tool result.
  if (mode === "deny" && argv[0] === "--oppi-agent-tools") {
    assert.equal(probe.status, 1, probe.stderr);
    const list = JSON.parse(probe.stdout);
    assert.ok(list.result.tools.some((tool) => tool.name === read));
    process.exit(1);
  }
  assert.equal(probe.status, 0, probe.stderr);
  return probe.stdout
    .trim()
    .split(/\r?\n/)
    .map((line) => JSON.parse(line).result);
}
function runMcp(command, argv) {
  const [list, result] = probeMcp(command, argv);
  assert.ok(list.tools.some((t) => t.name === read));
  assert.equal(result.isError, mode === "read-only");
  if (!writing)
    assert.ok(result.content[0].text.includes("only-the-project-knows"));
  log("mcp result");
}
const imageSupport = mode === "images" ? { image: true } : {};
function checkImage(blocks, claude = false) {
  if (mode !== "images") return;
  assert.equal(blocks.length, 2);
  assert.equal(blocks[0].type, "text");
  assert.doesNotMatch(blocks[0].text, /iVBORw0KGgo|card\.png/);
  const image = blocks[1];
  assert.equal(image.type, "image");
  const source = claude ? image.source : image;
  if (claude) assert.equal(source.type, "base64");
  assert.equal(claude ? source.media_type : source.mimeType, "image/png");
  assert.match(source.data, /^iVBORw0KGgo/);
  log("image received");
}
function checkHistory(messages) {
  assert.equal(messages.at(-1).role, "user");
  if (mode === "history" && messages.at(-1).content.includes("Check again")) {
    assert.ok(messages.some((m) => m.role === "assistant" && m.content.includes("Verified reply")));
    log("verified history");
  }
}
if (glab) {
  assert.equal(process.env.GITLAB_API_HOST, "gitlab.com");
  assert.equal(process.env.GLAB_API_PROTOCOL, "https");
  assert.equal(process.env.GLAB_SKIP_TLS_VERIFY, "false");
  assert.equal(process.env.GLAB_DEBUG, "false");
  if (args[0] === "config") {
    assert.deepEqual(args, [
      "config",
      "get",
      "use_keyring",
      "--host",
      "gitlab.com",
    ]);
    log("keyring");
    if (mode !== "expired")
      console.log(mode === "plaintext" ? "false" : "true");
  } else if (args[0] === "auth") {
    if (args.includes("--help")) console.log("--insecure-storage");
    else {
      assert.equal(flag("--hostname"), "gitlab.com");
      assert.ok(
        args.includes("--web") && args.includes("--insecure-storage=false"),
      );
      log("login");
      writeFileSync(state, "renewed");
    }
  } else if (args[1] === "user") {
    assert.deepEqual(args, ["api", "user", "--hostname", "gitlab.com"]);
    log("status");
    emit({ id: 42, state: "active", email: "account-NOT-FOR-CHAT" });
  } else {
    assert.equal(args[1], "ai/third_party_agents/direct_access");
    log("grant refused");
    console.error("fixture-secret");
    process.exitCode = 1;
  }
} else if (kiro) {
  if (kiroKey) assert.equal(process.env.KIRO_API_KEY, "ksk_fixture-secret");
  const home = process.env.KIRO_HOME;
  assert.equal(home, join(process.env.HOME, "config"));
  const prefs = JSON.parse(
    readFileSync(join(home, "settings", "cli.json"), "utf8"),
  );
  assert.equal(prefs["memory.mode"], "disabled");
  assert.equal(prefs["codeWhisperer.shareCodeWhispererContentWithAWS"], false);
  if (args[0] === "whoami") {
    log("status");
    if (mode === "rotate") writeFileSync(state, "renewed");
    emit(
      mode === "expired"
        ? { account: null }
        : {
            email: "account-NOT-FOR-CHAT",
            accountType:
              mode === "api" || mode === "key-job" ? "ApiKey" : "BuilderId",
          },
    );
    process.exit(mode === "expired" ? 1 : 0);
  }
  assert.deepEqual(args, [
    "acp",
    "--agent-engine=v3",
    "--auth-method=cli",
    "--workspace-trust=trusted",
  ]);
  const agent = readFileSync(".kiro/agents/oppi.md", "utf8");
  assert.match(agent, /excludedTools: \["@builtin"\]/);
  assert.match(agent, /capability: builtin\s+effect: deny/);
  const sessionId = "sess_oppi_fixture",
    valid = "claude-sonnet-5.5";
  let selected, server;
  const options = (off) => [
    { id: "mode", currentValue: "oppi" },
    {
      id: "model",
      currentValue: mode === "wrong-model" ? "other" : (selected ?? "auto"),
      options: [{ value: "auto" }, { value: valid }],
    },
    {
      id: "autopilot",
      currentValue: off && mode !== "unrestricted" ? "off" : "on",
    },
    {
      id: "contentCollection",
      currentValue: mode === "collect" ? "enabled" : "disabled",
    },
    { id: "memoryReflection", currentValue: "off" },
  ];
  const notify = (method, payload) =>
    emit({ jsonrpc: "2.0", method, params: { sessionId, ...payload } });
  const update = (sessionUpdate, data) =>
    notify("session/update", { update: { sessionUpdate, ...data } });
  const chunk = (text) =>
    update("agent_message_chunk", { content: { type: "text", text } });
  for await (const line of input) {
    const { id, method, params } = JSON.parse(line);
    const ok = (result) => emit({ id, jsonrpc: "2.0", result });
    if (method === "initialize") {
      assert.equal(params.clientInfo.name, "oppi");
      ok({
        protocolVersion: 1,
        agentInfo: { name: "Kiro CLI Agent", version: "3.14.0" },
        agentCapabilities: { sessionCapabilities: { close: {}, delete: {} }, promptCapabilities: imageSupport },
      });
    } else if (method === "session/new") {
      assert.equal(params._meta.kiro.modeId, "oppi");
      selected = params._meta.kiro.modelId;
      if (!selected) log("models");
      notify("_kiro/tools/didChange", {
        tags:
          mode === "native-tools" ? [{ source: "builtin", tag: "read" }] : [],
      });
      if (selected) {
        server = JSON.parse(agent.match(/mcpServers: (.+)/)[1]).oppi;
        assert.deepEqual(server.args, ["--oppi-agent-tools"]);
        notify("_kiro/mcp/status", {
          servers: [{ name: "oppi", status: "connecting" }],
        });
      }
      ok({
        sessionId,
        modes: { currentModeId: "oppi" },
        _meta: { memoryConfig: { mode: "disabled" } },
        configOptions: options(false),
      });
    } else if (method === "session/set_config_option") {
      assert.deepEqual(params, {
        sessionId,
        configId: "autopilot",
        value: "off",
      });
      ok({ configOptions: options(true) });
      const tools = JSON.parse(readFileSync("oppi-tools.json", "utf8"));
      notify("_kiro/mcp/status", {
        servers: [
          {
            name: mode === "other-mcp" ? "other" : "oppi",
            status: "connected",
            tools,
          },
        ],
      });
    } else if (method === "session/prompt") {
      log("turn " + selected);
      assert.equal(params.sessionId, sessionId);
      checkImage(params.prompt);
      checkHistory(JSON.parse(params.prompt[0].text));
      if (mode === "truncated") process.exit(0);
      if (mode === "stalled") {
        chunk("Partial reply");
        await stall();
        break;
      }
      if (mode === "foreign") {
        emit({
          id: 26,
          jsonrpc: "2.0",
          method: "session/request_permission",
          params: { sessionId },
        });
        break;
      }
      if (mode === "overage") {
        update("session_info_update", {
          _meta: { kiro: { isUsingOverage: true } },
        });
        break;
      }
      chunk("Checking.\n");
      runMcp(server.command, server.args);
      chunk("Verified ");
      chunk("reply");
      ok({
        stopReason: "end_turn",
        usage: { inputTokens: 24, outputTokens: 14 },
      });
    } else {
      assert.ok(["session/close", "session/delete"].includes(method));
      assert.equal(params.sessionId, sessionId);
      log(method);
      ok({});
    }
  }
} else if (vibe || copilot) {
  const noAccount = vibe && process.env.VIBE_AUTH_MECHANISM === "api_key";
  if (vibe) {
    assert.equal(process.env.VIBE_DISABLED_TOOLS, '["*"]');
    assert.equal(process.env.VIBE_ENABLE_MCP, "false");
    assert.equal(process.env.VIBE_TOKEN_STORE, "keyring");
    assert.equal(process.env.VIBE_CLI_OIDC_ENABLED, noAccount ? "0" : "1");
    assert.equal(process.env.VIBE_DEFAULT_APPROVAL_POLICY, "ask");
  } else {
    assert.equal(process.env.COPILOT_HOME, process.env.HOME);
    assert.ok(statSync(".git/objects").isDirectory());
    assert.ok(statSync(".git/refs").isDirectory());
    assert.equal(readFileSync(".git/HEAD", "utf8"), "ref: refs/heads/main\n");
    assert.ok(args.includes("--available-tools="));
    assert.ok(args.includes("--disable-builtin-mcps"));
    assert.ok(args.includes("--sync-session=off"));
    assert.equal(
      process.env.COPILOT_PROVIDERS_CONFIG,
      join(process.cwd(), "no-custom-providers.json"),
    );
  }
  const sessionId = basename(process.cwd());
  const update = (sessionUpdate, payload = {}) =>
    emit({
      jsonrpc: "2.0",
      method: "session/update",
      params: { sessionId, update: { sessionUpdate, ...payload } },
    });
  const valid = vibe ? "mistral-large-4-0" : "gpt-5.3-codex";
  const effort = vibe ? "thinking" : "reasoning_effort";
  let choice = valid,
    level = "high";
  const options = () => [
    {
      id: "mode",
      currentValue:
        mode === "unrestricted" ? "auto-approve" : vibe ? "ask" : "agent",
    },
    {
      id: "model",
      currentValue: choice,
      options: [
        { value: valid, name: valid },
        { value: "--bad" },
        { value: "auto" },
      ],
    },
    {
      id: effort,
      currentValue: level,
      options: ["low", "medium", "high"].map((value) => ({ value })),
    },
    { id: "allow_all", currentValue: "off" },
  ];
  for await (const line of input) {
    const { id, method, params } = JSON.parse(line);
    const ok = (result) => emit({ jsonrpc: "2.0", id, result });
    const fail = (code, message) =>
      emit({ jsonrpc: "2.0", id, error: { code, message } });
    if (method === "initialize") {
      log("status");
      ok({
        protocolVersion: 1,
        agentCapabilities: { promptCapabilities: imageSupport },
        agentInfo: {
          name: vibe ? "@mistralai/mistral-vibe" : "Copilot",
          version: mode === "old-client" ? "1.0.100" : "1.0.129",
        },
      });
    } else if (method === "session/new") {
      assert.deepEqual(params.mcpServers, []);
      assert.equal(
        realpathSync.native(params.cwd),
        realpathSync.native(process.cwd()),
      );
      if (noAccount && mode !== "api") {
        log("checked fallback");
        fail(
          -32000,
          mode === "wrong-error"
            ? "unrelated error"
            : "Missing API key for mistral provider.",
        );
        break;
      }
      if (mode === "expired") {
        fail(-32000, "expired-NOT-FOR-CHAT");
        break;
      }
      if (mode === "rotate") writeFileSync(state, "renewed");
      log("models");
      update("available_commands_update", { availableCommands: [] });
      ok({
        sessionId,
        configOptions: options(),
        provider: mode === "api" ? "byok" : undefined,
      });
    } else if (method === "session/set_config_option") {
      assert.equal(params.sessionId, sessionId);
      if (params.configId === "model") {
        assert.equal(params.value, valid);
        choice = mode === "wrong-model" ? "different" : params.value;
      } else {
        assert.equal(params.configId, effort);
        level = params.value;
        log("effort " + level);
      }
      ok({ configOptions: options() });
    } else if (method === "session/prompt") {
      assert.equal(params.sessionId, sessionId);
      log("turn " + choice);
      if (mode === "foreign") update("tool_call", { title: "Bash" });
      if (mode === "change-mode") {
        const configOptions = options();
        configOptions.find((o) => o.id === "allow_all").currentValue = "on";
        update("config_option_update", { configOptions });
      }
      if (mode === "change-billing")
        update("usage_update", { _meta: { billingMode: "apiKey" } });
      if (mode === "overage") {
        fail(429, "usage-NOT-FOR-CHAT");
        break;
      }
      checkImage(params.prompt);
      const text = answer(params.prompt[0].text);
      for (const value of [text.slice(0, 5), text.slice(5)])
        update("agent_message_chunk", {
          content: { type: "text", text: value },
        });
      if (mode === "truncated") break;
      ok({
        stopReason: "end_turn",
        usage: { inputTokens: 12, outputTokens: 7, totalTokens: 19 },
      });
      if (copilot) {
        const dir = join(process.env.HOME, "session-state", sessionId);
        mkdirSync(dir, { recursive: true });
        writeFileSync(
          join(dir, "events.jsonl"),
          JSON.stringify({
            type: "session.shutdown",
            data: {
              currentModel: choice,
              shutdownType: "routine",
              totalNanoAiu: 1250000000,
            },
          }) + "\n",
        );
      }
    } else assert.fail(method);
  }
  input.close();
} else if (kimi) {
  assert.equal(process.env.KIMI_CODE_HOME, process.env.HOME);
  const cn = profile === "kimi-coding";
  if (args[0] === "provider") {
    assert.deepEqual(args, ["provider", "list", "--json"]);
    log("status");
    log("models");
    if (mode === "rotate") writeFileSync(state, "renewed");
    const base = "https://api.kimi." + (cn ? "com" : "ai") + "/coding/v1";
    emit(
      mode === "expired"
        ? { providers: {}, models: {} }
        : {
            providers: {
              "managed:kimi-code": {
                type: "kimi",
                baseUrl:
                  mode === "wrong-region" ? "https://unexpected.test/" : base,
                oauth: { key: "managed" },
                apiKey: mode === "api" ? "key-NOT-FOR-CHAT" : undefined,
              },
            },
            models: {
              "kimi/main": {
                model: "kimi-for-coding",
                provider: "managed:kimi-code",
              },
              "kimi/secondary": { model: "k3", provider: "managed:kimi-code" },
            },
          },
    );
    process.exit(0);
  }
  assert.deepEqual(args, ["acp"]);
  const agent = readFileSync(
    join(process.env.KIMI_CODE_HOME, "agents", "agent.md"),
    "utf8",
  );
  assert.match(agent, /name: agent[\s\S]*override: true\ntools: \[\]/);
  const sessionId = "session_" + basename(process.cwd());
  const update = (sessionUpdate, payload = {}) =>
    emit({
      jsonrpc: "2.0",
      method: "session/update",
      params: { sessionId, update: { sessionUpdate, ...payload } },
    });
  let chosen;
  for await (const line of input) {
    const { id, method, params } = JSON.parse(line);
    const ok = (result) => emit({ jsonrpc: "2.0", id, result });
    assert.equal(
      method,
      [
        "",
        "initialize",
        "authenticate",
        "session/new",
        "session/set_config_option",
        "session/prompt",
      ][id],
    );
    if (id === 1)
      ok({ protocolVersion: 1, agentInfo: { name: "Kimi Code CLI" }, agentCapabilities: { promptCapabilities: imageSupport } });
    if (id === 2) {
      assert.equal(params.methodId, "login");
      if (mode === "invalid-refresh") {
        emit({
          jsonrpc: "2.0",
          id,
          error: { code: -32000, message: "token-NOT-FOR-CHAT" },
        });
        break;
      }
      ok({});
    }
    if (id === 3) {
      assert.deepEqual(params.mcpServers, []);
      assert.equal(
        realpathSync.native(params.cwd),
        realpathSync.native(process.cwd()),
      );
      ok({ sessionId });
    }
    if (id === 4) {
      assert.equal(params.sessionId, sessionId);
      assert.equal(params.configId, "model");
      chosen = params.value;
      ok({
        configOptions: [
          {
            id: "model",
            currentValue: mode === "wrong-model" ? "old" : chosen,
          },
        ],
      });
    }
    if (id === 5) {
      log("turn " + (chosen === "kimi/secondary" ? "k3" : "kimi-for-coding"));
      if (mode === "foreign") update("tool_call", { title: "Bash" });
      if (mode === "overage") {
        emit({
          jsonrpc: "2.0",
          id,
          error: { code: 429, message: "account-NOT-FOR-CHAT" },
        });
        break;
      }
      checkImage(params.prompt);
      const text = answer(params.prompt[0].text);
      const dir = join(
        process.env.KIMI_CODE_HOME,
        "sessions",
        "wd_oppi-bridge",
        sessionId,
        "agents",
        "main",
      );
      mkdirSync(dir, { recursive: true });
      const record = {
        type: "usage.record",
        agentId: "main",
        usageScope: "turn",
        usage: {
          inputOther: 10,
          inputCacheRead: 2,
          output: 7,
          inputCacheCreation: 0,
        },
      };
      writeFileSync(join(dir, "wire.jsonl"), JSON.stringify(record) + "\n");
      for (const value of [text.slice(0, 4), text.slice(4)])
        update("agent_message_chunk", {
          content: { type: "text", text: value },
        });
      if (mode === "truncated") process.exit(0);
      ok({ stopReason: "end_turn" });
      update("usage_update", { used: 999, size: 4096 });
    }
  }
} else if (grok) {
  assert.equal(process.env.GROK_HOME, process.env.HOME);
  assert.equal(args[0], "--no-auto-update");
  assert.equal(process.env.GROK_WRITE_FILE, "0");
  if (args.includes("whoami")) {
    log("status");
    if (mode === "rotate") writeFileSync(state, "renewed");
    emit(
      mode === "expired"
        ? { status: "unauthenticated", isAuthenticated: false }
        : {
            status: "authenticated",
            isAuthenticated: true,
            hasAccessToken: true,
            hasRefreshToken: mode !== "api",
            email: mode === "new-user" ? "other-NOT-FOR-CHAT" : "email-NOT-FOR-CHAT",
          },
    );
    process.exit(0);
  }
  if (args.includes("usage")) {
    emit({ remainingPercent: 78, login: "login-NOT-FOR-CHAT" });
    process.exit(0);
  }
  if (args.includes("models")) {
    log("models");
    console.log("Available models:\n * grok-4.7 (default)\n   grok-4.5");
    process.exit(0);
  }
  assert.equal(flag("--output-format"), "streaming-json");
  assert.equal(flag("--max-turns"), "1");
  assert.ok(flag("--disallowed-tools").split(",").includes(flag("--tools")));
  assert.ok(
    args.includes("--disable-web-search") &&
      args.includes("--no-subagents") &&
      args.includes("--no-memory"),
  );
  const text = answer(
    readFileSync(flag("--system-prompt-file"), "utf8") +
      "\n" +
      readFileSync(flag("--prompt-file"), "utf8"),
  );
  if (mode === "switch-user") writeFileSync(state, "new-user");
  log("turn " + model);
  emit({
    type: "available_commands",
    tools: mode === "foreign" ? ["read_file"] : [],
  });
  for (const data of [text.slice(0, 4), text.slice(4)])
    emit({ type: "text", data });
  if (mode !== "truncated")
    emit({
      type: "end",
      num_turns: 1,
      stopReason: "end_turn",
      usage: {
        ...usage,
        input_tokens: 10,
        total_tokens: 19,
        cache_read_input_tokens: 2,
      },
      modelUsage: { [model]: { modelCalls: 1 } },
      isUsingOverage: mode === "overage",
    });
  input.close();
} else if (muse) {
  const payload = (kind, extra) =>
    emit({ schema_version: 1, payload: { kind, ...extra } });
  assert.equal(process.env.MUSE_CONTRIBUTOR_MODE, "0");
  if (args[0] === "usage") {
    log("status");
    if (mode === "rotate") writeFileSync(state, "renewed");
    if (mode === "expired") process.exit(1);
    emit(
      mode === "api"
        ? { billing: "api" }
        : {
            usage: {
              tier: "private-NOT-FOR-CHAT",
              window: { usedPercent: mode === "overage" ? 100 : 17 },
              weekly: { usedPercent: 46 },
            },
          },
    );
    process.exit(0);
  }
  assert.equal(args[0], "exec");
  assert.equal(flag("--contributor-mode"), "off");
  assert.ok(args.includes("telemetry.enabled=false"));
  if (args.includes("--list-models")) {
    log("models");
    console.log("muse-spark-1.3\nmuse-wonder-1.0\nprivate-NOT-FOR-CHAT");
    process.exit(0);
  }
  log("turn " + model);
  assert.equal(flag("--preset"), "empty");
  assert.ok(
    args.includes("run.toolset=[]") &&
      args.includes("--disable-shell") &&
      args.includes("--disable-write") &&
      args.includes("--no-session-log"),
  );
  const prompt = readFileSync(flag("--prompt-file"), "utf8");
  const response = answer(prompt);
  payload("run_model_configured", { provider_id: "meta", model_id: model });
  payload("task_lifecycle", {
    event: {
      kind: "side_effect_intent",
      operation: mode === "foreign" ? "tool.exec" : "model.meta.response",
    },
  });
  for (const text of [response.slice(0, 6), response.slice(6)])
    payload("run_output_delta", { text });
  payload("run_usage", {
    models: [{ model, ...usage, cached_tokens: 2 }],
    ...(mode === "change-billing" ? { billing: "api" } : {}),
    ...(mode === "no-allowance" ? {} : {
      allowance: {
        tier: "private-NOT-FOR-CHAT",
        isUsingOverage: mode === "mid-overage",
        window: { usedPercent: 23 },
        weekly: { usedPercent: 60 },
      },
    }),
    calls: 1,
    completed_calls: 1,
  });
  if (mode !== "truncated")
    payload("run_terminal", { text: response, terminal: "completed" });
  input.close();
} else if (claude && args.includes("logout")) {
  assert.deepEqual(args.slice(-2), ["auth", "logout"]);
  log("logout");
  console.log("account-NOT-FOR-CHAT");
  if (mode === "logout-error") process.exit(1);
  if (mode !== "logout-stale") writeFileSync(state, "expired");
  process.exit(0);
} else if (args.includes("status") || args.includes("--status")) {
  log("status");
  const expired = mode === "expired";
  if (mode === "rotate") writeFileSync(state, "renewed");
  if (claude)
    emit({
      loggedIn: !expired,
      authMethod: mode === "api" ? "api_key" : "claude.ai",
      email: mode === "new-user" ? "other-NOT-FOR-CHAT" : "account-NOT-FOR-CHAT",
      orgId: mode === "new-org" ? "other-org-NOT-FOR-CHAT" : "org-NOT-FOR-CHAT",
      subscriptionType: "pro",
      apiProvider: "firstParty",
    });
  process.exit(expired ? 1 : 0);
}
if (!glab && !kiro && !muse && !kimi && !grok && !vibe && !copilot) {
  if (!claude && args[0] === "models") {
    log("models");
    console.log(
      "gemini-3.8-flash-medium   Gemini Flash\nprivate-NOT-FOR-CHAT\nclaude-not-google",
    );
    process.exit(0);
  }
  if (!claude && args[0] === "usage") {
    log("usage");
    const quota = {
      email: "account-NOT-FOR-CHAT",
      quota: {
        groups: [{
          buckets: [
            { name: "Gemini", remaining_fraction: 0.72 },
            { name: "Weekly", remaining_amount: 17 },
          ],
        }],
      },
    };
    if (mode === "bad-quota") emit({ status: "SUCCESS" });
    else if (mode === "usage-key") emit({ ...quota, authMethod: "apiKey" });
    else if (mode === "usage-cloud")
      emit({ ...quota, result: { auth: { type: "google_adc" } } });
    else emit(quota);
    process.exit(0);
  }
  assert.equal(flag("--output-format"), "stream-json");
  assert.ok(args.includes("--disable-slash-commands"));
  const settings = JSON.parse(flag("--settings"));
  if (claude) {
    assert.ok(
      args.includes("--restricted") &&
        args.includes("--strict-mcp-config") &&
        args.includes("--no-session-persistence"),
    );
    assert.equal(flag("--tools"), "");
    assert.equal(flag("--setting-sources"), "");
    assert.equal(flag("--permission-mode"), "dontAsk");
    assert.equal(settings.disableAllHooks, true);
    let names;
    for await (const line of input) {
      const frame = JSON.parse(line);
      if (frame.type === "control_request") {
        if (frame.request.subtype === "get_usage") {
          assert.ok(args.includes("--safe-mode"));
          assert.deepEqual(frame.request, { subtype: "get_usage", skip_behaviors: true });
          log("plan usage");
          const limits = {
            limits: [
              { kind: "session", percent: 26, resets_at: new Date(Date.now() + 9_000_000).toISOString() },
              { kind: "weekly_all", percent: 61, resets_at: new Date(Date.now() + 388_800_000).toISOString() },
              { kind: "weekly_scoped", percent: 81, scope: { model: { display_name: "Opus" } } },
              { kind: "weekly_scoped", percent: 33, scope: { model: { display_name: "account-NOT-FOR-CHAT" } } },
            ],
            extra_usage: { is_enabled: true, used_credits: 235, monthly_limit: 1000, currency: "USD" },
          };
          emit({
            type: "control_response",
            response: {
              request_id: frame.request_id,
              subtype: "success",
              response: {
                session: { total_cost_usd: 1001.56 },
                rate_limits_available: true,
                rate_limits: mode === "no-meters" ? null : limits,
              },
            },
          });
          break;
        }
        log("models");
        assert.equal(frame.request.subtype, "initialize");
        emit({
          type: "control_response",
          response: {
            request_id: frame.request_id,
            subtype: "success",
            response: {
              models: [
                { value: "sonnet", resolvedModel: "claude-sonnet-5-6", supportsEffort: true, supportedEffortLevels: ["medium", "high", "xhigh", "max"] },
                { value: "haiku", resolvedModel: "claude-haiku-5-5", supportsEffort: true, supportedEffortLevels: ["xhigh", "medium", "low", "low", "not-an-effort"] },
                { value: "--invalid" },
              ],
            },
          },
        });
        break;
      }
      if (!names) {
        assert.equal(flag("--max-turns"), "1");
        assert.ok(
          readFileSync(flag("--system-prompt-file"), "utf8").includes("OPPi"),
        );
        const { command, args: argv } = JSON.parse(flag("--mcp-config"))
          .mcpServers.oppi;
        assert.deepEqual(argv, ["--oppi-tool-inventory"]);
        const [list, attempt] = probeMcp(command, argv);
        assert.ok(attempt.isError);
        names = list.tools.map((tool) => "mcp__oppi__" + tool.name);
        assert.ok(names.includes("mcp__oppi__" + read));
        if (mode === "foreign") names.push("Bash");
      }
      if (frame.type === "assistant") {
        const block = frame.message.content[0];
        if (mode === "history" && block.type === "text") {
          assert.equal(block.text, "Verified reply");
          log("verified history");
        } else {
          assert.equal(block.name, "mcp__oppi__" + read);
        }
        continue;
      }
      emit({
        type: "system",
        subtype: "init",
        tools: names,
        permissionMode: "dontAsk",
        apiKeySource: "none",
      });
      if (frame.message.content[0]?.type === "text") checkImage(frame.message.content, true);
      if (frame.shouldQuery === false) {
        log("replayed");
        emit({ type: "result", num_turns: 0, is_error: false });
        continue;
      }
      log("turn " + model);
      if (args.includes("--effort")) log("effort " + flag("--effort"));
      const result = frame.message.content[0];
      const tool = result.type !== "tool_result";
      if (tool && mode.startsWith("switch-")) writeFileSync(state, mode.replace("switch-", "new-"));
      if (!tool) {
        assert.equal(result.tool_use_id, "request1");
        if (writing) assert.equal(result.is_error, mode === "read-only");
        else
          assert.ok(
            JSON.stringify(result.content).includes("only-the-project-knows"),
          );
      }
      const stream = (event) => emit({ type: "stream_event", event });
      stream({
        type: "message_start",
        message: { model: "claude-sonnet-5-6" },
      });
      if (mode === "stalled") {
        stream({
          type: "content_block_delta",
          delta: { type: "text_delta", text: "Partial reply" },
        });
        await stall();
        break;
      }
      if (mode === "overage")
        emit({
          type: "rate_limit_event",
          rate_limit_info: { isUsingOverage: true },
        });
      if (tool)
        for (const [rateLimitType, utilization] of [["five_hour", 0.21], ["seven_day", 0.58], ["seven_day_opus", 0.73]])
          emit({ type: "rate_limit_event", rate_limit_info: { rateLimitType, utilization, resetsAt: Math.floor(Date.now() / 1000) + 3600 } });
      if (!tool)
        for (const text of ["Verified ", "reply"])
          stream({
            type: "content_block_delta",
            delta: { type: "text_delta", text },
          });
      const content = tool
        ? [
            {
              type: "tool_use",
              id: "request1",
              name: mode === "unlisted" ? "Bash" : "mcp__oppi__" + read,
              input: file,
            },
          ]
        : [{ type: "text", text: "Verified reply" }];
      emit({ type: "assistant", message: { content } });
      if (mode === "truncated") break;
      stream({ type: "message_stop" });
      emit({
        type: "result",
        num_turns: tool ? 2 : 1,
        is_error: tool,
        subtype: tool ? "error_max_turns" : "success",
        stop_reason: tool ? "tool_use" : "end_turn",
        usage,
      });
      if (mode === "extra-frame")
        emit({
          type: "system",
          subtype: "init",
          tools: names,
          permissionMode: "dontAsk",
          apiKeySource: "none",
        });
      process.exitCode = tool ? 1 : 0;
    }
  } else {
    assert.ok(args.includes("--no-server"));
    assert.equal(flag("--agent"), "oppi");
    mkdirSync(join(process.env.HOME, ".gemini", "config"), { recursive: true });
    assert.equal(settings.toolPermission, "request-review");
    assert.equal(settings.useG1Credits, false);
    assert.ok(settings.permissions.deny.includes("command(*)"));
    const fileText = readFileSync(".agents/agents/oppi.md", "utf8");
    assert.match(fileText, /excludeDefaultComponents: true\ntools: \[\]/);
    assert.ok(fileText.includes(read));
    assert.doesNotMatch(fileText, /OPPI_CALLS/);
    assert.deepEqual(settings.permissions.allow, ["mcp(oppi/*)"]);
    const [{ name, command, args: argv }] = JSON.parse(
      fileText.match(/mcpServers: (.+)/)[1],
    );
    assert.equal(name, "oppi");
    assert.deepEqual(argv, ["--oppi-agent-tools"]);
    for await (const line of input) {
      const messages = JSON.parse(JSON.parse(line).message.content);
      checkHistory(messages);
      log("turn " + model);
      writeFileSync(
        join(process.env.HOME, ".gemini", "config", "mcp_config.json"),
        "",
      );
      send("init", {
        model,
        agent: "oppi",
        permission_mode: "request-review",
        billing_mode: mode === "api" ? "api_key" : undefined,
      });
      if (mode === "stalled") {
        send("step_update", {
          step_type: "agent_response",
          text_delta: "Partial reply",
        });
        await stall();
        break;
      }
      if (mode === "foreign")
        send("step_update", { step_type: "tool", tool_name: "run_command" });
      if (mode === "truncated") break;
      if (mode === "api" || mode === "foreign" || mode === "overage") {
        send("result", {
          status: "SUCCESS",
          num_turns: 1,
          response: "Invalid source",
          usage,
          using_credits: mode === "overage",
        });
        break;
      }
      const before = "Checking.\n";
      send("step_update", { step_type: "agent_response", text_delta: before });
      runMcp(command, argv);
      send("step_update", {
        step_type: "tool",
        tool_name: "call_mcp_tool",
        tool_info: { parameters: { ServerName: "oppi", ToolName: read } },
      });
      const response = "Verified reply";
      for (const part of [response.slice(0, 3), response.slice(3)])
        send("step_update", { step_type: "agent_response", text_delta: part });
      send("result", {
        status: "SUCCESS",
        num_turns: 1,
        response: before + response,
        usage: { input_tokens: 24, output_tokens: 14 },
      });
    }
  }
}
