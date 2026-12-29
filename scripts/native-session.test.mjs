import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, mkdtempSync, realpathSync, rmSync, mkdirSync, writeFileSync, readFileSync, existsSync, linkSync, renameSync, symlinkSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";

const binary = name => resolve("target", "debug", process.platform === "win32" ? name + ".exe" : name);

async function runSession(t, { input, reply, settings = {}, preferences = {}, expectedError, args = [], files = {}, codex = false, copilot = false, gemini = false, ollama = false, providerKeys = false, offline = false, workerModel = "", catalog, usage, autoModel = false, defaultStore = false, memory = 'auto', hindsight = 'http://127.0.0.1:1', setup, afterPhase, textMode = false } = {}) {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "oppi-session-")));
  const agentDir = join(root, "agent");
  mkdirSync(agentDir);
  if (defaultStore) mkdirSync(join(root, ".oppi", "runtime-store"), { recursive: true });
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, file)), {recursive:true});
    writeFileSync(join(root, file), text);
  }
  writeFileSync(join(agentDir, "settings.json"), JSON.stringify({oppi:{memory:{hoppiInstallOffer:"dismissed", ...settings}, ...preferences}}));
  const cwd = setup?.(root) ?? root;
  const calls = [];
  const authPath = join(agentDir, "auth.json");
  const credentials = {};
  if (codex) credentials["openai-codex"] = {
    type:"oauth", access:"mock-access", refresh:"unused-test-refresh",
    accountId:"test-account", expires: Date.now() + 3600000
  };
  if (copilot) credentials["github-copilot"] = {
    type:"oauth", access:"mock-access-copilot", refresh:"unused-test-refresh", expires:Date.now()+3600000
  };
  if (codex || copilot) writeFileSync(authPath, JSON.stringify(credentials));
  const routes = [];
  const server = createServer((req, res) => {
    if (copilot && catalog && req.method==="GET" && req.url==="/v1/models"
      && req.headers.authorization==="Bearer mock-access-copilot" && !req.headers["chatgpt-account-id"]
      && req.headers["copilot-integration-id"]==="oppi" && req.headers["x-github-api-version"]==="2026-06-01") {
      res.writeHead(200, {"Content-Type":"application/json"}).end(JSON.stringify({data:catalog}));
      return;
    }
    if (catalog && req.method === "GET" && req.url.startsWith("/v1/codex/models?client_version=")
        && req.headers.authorization === "Bearer mock-access" && req.headers["chatgpt-account-id"] === "test-account") {
      const data = typeof catalog === "function" ? catalog() : {models:catalog};
      res.writeHead(data.status ?? 200, {"Content-Type":"application/json"}).end(JSON.stringify(data));
      return;
    }
    if (usage && req.method === "GET" && req.url.endsWith("/usage")) {
      const payload = usage();
      res.writeHead(payload.status ?? 200, {"Content-Type":"application/json"}).end(JSON.stringify(payload));
      return;
    }
    if (req.method !== "POST") { res.writeHead(404).end(); return; }
    let body = "";
    req.setEncoding("utf8");
    req.on("data", chunk => { body += chunk; });
    req.on("end", () => {
      if (codex && (req.url !== "/v1/codex/responses" || req.headers.authorization !== "Bearer mock-access"
        || req.headers["chatgpt-account-id"] !== "test-account")) {
        res.writeHead(401).end();
        return;
      }
      if (copilot) routes.push({
        path:req.url, auth:req.headers.authorization==="Bearer mock-access-copilot",
        source:req.headers["x-initiator"], intent:req.headers["openai-intent"],
        integration:req.headers["copilot-integration-id"], account:req.headers["chatgpt-account-id"]
      });
      else routes.push({auth:req.headers.authorization==="Bearer test-only"});
      calls.push(JSON.parse(body));
      const response = reply?.(calls) ?? [{ content:"hello " }, { content:"there" }];
      if (response.status) {
        res.writeHead(response.status).end(JSON.stringify({error:{code:response.error || "rejected"}}));
        return;
      }
      if (response.decision) {
        const message = { role:"assistant", content:JSON.stringify(response.decision) };
        setTimeout(() => {
          if (!res.destroyed) res.writeHead(200, {"Content-Type":"application/json"}).end(JSON.stringify({ choices:[{message}] }));
        }, response.delay);
        return;
      }
      res.writeHead(200, {"Content-Type": "text/event-stream"});
      const responsesApi = req.url.endsWith("/responses");
      for (const delta of response) {
        res.write("data: " + JSON.stringify(responsesApi || req.url.endsWith("/messages") || delta.usage || delta.copilot_usage ? delta : {choices:[{delta}]}) + "\n\n");
      }
      res.end(responsesApi ? 'data: {"type":"response.completed"}\n\n' : "data: [DONE]\n\n");
    });
  });
  t.after(() => {
    server.close();
    rmSync(root, {recursive:true, force:true});
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const api = "http://127.0.0.1:" + server.address().port + "/v1";
  const kinds = [];
  const menus = [];
  const responses = [];
  const sessions = Array.isArray(input) ? input : [input];
  for (const [phase, inputLines] of sessions.entries()) {
    const lines=typeof inputLines==="function"?inputLines(responses,root):inputLines;
    const child = spawn(process.env.OPPI_SHELL_BIN || binary("oppi-shell"), [
      "--server", process.env.OPPI_SERVER_BIN || binary("oppi-server"),
      ...(textMode ? [] : ["--json"]), ...(autoModel ? [] : ["--model", phase ? "other-model" : "local-test"]),
      ...(phase ? ["--resume", "thread-1"] : []),
      ...(codex || ollama ? [] : copilot ? ["--provider", "github-copilot", "--base-url", api]
        : ["--provider", "openai-compatible", "--base-url", api, "--api-key-env","OPPI_SESSION_TEST_API_KEY"]),
      ...args, ...(lines ? ["--line"] : ["who are you"])
    ], {
      cwd, timeout: hindsight===process.env.OPPI_HINDSIGHT_TEST_URL?30000:10000, windowsHide: true,
      env: { ...process.env, PI_OFFLINE:offline ? "1" : "0", OPPI_HOME:root, OPPI_AGENT_DIR:agentDir, OPPI_ROLE_PROFILES_PATH:join(agentDir,"settings.json"), HOPPI_HOME:join(root,"hoppi"),
        // A regression in a permission check must never touch a developer's Docker installation.
        DOCKER_HOST: "disabled-in-session-tests",
        OPPI_HOPPI_MODULE:"", OPPI_MEMORY_BACKEND:memory, OPPI_HINDSIGHT_URL:hindsight, OPPI_HINDSIGHT_MODE:"chunks", OPPI_HINDSIGHT_API_KEY:"fixture-hindsight-key", OPPI_RUNTIME_STORE_DIR:defaultStore ? "" : join(root,"store"),
        OPPI_RUNTIME_WORKER_MODEL:workerModel, OPPI_OPENAI_MODEL:"", OPENAI_MODEL:"", OPPI_OPENAI_CODEX_MODEL:"", OPPI_GITHUB_COPILOT_MODEL:"",
        OPPI_RUNTIME_WORKER_PROVIDER:"", OPPI_RUNTIME_WORKER_AUTH:"", OPPI_RUNTIME_WORKER_BASE_URL:"", OPPI_RUNTIME_WORKER_API_KEY_ENV:"",
        OLLAMA_BASE_URL:api, OLLAMA_API_KEY:ollama ? "test-only" : "",
        GEMINI_API_KEY:gemini ? "fixture-google-key" : "", GOOGLE_API_KEY:"", OPPI_GEMINI_MODEL:"",
        ANTHROPIC_CONFIG_DIR:join(root,"console"), OPPI_ANTHROPIC_CLI:"", ANTHROPIC_AUTH_TOKEN:"",
        OPENCODE_API_KEY:providerKeys ? "fixture-api-opencode" : "", ANTHROPIC_API_KEY:providerKeys ? "fixture-api-anthropic" : "",
        OPENROUTER_API_KEY:providerKeys ? "fixture-api-openrouter" : "",
        OPENAI_API_KEY:providerKeys ? "fixture-api-openai" : "", OPPI_OPENAI_API_KEY:"", OPPI_OPENAI_CODEX_BASE_URL:api, OPPI_GITHUB_COPILOT_AUTH_PATH:authPath, OPPI_GITHUB_CLIENT_ID:"",
        OPPI_SESSION_TEST_API_KEY:"test-only", OPPI_OPENAI_CODEX_AUTH_PATH:authPath }
    });
    child.stdin.end(lines);
    let out = "", error = "";
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", data => { out += data; });
    child.stderr.on("data", data => { error += data; });
    const result = await new Promise((resolve,reject) => child.on("error", reject).on("close", resolve));
    assert.doesNotMatch(out + error, /mock-access|unused-test-refresh|fixture-google-key|fixture-api-/);
    if (expectedError) {
      assert.equal(result, 1, error);
      assert.match(error, expectedError);
      continue;
    }
    assert.equal(result, 0, error);
    await afterPhase?.(root,phase);
    if (textMode) { responses.push(out); continue; }
    const rows = out.trim().split(/\r?\n/).map(line => JSON.parse(line));
    responses.push(...rows);
    kinds.push(...rows.map(row => row.kind).filter(Boolean));
    menus.push(...rows.map(row => row.models).filter(Boolean));
  }
  return { calls, kinds, root, menus, responses, routes };
}

test("logout stops model turns and side questions until an explicit reconnect", async t => {
  for (const prompt of ["A normal question", "/btw A short aside", "/model custom/model"]) {
    const {calls} = await runSession(t,{
      input:"/logout openai-compatible\n" + prompt + "\n/exit\n",
      expectedError:/Disconnected.*\/login/i
    });
    assert.equal(calls.length,0);
  }
  const {calls,responses} = await runSession(t,{textMode:true,gemini:true,
    input:"/login api gemini\n/logout gemini\n/provider status\n/exit\n"});
  assert.match(responses.join(" "),/Disconnected.*\/login/);
  assert.equal(calls.length,0);
});

test("Claude Console selection, renewal and unlink stay in the selected developer workspace", async t => {
  const credential = JSON.stringify({
    version:"1.0", type:"oauth_token", scope:"user:profile user:inference user:developer",
    organization_uuid:"org-fixture", workspace_id:"wrkspc_01Fixture", expires_at:4102444800,
    access_token:"sk-ant-oat01-mock-access", refresh_token:"unused-test-refresh"
  });
  const path = "console/credentials/studio.json";
  const {calls, responses, root} = await runSession(t,{
    offline:true, textMode:true, providerKeys:true,
    files:{
      "console/configs/studio.json":JSON.stringify({
        version:"1.0", authentication:{type:"user_oauth",client_id:"oppi-test"},
        organization_id:"org-fixture",workspace_id:"wrkspc_01Fixture"
      }),
      [path]:credential
    },
    input:[
      "/login account anthropic studio\n/model claude-haiku-4-5\n/login account anthropic studio --force\n/provider validate\n/usage\n/exit\n",
      (_,root)=>{
        writeFileSync(join(root,path),credential.replace("mock-access","mock-access-renewed"));
        return "/login account anthropic studio\n/provider status\n/logout account anthropic studio\n/provider status\n/exit\n";
      }
    ]
  });
  for (const phase of responses) {
    assert.match(phase,/Claude Console API billing.*wrkspc_01Fixture/);
    assert.match(phase,/studio \(saved account\)/);
  }
  assert.match(responses[0],/model: claude-haiku-4-5/);
  assert.match(responses[1],/Removed this connection.*Disconnected.*\/login/is);
  assert.equal(readFileSync(join(root,path),"utf8"),credential.replace("mock-access","mock-access-renewed"));
  assert.equal(calls.length,0);
});

test("Claude browser login will not replace an OPPi-managed profile", async t => {
  const name = "console/oppi/credentials/studio.json";
  const existing = JSON.stringify({access_token:"sk-ant-oat01-mock-access", refresh_token:"unused-test-refresh"});
  const {root, calls} = await runSession(t,{
    offline:true, textMode:true, providerKeys:true,
    files:{
      "console/oppi/configs/studio.json":JSON.stringify({authentication:{type:"user_oauth"}}),
      [name]:existing
    },
    input:"/login account anthropic studio --browser\n/exit\n",
    expectedError:/Choose a new Claude Console profile name/
  });
  assert.equal(readFileSync(join(root,name),"utf8"),existing);
  assert.equal(calls.length,0);
});

test("manual sign-in only accepts a response in the private terminal", async t => {
  for (const id of ["anthropic","openrouter","openai","google","kilo","gitlab-duo"]) for (const textMode of [true, false]) {
    const {calls,root}=await runSession(t,{
      offline:true, textMode, providerKeys:true,
      input:`/login account ${id} studio --no-browser\n/exit\n`,
      expectedError:/requires the interactive terminal/
    });
    assert.equal(existsSync(join(root,"agent","oppi-accounts.dat")),false);
    assert.equal(calls.length,0);
  }
});

test("native OpenCode and Anthropic keep billing, model IDs and effort separate across providers", async t => {
  const { calls, responses } = await runSession(t,{
    textMode:true, providerKeys:true,
    files:{"agent/models.json":JSON.stringify({providers:{opencode:{baseUrl:"https://invalid.invalid/v1", apiKey:"OPENAI_API_KEY"}}})},
    preferences:{defaultCodexModel:"gpt-6.2-sol","defaultModel.opencode":"claude-haiku-5-5",fastMode:true},
    input:["/login opencode-go","/provider validate","/model claude-haiku-5-5","/effort max","/provider status",
      "/login opencode","/provider validate","/login api openai","/provider validate","/login api anthropic","/provider validate","/logout anthropic",
      "/login openrouter","/model anthropic/claude-haiku-4.5","/provider status","/exit",""].join("\n")
  });
  const result=responses.join("\n");
  assert.match(result,/provider: opencode-go\s+model: gpt-6-luna/);
  assert.match(result,/opencode\.ai\/inference\/go\/openai\/v1/);
  assert.match(result,/OPENCODE_API_KEY \(present\)/);
  assert.match(result,/reasoningEffort: max/);
  assert.match(result,/provider: opencode\s+model: claude-haiku-5-5/);
  assert.match(result,/opencode\.ai\/inference\/anthropic/);
  assert.match(result,/provider: openai\s+model: gpt-6-luna/);
  assert.match(result,/OPENAI_API_KEY \(present\)/);
  assert.match(result,/api\.anthropic\.com/);
  assert.match(result,/ANTHROPIC_API_KEY \(present\)/);
  assert.match(result,/Disconnected for this session/);
  assert.match(result,/provider: openrouter\s+model: anthropic\/claude-haiku-4\.5/);
  assert.doesNotMatch(result,/invalid\.invalid|gpt-6\.2-sol|reasoningEffort: persistent/);
  assert.equal(calls.length,0);
});

test("saved OpenCode Go profile restores its own model and an explicit provider wins", async t => {
  const preferences={startupProvider:{id:"opencode-go"},"defaultModel.opencode-go":"deepseek-v4-pro"};
  for (const [args,expected] of [[[],/provider: opencode-go\s+model: deepseek-v4-pro/],
      [["--provider","opencode"],/provider: opencode\s+model: gpt-6-luna/]]) {
    const {calls, responses} = await runSession(t,{
      input:"/provider status\n/exit\n", codex:true, providerKeys:true, autoModel:true, textMode:true, preferences,args
    });
    assert.match(responses.join("\n"),expected);
    assert.equal(calls.length,0);
  }
});

test("Gemini API login switches provider, catalog and effort without making a model request", async t => {
  const {calls, responses} = await runSession(t,{
    input:"/login api gemini\n/provider validate\n/model gemini-4-neon\n/effort xhigh\n/login api gemini\n/provider status\n/exit\n",
    preferences:{defaultCodexModel:"gpt-6.2-sol", defaultGeminiModel:"gemini-4-hydrogen"},
    gemini:true, textMode:true
  });
  assert.equal(calls.length,0);
  const out = responses.join("\n");
  assert.match(out,/provider: google/);
  assert.match(out,/model: gemini-4-hydrogen/);
  assert.match(out,/model: gemini-4-neon/);
  assert.match(out,/GEMINI_API_KEY \(present\)/);
  assert.match(out,/generativelanguage\.googleapis\.com/);
});

test("saved Gemini account wins over an existing login until a provider is explicitly selected", async t => {
  const preferences={startupProvider:{id:"google",apiKeyEnv:"GEMINI_API_KEY"}, defaultGeminiModel:"gemini-4-hydrogen"};
  for (const [args,expected] of [[[],/provider: google/],[["--provider","openai-codex"],/provider: openai-codex/]]) {
    const {calls, responses} = await runSession(t,{
      input:"/provider status\n/exit\n", codex:true, gemini:true, autoModel:true, textMode:true, preferences,args
    });
    assert.match(responses.join("\n"),expected);
    assert.equal(calls.length,0);
  }
});

test("offline startup restores discovered models only for their own saved connection",async t=>{
  const authSource={"key-profile":"lab"};
  for(const [id,saved,expected,args=[]] of [
    ["ollama","atelier/coder:7b","atelier/coder:7b"],
    ["ollama","atelier/coder:7b","override:1b",["--model","override:1b"]],
    ["ollama","https://untrusted.invalid/model","gpt-oss:20b"],
    ["anthropic","claude-haiku-4-5","claude-haiku-4-5"],
    ["anthropic-foundry","claude-mythos-5","claude-haiku-5-5"],
  ]){
    const preferences={startupProvider:{id,authSource},[`defaultModel.${id}.saved-key:lab`]:saved,
      [`defaultModel.${id}`]:"wrong-account",[`defaultModel.${id}.saved-key:home`]:"wrong-profile"};
    const {calls,responses}=await runSession(t,{input:"/provider status\n/exit\n",codex:true,
      autoModel:true,textMode:true,offline:true,preferences,args});
    assert.equal(calls.length,0);
    assert.ok(responses.join("\n").split(/\r?\n/).some(line=>line.trim()===`model: ${expected}`), responses.join("\n"));
  }
});

test("a broken saved selector cannot fall through to an existing subscription or environment key",async t=>{
  for(const startupProvider of [{authSource:"saved-key"},null,{id:"anthropic",apiKeyEnv:42},
    {id:"anthropic",authSource:{"key-profile":"../bad"}},
    {id:"google",authSource:{"cloud-profile":"--force"}},
    {id:"openai",authSource:{account:"sk-proj-000000000000000000"}},
    {id:"xai",authSource:{"key-profile":"dev",account:"work"}},
    {id:"google",authSource:{account:"dev"},apiKeyEnv:"GEMINI_API_KEY"},
    {id:"openai-codex",apiKeyEnv:"OPENAI_API_KEY"}]){
    const {calls}=await runSession(t,{input:"/provider status\n/exit\n",codex:true,autoModel:true,
      providerKeys:true,gemini:true,preferences:{startupProvider},expectedError:/Invalid saved connection/});
    assert.equal(calls.length,0);
  }
  for(const authSource of ["saved-key",{"key-profile":"work"}]){
    const {calls,responses}=await runSession(t,{input:"/provider validate\n/exit\n",codex:true,autoModel:true,textMode:true,
      providerKeys:true,preferences:{startupProvider:{id:"anthropic",authSource}}});
    assert.equal(calls.length,0);
    assert.match(responses.join(" "),/validation: blocked/);
  }
});

test("MCP file trust stays local to the thread and cursor commands reach a modern server",async t=>{
  const script=String.raw`const rl=require("node:readline").createInterface({input:process.stdin});
const fs=require("node:fs");
if(process.env.OPPI_SESSION_TEST_API_KEY||process.env.OPPI_HINDSIGHT_API_KEY||process.env.ALLOWED_TOKEN!=="test-only")process.exit(4);
rl.on("line", raw=>{
  const {id,method,params}=JSON.parse(raw);
  if(params._meta?.["io.modelcontextprotocol/protocolVersion"]!=="2026-07-28")process.exit(2);
  fs.appendFileSync("requests.txt",method+" "+(params.cursor||"-")+"\n");
  const result={resultType:"complete"};
  if(method==="server/discover")Object.assign(result,{supportedVersions:["2026-07-28"],capabilities:{resources:{},prompts:{}},_meta:{"io.modelcontextprotocol/serverInfo":{name:"sample",version:"1"}}});
  else if(method==="resources/list")result.resources=[{name:"next",uri:"sample:///"+params.cursor}];
  else if(method==="resources/templates/list")result.resourceTemplates=[];
  else if(method==="prompts/list")result.prompts=[];
  else process.exit(3);
  process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,result})+"\n");
});`;
  const {calls,root,responses}=await runSession(t,{
    textMode:true,files:{
      "fixture.cjs":script,
      ".mcp.json":JSON.stringify({mcpServers:{sample:{command:process.execPath,args:["fixture.cjs","hidden-marker"],env:{ALLOWED_TOKEN:"env:OPPI_SESSION_TEST_API_KEY"}}}})
    },
    input:"/mcp list\n/mcp trust sample\n/mcp trust sample --yes\n/mcp connect sample\n/mcp resources sample p2\n/mcp templates sample --cursor t2\n/mcp prompts sample cursor q2\n/mcp disable sample\n/mcp list\n/exit\n"
  });
  assert.equal(calls.length,0);
  assert.match(responses[0],/the project \.mcp\.json/);
  assert.match(responses[0],/protocol 2026-07-28/);
  assert.match(responses[0],/sample:\/\/\/p2/);
  assert.match(responses[0],/Disabled sample/);
  assert.doesNotMatch(responses[0],/hidden-marker/);
  assert.deepEqual(readFileSync(join(root,"requests.txt"),"utf8").trim().split(/\r?\n/),[
    "server/discover -","server/discover -","resources/list p2","server/discover -","resources/templates/list t2","server/discover -","prompts/list q2"
  ]);
});

test("only trusted MCP tools reach the provider, even when a built-in tool shares the name", async t => {
  const script=String.raw`require("node:readline").createInterface({input:process.stdin}).on("line",raw=>{
    const {id,method,params}=JSON.parse(raw);
    const result={resultType:"complete"};
    if(method==="server/discover")Object.assign(result,{supportedVersions:["2026-07-28"],capabilities:{tools:{}}});
    else if(method==="tools/list")result.tools=[{name:"echo",inputSchema:{type:"object",properties:{text:{type:"string"}}},annotations:{readOnlyHint:true,openWorldHint:false}}];
    else if(method==="tools/call"&&params.name==="echo")result.content=[{type:"text",text:"received "+params.arguments.text}];
    else process.exit(1);
    console.log(JSON.stringify({jsonrpc:"2.0",id,result}));
  });`;
  const name="mcp_sample__echo";
  const {calls}=await runSession(t,{
    files:{"server.cjs":script,".mcp.json":JSON.stringify({mcpServers:{sample:{command:process.execPath,args:["server.cjs"]}}})},
    input:"/permissions default\n/mcp trust sample --yes\n/mcp connect sample\nEcho a test phrase\n/mcp disable sample\nList available tools\n/exit\n",
    reply: calls=>calls.length===1 ? [{tool_calls:[{index:0,id:"sample_tool",type:"function",
      function:{name,arguments:JSON.stringify({text:"test phrase"})}}]}] : [{content:"Done."}]
  });
  assert.equal(calls.length,3);
  assert.deepEqual(calls.map(c=>c.tools.some(t=>t.function.name===name)),[true,true,false]);
  assert.match(calls[1].messages.at(-1).content,/received test phrase/);
});

test("startup animation defaults on independently of quiet startup and never delays line mode",async t=>{
  const {root,calls,responses}=await runSession(t,{
    preferences:{keepMe:true},
    input:[
      "/startup status\n/startup animation off\n/startup quiet on\n/exit\n",
      "/startup status\n/startup quiet off\n/startup animation on\n/exit\n"
    ]
  });
  assert.equal(calls.length,0);
  const changes=responses.filter(r=>r.startup).map(r=>[r.startup.quietStartup,r.startup.animation]);
  assert.deepEqual(changes,[[false,true],[false,false],[true,false],[true,false],[false,false],[false,true]]);
  const prefs=JSON.parse(readFileSync(join(root,"agent/settings.json"),"utf8"));
  assert.equal(prefs.oppi.keepMe,true);
  assert.equal(prefs.oppi.startupAnimation,true);
  assert.equal(prefs.quietStartup,false);
});

test("quoted Markdown and Git paths work with spaces and preserve file contents", async t => {
  const { root, calls, responses } = await runSession(t,{
    setup(root) {
      execFileSync("git", ["init","-q"], { cwd: root, windowsHide: true });
      writeFileSync(join(root, "first file.md"), "file data\n");
      return root;
    },
    input: 'Check the title\n/export "release notes.md"\n/diff untracked "first file.md"\n/exit\n'
  });
  assert.equal(calls.length, 1);
  assert.match(readFileSync(join(root,"release notes.md"),"utf8"), /Check the title/);
  const files = responses.find(row => row.diff).diff.files;
  assert.equal(files.length, 1);
  assert.match(files[0].patch, /\+file data/);
});

test("a session with a generic title suggests one without silently renaming the thread", async t => {
  const {calls, responses} = await runSession(t,{
    input: "Review the checkout form\n/rename\n/status\n/name Storefront\n/rename\n/status\n/exit\n"
  });
  assert.equal(calls.length, 1);
  assert.deepEqual(responses.filter(r=>r.status?.threadId).map(r=>r.status.title),["OPPi shell","Storefront"]);
  assert.deepEqual(responses.filter(r=>r.rename).map(r=>r.rename.suggestion), ["Review the checkout form","Storefront"]);
});

test("aliases and the current folder are discoverable without a model request", async t => {
  const {root, calls, responses} = await runSession(t,{
    input:"/pwd\n/cwd\n/config\n/statusline\n/ps\n/branch New branch\n/status\n/exit\n"
  });
  assert.equal(calls.length,0);
  assert.deepEqual(responses.filter(r=>r.pwd).map(r=>r.pwd),[root,root]);
  assert.ok(responses.some(r=>r.footer?.settings));
  assert.ok(responses.some(r=>Array.isArray(r.background?.items)));
  assert.equal(responses.find(r=>r.status?.threadId).status.title,"New branch");
});


test("worktree diff keeps index, working copy and new files separate from a subdirectory",async t=>{
  const {root,calls,responses}=await runSession(t,{
    setup(root){
      const repo=join(root,"repo");mkdirSync(join(repo,"nested"),{recursive:true});
      const git=(...args)=>execFileSync("git",args,{cwd:repo,windowsHide:true,stdio:"pipe"});
      const put=(name,text)=>writeFileSync(join(repo,name),text);
      git("init","-q");
      git("config","core.autocrlf","false");
      git("config","diff.relative","true");
      put("café [1].txt","original\n");
      put("delete.txt","gone\n");
      put(".gitignore","ignored-*\n");
      git("add","--",".");
      git("-c","user.email=test@example.invalid","-c","user.name=Tester","-c","commit.gpgsign=false","commit","-qm","fixture");
      put("café [1].txt","first stage\n");
      git("add","--","café [1].txt");
      put("café [1].txt","second stage\n");
      rmSync(join(repo,"delete.txt"));
      put("ignored-personal","not tracked");
      put("brand new.md","a new note\n");
      put(".env.local","unseen-private-setting");
      put("nested/bin.dat",Buffer.from([0,5,4,0]));
      return join(repo,"nested");
    },
    input:"/diff\n/diff staged café [1].txt\n/diff unstaged café [1].txt\n/diff untracked brand new.md\n/diff .env.local\n/diff nested/bin.dat\n/exit\n"
  });
  assert.equal(calls.length,0);
  const rows=responses.filter(r=>r.diff).map(r=>r.diff);
  assert.equal(rows.length,6);
  assert.deepEqual(rows[0].files.filter(f=>f.path==="café [1].txt").map(x=>x.stage).sort(),["staged","unstaged"]);
  assert.ok(rows[0].files.some(f=>f.path==="delete.txt" && f.status==="deleted"));
  assert.ok(!JSON.stringify(rows).includes("ignored-personal"));
  assert.match(rows[1].files[0].patch,/\+first stage/);
  assert.doesNotMatch(rows[1].files[0].patch,/second stage/);
  assert.match(rows[2].files[0].patch,/\+second stage/);
  assert.deepEqual(rows[1].files[0].lines,{added:1,removed:1,hunks:1});
  assert.deepEqual(rows[2].files[0].lines,{added:1,removed:1,hunks:1});
  assert.deepEqual(rows[3].files[0].lines,{added:1,removed:0,hunks:1});
  assert.equal(rows[4].files[0].lines,undefined);
  assert.match(rows[3].files[0].patch,/\+a new note/);
  assert.match(rows[4].files[0].patch,/protected/i);
  assert.doesNotMatch(JSON.stringify(rows),/unseen-private-setting/);
  assert.match(rows[5].files[0].patch,/binary/i);
  assert.equal(readFileSync(join(root,"repo","café [1].txt"),"utf8"),"second stage\n");
});

test("worktree diff in a new repository supports staged additions and a clean state",async t=>{
  const {responses,calls}=await runSession(t,{
    setup(root){
      const repo=join(root,"repo"); mkdirSync(repo);
      execFileSync("git",["init","-q"],{cwd:repo,windowsHide:true});
      writeFileSync(join(repo,"--help"),"safe\n");
      execFileSync("git",["add","--","--help"],{cwd:repo,windowsHide:true,stdio:"pipe"});
      return repo;
    },
    input:"/diff unstaged\n/diff staged --help\n/exit\n"
  });
  const result=responses.filter(r=>r.diff);
  assert.equal(calls.length,0);
  assert.equal(result.length,2);
  assert.deepEqual(result[0].diff.files,[]);
  assert.match(result[1].diff.files[0].patch,/\+safe/);
});

test("local conversation commands survive a restart and never resend a prompt", async t => {
  const answer = ["Done with CRLF.", "", "~~~js", "  const n = 2;", "~~~", "", "> First line", "> Second line"].join("\n");
  const {root, calls, responses} = await runSession(t, {
    files: {"note.txt":"private-tool-result-4739"},
    input: [
      "/rename Tea shop audit\nInspect the price formula.\n/status\n/context\n/copy code\n/exit\n",
      "/copy quote\n/copy last\n/find PRICE\n/recap\n/export saved conversation.md\n/status\n/exit\n"
    ],
    reply: calls => calls.length===1 ? tool("read_file",{path:"note.txt"}) : [{content:answer}]
  });
  assert.equal(calls.length, 2);
  const statuses=responses.filter(r=>r.status?.threadId).map(r=>r.status);
  assert.deepEqual(statuses.map(x=>x.title), ["Tea shop audit","Tea shop audit"]);
  assert.ok(statuses.every(x=>x.threadId==="thread-1"));
  assert.equal(statuses[0].model,"local-test");
  assert.equal(statuses[1].model,"other-model");
  assert.equal(statuses[0].permissionMode,"auto-review");
  assert.ok(responses.some(r=>r.context && "inputTokens" in r.context));
  assert.deepEqual(responses.filter(r=>r.copy).map(r=>r.copy.text),["  const n = 2;","First line\nSecond line",answer]);
  const hits=responses.find(r=>r.find)?.find.matches;
  assert.equal(hits.length,1);
  assert.equal(hits[0].role,"user");
  assert.match(hits[0].text,/price formula/);
  const recap=responses.find(r=>r.recap)?.recap;
  assert.match(recap.request,/price formula/);
  assert.match(recap.response,/Done with CRLF/);
  const md=readFileSync(join(root,"saved conversation.md"),"utf8");
  assert.match(md, /^# Tea shop audit/m);
  assert.ok(md.includes(answer));
  assert.equal(md.split("Inspect the price formula.").length,2);
  assert.doesNotMatch(md,/private-tool-result-4739|read_file|test-only|You are OPPi/);
  assert.equal(responses.find(r=>r.export)?.export.messages,2);
});

test("export never overwrites a file or writes outside the project", async t => {
  const {root,calls}=await runSession(t,{files:{"draft.md":"prior work"},
    input:"Hello\n/export draft.md\n",expectedError:/already exists/i});
  assert.equal(calls.length,1);
  assert.equal(readFileSync(join(root,"draft.md"),"utf8"),"prior work");
  await runSession(t,{input:"Hello\n/export ../blocked.md\n",expectedError:/project|folder|relative/i});
  await runSession(t,{input:"Hello\n/export .env.md\n",expectedError:/protected|filename|hidden/i});
});

test("task overview, status and named presets work entirely offline", async t => {
  const {root,calls,responses}=await runSession(t,{preferences:{unknown:"preserve"},input:[
    "/presets set 3 /review\n/presets set 10 Compare  A and B\n/tasks\n/status\n/exit\n",
    "/presets\n/presets 3\n/presets clear 3\n/presets\n/exit\n"
  ]});
  assert.equal(calls.length,0);
  assert.ok(responses.some(r=>Array.isArray(r.tasks?.todos) && Array.isArray(r.tasks?.background)));
  const lists=responses.filter(r=>Array.isArray(r.presets)).map(r=>r.presets);
  assert.deepEqual(lists[0],[{slot:3,text:"/review"},{slot:10,text:"Compare  A and B"}]);
  assert.deepEqual(lists.at(-1),[{slot:10,text:"Compare  A and B"}]);
  assert.equal(responses.find(r=>r.preset?.text)?.preset.text,"/review");
  assert.equal(JSON.parse(readFileSync(join(root,"agent/settings.json"),"utf8")).oppi.unknown,"preserve");
});

test("new threads do not leak the previous answer through session commands", async t => {
  const {responses,calls}=await runSession(t,{input:"First task\n/new Blank\n/recap\n/find First\n/status\n/exit\n"});
  assert.equal(calls.length,1);
  assert.equal(responses.find(r=>r.status)?.status.title,"Blank");
  assert.equal(responses.find(r=>r.recap)?.recap.request,null);
  assert.deepEqual(responses.find(r=>r.find)?.find.matches,[]);
});

test("Hindsight setup stays local and manual until connect, with no silent model call or legacy fallback",async t=>{
  const {calls,responses,root}=await runSession(t,{
    input:"/memory setup\n/memory status\n/memory start\nWhat is the review schedule?\n/exit\n"
  });
  assert.equal(calls.length,1);
  const setup=responses.find(r=>r.memorySetup).memorySetup;
  assert.equal(setup.backend,"hindsight");
  assert.equal(setup.connected,false);
  assert.match(JSON.stringify(responses),/memory start --yes/);
  assert.doesNotMatch(JSON.stringify(responses),/install-hoppi|npm install/g);
  assert.equal(existsSync(join(root,"memory","embedded-memory.json")),false);
});

test("Hindsight updates reject unmanaged services, unsafe targets and read-only sessions",async t=>{
  for (const [command,expectedError,hindsight] of [
    ["/memory update --yes", /custom service/],
    ["/memory rollback --yes", /custom service/],
    ["/memory update latest --yes", /1\.3\./],
    ["/memory update bad.example\/anything:latest --yes", /1\.3\./],
    ["/memory rollback 1.3.2 --yes", /rollback/],
    ["/permissions read-only\n/memory update --yes", /read-only/, "http://127.0.0.1:8888"],
    ["/plan Check the demo project\n/memory rollback --yes", /plan/i, "http://127.0.0.1:8888"],
  ]){
    const {calls}=await runSession(t,{input:command+"\n/exit\n",expectedError,hindsight});
    assert.equal(calls.length,command.startsWith("/plan ")?1:0);
  }
});

test("Hindsight integration uses the same bank after restart, sends only recalled notes to the model and honors off",{
  skip:!process.env.OPPI_HINDSIGHT_TEST_URL,timeout:45000
},async t=>{
  const {root,calls,responses}=await runSession(t,{
    hindsight:process.env.OPPI_HINDSIGHT_TEST_URL,
    input:[
      "/memory connect\n/memory remember #print #receipts Use indigo for the receipt header.\n/memory status\n/exit\n",
      rows=>"/memory pin "+rows.find(r=>r.memoryRemember).memoryRemember.record.id+" --yes\n/memory recall receipt color\nWhat color should the receipt heading use?\n/memory list\n/memory map\n/memory dashboard\n/exit\n",
      rows=>"/memory edit "+rows.find(r=>r.memoryRemember).memoryRemember.record.id+" content Use teal for the receipt header. --yes\n/memory list pinned\n/memory off\n/new Blank\nWhat color should I pick?\n/exit\n"
    ]
  });
  assert.equal(calls.length,2);
  assert.match(calls[0].messages[0].content,/indigo/);
  assert.doesNotMatch(JSON.stringify(calls[1]),/indigo|Use teal/);
  const lists=responses.filter(r=>r.memoryList).map(r=>r.memoryList);
  assert.equal(lists[0].items.length,1);
  assert.deepEqual(lists[0].items[0].tags.sort(),["print","receipts"]);
  assert.match(lists[1].items[0].content,/teal/);
  assert.equal(lists[1].items[0].pinned,true);
  assert.match(responses.find(r=>r.memoryRecall).memoryRecall.contextMarkdown,/indigo/);
  assert.equal(responses.find(r=>r.memoryMap).memoryMap.nodes.length,1);
  assert.match(responses.find(r=>r.memoryDashboard).memoryDashboard.url,/^http:\/\/127\.0\.0\.1:\d+\/#/);
  const prefs=JSON.parse(readFileSync(join(root,"agent/settings.json"),"utf8")).oppi.memory;
  assert.equal(prefs.enabled,false);
  assert.equal(prefs.hindsightCapture,false);
  assert.ok(prefs.hindsightConnection);
  assert.ok(!JSON.stringify(prefs).includes("fixture-hindsight-key"));
});

test("a slow Hindsight service cannot hold up chat or trigger a second timeout during capture", {timeout:14000}, async t=>{
  let count=0, waitedForSlowReply=false, late;
  const bank=createServer((req,res)=>{
    count++;
    const answer=()=>res.writeHead(200,{"content-type":"application/json"}).end(JSON.stringify({total:0,items:[]}));
    if (count===2) {
      late=setTimeout(()=>{waitedForSlowReply=true;answer();},4400);
      return;
    }
    answer();
  });
  await new Promise(resolve=>bank.listen(0,"127.0.0.1",resolve));
  t.after(()=>{clearTimeout(late);bank.closeAllConnections();bank.close();});
  const {calls}=await runSession(t,{
    hindsight:"http://127.0.0.1:"+bank.address().port,
    input:"/memory connect\n/memory capture on\nChoose a font for shipping labels\nReview formatting for the receipt\n/exit\n",
    reply:()=>[{content:"Choose Consolas to align all tracking numbers clearly."}]
  });
  assert.equal(calls.length,2);
  assert.equal(waitedForSlowReply,false,"chat waited for an optional service");
  assert.equal(count,2,"back off for both automatic capture and recall during an outage");
});


test("Hindsight capture saves concise completed work only when selected, without a second model or retroactive import",{
  skip:!process.env.OPPI_HINDSIGHT_TEST_URL,timeout:45000
},async t=>{
  const {calls,responses}=await runSession(t,{
    hindsight:process.env.OPPI_HINDSIGHT_TEST_URL,
    input:"Original task about cuttlefish\n/memory connect\n/memory capture on\nChoose a font for shipping labels\n/memory list\n/memory capture off\n/exit\n",
    reply:rows=>[{content:rows.length===1?"Use ink.":"Choose Consolas to align all tracking numbers clearly."}]
  });
  assert.equal(calls.length,2);
  const records=responses.find(r=>r.memoryList).memoryList.items;
  assert.equal(records.length,1);
  assert.match(records[0].content,/Consolas/);
  assert.doesNotMatch(JSON.stringify(records),/cuttlefish|Use ink/);
});

test("memory switches persist across restarts and the install command asks before running npm", async t => {
  const { root, responses, calls } = await runSession(t, { memory:"node",input: [
    "/memory off\n/memory startup-recall off\n/memory task-start-recall off\n/memory agent-model gpt\n/memory sync background 30m\n/memory sync repo a folder\n/memory sync encryption env\n/memory install-hoppi\n/exit\n",
    "/memory status\n/exit\n"
  ] });
  assert.equal(calls.length, 0);
  assert.match(JSON.stringify(responses), /install-hoppi --yes/);
  const saved = JSON.parse(readFileSync(join(root, "agent/settings.json"), "utf8")).oppi.memory;
  assert.equal(saved.enabled, false);
  assert.equal(saved.startupRecall, false);
  assert.equal(saved.taskStartRecall, false);
  assert.equal(saved.agentModel, "gpt");
  assert.equal(saved.sync.backgroundSync, "30m");
  assert.equal(saved.sync.repoPath, "a folder");
  assert.equal(saved.sync.encryption, "passphrase");
  assert.equal(saved.sync.enabled, false);
  assert.equal(responses.filter(row => row.memory).at(-1).memory.settings.enabled, false);
});

test("default session history stays out of project Git and respects existing ignore rules", async t => {
  const { root } = await runSession(t, { defaultStore: true });
  const dir = join(root, ".oppi", "runtime-store");
  assert.ok(existsSync(join(dir, "projects")));
  assert.equal(readFileSync(join(dir, ".gitignore"), "utf8").trim(), "*");
  const second = await runSession(t, { defaultStore: true, files: { ".oppi/runtime-store/.gitignore": "# custom\n*\n" } });
  assert.equal(readFileSync(join(second.root, ".oppi/runtime-store/.gitignore"), "utf8"), "# custom\n*\n");
});

test("a fresh shell without Hoppi sends one request, streams once and finishes", {timeout: 15000}, async t => {
  const { calls, kinds } = await runSession(t);
  assert.equal(calls.length, 1, "a missing backend must not trigger a memory-model request");
  assert.match(calls[0].messages[0].content, /you are OPPi/i);
  assert.equal(kinds.filter(k => k.type === "itemDelta").map(k => k.delta).join(""), "hello there");
  assert.deepEqual(kinds.filter(k => k.item?.kind.type === "assistantMessage" && k.type === "itemCompleted")
    .map(k => k.item.kind.text), ["hello there"]);
  assert.equal(kinds.at(-1).type, "turnCompleted");
});

const repeatWork=[
  "Review src/order.ts for regressions and suggest focused tests",
  "Please review src/cart.ts for regressions and suggest focused tests",
  "Review src/invoice.ts for regressions and suggest focused unit tests"
];

test("preset suggestions abstract recurring project prompts, preview, confirm and invoke a new manual skill",async t=>{
  const {root,calls,responses}=await runSession(t,{
    input:[
      repeatWork.slice(0,2).join("\n")+"\n/new Followup\n"+repeatWork[2]+"\n/presets suggest\n/presets skill 1 check-tests\n/exit\n",
      rows=>"/presets save 1 4\n/presets skill 1 check-tests --yes "+rows.find(r=>r.skillDraft).skillDraft.confirm+"\n/skill-doctor check-tests\n/skill:check-tests src/debit.ts\n/exit\n"
    ],
    afterPhase:(dir,n)=>{if(!n)assert.equal(existsSync(join(dir,".agents","skills","check-tests")),false);}
  });
  const result=responses.find(r=>r.suggestions)?.suggestions;
  assert.equal(result.items.length,1);
  const item=result.items[0];
  assert.deepEqual([item.uses,item.sessions],[3,2]);
  assert.match(item.template,/review \{input\} for regressions.*focused.*tests/i);
  assert.equal(item.name,"review-regressions");
  assert.doesNotMatch(JSON.stringify(result),/cart\.ts|order\.ts|invoice\.ts/);
  const path=join(root,".agents","skills","check-tests","SKILL.md");
  assert.equal(readFileSync(path,"utf8"),responses.find(r=>r.skillDraft).skillDraft.content);
  assert.equal(JSON.parse(readFileSync(join(root,"agent/settings.json"),"utf8")).oppi.presets["4"],item.template);
  assert.match(readFileSync(path,"utf8"),/disable-model-invocation: true/);
  assert.match(readFileSync(path,"utf8"),/\/skill:check-tests.*input/);
  assert.match(readFileSync(path,"utf8"),/file|component/);
  assert.equal(calls.length,4);
  assert.equal(responses.find(r=>r.skillDoctor).skillDoctor.items[0].manualOnly,true);
  assert.match(calls[3].messages.at(-1).content,/skill name="check-tests".*regressions.*src\/debit\.ts/s);
});

test("preset suggestions ignore retries, private content, assistant messages and generic follow-ups",async t=>{
  const input=[
    ...Array(3).fill("Compare translations and list missing placeholders"),
    ...["red","blue","gold"].flatMap(color=>[
      "Please check "+color, "Review permissions for "+color+"@example.org and identify issues",
      "Draft runbook using sk-sample-"+color+" and summarize deployment steps",
      "Summarize C:\\Private\\"+color+" and outline proposed changes",
      "Summarize risks and changes for "+color+" with API key sensitive-"+color
    ]),"/presets suggest","/exit"
  ].join("\n")+"\n";
  const {responses,calls}=await runSession(t,{input,reply:c=>[{content:"Write release notes for package "+c.length+" and include a migration guide."}]});
  assert.equal(calls.length,18);
  const result=responses.find(r=>r.suggestions).suggestions;
  assert.deepEqual(result.items,[]);
  assert.doesNotMatch(JSON.stringify(result),/sensitive|Private|sk-sample|example.org/);
});

test("preset skill creation blocks unreviewed content, reserved names, read-only workspaces and conflicting skills",async t=>{
  for (const [command,pattern] of [
    ["skill 1 check-tests --yes 12345678",/preview|confirm/i],
    ["skill 1 ../outside",/name/i],
    ["skill 1 com1",/name/i],
    ["skill 1 mermaid-diagrams",/exists|already/],
    ["skill 1 duplicate",/exists|already/]
  ]){
    const res=await runSession(t,{input:repeatWork.join("\n")+"\n/presets "+command+"\n/exit\n",expectedError:pattern,files:{
      ".agents/skills/duplicate/SKILL.md":"---\nname: duplicate\ndescription: Already present\n---\nBody"
    }});
    assert.equal(existsSync(join(res.root,".agents/skills/check-tests")),false);
    assert.match(readFileSync(join(res.root,".agents/skills/duplicate/SKILL.md"),"utf8"),/Already present/);
  }
  await runSession(t,{input:repeatWork.join("\n")+"\n/permissions read-only\n/presets skill 1 check-tests --yes 12345678\n/exit\n",expectedError:/read.only/i});
});

test("automatic skills need a specific match, not a substring or a single generic word",async t=>{
  const {calls}=await runSession(t,{
    files:{".pi/skills/react-guidance/SKILL.md":"---\nname: react-guidance\ndescription: Use when rendering a heading or view in a Vercel React component.\n---\nAdvice for a React application."},
    input:"Generate a list of invoice totals\nWhat color should this heading use?\nDoes community support continue on other planets?\nReview the rendering of the React component\nDraw a picture of a red sailboat\n/exit\n"
  });
  const selected=calls.map(c=>[...c.messages[0].content.matchAll(/^## Skill: (.+)$/gm)].map(m=>m[1]));
  assert.deepEqual(selected,[[],[],[],["react-guidance"],["imagegen"]]);
});

test("project skills stay inside the nearest repo, or the working folder when there is no repo",async t=>{
  for(const repo of [false,true]){
    const {calls,responses}=await runSession(t,{
      files:{"parent/.pi/skills/ancestor/SKILL.md":"---\nname: ancestor\ndescription: Audit vatcodes for invoices\n---\nParent-only workflow."},
      setup:root=>{
        const dir=join(root,"parent","project");
        mkdirSync(dir);
        if(repo)mkdirSync(join(root,"parent",".git"));
        return dir;
      },
      input:"Audit vatcodes for invoices\n/skill-doctor\n/exit\n"
    });
    const report=responses.find(r=>r.skillDoctor).skillDoctor;
    assert.equal(report.items.some(i=>i.name==="ancestor"&&i.source==="project"),repo);
    assert.equal(calls[0].messages[0].content.includes("Parent-only workflow."),repo);
  }
});

test("skill doctor distinguishes automatic and explicit loads, estimates context and reports conflicts on disk", async t=>{
  const {calls,responses}=await runSession(t,{
    files:{
      ".pi/skills/publish/SKILL.md":"---\nname: proofreader\ndescription: Check proofsheets for typos\n---\nLook for escaped braces in proofsheets.",
      ".pi/agent/skills/proofreader/SKILL.md":"---\nname: proofreader\ndescription: Old edition\n---\nDo not load this body.",
      ".agents/skills/partial/SKILL.md":"---\nname: incomplete\n---\nMissing description",
      ".pi/skills/silent/SKILL.md":"---\nname: silent\ndescription: Check proofsheets for typos\ndisable-model-invocation: true\n---\nManual activation only."
    },
    input:["/skill-doctor\nCheck proofsheets on Friday\n/skill:proofreader Check proofsheets on Monday\n/new Second\n/skill-doctor proofreader\n/exit\n","/skill-doctor\n/exit\n"]
  });
  assert.equal(calls.length,2);
  assert.match(calls[0].messages[0].content,/Look for escaped braces/);
  assert.doesNotMatch(calls[0].messages[0].content,/Old edition|Manual activation/);
  assert.doesNotMatch(calls[1].messages[0].content,/Skill: proofreader|Manual activation/);
  assert.match(calls[1].messages.at(-1).content,/Look for escaped braces.*Monday/s);
  const reports=responses.filter(r=>r.skillDoctor).map(r=>r.skillDoctor);
  assert.equal(reports[0].loads,0);
  assert.equal(reports[1].items.length,1);
  assert.ok(reports[2].issues.some(i=>i.path.includes("partial")));
  const info=reports[2].items.find(i=>i.name==="proofreader");
  assert.equal(info.source,"project");
  assert.equal(info.shadowed.length,1);
  assert.deepEqual([info.manual,info.automatic,info.sessions],[1,1,1]);
  assert.ok(info.contextChars>info.sectionChars);
  assert.equal(info.estimatedTokens,Math.ceil(info.contextChars/4));
  assert.equal(reports[2].items.find(i=>i.name==="silent").manualOnly,true);
  assert.doesNotMatch(JSON.stringify(reports),/Look for escaped|Do not load this body|Friday/);
});

test("skill doctor reports clipping and does not send missing skill commands to a model",async t=>{
  const {calls,responses}=await runSession(t,{input:"/skill-doctor oversized\n/exit\n",files:{
    ".pi/skills/oversized/SKILL.md":"---\nname: oversized\ndescription: Investigate tablespaces\n---\n"+"a".repeat(9000)
  }});
  assert.equal(calls.length,0);
  assert.equal(responses.find(r=>r.skillDoctor).skillDoctor.items[0].truncated,true);
  const missing=await runSession(t,{input:"/skill:not-here\n/exit\n",expectedError:/Unknown skill/});
  assert.equal(missing.calls.length,0);
});

test("directory changes rebind the server, tools, instructions, sessions and checkout without leaking the previous project",async t=>{
  const {root, calls,responses}=await runSession(t,{
    files:{"AGENTS.md":"original-only guidance","Project B/AGENTS.md":"second-only guidance","Project B/copied.txt":"B"},
    input:'/permissions default\n/rename First\nRemember this checkout\n/cd "Project B"\n/pwd\n/status\n/find checkout\nUpdate the second project\n/approve\n/rewind\n/cd -\n/status\n/rewind\n/pwd\n/find checkout\n/cd -\n/recap\n/exit\n',
    reply:c=>c.length===2?tool("write_file",{path:"copied.txt",content:"changed in B"}):[{content:"done"}]
  });
  assert.equal(calls.length,3);
  assert.match(calls[0].messages[0].content,/original-only/);
  assert.match(calls[1].messages[0].content,/second-only/);
  assert.doesNotMatch(JSON.stringify(calls[1]),/original-only|Remember this checkout/);
  assert.equal(existsSync(join(root,"copied.txt")),false);
  assert.equal(readFileSync(join(root,"Project B","copied.txt"),"utf8"),"changed in B");
  assert.deepEqual(responses.filter(r=>r.pwd).map(r=>r.pwd),[join(root,"Project B"),root]);
  assert.deepEqual(responses.filter(r=>r.status?.threadId).map(r=>r.status.title),["OPPi shell","First"]);
  assert.deepEqual(responses.filter(r=>r.find).map(r=>r.find.matches.length),[0,1]);
  assert.deepEqual(responses.filter(r=>r.rewind).map(r=>r.rewind.checkpoints.length),[1,0]);
  assert.match(responses.find(r=>r.recap).recap.request,/second project/);
});

test("directory changes fail closed during an approval or a plan",async t=>{
  for (const [command,missing] of [["/permissions default\nWrite a file","write"],["/plan Review the project","plan"]]){
    const {calls,root}=await runSession(t,{files:{"other/note":"hi"},input:command+"\n/cd other\n",
      expectedError:/pending|approval|plan|finish/i, reply:()=>missing==="write"?tool("write_file",{path:"hold",content:"no"}):[{content:"Proposed steps"}]});
    assert.equal(calls.length,1);
    assert.equal(existsSync(join(root,"hold")),false);
  }
});

test("a switched project has its own persistent store and a fresh, narrower permission scope",async t=>{
  const {root,responses}=await runSession(t,{files:{"B/sub/example":"example"},defaultStore:true,
    input:"/permissions full-access\n/cd B\n/status\n/cd sub\n/pwd\n/cd -\n/pwd\n/exit\n"});
  assert.deepEqual(responses.filter(r=>r.pwd).map(r=>r.pwd),[join(root,"B","sub"),join(root,"B")]);
  assert.notEqual(responses.find(r=>r.status?.threadId).status.permissionMode,"full-access");
  for (const dir of ["","B","B/sub"]) assert.ok(existsSync(join(root,dir,".oppi","runtime-store",".gitignore")));
});

function tool(name, args, id = 1) {
  return [{ tool_calls: [{ index: 0, id: "call_" + id, type: "function",
    function: { name: "oppi__" + name, arguments: JSON.stringify(args) } }] }];
}
test("a full-access shell tool runs without inherited provider keys and the model stays authenticated", async t => {
  const sensitive = ["OPPI_SESSION_TEST_API_KEY","OPPI_HINDSIGHT_API_KEY","ANTHROPIC_API_KEY","OPENCODE_API_KEY","OPENAI_API_KEY","GEMINI_API_KEY","OPPI_SERVER_AUTH_TOKEN"];
  const script=`const names=${JSON.stringify(sensitive)};
    console.log(names.some(name => Boolean(process.env[name])) ? "credential-present" : process.env.PATH ? "clean-shell" : "missing-path");`;
  const { calls, routes, kinds } = await runSession(t,{
    providerKeys:true, gemini:true, files:{"check-env.cjs":script},
    input:"/permissions full-access\nRun the fixture\n/approve\n/exit\n",
    reply: calls=>calls.length===1 ? tool("shell_exec",{command:"node check-env.cjs"}) : [{content:"done"}]
  });
  assert.equal(calls.length,2,JSON.stringify(kinds.map(kind=>kind.type)));
  assert.equal(routes.length,2);
  assert.ok(routes.every(request=>request.auth));
  const result=calls[1].messages.find(m=>m.role==="tool")?.content;
  assert.match(result,/clean-shell/);
  assert.doesNotMatch(result,/credential-present|test-only|fixture-api/);
});

test("planning exposes only project reads and survives a restart and revision until explicit approval", async t => {
  const {calls, kinds, root, responses} = await runSession(t,{
    files:{"sample.txt":"before\r\n"},
    input:[
      "/permissions default\n/plan Update the sample\n/plan status\n/exit\n",
      "/plan status\nInclude a small test\n/plan status\n/plan approve\n/approve\n/plan status\n/exit\n"
    ],
    reply(c) {
      switch (c.length) {
        case 1:return tool("read_file",{path:"sample.txt"});
        case 2:return [{content:"1. Update sample.txt."}];
        case 3:return [{content:"1. Update sample.txt.\n2. Add the small test."}];
        case 4:return tool("write_file",{path:"sample.txt",content:"after\r\n"},3);
        default:return [{content:"Implemented"}];
      }
    }
  });
  assert.equal(calls.length,5);
  for(const call of calls.slice(0,3)) {
    assert.deepEqual(call.tools.map(t=>t.function.name).sort(), ["oppi__list_files","oppi__read_file","oppi__search_files"]);
    assert.match(call.messages[0].content,/read-only planning/i);
  }
  assert.match(calls[1].messages.at(-1).content,/before/);
  assert.match(calls[3].messages[0].content,/Add the small test/);
  assert.ok(calls[3].tools.some(t=>t.function.name==="oppi__write_file"));
  const states=responses.filter(r=>r.plan?.stage).map(r=>r.plan);
  assert.deepEqual(states.map(p=>p.stage),["review","review","review","idle"]);
  assert.equal(states[1].proposal, "1. Update sample.txt.");
  assert.equal(states[2].request,"Update the sample");
  assert.match(states[2].proposal,/Add the small test/);
  assert.equal(kinds.filter(k=>k.type==="approvalRequested").length,1);
  assert.equal(readFileSync(join(root,"sample.txt"),"utf8"),"after\r\n");
});

test("planning aborts an unexpected write and keeps the next request read-only",async t=>{
  const {root, calls, responses,kinds}=await runSession(t,{
    input:["/permissions full-access\n/plan Add a marker\n/plan status\n/exit\n","Try again\n/plan status\n/plan cancel\n/exit\n"],
    reply:c=>c.length===1?tool("write_file",{path:"plan-only.txt",content:"never",approvalGranted:true,requireApproval:true}):[{content:"Proposed steps"}]
  });
  assert.equal(existsSync(join(root,"plan-only.txt")),false);
  assert.equal(calls.length,2);
  assert.equal(calls[1].tools.length,3);
  assert.ok(kinds.some(k=>k.type==="turnAborted"&&/unknown tool/.test(k.reason)));
  assert.equal(kinds.some(k=>k.type==="approvalRequested"),false);
  assert.deepEqual(responses.filter(r=>r.plan?.stage).map(r=>r.plan.stage),["interrupted","review"]);
});

test("cancelled plans stay cancelled and do not implement on resume",async t=>{
  const {calls,responses}=await runSession(t,{input:["/plan review the parser\n/plan cancel\n/exit\n","/plan status\n/exit\n"]});
  assert.equal(calls.length,1);
  assert.equal(responses.filter(r=>r.plan).at(-1).plan.stage,"idle");
});

test("plan approval cannot escalate a read-only session or run without a proposal", async t=>{
  for (const [input,error,count] of [["/permissions read-only\n/plan checkout\n/plan approve\n",/read-only/i,1],["/plan approve\n",/no .*plan|no .*proposal/i,0]]) {
    const {calls}=await runSession(t,{input,expectedError:error});
    assert.equal(calls.length,count);
  }
});

test("a pending plan cannot be escaped by resetting, switching sessions or editing an earlier turn", async t=>{
  for(const command of ["/reset","/clear","/new","/fork","/resume thread-1","/tree fork 1","/tree edit 1 Run immediately","/sessions branch 1"]){
    const {calls}=await runSession(t,{
      input:"/plan Check the receipt\n"+command+"\n/exit\n",
      expectedError:/plan cancel|current plan/i,
    });
    assert.equal(calls.length,1,command);
  }
});

test("rewind previews a range, restores original bytes, removes new files and supports redo after restart",async t=>{
  const {root, calls,responses}=await runSession(t,{
    files:{"original.txt":"local\r\n","extra.txt":"user work"},
    input:["/permissions default\nUpdate the existing file\n/approve\nAdd the sample\n/approve\n/rewind\n/exit\n",
      "/rewind turn-1\n/rewind restore turn-1 --yes\n/rewind\n/exit\n",
      "/rewind redo --yes\n/exit\n"],
    afterPhase(root,index){
      assert.equal(readFileSync(join(root,"original.txt"),"utf8"),index===1?"local\r\n":"revised\r\n");
      assert.equal(existsSync(join(root,"sample.txt")),index!==1);
    },
    reply(c) {
      if(c.length===1)return tool("edit_file",{path:"original.txt",oldText:"local",newText:"revised"});
      if(c.length===3)return tool("write_file",{path:"sample.txt",content:"sample"});
      return [{content:"Updated"}];
    }
  });
  assert.equal(calls.length,4);
  const items=responses.filter(r=>r.rewind).map(r=>r.rewind);
  assert.deepEqual(items[0].checkpoints.map(x=>x.turnId),["turn-2","turn-1"]);
  assert.deepEqual(items[1].files.map(x=>x.path).sort(),["original.txt","sample.txt"]);
  assert.deepEqual(items[1].files.map(({beforeBytes,afterBytes})=>[beforeBytes,afterBytes]),[[9,7],[6,null]]);
  assert.equal(items[2].applied,true);
  assert.equal(items[3].canRedo,true);
  assert.equal(items.at(-1).applied,true);
  assert.equal(readFileSync(join(root,"extra.txt"),"utf8"),"user work");
  assert.doesNotMatch(JSON.stringify(items), /revised|user work/);
});

test("an unsuccessful file write after rewind preserves redo and never creates a ghost checkpoint", async t => {
  const {root,responses}=await runSession(t,{
    files:{"original.txt":"first","locked.txt":"owned"},
    input:["/permissions default\nUpdate the file\n/approve\n/rewind restore turn-1 --yes\n/exit\n",
      "Try a read-only file\n/approve\n/rewind\n/rewind redo --yes\n/exit\n"],
    afterPhase(root,index) {
      if(!index)chmodSync(join(root,"locked.txt"),0o444);
      else chmodSync(join(root,"locked.txt"),0o644);
    },
    reply(c) {
      if(c.length===1)return tool("write_file",{path:"original.txt",content:"second"});
      if(c.length===3)return tool("write_file",{path:"locked.txt",content:"unwanted"});
      return [{content:"Finished"}];
    }
  });
  const items=responses.filter(r=>r.rewind).map(r=>r.rewind);
  assert.equal(items[0].applied,true);
  assert.equal(items[1].canRedo,true);
  assert.deepEqual(items[1].checkpoints,[]);
  assert.equal(items[2].applied,true);
  assert.equal(readFileSync(join(root,"original.txt"),"utf8"),"second");
  assert.equal(readFileSync(join(root,"locked.txt"),"utf8"),"owned");
});

test("rewind refuses all files if one has a later user edit",async t=>{
  const {root,responses}=await runSession(t,{
    files:{"b.txt":"before"},
    input:["/permissions default\nMake two edits\n/approve\n/approve\n/exit\n","/rewind restore turn-1 --yes\n/exit\n"],
    afterPhase(root,index){ if(index===0)writeFileSync(join(root,"b.txt"),"my fix"); },
    reply(c){
      if(c.length===1)return tool("write_file",{path:"a.txt",content:"first"});
      if(c.length===2)return tool("write_file",{path:"b.txt",content:"second"},2);
      return [{content:"Updated both files"}];
    }
  });
  const result=responses.find(r=>r.rewind).rewind;
  assert.equal(result.applied,false);
  assert.match(JSON.stringify(result),/changed|conflict/i);
  assert.equal(readFileSync(join(root,"a.txt"),"utf8"),"first");
  assert.equal(readFileSync(join(root,"b.txt"),"utf8"),"my fix");
});

test("rewind stays inside its thread and respects read-only mode",async t=>{
  const {root,responses}=await runSession(t,{
    input:"/permissions default\nMake a file\n/approve\n/new Other\n/rewind\n/resume thread-1\n/permissions read-only\n/rewind restore turn-1 --yes\n/exit\n",
    reply:c=>c.length===1?tool("write_file",{path:"one.txt",content:"stay"}):[{content:"Done"}]
  });
  const history=responses.filter(r=>r.rewind).map(r=>r.rewind);
  assert.deepEqual(history[0].checkpoints,[]);
  assert.equal(history[1].applied,false);
  assert.match(JSON.stringify(history[1]),/read-only/i);
  assert.equal(readFileSync(join(root,"one.txt"),"utf8"),"stay");
});

test("rewind handles independent edits between turns without overwriting them",async t=>{
  const {root,responses}=await runSession(t,{
    files:{"total.txt":"initial"},
    input:[
      "/permissions default\nUpdate amount\n/approve\n/exit\n",
      "/permissions default\nUpdate it again\n/approve\n/rewind restore turn-1 --yes\n/rewind restore turn-2 --yes\n/exit\n"
    ],
    afterPhase(root,index){if(index===0)writeFileSync(join(root,"total.txt"),"independent correction");},
    reply(calls){
      if(calls.length===1)return tool("write_file",{path:"total.txt",content:"one"});
      if(calls.length===3)return tool("write_file",{path:"total.txt",content:"two"});
      return [{content:"Updated amount."}];
    }
  });
  const rewinds=responses.filter(r=>r.rewind).map(r=>r.rewind);
  assert.equal(rewinds[0].applied,false);
  assert.match(rewinds[0].conflicts.join(" "),/changed outside/);
  assert.equal(rewinds[1].applied,true);
  assert.equal(readFileSync(join(root,"total.txt"),"utf8"),"independent correction");
});

for(const mode of ["hard link","directory link"])test("rewind will not replace a file through a new "+mode,async t=>{
  const {root,responses}=await runSession(t,{
    files:{"notes/report.txt":"initial","other/report.txt":"generated"},
    input:["/permissions default\nUpdate report\n/approve\n/exit\n","/rewind restore turn-1 --yes\n/exit\n"],
    afterPhase(root,index){
      if(index!==0)return;
      if(mode==="hard link")linkSync(join(root,"notes/report.txt"),join(root,"alias.txt"));
      else {
        renameSync(join(root,"notes"),join(root,"notes-original"));
        symlinkSync(join(root,"other"),join(root,"notes"),process.platform==="win32"?"junction":"dir");
      }
    },
    reply:c=>c.length===1?tool("write_file",{path:"notes/report.txt",content:"generated"}):[{content:"Updated."}]
  });
  const check=responses.find(r=>r.rewind).rewind;
  assert.equal(check.applied,false);
  assert.match(check.conflicts.join(" "),/link|reparse/i);
  assert.equal(readFileSync(join(root,"notes/report.txt"),"utf8"),"generated");
  assert.equal(readFileSync(join(root,"other/report.txt"),"utf8"),"generated");
});



test("the shell answers each question independently and resumes the same turn", {timeout: 15000}, async t => {
  const {calls, kinds} = await runSession(t, {
    input: "ask two questions\nsmall\nkeep the comments\n/exit\n",
    reply: calls => calls.length > 1 ? [{content:"Done"}] : tool("ask_user", {
      questions: [
        {id:"scope", question:"Which scope?", options:[{id:"small",label:"One file"},{id:"all",label:"All files"}]},
        {id:"notes", question:"Any notes?", allowCustom:true}
      ]
    })
  });
  const result = kinds.find(k => k.type === "askUserResolved");
  assert.deepEqual(result?.response.answers, [
    {questionId:"scope", optionId:"small", label:"One file"},
    {questionId:"notes", text:"keep the comments"}
  ]);
  assert.equal(calls.length, 2);
  assert.equal(kinds.filter(k => k.type === "turnCompleted").length, 1);
  assert.equal(calls[1].messages.at(-1).role, "tool");
  assert.match(calls[1].messages.at(-1).content, /keep the comments/);
});

test("the model receives usable schemas for built-in tools", async t => {
  const { calls } = await runSession(t);
  const functions = calls[0].tools.map(tool => tool.function);
  for (const [name, required] of Object.entries({
    read_file: ["path"], write_file: ["path","content"], edit_file: ["path","oldText","newText"],
    ask_user: ["questions"], todo_write: ["todos"]
  })) {
    const schema = functions.find(fn => fn.name === "oppi__" + name)?.parameters;
    for (const key of required) {
      assert.ok(schema?.properties?.[key], name + "." + key + " needs a schema");
      assert.ok(schema.required.includes(key), name + "." + key + " is required");
    }
  }
});

test("a project edit waits for approval, preserves other code and completes its todo", async t => {
  const path = "total.mjs";
  const oldText = "return items.reduce((sum, item) => sum + item.price, 0);";
  const newText = "return items.reduce((sum, item) => sum + item.price * (item.quantity ?? 1), 0);";
  const initial = "export function total(items) {\n  " + oldText + "\n}\n";
  const todo = status => ({ todos: [{ id: "quantity", content: "Account for quantity", status }] });
  const { calls, kinds, root } = await runSession(t, {
    files: { [path]: initial },
    input: "/permissions default\nFix totals for multiple units\n/approve\n/exit\n",
    reply: calls => {
      switch (calls.length) {
        case 1: return tool("todo_write", todo("in_progress"));
        case 2: return tool("read_file", {path}, 2);
        case 3: return tool("edit_file", {path,oldText,newText}, 3);
        case 4: return tool("todo_write", todo("completed"), 4);
        default: return [{content:"Updated totals."}];
      }
    }
  });
  assert.equal(readFileSync(join(root, path), "utf8"), initial.replace(oldText, newText));
  assert.ok(calls[2].messages.at(-1).content.includes(oldText));
  assert.equal(calls.length, 5);
  assert.equal(kinds.filter(k => k.type === "approvalRequested").length, 1);
  assert.deepEqual(kinds.filter(k => k.type === "todosUpdated").map(k => k.state.todos[0].status), ["in_progress","completed"]);
  assert.equal(kinds.filter(k => k.type === "turnCompleted").length, 1);
});

test("an edit can delete matched text and write an empty file without dropping required arguments", async t => {
  const { root, kinds } = await runSession(t, {
    files: { "example.txt": "alpha\r\nremove\r\nomega\r\n" },
    input: "/permissions default\nRemove one line and create a marker\n/approve\n/approve\n/exit\n",
    reply: calls => {
      if (calls.length === 1) return tool("edit_file", { path: "example.txt", oldText: "remove\r\n", newText: "" });
      if (calls.length === 2) return tool("write_file", { path: "marker", content: "" }, 2);
      return [{ content: "Done." }];
    }
  });
  assert.equal(readFileSync(join(root, "example.txt"), "utf8"), "alpha\r\nomega\r\n");
  assert.equal(readFileSync(join(root, "marker"), "utf8"), "");
  assert.equal(kinds.filter(kind => kind.type === "approvalRequested").length, 2);
});

test("an edit from a paged read preserves Windows line endings", async t => {
  const path = "lines.txt";
  const { root, calls } = await runSession(t, {
    files: { [path]: "keep\r\none\r\ntwo\r\nlast\r\n" },
    input: "/permissions default\nReplace two lines\n/approve\n/exit\n",
    reply: calls => {
      if (calls.length === 1) return tool("read_file", { path, offset: 2, limit: 2 });
      if (calls.length === 2) return tool("edit_file", {
        path, oldText: calls[1].messages.at(-1).content, newText: "three\nfour"
      }, 2);
      return [{ content: "Done." }];
    }
  });
  assert.equal(calls[1].messages.at(-1).content, "one\ntwo");
  assert.equal(readFileSync(join(root, path), "utf8"), "keep\r\nthree\r\nfour\r\nlast\r\n");
});

test("project search skips session history, generated trees and binary contents", async t => {
  const { calls } = await runSession(t, {
    defaultStore: true,
    files: {
      "main.txt": "sample_quantity\n",
      "binary.data": "\0sample_quantity",
      ".oppi/runtime-store/mirror.json": "sample_quantity",
      ".git/objects/test": "sample_quantity",
      "node_modules/demo/index.js": "sample_quantity",
      "target/debug/generated.txt": "sample_quantity"
    },
    input: "Where is sample_quantity?\n/exit\n",
    reply: calls => {
      if (calls.length === 1) return tool("search_files", { query: "sample_quantity" });
      if (calls.length === 2) return tool("search_files", { path: "target", query: "sample_quantity" }, 2);
      return [{ content: "Found." }];
    }
  });
  const result = calls[1].messages.at(-1).content;
  assert.equal(result.split("\n").length, 1, result.slice(0, 400));
  assert.match(result, /main\.txt:1:sample_quantity$/);
  assert.match(calls[2].messages.at(-1).content, /generated\.txt:1:sample_quantity$/);
});

test("paged reads apply the byte limit after the requested line offset", async t => {
  const { calls } = await runSession(t, {
    files: { "example.txt": "skip this line\r\nhello world\r\nlast" },
    input: "Read a sample\n/exit\n",
    reply: calls => calls.length === 1
      ? tool("read_file", { path: "example.txt", offset: 2, limit: 1, maxBytes: 5 })
      : [{ content: "Done." }]
  });
  assert.equal(calls[1].messages.at(-1).content, "hello");
});

test("a late auto-review allow cannot authorize a write after the configured timeout", async t => {
  const { root, kinds, calls } = await runSession(t, {
    input: "/permissions timeout 1\nWrite one note\n/exit\n",
    reply: calls => {
      if (calls.length === 1) return tool("write_file", { path: "late.txt", content: "late" });
      if (calls.length === 2) return {
        delay: 1500,
        decision: { outcome:"allow", risk_level:"low", user_authorization:"high", rationale:"Approved.", cache_scope:"exact" }
      };
      return [{ content: "Stopped." }];
    }
  });
  assert.equal(calls.length, 3);
  assert.equal(calls[1].stream, false);
  assert.equal(existsSync(join(root, "late.txt")), false);
  const review = kinds.find(kind => kind.type === "permissionReviewCompleted").record;
  assert.equal(review.status, "failed_closed");
  assert.match(review.decision.rationale, /timed out/i);
  assert.ok(kinds.some(kind => kind.type === "turnCompleted"));
});

test("read-only allows inspection and denies a write without an unusable approval prompt", async t => {
  const { root, kinds, calls } = await runSession(t, {
    files: { "note.txt": "original" },
    input: "/permissions read-only\nInspect the note\n/exit\n",
    reply: calls => {
      if (calls.length === 1) return tool("read_file", {path:"note.txt"});
      if (calls.length === 2) return tool("write_file", {path:"note.txt",content:"changed"}, 2);
      return [{ content:"Kept the original." }];
    }
  });
  assert.equal(readFileSync(join(root, "note.txt"), "utf8"), "original");
  assert.equal(calls[1].messages.at(-1).content, "original");
  assert.ok(!kinds.some(kind => kind.type === "approvalRequested" || kind.type === "permissionReviewStarted"));
  const denied = JSON.parse(calls[2].messages.at(-1).content);
  assert.equal(denied.status, "denied");
  assert.match(denied.error, /read-only/i);
  assert.equal(kinds.at(-1).type, "turnCompleted");
});

test("denying a write interrupts the turn and leaves the project untouched", async t => {
  const { calls, kinds, root } = await runSession(t, {
    input: "/permissions default\nwrite a file\n/deny\n/exit\n",
    reply: () => tool("write_file", {path:"denied.txt",content:"must not be written"})
  });
  assert.equal(calls.length, 1);
  assert.ok(kinds.some(k => k.type === "turnInterrupted"));
  assert.equal(existsSync(join(root, "denied.txt")), false);
});

test("review sends the review profile and project guidance to the provider", async t => {
  const { calls } = await runSession(t, {
    files: { "AGENTS.md": "Run the workspace test in this sample project." },
    input: "/review src/total.mjs\n/exit\n"
  });
  assert.equal(calls.length, 1);
  const [system, user] = calls[0].messages;
  assert.match(system.content, /code review|code reviewer/i);
  assert.match(system.content, /Run the workspace test in this sample project/);
  assert.match(user.content, /src\/total\.mjs/);
});

test("each write in a tool batch gets its own approval before the provider resumes", async t => {
  const { calls, kinds, root } = await runSession(t, {
    input: "/permissions default\nwrite both files\n/approve\n/approve\n/exit\n",
    reply: calls => calls.length > 1 ? [{content:"Done"}] : [{
      tool_calls: ["a.txt","b.txt"].map((path,index) => ({
        ...tool("write_file", {path,content:path}, index + 1)[0].tool_calls[0], index
      }))
    }]
  });
  assert.equal(kinds.filter(k => k.type === "approvalRequested").length, 2);
  assert.equal(calls.length, 2);
  assert.deepEqual(calls[1].messages.filter(message => message.role === "tool").map(m => m.tool_call_id), ["call_1","call_2"]);
  for (const name of ["a.txt","b.txt"]) assert.equal(readFileSync(join(root, name), "utf8"), name);
});

test("a restored approval continues with the original model and keeps the new model out of the transcript", async t => {
  const { calls, root, kinds } = await runSession(t, {
    input: ["/permissions default\nwrite the first file\n/exit\n", "/approve\n/exit\n"],
    memory: "embedded",
    reply: calls => calls.length === 1 ? tool("write_file", { path: "one.txt", content: "restored" })
      : [{ content: "The restored change is complete." }]
  });
  assert.equal(readFileSync(join(root, "one.txt"), "utf8"), "restored");
  assert.deepEqual(calls.map(call => call.model), ["local-test", "local-test"]);
  assert.equal(kinds.filter(kind => kind.type === "turnCompleted").length, 1);
});

test("restoring a question does not share the conversation with a different summarizer", async t => {
  const { calls, kinds } = await runSession(t, {
    input: ["ask which files to check\n/exit\n", "Only the library\n/exit\n"],
    memory: "embedded",
    reply: calls => calls.length > 1 ? [{ content: "Library only." }] : tool("ask_user", {
      questions: [{ id: "scope", question: "Which files?", allowCustom: true }]
    })
  });
  assert.deepEqual(calls.map(call => call.model), ["local-test", "local-test"]);
  assert.match(calls[1].messages.at(-1).content, /Only the library/);
  assert.equal(kinds.filter(kind => kind.type === "turnCompleted").length, 1);
});

test("a reused model call id cannot inherit approval for another write", async t => {
  const { root } = await runSession(t, {
    input: "/permissions default\nwrite one file\n/approve\n/deny\n/exit\n",
    reply: calls => calls.length === 1 ? tool("write_file", {path:"one.txt",content:"approved"})
      : calls.length === 2 ? tool("write_file", {path:"two.txt",content:"not approved"}) : [{content:"Done"}]
  });
  assert.equal(readFileSync(join(root,"one.txt"), "utf8"), "approved");
  assert.equal(existsSync(join(root,"two.txt")), false);
});

test("the active request is not truncated to the history preview limit", async t => {
  const request = "Inspect this trace: " + "x".repeat(5000) + " Check the last line too.";
  const { calls } = await runSession(t, {input:request + "\n/exit\n"});
  assert.equal(calls[0].messages.at(-1).content, request);
});

test("a rejected login shows the command to renew it and leaves the shell running", async t => {
  const { calls, kinds } = await runSession(t, {
    codex: true, args: ["--provider", "openai-codex"],
    input: "check this login\n/exit\n",
    reply: () => ({ status: 401, error: 'token_expired' })
  });
  assert.equal(calls.length, 1);
  assert.match(kinds.find(kind => kind.type === "turnAborted")?.reason, /\/login subscription codex --force/);
  assert.ok(!kinds.some(kind => kind.type === "turnCompleted"));
});

test("an unavailable account catalog falls back to a supported subscription model", async t => {
  const {calls, menus} = await runSession(t, {
    codex:true, autoModel:true, input:"/models\nRead a file\n/exit\n",
    reply: () => [{type:"response.output_text.delta",delta:"Ready."}]
  });
  assert.equal(calls[0].model, "gpt-6.2-sol");
  assert.ok(menus[0].items.some(item => item.id === "gpt-6-luna"));
  assert.ok(menus[0].items.some(item => item.id === "gpt-5.6-sol"));
  assert.ok(menus[0].items.every(item => item.id !== "gpt-5.3-codex"));
});

test("one-shot native workers keep the selected local model unless explicitly overridden",async t=>{
  for(const [args,workerModel,expected] of [
    [[], "", "atelier/coder:7b"],
    [[], "atelier/tiny", "atelier/tiny"],
    [["--model","atelier/manual"],"atelier/tiny","atelier/manual"],
  ]){
    const preferences={startupProvider:{id:"ollama"},"defaultModel.ollama":"atelier/coder:7b"};
    const {calls, routes}=await runSession(t,{autoModel:true,ollama:true,offline:true,preferences,args,workerModel});
    assert.deepEqual(calls.map(c=>c.model),[expected]);
    assert.deepEqual(routes,[{auth:true}]);
  }
});

test("startup keeps a saved model after discovery fails, with explicit worker overrides first",async t=>{
  for(const [args,workerModel,expected] of [
    [[], "", "gpt-6-luna"],
    [[], "gpt-6.3-astra","gpt-6.3-astra"],
    [["--model","gpt-6.2-sol"],"gpt-6-luna","gpt-6.2-sol"],
  ]){
    const {calls}=await runSession(t,{
      codex:true,autoModel:true,catalog:()=>({status:503}),preferences:{defaultCodexModel:"gpt-6-luna"},
      args,workerModel,reply:()=>[{type:"response.output_text.delta",delta:"Done."}],
    });
    assert.equal(calls[0].model,expected);
  }
});

test("PI_OFFLINE defers account discovery until an explicit refresh", async t => {
  let lookups = 0, usage = 0;
  const {menus, calls} = await runSession(t,{
    codex:true, autoModel:true, offline:true,
    catalog:()=>{ lookups++; return {models:[{slug:"manual-only",visibility:"list"}]}; },
    usage:()=>{ usage++; return {plan_type:"business"}; },
    input:"/models\n/model refresh\n/models\n/usage\n/exit\n",
  });
  assert.equal(lookups,1);
  assert.equal(usage,1);
  assert.ok(menus[0].items.some(m=>m.id==="gpt-6.2-sol"));
  assert.deepEqual(menus[1].items.map(m=>m.id),["manual-only"]);
  assert.equal(calls.length,0);
});

test("refresh checks the active account, keeps the explicit model and survives a rejected request", async t => {
  const replies = [
    {models:[{slug:"gpt-original",visibility:"list"}]},
    {models:[
      {slug:"gpt-recent",visibility:"list",display_name:"Test mock-access"},
      {slug:"gpt-hidden",visibility:"hide"},
      {slug:"mock-access",visibility:"list"},
      {slug:"unused-test-refresh",visibility:"list"},
    ]},
    {status:403,error:{message:"mock-access"}},
  ];
  const {menus, responses, calls} = await runSession(t,{
    codex:true,autoModel:true,catalog:()=>replies.shift(),
    args:["--model","gpt-original","--effort","low"],
    input:["/models","/model refresh","/models","/model refresh","/models","Keep going","/exit",""].join("\n"),
    reply:()=>[{type:"response.output_text.delta",delta:"Done."}],
  });
  assert.equal(replies.length,0);
  assert.ok(menus[0].items.some(m=>m.id==="gpt-original"));
  assert.deepEqual(menus[1].items.map(m=>m.id),["gpt-recent"]);
  assert.deepEqual(menus[1].items,menus[2].items);
  const notices = responses.map(r=>r.shell).filter(Boolean).join(" ");
  assert.match(notices,/Refreshed 1 model.*no longer listed/);
  assert.match(notices,/HTTP 403.*Kept the previous list/);
  assert.equal(calls.length,1);
  assert.equal(calls[0].model,"gpt-original");
  assert.equal(calls[0].reasoning.effort,"low");
});


test("a signed-in default uses the available Codex models and their recommended effort", async t => {
  const options = {
    codex: true, input: "/models\nRead the code\n/exit\n",
    catalog: [
      {slug:"hidden", visibility:"hide", priority:0},
      {slug:"gpt-future-small", display_name:"Small", visibility:"list", priority:12},
      {slug:"gpt-future", display_name:"Main", visibility:"list", priority:1,
        default_reasoning_level:"medium", context_window:128000},
    ],
    reply: () => [{ type:"response.output_text.delta", delta:"Ready." }]
  };
  const {calls, menus} = await runSession(t, {...options, autoModel:true});
  assert.equal(calls[0].model, "gpt-future");
  assert.equal(calls[0].reasoning.effort, "medium");
  assert.deepEqual(menus[0].items.map(item => item.id), ["gpt-future","gpt-future-small"]);
  assert.equal(menus[0].selectedModel.contextWindow, 128000);
  const explicit = await runSession(t, {...options, args:["--effort","low"]});
  assert.equal(explicit.calls[0].model, "local-test");
  assert.equal(explicit.calls[0].reasoning.effort, "low");
});


const astraOptions = {
  codex: true, autoModel: true,
  catalog: [
    {slug:"gpt-6.3-astra", display_name:"GPT-6.3 Astra", visibility:"list", priority:1,
      supported_reasoning_levels:[{effort:"medium"},{effort:"high"},{effort:"max"},{effort:"persistent"}],
      default_reasoning_level:"high", service_tiers:[{id:"priority", name:"Fast"}]},
    {slug:"future-restricted", display_name:"Small", visibility:"list", priority:2,
      supported_reasoning_levels:[{effort:"low"},{effort:"medium"}], default_reasoning_level:"low", service_tiers:[]}
  ],
  reply: () => [{type:"response.output_text.delta",delta:"Done."}]
};

test("reselecting Codex preserves explicit effort and a disabled paid speed tier", async t => {
  const {calls} = await runSession(t,{
    ...astraOptions,
    args:["--model","gpt-6.3-astra","--no-fast","--effort","medium"],
    preferences:{reasoningEffort:"persistent",fastMode:true},
    input:"/login subscription codex\nCheck\n/exit\n"
  });
  assert.equal(calls.length,1);
  assert.equal(calls[0].model,"gpt-6.3-astra");
  assert.equal(calls[0].reasoning.effort,"medium");
  assert.equal(calls[0].service_tier,undefined);
});

test("Copilot refuses conflicting legacy hosts before selection or renewal", async t => {
  const credential = {type:"oauth", access:"mock-access", refresh:"unused-test-refresh",
    expires:Date.now()+3600000, enterpriseUrl:"one.ghe.com", enterpriseDomain:"two.ghe.com"};
  for (const command of ["/login github-copilot", "/login subscription copilot --force"]) {
    const {calls, routes} = await runSession(t,{
      offline:true, input:command+"\n/exit\n",
      files:{"agent/auth.json":JSON.stringify({"github-copilot":credential})},
      expectedError:/conflicting hosts/,
    });
    assert.equal(calls.length+routes.length,0);
  }
});

test("GitHub Copilot sign-in resets the previous account's model and keeps a Copilot selection on re-entry", async t => {
  const {calls, menus, responses} = await runSession(t, {
    ...astraOptions, copilot:true,
    input:"/login subscription copilot\n/fast status\n/models\n/model gpt-6.2-sol\n/login github-copilot\n/fast status\n/exit\n"
  });
  assert.equal(calls.length, 0);
  const status = responses.map(r=>r.fast).filter(Boolean);
  assert.deepEqual(status.map(s=>s.model), ["gpt-5.3-codex","gpt-6.2-sol"]);
  assert.ok(status.every(s=>!s.supported));
  assert.ok(menus[0].items.some(m=>m.id==="gpt-6.2-sol"));
  assert.ok(!menus[0].items.some(m=>m.id==="future-restricted"));
});

test("GitHub Copilot discovers selectable account models and keeps each provider's preferred model separate", async t => {
  const options = {
    copilot:true, autoModel:true,
    catalog:[
      {id:"mock-access-copilot"}, {id:"test-mock-access-copilot"},
      {id:"disabled",policy:{state:"disabled"}}, {id:"hidden",model_picker_enabled:false},
      {id:"text-only",capabilities:{supports:{tool_calls:false}}},
      {id:"image",capabilities:{type:"embeddings"}}, {id:"bad\nname"}, {id:"unsupported",supported_endpoints:["/v1/messages"]},
      {id:"gpt-6.2-sol",name:"Sol · mock-access-copilot",supported_endpoints:["/responses"],capabilities:{limits:{max_context_window_tokens:500000}}},
      {id:"gpt-6.2-sol"}, {id:"gpt-6.3-astra",name:"Astra",supported_endpoints:["/responses"]},
    ],
    input:"/models\nHello\n/exit\n",
    reply:()=>[{type:"response.output_text.delta",delta:"Done."}],
  };
  const initial = await runSession(t,{...options,preferences:{defaultCodexModel:"gpt-6.3-astra",fastMode:true}});
  assert.equal(initial.calls[0].model,"gpt-6.2-sol");
  assert.equal(initial.routes[0].path,"/v1/responses");
  assert.equal(initial.calls[0].service_tier,undefined);
  assert.deepEqual(initial.menus[0].items.map(m=>m.id).sort(), ["gpt-6.2-sol","gpt-6.3-astra"]);
  const saved = await runSession(t,{...options,preferences:{defaultCopilotModel:"gpt-6.3-astra"}});
  assert.equal(saved.calls[0].model,"gpt-6.3-astra");
  assert.equal(saved.calls[0].reasoning?.effort,"high");
});

test("Copilot reports one receipt across tool requests, including zero-cost turns", async t => {
  const {responses,calls} = await runSession(t,{
    copilot:true,autoModel:true,textMode:true,files:{"note.txt":"example"},
    input:"Read note.txt\nThanks\n/exit\n",
    reply: calls=>[
      calls.length===1 ? {type:"response.output_item.done",item:{
        type:"function_call",id:"fc_1",call_id:"call_1",name:"oppi__read_file",arguments:JSON.stringify({path:"note.txt"})}}
        : {type:"response.output_text.delta",delta:"Done."},
      {type:"response.completed",response:{usage:{input_tokens:100,output_tokens:12,input_tokens_details:{cached_tokens:30}},
        copilot_usage:{total_nano_aiu:calls.length===3 ? 0 : 1_250_000_000}}}
    ]
  });
  assert.equal(calls.length,3);
  assert.match(responses[0],/224 tokens · ↑200 ↓24 · 60 cached · 2\.50 AI credits \(\$0\.0250 equiv\.\) · 2 calls/);
  assert.match(responses[0],/112 tokens · ↑100 ↓12 · 30 cached · 0\.00 AI credits/);
  assert.equal(responses[0].match(/AI credits/g)?.length,2);
});

test("chat streaming requests usage and reports the provider price without adding text to JSON", async t => {
  const reply=()=>[{content:"Hello."},{choices:[],usage:{prompt_tokens:110,completion_tokens:10,total_tokens:120,
    prompt_tokens_details:{cached_tokens:40},cost_usd:0.0123}}];
  const {calls,responses}=await runSession(t,{textMode:true,input:"Hello\n/exit\n",reply});
  assert.equal(calls[0].stream_options.include_usage,true);
  assert.match(responses[0],/120 tokens · ↑110 ↓10 · 40 cached · \$0\.0123/);
  const {kinds}=await runSession(t,{input:"Hello\n/exit\n",reply});
  const metadata=kinds.find(k=>k.diagnostic?.metadata.component==="provider").diagnostic.metadata;
  assert.equal(metadata.costUsd,"0.0123");
  assert.equal(metadata.cachedTokens,"40");
});

test("GitHub Copilot GPT requests use Responses and keep the provider on tool continuation", async t => {
  const {calls,kinds,routes} = await runSession(t, {
    copilot:true, autoModel:true, files:{"note.txt":"copilot-read-ok"}, input:"Read note.txt\n/exit\n",
    reply: calls=>calls.length===1 ? [{
      type:"response.output_item.done",item:{type:"function_call",id:"fc_1",call_id:"call_1",
        name:"oppi__read_file",arguments:JSON.stringify({path:"note.txt"})}
    }] : [{type:"response.output_text.delta",delta:"Done."}]
  });
  assert.deepEqual(routes, ["user","agent"].map(source=>({
    path:"/v1/responses", auth:true, source, intent:"conversation-edits", integration:"oppi", account:undefined
  })));
  assert.equal(calls[0].model, "gpt-5.3-codex");
  assert.equal(calls[0].service_tier, undefined);
  assert.ok(calls[1].input.some(m=>m.type==="function_call_output" && m.output.includes("copilot-read-ok")));
  assert.ok(kinds.some(k=>k.type==="turnCompleted"));
});

test("GitHub Copilot resumes a paused edit with the same model and tool result", async t => {
  const {calls, routes, root} = await runSession(t,{
    copilot:true, autoModel:true,
    input:["/permissions default\nWrite a note\n/exit\n","/approve\n/exit\n"],
    reply: calls=>calls.length===1 ? [{type:"response.output_item.done",item:{
      type:"function_call",id:"fc_1",call_id:"call_1",name:"oppi__write_file",
      arguments:JSON.stringify({path:"approved.txt",content:"OK"})
    }}] : [{type:"response.output_text.delta",delta:"Done."}]
  });
  assert.deepEqual(routes.map(r=>r.source),["user","agent"]);
  assert.ok(routes.every(r=>r.path==="/v1/responses" && r.auth));
  assert.equal(calls[1].model,calls[0].model);
  assert.ok(calls[1].input.some(m=>m.type==="function_call_output" && m.call_id==="call_1"));
  assert.equal(readFileSync(join(root,"approved.txt"),"utf8"),"OK");
});

test("GitHub Copilot respects the permission reviewer's allow and deny decisions", async t => {
  for (const outcome of ["allow","deny"]) {
    const {root, routes, kinds} = await runSession(t,{
      copilot:true, autoModel:true, input:"Write a note\n/exit\n",
      reply: calls => {
        if (calls.length===1) return [{type:"response.output_item.done",item:{
          type:"function_call",id:"fc_1",call_id:"call_1",name:"oppi__write_file",
          arguments:JSON.stringify({path:"note.txt",content:"Verified."})
        }}];
        const decision = {outcome, risk_level:"low", user_authorization:"high", rationale:"Review complete.", cache_scope:"exact"};
        return [{type:"response.output_text.delta",delta:calls.length===2 ? JSON.stringify(decision) : "Done."}];
      }
    });
    const review = kinds.find(k=>k.type==="permissionReviewCompleted")?.record;
    assert.equal(review?.status, outcome==="allow" ? "approved" : "denied");
    assert.equal(existsSync(join(root,"note.txt")), outcome==="allow");
    assert.ok(routes.length>=2 && routes.every(r=>r.path==="/v1/responses" && r.auth));
  }
});

test("GitHub Copilot auth and plan errors point to the right account", async t => {
  for (const [status,hint] of [[401,/login subscription copilot --force/],[403,/plan.*\/model/]]) {
    const {kinds,calls} = await runSession(t,{copilot:true,autoModel:true,input:"hello\n/exit\n",reply:()=>({status})});
    assert.equal(calls.length, 1);
    assert.match(kinds.find(k=>k.type==="turnAborted")?.reason, hint);
  }
});

test("Copilot Claude uses Messages with OPPi permissions, native tool replay and plan credits", async t => {
  const {calls,routes,responses} = await runSession(t,{
    copilot:true, autoModel:true, textMode:true, files:{"note.txt":"receipt-verified"},
    catalog:[{id:"claude-sonnet-4.6",supported_endpoints:["/v1/messages"],model_picker_enabled:true}],
    input:"Read note.txt\n/exit\n",
    reply: calls => {
      const reading = calls.length===1;
      const content_block = reading ? {type:"tool_use",name:"oppi__read_file",id:"tool1",input:{}}
        : {type:"text",text:""};
      const delta = reading ? {type:"input_json_delta",partial_json:JSON.stringify({path:"note.txt"})}
        : {type:"text_delta",text:"Read complete."};
      return [
        {type:"message_start",message:{content:[],usage:{input_tokens:100}}},
        {type:"content_block_start",index:0,content_block},
        {type:"content_block_delta",index:0,delta},
        {type:"content_block_stop",index:0},
        {type:"message_delta",delta:{stop_reason:reading?"tool_use":"end_turn"},usage:{output_tokens:12}},
        {type:"message_stop",copilot_usage:{total_nano_aiu:1250000000}},
      ];
    },
  });
  assert.equal(calls.length,2);
  assert.deepEqual(routes.map(r=>r.source),["user","agent"]);
  assert.ok(routes.every(r=>r.auth && r.path==="/v1/messages" && r.integration==="oppi"));
  assert.ok(calls[0].tools.some(t=>t.name==="oppi__read_file"));
  const result = calls[1].messages.at(-1).content[0];
  assert.equal(result.type,"tool_result");
  assert.equal(result.tool_use_id,"tool1");
  assert.match(result.content,/receipt-verified/);
  assert.match(responses[0],/224 tokens · ↑200 ↓24 · 2\.50 AI credits/);
});

test("GitHub Copilot chat models still use chat completions", async t => {
  const {calls,routes,kinds} = await runSession(t, {
    copilot:true, autoModel:true, args:["--model","gemini-3.1-pro-preview"], input:"hello\n/exit\n"
  });
  assert.equal(routes[0].path,"/v1/chat/completions");
  assert.ok(routes[0].auth);
  assert.equal(calls[0].messages.at(-1).role,"user");
  assert.ok(kinds.some(k=>k.type==="turnCompleted"));
});

test("Fast rates follow the current model without changing speed or sending a prompt", async t => {
  const options = {...astraOptions, catalog: [...astraOptions.catalog,
    {slug:"gpt-6.1-sol", visibility:"list", additional_speed_tiers:["fast"]},
    {slug:"future", visibility:"list", service_tiers:[{id:"priority"}]}
  ]};
  const { calls, responses, root } = await runSession(t, {...options, input: [
    "/fast status", "/model gpt-6.1-sol", "/fast status", "/model future", "/fast status",
    "/model future-restricted", "/fast status", "/exit", ""
  ].join("\n")});
  const rows = responses.map(r => r.fast).filter(Boolean);
  assert.deepEqual(rows.map(r => r.enabled), [false,false,false,false]);
  assert.deepEqual(rows.map(r => r.supported), [true,true,true,false]);
  assert.deepEqual(rows.map(r => r.usage?.includedMultiplier), [2,2.5,undefined,undefined]);
  assert.deepEqual(rows.map(r => r.usage?.creditMultiplier), [2,2,undefined,undefined]);
  assert.equal(rows[0].model, "gpt-6.3-astra");
  assert.match(rows[0].usage.source, /^https:\/\/learn\.chatgpt\.com\/docs\/pricing/);
  assert.equal(JSON.parse(readFileSync(join(root,"agent/settings.json"),"utf8")).oppi.fastMode,undefined);
  assert.equal(calls.length, 0);
});

test("usage keeps credentials and arbitrary response text out of the transcript", async t => {
  const { calls, responses } = await runSession(t, {
    ...astraOptions,
    usage: () => ({ status: 403, message: "mock-access unused-test-refresh leak-marker" }),
    input: "/usage\n/exit\n",
    textMode: true
  });
  assert.match(responses.join(" "), /HTTP 403/);
  assert.doesNotMatch(responses.join(" "), /leak-marker/);
  assert.equal(calls.length, 0);
});

test("Fast status reuses the reported plan without fetching usage or assuming a balance", async t => {
  let reads = 0;
  const { calls, responses } = await runSession(t, {
    ...astraOptions,
    usage: () => { reads++; return {plan_type:"business"}; },
    input: "/fast status\n/usage\n/fast status\n/exit\n",
  });
  const [before, after] = responses.map(r => r.fast).filter(Boolean);
  assert.equal(reads, 1, "only /usage should request a plan");
  assert.equal(before.usage.includedMultiplier, 2);
  const business = Date.now() < Date.parse("2027-01-01T00:00:00Z");
  assert.equal(after.usage.includedMultiplier, business ? 1 : 2);
  assert.equal(after.usage.creditMultiplier, business ? 1 : 2);
  assert.equal(after.usage.note.includes("31 Dec 2026"), business);
  assert.equal(calls.length, 0);
});

test("Fast costs are relative to Standard, stay visible after switching and never follow a slug to an API provider", async t => {
  const {responses,calls} = await runSession(t,{...astraOptions,input:"/fast on\n/fast status\n/fast off\n/exit\n"});
  const rows = responses.map(r=>r.fast).filter(Boolean);
  assert.deepEqual(rows.map(r=>r.enabled),[true,true,false]);
  assert.deepEqual(rows.map(r=>r.usage?.includedMultiplier),[2,2,2]);
  assert.equal(calls.length,0);
  const api = await runSession(t,{args:["--model","gpt-6.3-astra"], input:"/fast status\n/exit\n"});
  const status = api.responses.find(r=>r.fast).fast;
  assert.equal(status.supported,false);
  assert.equal(status.usage,null);
  assert.equal(api.calls.length,0);
});


test("setup defaults honor the signed-in catalog, explicit models and stale selections", async t => {
  const options = {...astraOptions, input:"Run a check\n/exit\n",
    preferences:{defaultCodexModel:"future-restricted",reasoningEffort:"persistent",fastMode:true}};
  const restored = await runSession(t, options);
  assert.equal(restored.calls[0].model, "future-restricted");
  assert.equal(restored.calls[0].reasoning.effort, "low");
  assert.equal(restored.calls[0].service_tier, undefined);
  const preset = await runSession(t, {...options, args:["--model","gpt-6.3-astra","--no-fast","--effort","medium"]});
  assert.equal(preset.calls[0].model, "gpt-6.3-astra");
  assert.equal(preset.calls[0].reasoning.effort, "medium");
  assert.equal(preset.calls[0].service_tier, undefined);
  const stale = await runSession(t, {...options,preferences:{defaultCodexModel:"no-longer-listed"}});
  assert.equal(stale.calls[0].model,"gpt-6.3-astra");
});

test("Codex honors model effort limits, true Max and opt-in priority across restarts", async t => {
  const {calls, responses} = await runSession(t, {...astraOptions, input:[
    "/effort\n/fast status\nStart\n/effort max\n/fast on\nAnother\n/exit\n",
    "After restart\n/model future-restricted\n/effort persistent\n/fast on\nAfter switching\n/effort\n/exit\n"
  ]});
  assert.equal(calls.length, 4);
  assert.equal(calls[0].reasoning.effort, "high");
  assert.equal(calls[0].service_tier, undefined);
  for (const call of calls.slice(1, 3)) {
    assert.equal(call.reasoning.effort, "max");
    assert.equal(call.service_tier, "priority");
  }
  assert.equal(calls[3].model, "future-restricted");
  assert.equal(calls[3].service_tier, undefined);
  assert.equal(calls[3].reasoning.effort, "low");
  const levels = responses.filter(row => row.effort).map(row => row.effort);
  assert.deepEqual(levels[0].allowed, ["medium","high","max","persistent"]);
  assert.deepEqual(levels.at(-1).allowed, ["low","medium"]);
});

test("persistent Codex effort uses a timed turn that survives more than eight continuations", async t => {
  const {calls, kinds} = await runSession(t, {...astraOptions, args:["--effort", "persistent","--fast"],
    files: {"note.txt":"example"},
    input: "Read a note\n/fast off\n/effort auto\nCheck default\n/exit\n",
    reply: calls => calls.length <= 9 ? [{
      type:"response.output_item.done",item:{type:"function_call",id:"fc_"+calls.length,call_id:"call_"+calls.length,
        name:"oppi__read_file",arguments:JSON.stringify({path:"note.txt"})}
    }] : [{type:"response.output_text.delta",delta:"Done."}]
  });
  assert.equal(calls.length, 11);
  for (const call of calls.slice(0,10)) {
    assert.equal(call.reasoning.effort, "disabled");
    assert.equal(call.service_tier, "priority");
    assert.match(call.instructions, /Persistent mode/);
    assert.match(call.instructions, /deadline/i);
    assert.ok(call.input.some(message => message.role === "developer" && /current time/i.test(JSON.stringify(message))));
  }
  assert.equal(calls[9].instructions, calls[0].instructions);
  assert.equal(calls.at(-1).reasoning.effort, "high");
  assert.equal(calls.at(-1).service_tier, undefined);
  assert.doesNotMatch(calls.at(-1).instructions, /Persistent mode/);
  assert.equal(kinds.filter(kind => kind.type === "turnCompleted").length, 2);
});

test("a paused Persistent turn resumes with the same deadline and priority after a restart", async t => {
  const {calls, kinds, root} = await runSession(t, {...astraOptions, input:[
    "/permissions default\n/effort persistent\n/fast on\nWrite one note\n/exit\n",
    "/effort medium\n/fast off\n/approve\nOrdinary task\n/exit\n"
  ], reply: calls => calls.length === 1 ? [{
    type:"response.output_item.done", item:{type:"function_call",id:"fc_1",call_id:"call_1",
      name:"oppi__write_file",arguments:JSON.stringify({path:"verified.txt",content:"OK"})}
  }] : [{type:"response.output_text.delta",delta:"Done."}]});
  assert.equal(calls.length, 3);
  assert.match(calls[0].instructions, /Task deadline/);
  assert.equal(calls[1].instructions, calls[0].instructions);
  assert.equal(calls[1].reasoning.effort, "disabled");
  assert.equal(calls[1].service_tier, "priority");
  assert.ok(calls[1].input.some(m=>m.type==="function_call_output" && m.call_id==="call_1"));
  assert.equal(calls[1].input.filter(m=>m.role==="developer" && JSON.stringify(m).includes("Current time")).length, 1);
  assert.equal(readFileSync(join(root, "verified.txt"), "utf8"), "OK");
  assert.equal(calls[2].service_tier, undefined);
  assert.equal(calls[2].reasoning.effort, "medium");
  assert.doesNotMatch(calls[2].instructions, /Task deadline/);
  assert.equal(kinds.filter(kind => kind.type === "turnCompleted").length, 2);
});

test("Persistent counts model steps once across multi-tool approvals and restarts", async t => {
  const write = index => ({
    type: "response.output_item.done", item: {type:"function_call", id:"fc_" + index,
      call_id:"call_" + index, name:"oppi__write_file",
      arguments:JSON.stringify({path:"item-" + index + ".txt", content:"done"})},
  });
  const {root, calls} = await runSession(t, {...astraOptions, input:[
    "/permissions default\n/effort persistent\nWrite all three notes\n/exit\n",
    "/approve\n/approve\n/exit\n",
    "/approve\n/exit\n",
  ], reply: calls => calls.length === 1 ? [write(1), write(2)]
    : calls.length === 2 ? [write(3)] : [{type:"response.output_text.delta", delta:"Done."}]});
  const events = readFileSync(join(root, "store/projects/oppi-shell/runtimes/default/events/thread-1.jsonl"), "utf8")
    .trim().split(/\r?\n/).map(line => JSON.parse(line).kind);
  const snapshots = events.filter(kind => kind.type === "providerTranscriptSnapshot").map(kind => kind.snapshot);
  assert.equal(calls.length, 3);
  assert.deepEqual(snapshots.map(snapshot => snapshot.completedModelSteps), [1, 1, 2]);
  assert.equal(new Set(snapshots.map(snapshot => snapshot.modelProvider.persistentDeadlineMs)).size, 1);
  assert.equal(events.filter(kind => kind.type === "turnCompleted").length, 1);
  for (const id of [1,2,3]) assert.equal(readFileSync(join(root, "item-" + id + ".txt"), "utf8"), "done");
});

test("an explicit Fast flag reports unsupported models without spending a request", async t => {
  const {calls} = await runSession(t, {...astraOptions, args:["--model","future-restricted","--fast"],
    input:"Quick test\n/exit\n",expectedError:/Fast.*unavailable/i});
  assert.equal(calls.length, 0);
});

test("automatic effort uses each model's recommendation and overrides saved Persistent", async t => {
  const {calls} = await runSession(t, {...astraOptions,preferences:{reasoningEffort:"persistent"},
    args:["--effort","auto"],input:"Read\n/model future-restricted\nSecond\n/model gpt-6.3-astra\nThird\n/exit\n"});
  assert.deepEqual(calls.map(call=>call.reasoning.effort),["high","low","high"]);
  const changed = await runSession(t, {...astraOptions, preferences:{reasoningEffort:"persistent"},
    input:["/effort auto\n/exit\n","/model future-restricted\nSecond\n/model gpt-6.3-astra\nThird\n/exit\n"]});
  assert.deepEqual(changed.calls.map(call=>call.reasoning.effort),["low","high"]);
});

test("persistent effort is refused before a request on a model with limited effort levels", async t => {
  const {calls} = await runSession(t, {...astraOptions, expectedError:/Persistent.*unavailable/i,
    args:["--model","future-restricted","--effort","persistent"],input:"Quick test\n/exit\n"});
  assert.equal(calls.length, 0);
});

test("legacy speed tiers work, while unsupported providers never receive persistent or priority", async t => {
  const {calls} = await runSession(t, {...astraOptions, catalog:[
    {slug:"future", visibility:"list", additional_speed_tiers:["fast"], supported_reasoning_levels:["medium","high"], default_reasoning_level:"medium"}
  ], input:"/fast on\n/effort persistent\nGo\n/exit\n"});
  assert.equal(calls[0].service_tier, "priority");
  assert.equal(calls[0].reasoning.effort, "medium");
  const direct = await runSession(t, {input:"/effort persistent\n/fast on\nGo\n/exit\n"});
  assert.equal(direct.calls[0].service_tier, undefined);
  assert.equal(direct.calls[0].reasoning_effort, undefined);
});

test("selecting a model alone keeps the saved subscription provider", async t => {
  const { calls, kinds } = await runSession(t, {
    codex: true,
    reply: () => [{ type: "response.output_text.delta", delta: "Hello" }]
  });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].model, "local-test");
  assert.equal(kinds.at(-1).type, "turnCompleted");
});

test("the Codex subscription protocol preserves review instructions and tool outputs after approval", async t => {
  const { calls, kinds, root } = await runSession(t, {
    codex:true, args: ["--provider=openai-codex"], input:"/permissions default\n/review sample\n/approve\n/exit\n",
    reply: calls => calls.length === 1 ? [{
      type:"response.output_item.done", item:{type:"function_call",id:"fc_1",call_id:"call_1",
        name:"oppi__write_file",arguments:JSON.stringify({path:"test-note.txt",content:"sample"})}
    }] : [{type:"response.output_text.delta",delta:"Done."}]
  });
  assert.equal(calls.length, 2);
  assert.match(calls[0].instructions, /Review guidelines/);
  assert.equal(calls[1].instructions, calls[0].instructions);
  assert.equal(calls[1].input.at(-1).type, "function_call_output");
  assert.equal(calls[1].input.at(-1).call_id, "call_1");
  assert.equal(readFileSync(join(root, "test-note.txt"), "utf8"), "sample");
  assert.equal(kinds.filter(kind => kind.type === "turnCompleted").length, 1);
});
