import { createHash } from "node:crypto";
import assert from "node:assert/strict";
import { execFile, spawnSync } from "node:child_process";
import { existsSync, readFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { zstdDecompressSync } from "node:zlib";

const cli = process.env.OPPI_CLI_BIN || resolve("packages/cli/dist/main.js");
const memoryServer = process.env.OPPI_SERVER_BIN || resolve("target", "debug", process.platform === "win32" ? "oppi-server.exe" : "oppi-server");

function codexReply() {
  const part = { type: "output_text", text: "Local test reply", annotations: [] };
  const item = { type: "message", id: "msg_local", role: "assistant", content: [part] };
  return [
    { type: "response.created", response: { id: "resp_local" } },
    { type: "response.output_item.added", item: { ...item, content: [] } },
    { type: "response.content_part.added", part: { ...part, text: "" } },
    { type: "response.output_text.delta", delta: part.text },
    { type: "response.output_item.done", item },
    { type: "response.completed", response: { status: "completed", output: [item], usage: {input_tokens:100,output_tokens:10,total_tokens:110,input_tokens_details:{cached_tokens:20}} } },
  ].map(event => "data: " + JSON.stringify(event) + "\n\n").join("");
}

// Keep stdin open until each JSONL reply arrives. Pi exits on EOF, which can
// truncate a large model or command list still buffered in a pipe on macOS.
function runRpc(child, baseUrl, input, reject) {
  const prompts = Array.isArray(input);
  const queue = prompts ? [...input] : input.trim().split("\n").map(line => JSON.parse(line));
  const send = request => child.stdin.write(JSON.stringify(request) + "\n");
  const lines = createInterface({ input: child.stdout });
  let awaitingTurn = false;
  lines.on("line", line => {
    try {
      const event = JSON.parse(line);
      if (event.type === "response") {
        assert.equal(event.success, true, event.error);
        if (!prompts) return queue.length ? send(queue.shift()) : child.stdin.end();
        // Only prompt the isolated loopback fixture.
        if (event.command === "get_state") {
          assert.equal(event.data.model.baseUrl, baseUrl);
          if (event.data.isStreaming || event.data.isCompacting) return send({ type: "get_state" });
        } else if (event.command !== "prompt" || awaitingTurn) return;
      } else if (event.type === "agent_settled" && awaitingTurn) {
        return send({ type: "get_state" });
      } else {
        return;
      }
      const message = queue.shift();
      if (!message) return child.stdin.end();
      awaitingTurn = !message.startsWith("/");
      send({ type: "prompt", message });
    } catch (error) {
      lines.close();
      child.kill();
      reject(error);
    }
  });
  send(prompts ? { type: "get_state" } : queue.shift());
}

async function runPi(t, args, input, providers, settings, extra = {}, login = {}) {
  const cwd = mkdtempSync(join(tmpdir(), "oppi-pi-"));
  const home = join(cwd, ".oppi");
  const agent = join(home, "agent");
  mkdirSync(agent, { recursive: true });
  const legacy = join(home, "legacy.mjs");
  const marker = join(home, "legacy-invoked");
  writeFileSync(legacy, 'import {writeFileSync} from "node:fs"; writeFileSync(' + JSON.stringify(marker) + ', "unexpected legacy startup");');
  const calls = [];
  const requests = [];
  const server = createServer((req, res) => {
    // Pi tries a WebSocket upgrade before falling back to compressed SSE.
    if (req.method !== "POST") return res.writeHead(404).end();
    const chunks = [];
    req.on("data", chunk => chunks.push(chunk));
    req.on("end", () => {
      const body = Buffer.concat(chunks);
      requests.push({
        path: req.url, session: req.headers["x-opencode-session"],
        accountHeader: req.headers.authorization === "Bearer sk-ant-oat-fixture-local",
        apiHeader: req.headers["x-api-key"] === "fixture-local",
        consoleBearer: req.headers.authorization === "Bearer test-only",
        consoleKey: req.headers["x-api-key"] === "test-only",
      });
      calls.push(JSON.parse(req.headers["content-encoding"] === "zstd" ? zstdDecompressSync(body) : body));
      // Release the test server socket before closing Pi's RPC input on Windows.
      res.writeHead(200, { "content-type": "text/event-stream", connection: "close" });
      if (req.url.split("?")[0].endsWith("/messages")) {
        const events = [
          { type:"message_start", message:{ id:"msg_local", role:"assistant", type:"message", model:calls.at(-1).model,
            content:[], usage:{ input_tokens:100, output_tokens:0 } } },
          { type:"content_block_start", index:0, content_block:{ type:"text", text:"" } },
          { type:"content_block_delta", index:0, delta:{ type:"text_delta", text:"Local Claude reply" } },
          { type:"content_block_stop", index:0 },
          { type:"message_delta", delta:{stop_reason:"end_turn"}, usage:{ output_tokens:10 } },
          { type:"message_stop" }
        ];
        return res.end(events.map(e => `event: ${e.type}\ndata: ${JSON.stringify(e)}\n\n`).join(""));
      }
      if (req.url.endsWith("/responses")) return res.end(codexReply());
      res.end('data: {"choices":[{"index":0,"delta":{"content":"Local test reply"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n');
    });
  });
  t.after(() => {
    server.close();
    rmSync(cwd, { force: true, recursive: true });
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const baseUrl = "http://127.0.0.1:" + server.address().port + "/v1";
  if (providers) {
    const claim = { "https://api.openai.com/auth": { chatgpt_account_id: "local-test" } };
    const key = "test." + Buffer.from(JSON.stringify(claim)).toString("base64url") + ".fixture";
    writeFileSync(join(agent, "auth.json"), JSON.stringify({
      "openai-codex": { type: "oauth", access: key, refresh: "fixture", expires: 4_102_444_800_000, accountId: "local-test" },
      "github-copilot": { type: "api_key", key:"test-only" },
      ...login,
    }));
  }
  if (settings) writeFileSync(join(agent, "settings.json"), JSON.stringify(settings));
  writeFileSync(join(agent, "models.json"), JSON.stringify({ providers: {
    ...(typeof providers === "function" ? providers(baseUrl) : providers),
    "oppi-test": { api: "openai-completions", apiKey: "test-only", models: [{ id: "local-test" }], baseUrl },
  } }));
  const stdout = await new Promise((resolve, reject) => {
    const selected = settings ? [] : ["--provider", "oppi-test", "--model", "local-test"];
    const child = execFile(process.execPath, [cli, "--no-session", "--no-skills", ...selected, ...args], {
      cwd, timeout: 20000, windowsHide: true,
      env: { ...process.env, OPPI_AGENT_DIR: agent, PI_CODING_AGENT_DIR: agent, OPPI_HOME: home,
        HOPPI_HOME: join(home, "hoppi"), OPPI_UPDATE_CHECK: "0", PI_OFFLINE: "1",
        OPPI_SYSTEM_PROMPT_VARIANT: "a", OPPI_MEMORY_BACKEND: "auto", OPPI_HOPPI_MODULE: legacy,
        OPPI_SETTINGS_PATH: join(agent, "settings.json"), OPPI_RUNTIME_STORE_DIR: "",
        OPPI_HINDSIGHT_URL: "http://127.0.0.1:1", OPPI_HINDSIGHT_API_KEY: "test-key-not-for-display",
        OPPI_SERVER_BIN: memoryServer, OPPI_NATIVE_SERVER_BIN: "", ...extra },
    }, (error, out, err) => error ? reject(new Error(error.message + "\n" + err)) : resolve(out));
    if (input) runRpc(child, baseUrl, input, reject);
    else child.stdin.end();
  });
  return { stdout, calls, requests, cwd, agent, legacyUsed: existsSync(marker) };
}

async function rpcModels(t, providers) {
  const { stdout, calls } = await runPi(t, ["--mode", "rpc"], '{"type":"get_available_models"}\n', providers);
  assert.equal(calls.length, 0);
  const responses = stdout.trim().split("\n").map(line => JSON.parse(line));
  return responses.find(row => row.command === "get_available_models").data.models;
}

test("Pi RPC starts without an install dialog and loads OPPi commands", async t => {
  const { stdout, calls } = await runPi(t, ["--mode", "rpc"], '{"type":"get_commands"}\n');
  const results = stdout.trim().split("\n").map(line => JSON.parse(line));
  assert.ok(!results.some(row => row.method === "confirm"), "unexpected installation prompt");
  const commands = results.find(row => row.command === "get_commands")?.data.commands.map(item => item.name);
  for (const name of ["permissions", "review", "effort", "fast", "todos", "prompt-variant", "memory", "settings:oppi"]) {
    assert.ok(commands?.includes(name), "missing /" + name);
  }
  assert.equal(calls.length, 0);
});

function memoryCli(t, args, url, native = false) {
  const cwd = mkdtempSync(join(tmpdir(), "oppi-memory-cli-"));
  t.after(() => rmSync(cwd, { force: true, recursive: true, maxRetries: 3 }));
  const bin = process.env.OPPI_SHELL_BIN || resolve("target", "debug", process.platform === "win32" ? "oppi-shell.exe" : "oppi-shell");
  const res = spawnSync(process.execPath, [cli, "mem", ...args, "--json"], { cwd, encoding: "utf8", windowsHide: true, timeout: 20000,
    env: { ...process.env, OPPI_AGENT_DIR: cwd, OPPI_HOME: cwd, OPPI_SETTINGS_PATH: join(cwd, "settings.json"), OPPI_SHELL_BIN: bin,
      OPPI_NATIVE_LAUNCHER: native ? "1" : "", OPPI_NATIVE_SHELL_BIN: "", OPPI_NATIVE_SERVER_BIN: "", OPPI_SERVER_BIN: memoryServer, OPPI_MEMORY_BACKEND: "auto",
      OPPI_HINDSIGHT_URL: url, OPPI_HINDSIGHT_API_KEY: "test-key-not-for-display", OPPI_UPDATE_CHECK: "0" } });
  assert.doesNotMatch(res.stdout + res.stderr, /test-key-not-for-display/);
  assert.ok(!existsSync(join(cwd, "settings.json")), "Checking memory must not grant recall");
  const result = JSON.parse(res.stdout);
  assert.equal(result.backend, "hindsight");
  assert.equal(res.status, result.ok ? 0 : 1, res.stderr);
  return result;
}

test("Managed Hindsight setup previews its Docker changes and rejects custom service starts", t => {
  const plan = memoryCli(t, ["install"], "http://127.0.0.1:8888");
  assert.equal(plan.ok, true, plan.error);
  assert.equal(plan.started, false);
  assert.match(plan.message, /127\.0\.0\.1:8888/);
  assert.match(plan.message, /oppi-hindsight-data/);
  assert.match(plan.message, /oppi mem install --yes/);
  const remote = memoryCli(t, ["install", "--yes"], "https://example.invalid");
  assert.equal(remote.ok, false);
  assert.match(remote.error, /custom service/);
});

test("Hindsight model previews are account-free and show the separate credential", t => {
  const local = "http://127.0.0.1:8888";
  const guide=memoryCli(t, ["model"], local);
  assert.match(guide.message,/oppi mem model chatgpt gpt-6-luna/);
  const nativeGuide=memoryCli(t,["model"],local,true);
  assert.match(nativeGuide.message,/oppi-native mem model chatgpt gpt-6-luna/);
  assert.doesNotMatch(nativeGuide.message,/\boppi mem\b/);
  const plan=memoryCli(t,["model","copilot","claude-haiku-5.5"],local);
  assert.equal(plan.confirmed,false);
  assert.match(plan.message,/OPPI_HINDSIGHT_COPILOT_TOKEN/);
  assert.match(plan.message,/claude-haiku-5.5 --yes/);
  assert.match(memoryCli(t,["model","chatgpt"],local).message,/hindsight-admin chatgpt login/);
  assert.match(memoryCli(t,["model","gemini"],local).message,/gemini-3\.1-flash-lite/);
  assert.match(memoryCli(t,["model","ollama","--yes"],"https://example.invalid").error,/custom service/);
});

test("Hindsight maintenance never acts on an external server",t=>{
  for (const action of ["update","rollback"]){
    const remote=memoryCli(t,[action,"--yes"],"https://example.invalid");
    assert.equal(remote.ok,false);
    assert.match(remote.error,/custom service/);
  }
});

test("Pi routes Hindsight maintenance to the shell and respects read-only mode",async t=>{
  const {stdout,calls}=await runPi(t, ["--mode","rpc","--provider","oppi-test","--model","local-test"],
    ["/memory start","/memory model","/memory model ollama --yes","/memory update --yes","/memory rollback --yes"],undefined,
    {oppi:{permissions:{mode:"read-only"}}});
  assert.equal(calls.length,0);
  assert.match(stdout,/memory start --yes/);
  assert.match(stdout,/memory model chatgpt gpt-6-luna/);
  assert.match(stdout,/unavailable in read-only mode/);
  assert.doesNotMatch(stdout,/test-key-not-for-display/);
});

test("Managed Hindsight setup checks the service without enabling recall", { skip: !process.env.OPPI_HINDSIGHT_TEST_URL }, t => {
  const info = memoryCli(t, ["setup"], process.env.OPPI_HINDSIGHT_TEST_URL);
  assert.equal(info.ok, true, info.error);
  assert.equal(info.connected, false);
  assert.equal(info.status.memoryCount, 0);
  assert.match(info.status.projectId, /^oppi-[0-9a-f]{24}$/);
  assert.equal(info.visualizer, "Hoppi");
});

test("Pi does not wake legacy Hoppi or contact an unconfirmed Hindsight endpoint", async t => {
  let lookups = 0;
  const server = createServer((_, res) => { lookups++; res.writeHead(500).end(); });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  t.after(() => server.close());
  const { stdout, calls, legacyUsed } = await runPi(t, ["--mode", "rpc", "--provider", "oppi-test", "--model", "local-test"],
    ["This prompt belongs only to the local provider. Do not copy it."], undefined,
    { oppi: { memory: { enabled: true, turnSummaries: true, hindsightCapture: true, hindsightConnection: "another-service" } } },
    { OPPI_HINDSIGHT_URL: "http://127.0.0.1:" + server.address().port });
  assert.equal(legacyUsed, false);
  assert.equal(lookups, 0);
  assert.doesNotMatch(stdout, /test-key-not-for-display/);
  assert.equal(calls.length, 1);
});

test("Pi and native Hindsight share consent, notes and the project bank", {
  skip: !process.env.OPPI_HINDSIGHT_TEST_URL, timeout: 45000,
}, async t => {
  const url = process.env.OPPI_HINDSIGHT_TEST_URL;
  const { stdout, calls, legacyUsed, cwd, agent } = await runPi(t, ["--mode", "rpc"], [
    "/memory connect",
    "/memory remember #billing Set the invoice footer to amber and use a condensed typeface.",
    "Which colour and font should the invoice footer use?",
    "/memory list",
  ], undefined, undefined, { OPPI_HINDSIGHT_URL: url + "/", OPPI_HINDSIGHT_MODE: "chunks" });
  assert.equal(legacyUsed, false, stdout.slice(0, 360));
  assert.doesNotMatch(stdout, /test-key-not-for-display/);
  assert.match(stdout, /Connected to Hindsight/);
  assert.equal(calls.length, 1);
  assert.match(JSON.stringify(calls[0].messages), /invoice footer to amber/);
  const memory = JSON.parse(readFileSync(join(agent, "settings.json"), "utf8")).oppi.memory;
  assert.equal(memory.hindsightConnection, createHash("sha256").update(url).digest("hex").slice(0, 32));
  assert.equal(memory.hindsightCapture, false);
  const { HindsightSession } = await import("../packages/pi-package/extensions/lib/hindsight.mjs");
  const session = new HindsightSession(cwd, { ...process.env, OPPI_NATIVE_SERVER_BIN: "", OPPI_SERVER_BIN: memoryServer,
    OPPI_HINDSIGHT_URL: url, OPPI_HINDSIGHT_MODE: "chunks", OPPI_RUNTIME_STORE_DIR: join(cwd, "forbidden") });
  try {
    const { items } = await session.run("list");
    assert.equal(items.length, 1);
    assert.match(items[0].content, /condensed typeface/);
    assert.deepEqual(items[0].tags, ["billing"]);
    assert.ok(!existsSync(join(cwd, "forbidden")), "Pi touched the conversation store");
  } finally {
    await session.close();
  }
});

test("Pi exits cleanly on RPC EOF immediately after consecutive streamed replies", async t => {
  const { calls, stdout } = await runPi(t, ["--mode", "rpc"], ["First sample", "Second sample", "Third sample"]);
  assert.equal(calls.length, 3);
  assert.equal(stdout.trim().split("\n").filter(line => JSON.parse(line).type === "agent_settled").length, 3);
});

test("automatic Pi saving keeps only completed turns between capture on and off", {
  skip: !process.env.OPPI_HINDSIGHT_TEST_URL, timeout: 45000,
}, async t => {
  const url = process.env.OPPI_HINDSIGHT_TEST_URL;
  const { cwd, calls } = await runPi(t, ["--mode", "rpc"], [
    "/memory connect",
    "An old idea about crimson labels should not be included in new automatic notes.",
    "/memory capture on",
    "Save the decision that customer invoice totals use plum borders and a narrow space before EUR.",
    "/memory capture off",
    "A later discussion about orange boxes should be kept outside the project notes.",
  ], undefined, undefined, { OPPI_HINDSIGHT_URL:url, OPPI_HINDSIGHT_MODE:"chunks" });
  assert.equal(calls.length, 3);
  const { HindsightSession } = await import("../packages/pi-package/extensions/lib/hindsight.mjs");
  const session = new HindsightSession(cwd, { ...process.env, OPPI_NATIVE_SERVER_BIN:"", OPPI_SERVER_BIN:memoryServer,
    OPPI_HINDSIGHT_URL:url, OPPI_HINDSIGHT_MODE:"chunks" });
  try {
    const {items} = await session.run("list");
    assert.equal(items.length,1);
    assert.match(items[0].content,/plum borders/);
    assert.match(items[0].content,/Local test reply/);
    assert.doesNotMatch(items[0].content,/crimson|orange/);
  } finally {
    await session.close();
  }
});

test("Pi keeps Anthropic account sign-in and API key billing separate through local Messages", async t => {
  for (const account of [true,false]) {
    const auth = account ? {type:"oauth", access:"sk-ant-oat-fixture-local", refresh:"unused", expires:4_102_444_800_000}
      : {type:"api_key", key:"fixture-local"};
    const { stdout, calls, requests } = await runPi(t, ["--mode","rpc","--provider","anthropic","--model","claude-haiku-4-5"],
      ["Reply locally."], baseUrl => ({ anthropic:{baseUrl} }), {defaultProvider:"openai-codex",defaultModel:"gpt-6.2-sol"},
      { ANTHROPIC_API_KEY:"", ANTHROPIC_AUTH_TOKEN:"", ANTHROPIC_OAUTH_TOKEN:"" }, {anthropic:auth});
    assert.equal(calls.length, 1, JSON.stringify(requests));
    assert.equal(calls[0].model, "claude-haiku-4-5");
    assert.match(requests[0].path, /\/messages/);
    assert.equal(requests[0].accountHeader, account);
    assert.equal(requests[0].apiHeader, !account);
    assert.match(stdout, /Local Claude reply/);
    assert.equal(stdout.includes("Claude · extra usage"), account);
    assert.doesNotMatch(stdout, /fixture-local/);
  }
});

for (const provider of ["opencode", "opencode-go"]) {
  test(`Pi keeps ${provider} on the selected account for Responses and Messages`, async t => {
    for (const model of ["gpt-6-luna", "claude-haiku-5-5"]) {
      const claude = model.startsWith("claude-");
      const { calls, stdout, requests } = await runPi(t, ["--mode", "rpc", "--provider", provider, "--model", model],
        ["First local prompt.", "Second local prompt."], baseUrl => ({ [provider]: { baseUrl, apiKey: "test-only" } }),
        { defaultProvider: "openai-codex", defaultModel: "gpt-6.2-sol" }, { OPENCODE_API_KEY: "", ANTHROPIC_API_KEY: "" });
      assert.equal(calls.length, 2);
      assert.ok(calls.every(call => call.model === model));
      assert.ok(requests.every(r => r.consoleKey === claude && r.consoleBearer === !claude));
      assert.ok(requests[0].session);
      assert.equal(requests[0].session, requests[1].session);
      assert.equal(stdout.includes("OpenCode Go plan"), provider === "opencode-go");
      assert.match(stdout, claude ? /Local Claude reply/ : /Local test reply/);
      assert.doesNotMatch(stdout, /test-only|Claude · extra usage/);
    }
  });
}

test("Pi keeps Gemini API and the Ultra subscription separate from the saved Codex account", async t => {
  for (const [provider, api] of [["google","google-generative-ai"], ["google-ai-ultra","google-interactions"]]) {
    const { stdout, calls } = await runPi(t, ["--mode","rpc","--provider",provider,"--model","gemini-helium"],
      '{"type":"get_state"}\n', {}, {defaultProvider:"openai-codex",defaultModel:"gpt-6.2-sol"},
      { GEMINI_API_KEY:"fixture-google-key", GOOGLE_API_KEY:"" });
    const model = stdout.trim().split("\n").map(line=>JSON.parse(line)).find(row=>row.command==="get_state").data.model;
    assert.equal(model.provider,provider);
    assert.equal(model.id,"gemini-helium");
    assert.equal(model.api,api);
    assert.doesNotMatch(stdout, /fixture-google-key/);
    assert.equal(calls.length,0);
  }
});

test("Pi offers current Codex subscription models without a model request", async t => {
  const models = (await rpcModels(t, {})).filter(m => m.provider === "openai-codex");
  assert.ok(models.some(m => m.id === "gpt-6.2-sol" && m.api === "openai-codex-responses"));
  assert.ok(!models.some(m => m.id === "gpt-5.5"));
});

test("Pi keeps a saved Codex account on Codex when another provider is available", async t => {
  const { stdout, calls } = await runPi(t, ["--mode", "rpc"], '{"type":"get_state"}\n', {}, {
    defaultProvider: "openai-codex", defaultModel: "gpt-5.5",
  });
  const state = stdout.trim().split("\n").map(line => JSON.parse(line)).find(row => row.command === "get_state");
  assert.equal(state.data.model?.provider, "openai-codex");
  assert.equal(state.data.model?.id, "gpt-6.2-sol");
  assert.equal(calls.length, 0);
});

test("Pi respects an explicit model over a retired saved Codex default", async t => {
  const { stdout, calls } = await runPi(t, ["--model", "oppi-test/local-test", "-p", "Who are you?"], "", {}, {
    defaultProvider: "openai-codex", defaultModel: "gpt-5.5",
  });
  assert.match(stdout, /Local test reply/);
  assert.equal(calls.length, 1);
});

test("Pi offers current GitHub Copilot models and starts on Copilot when requested", async t => {
  const {stdout,calls} = await runPi(t, ["--mode","rpc","--provider","github-copilot"],
    '{"type":"get_state"}\n{"type":"get_available_models"}\n', {}, {defaultProvider:"openai-codex",defaultModel:"gpt-6.2-sol"});
  const rows = stdout.trim().split("\n").map(line=>JSON.parse(line));
  const selected = rows.find(row=>row.command==="get_state").data.model;
  assert.equal(selected.provider,"github-copilot");
  assert.equal(selected.id,"gpt-5.3-codex");
  const models = rows.find(row=>row.command==="get_available_models").data.models.filter(m=>m.provider==="github-copilot");
  assert.ok(models.some(m=>m.id==="gpt-6.3-astra" && m.api==="openai-responses"));
  assert.ok(models.some(m=>m.id==="claude-haiku-4.5" && m.api==="anthropic-messages"));
  assert.equal(calls.length,0);
});

test("Pi uses the GitHub Copilot model over a saved Codex account", async t => {
  const { calls, stdout } = await runPi(t, ["--mode","rpc","--provider","github-copilot","--model","gpt-5.3-codex"],
    ["Reply locally."], baseUrl => ({"github-copilot": {baseUrl, apiKey:"test-only"}}),
    {defaultProvider:"openai-codex",defaultModel:"gpt-6.2-sol",oppi:{fastMode:true}});
  assert.equal(calls.length, 1);
  assert.equal(calls[0].model, "gpt-5.3-codex");
  assert.ok(Array.isArray(calls[0].input));
  assert.equal(calls[0].service_tier, undefined);
  assert.match(stdout, /110 tokens · ↑100 ↓10 · 20 cached · est\. 0\.03 AI credits/);
  assert.match(stdout, /Local test reply/);
});

test("Pi keeps a user-defined Codex provider intact", async t => {
  const custom = { "openai-codex": { baseUrl: "http://127.0.0.1:1/v1", api: "openai-completions",
    apiKey: "test-only", models: [{ id: "custom-model" }] } };
  const model = (await rpcModels(t, custom)).find(m => m.id === "custom-model");
  assert.equal(model?.provider, "openai-codex");
  assert.equal(model?.baseUrl, custom["openai-codex"].baseUrl);
});

test("Pi applies Fast and Persistent to a local Codex request, then returns to Standard", async t => {
  const providers = baseUrl => ({
    "openai-codex": { api: "openai-codex-responses", baseUrl, apiKey: "test-only",
      models: [{ id: "gpt-6.3-astra", name: "Astra", reasoning: true }] },
  });
  const { calls, stdout } = await runPi(t, ["--mode", "rpc"],
    ["/fast status", "/fast on", "/effort persistent", "Reply locally.", "/fast off", "/effort medium", "Again."],
    providers, { transport: "sse", defaultProvider: "openai-codex", defaultModel: "gpt-6.3-astra" });
  assert.equal(calls.length, 2, stdout.slice(-1400));
  const notices = stdout.trim().split("\n").map(line => JSON.parse(line))
    .filter(row => row.method === "notify" && row.message?.includes("plan allowance"))
    .map(row => row.message);
  assert.equal(notices.length, 3, "expect the comparison at status, on and off");
  assert.match(notices[0], /Astra 6\.3 · Standard[\s\S]+2× plan allowance or 2× credits[\s\S]+1%[^.]*2%/);
  assert.match(notices[0], /learn\.chatgpt\.com\/docs\/pricing/);
  assert.match(notices[1], /Astra 6\.3 · Fast/);
  assert.match(notices[2], /Astra 6\.3 · Standard/);
  const [priority, standard] = calls;
  assert.equal(priority.service_tier, "priority");
  assert.equal(priority.reasoning.effort, "disabled");
  assert.match(priority.instructions, /Persistent mode[\s\S]*Task deadline/);
  assert.match(priority.input.at(-1).content[0].text, /seconds remain/);
  assert.equal(standard.service_tier, undefined);
  assert.equal(standard.reasoning.effort, "medium");
  const instructions = standard.instructions ?? JSON.stringify(standard.input.find(item => item.role === "developer"));
  assert.match(instructions, /You are OPPi/);
  assert.doesNotMatch(instructions, /Task deadline/);
  assert.ok(stdout.includes("Local test reply"));
});

test("Pi print mode sends OPPi identity and packaged guidance to a local provider", async t => {
  const { stdout, calls } = await runPi(t, ["-p", "Who are you?"]);
  assert.match(stdout, /Local test reply/);
  assert.equal(calls.length, 1);
  const instructions = calls[0].messages.find(item => item.role === "system")?.content;
  assert.ok(instructions?.includes("You are OPPi"), "missing product identity");
  assert.ok(instructions.includes("OPPi agentic-loop experiment"), "missing prompt overlay");
  assert.ok(instructions.includes("OPPi feature routing"), "missing feature routing");
});
