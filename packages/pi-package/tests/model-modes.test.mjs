import assert from "node:assert/strict";
import test from "node:test";
import { getSupportedThinkingLevels } from "@earendil-works/pi-ai";
import { loadExtension } from "./load-extension.mjs";
import * as pricing from "../extensions/lib/fast-usage.mjs";
import { turnUsage } from "../extensions/lib/turn-usage.mjs";

const astra = {provider:"openai-codex", api:"openai-codex-responses", id:"gpt-6.3-astra", reasoning:true};

function session(model = astra) {
  const modes = loadExtension("model-modes");
  const effort = loadExtension("effort", {
    "@earendil-works/pi-ai": {getSupportedThinkingLevels},
    "./model-modes":modes, "@earendil-works/pi-tui":{},
    "./lib/fast-usage.mjs":pricing,
    "./prompt-variant":{readPromptCatalogPath:()=>({text:"Persistent mode test"})}
  });
  const commands = {}, events = {}, status = new Map(), errors = [], notices = [], bus = new Map();
  let thinking = "medium";
  effort.default({
    events: {on:(key,handler)=>bus.set(key,handler)},
    on:(name,fn)=>{events[name]=fn;},
    registerCommand:(name,command)=>{commands[name]=command;},
    setThinkingLevel:level=>{assert.ok(["off","minimal","low","medium","high","xhigh","max"].includes(level)); thinking=level;},
    getThinkingLevel:()=>thinking,
  });
  const ctx = {model, hasUI:false, isIdle:()=>true, ui:{
    notify:(msg,level)=>{if(level!=="info")errors.push(msg);else notices.push(msg);},
    setStatus:(key,value)=>value ? status.set(key,value) : status.delete(key)
  }};
  return {commands,events,bus,ctx,status,errors,notices,think:level=>{thinking=level;}};
}

test("Fast rates separate included usage and credits, with an expiring Business offer", () => {
  const now = Date.parse("2026-12-13T12:00:00Z");
  const through = Date.parse("2026-12-31T23:59:59Z");
  const ended = Date.parse("2027-01-01T00:00:00Z");
  assert.match(pricing.fastUsage("gpt-6.1-sol","pro",now),/2\.5× plan allowance or 2× credits/);
  assert.match(pricing.fastUsage(astra.id,"business",through),/1×.*1×.*31 Dec 2026/);
  assert.match(pricing.fastUsage(astra.id,undefined,now),/normally.*2×.*Business.*1×/);
  assert.doesNotMatch(pricing.fastUsage(astra.id,"business",ended),/Business|1×/);
  assert.match(pricing.fastUsage(astra.id,"business",ended),/2×/);
  assert.doesNotMatch(pricing.fastUsage("unknown","plus",now),/×/);
});

test("Pi labels distinguish the provider, short model name and version", () => {
  const {modelDisplayName} = loadExtension("model-modes");
  assert.equal(modelDisplayName(astra), "OpenAI - Astra 6.3");
  assert.equal(modelDisplayName({...astra,id:"gpt-6.2-sol"}), "OpenAI - Sol 6.2");
  assert.equal(modelDisplayName({provider:"openrouter",id:"anthropic/claude-haiku-4.5"}), "OpenRouter - Haiku 4.5");
  assert.equal(modelDisplayName({provider:"my-service",id:"models/my-model"}), "my-service - my-model");
});

test("OpenCode follows Pi’s model levels without enabling Codex mode or mixing plan costs", async () => {
  const { modelDisplayName } = loadExtension("model-modes");
  const model = { provider:"opencode-go", id:"claude-haiku-5-5", reasoning:true, thinkingLevelMap:{ minimal:null, max:"max" } };
  assert.equal(modelDisplayName(model), "OpenCode Go - Haiku 5.5");
  const { commands, ctx, notices, errors, status } = session(model);
  await commands.effort.handler("max",ctx);
  assert.match(notices[0], /Max/);
  assert.equal(status.size, 0);
  await commands.effort.handler("minimal",ctx);
  assert.match(errors[0], /does not expose/);
  const receipt = (provider, account = false) => turnUsage([{provider, model:model.id, role:"assistant",
    usage:{input:123, output:45, cost:{total:0.012}}}],account);
  assert.match(receipt("opencode-go"), /168 tokens.*OpenCode Go plan$/);
  assert.match(receipt("zai"), /GLM Coding Plan$/);
  assert.match(receipt("qwen-token-plan-individual-cn"), /Qwen Token Plan$/);
  assert.match(receipt("xiaomi-token-plan-sgp"), /Xiaomi Token Plan$/);
  assert.match(receipt("opencode"), /est\. \$0\.0120$/);
  assert.match(receipt("anthropic", true), /Claude · extra usage.*est\. \$0\.0120$/);
  assert.doesNotMatch(receipt("anthropic"), /extra usage|subscription/);
});

test("Gemini follows Pi’s effort map and distinguishes the plan from API pricing", async () => {
  const { modelDisplayName } = loadExtension("model-modes");
  const model = { provider:"google-ai-ultra", id:"gemini-4-neon", reasoning:true, thinkingLevelMap:{off:null, minimal:null, high:"high", xhigh:"xhigh"} };
  assert.equal(modelDisplayName(model), "Google AI Ultra - Gemini Neon");
  const {commands,ctx,notices,errors} = session(model);
  await commands.effort.handler("xhigh", ctx);
  assert.match(notices[0], /XHigh/);
  await commands.effort.handler("minimal", ctx);
  assert.match(errors[0], /does not expose/);
  const receipt = provider => turnUsage([{provider, model:model.id, role:"assistant", usage:{ input:1000, output:1000 }}], false);
  assert.match(receipt("google-ai-ultra"), /2000 tokens.*Google AI Ultra plan/);
  assert.match(receipt("google"), /2000 tokens.*est\. \$0\.0180/);
});

test("Pi explains Fast on Astra and Sol before and after a speed change", async () => {
  for (const id of ["gpt-6.3-astra","gpt-6.2-sol"]) {
    const {commands,events,ctx,status,notices} = session({...astra,id});
    const request = () => events.before_provider_request({payload:{model:id}},ctx);
    await commands.fast.handler("status",ctx);
    assert.equal(status.has("oppi.speed"),false);
    assert.equal(request(),undefined);
    assert.match(notices[0],/2×.*(plan|included).*2×.*credits/i);
    assert.match(notices[0],/1%.*2%/);
    await commands.fast.handler("on",ctx);
    assert.equal(request().service_tier,"priority");
    assert.match(notices[1],/2×.*credits/);
    await commands.fast.handler("off",ctx);
    assert.equal(request(),undefined);
  }
  const {commands,ctx,notices} = session({...astra,provider:"openai"});
  await commands.fast.handler("status",ctx);
  assert.match(notices[0],/unavailable/);
  assert.doesNotMatch(notices[0],/2×/);
});

test("Pi reuses only the current model's plan for Fast and resets it on model change", async () => {
  const {commands,events,ctx,bus,notices} = session();
  const update = bus.get("oppi.usage.fast");
  update({modelId:"gpt-6.2-sol", planType:"business"});
  await commands.fast.handler("status",ctx);
  assert.ok(notices.at(-1).includes(pricing.fastUsage(astra.id)));
  update({modelId:astra.id, planType:"business"});
  await commands.fast.handler("status",ctx);
  assert.ok(notices.at(-1).includes(pricing.fastUsage(astra.id,"business")));
  events.model_select({},ctx);
  await commands.fast.handler("status",ctx);
  assert.ok(notices.at(-1).includes(pricing.fastUsage(astra.id)));
});

test("Pi can use Fast, Max and Persistent on Codex without passing new levels to stock Pi", async t => {
  const {commands,events,ctx,status,errors,think} = session();
  t.after(()=>events.agent_end({},ctx));
  const payload = {model:astra.id,input:[{role:"user",content:"work"}],instructions:"Original instructions",reasoning:{effort:"medium"}};
  const request = ()=>events.before_provider_request({payload},ctx);
  assert.equal(await request(),undefined);
  await commands.fast.handler("on",ctx);
  await commands.effort.handler("max",ctx);
  await events.agent_start({},ctx);
  const max = await request();
  assert.equal(max.service_tier,"priority");
  assert.equal(max.reasoning.effort,"max");
  await events.agent_end({},ctx);
  await commands.effort.handler("persistent",ctx);
  await events.agent_start({},ctx);
  const first = await request();
  assert.match(first.instructions,/Original instructions[\s\S]+Persistent mode test[\s\S]+deadline/);
  assert.equal(first.reasoning.effort,"disabled");
  assert.equal(first.input.length,2);
  assert.equal(first.service_tier,"priority");
  assert.equal((await request()).instructions,first.instructions);
  assert.equal(payload.input.length,1);
  assert.equal(payload.service_tier,undefined);
  assert.equal(status.get("oppi.effort"),"persistent");
  assert.equal(status.get("oppi.speed"),"Fast");
  assert.equal(await events.before_provider_request({payload:{...payload,model:"other"}},ctx),undefined);
  await events.agent_end({},ctx);
  await commands.fast.handler("off",ctx);
  think("low");
  await events.agent_start({},ctx);
  assert.equal(await request(),undefined);
  assert.equal(status.has("oppi.effort"),false);
  assert.deepEqual(errors,[]);
});

test("Pi blocks unsupported long turns and priority on unrelated models and clears them on model switch", async () => {
  const {commands,events,ctx,status,errors} = session();
  await commands.fast.handler("on",ctx);
  await commands.effort.handler("persistent",ctx);
  ctx.model = {...astra,provider:"custom"};
  await events.model_select({},ctx);
  assert.equal(status.size,0);
  await commands.fast.handler("on",ctx);
  await commands.effort.handler("persistent",ctx);
  assert.equal(errors.length,2);
  assert.equal(await events.before_provider_request({payload:{model:astra.id}},ctx),undefined);
});
