// Read only the MIT catalog data. Do not execute code from a checkout or resolve credentials.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// Human-reviewed destinations. A model feed cannot introduce another origin.
const hosts = {
  "otari": "api.otari.ai",
  "abliteration": "api.abliteration.ai",
  "aiand": "api.aiand.com",
  "aimlapi": "api.aimlapi.com",
  "alibaba-coding-plan": "coding-intl.dashscope.aliyuncs.com",
  "alibaba-token-plan": "token-plan.ap-southeast-1.maas.aliyuncs.com",
  "bedrock-mantle": "bedrock-mantle.{region}.api.aws",
  "chutes": "llm.chutes.ai",
  "cline-pass": "api.cline.bot",
  "commandcode": "api.commandcode.ai",
  "coralbricks": "inference.coralbricks.ai",
  "coralbricks-subscription": "inference.coralbricks.ai",
  "coreweave": "api.inference.wandb.ai",
  "deepinfra": "api.deepinfra.com",
  "firepass": "api.fireworks.ai",
  "fireworks-nexus": "api.fireworks.ai",
  "gitlab-duo": "cloud.gitlab.com",
  "gmi-cloud": "api.gmi-serving.com",
  "helmcode": "api.helmcode.com",
  "inception": "api.inceptionlabs.ai",
  "kilo": "api.kilo.ai",
  "kimi-code-global": "api.kimi.ai",
  "minimax-code": "api.minimax.io",
  "minimax-code-cn": "api.minimaxi.com",
  "modular": "api.modular.com",
  "nanogpt": "nano-gpt.com",
  "novita": "api.novita.ai",
  "ollama-cloud": "ollama.com",
  "qianfan": "qianfan.baidubce.com",
  "qwen-portal": "portal.qwen.ai",
  "refuseless": "api.refuseless.com",
  "sakana": "api.sakana.ai",
  "sambanova": "api.sambanova.ai",
  "sarvam": "api.sarvam.ai",
  "scaleway": "api.scaleway.ai",
  "snowflake": "snowflake-account.invalid",
  "stencil": "cloud.stencil.so",
  "stepfun": "api.stepfun.ai",
  "stepfun-cn": "api.stepfun.com",
  "stepfun-plan": "api.stepfun.ai",
  "stepfun-plan-cn": "api.stepfun.com",
  "subq": "api.subq.ai",
  "synthetic": "api.synthetic.new",
  "umans": "api.code.umans.ai",
  "venice": "api.venice.ai",
  "verda": "inference.verda.com",
  "wafer-serverless": "pass.wafer.ai",
  "yolo-auto": "yolo-auto.com",
  "zenmux": "zenmux.ai",
  "zhipu-coding-plan": "open.bigmodel.cn",
  "arkanecloud": "console.arkanecloud.com",
  "charm-hyper": "hyper.charm.land",
  "neuralwatt": "api.neuralwatt.com",
  "siliconflow": "api.siliconflow.com",
  "siliconflow-cn": "api.siliconflow.cn",
  "singularityapi-dev": "api.singularityapi.dev",
  "singularityapi-tech": "api.singularityapi.tech",
  "modal": "inference.us-west.modal.direct"
};
// Enable manual refresh only for reviewed list routes. Discovery providers already fetch on connect.
export const refreshable = new Set([
  "abliteration", "aiand", "aimlapi", "alibaba-coding-plan", "alibaba-token-plan", "anthropic",
  "azure", "baseten", "bedrock-mantle", "cerebras", "chutes", "cline-pass",
  "commandcode", "coralbricks", "coralbricks-subscription", "coreweave", "deepinfra", "deepseek",
  "fireworks", "gmi-cloud", "groq", "helmcode", "huggingface", "inception",
  "kilo", "kimi-code-global", "kimi-coding", "meta", "mistral", "modular",
  "moonshotai", "moonshotai-cn", "nanogpt", "novita", "nvidia", "ollama-cloud",
  "openai", "opencode", "opencode-go", "openrouter", "qianfan", "qwen-portal",
  "radius", "refuseless", "sakana", "sambanova", "sarvam", "scaleway",
  "stencil", "stepfun", "stepfun-cn", "stepfun-plan", "stepfun-plan-cn",
  "subq", "synthetic", "together", "venice",
  "vercel-ai-gateway", "verda", "wafer-serverless", "xai", "yolo-auto", "zai",
  "zai-coding-cn", "zenmux", "zhipu-coding-plan",
]);

const dynamic = {
  "fireworks-nexus": "https://api.fireworks.ai/inference/v1",
  "otari": "https://api.otari.ai/api/v1",
  "arkanecloud": "https://console.arkanecloud.com/api/v2",
  "charm-hyper": "https://hyper.charm.land/v1",
  "neuralwatt": "https://api.neuralwatt.com/v1",
  "siliconflow": "https://api.siliconflow.com/v1",
  "siliconflow-cn": "https://api.siliconflow.cn/v1",
  "singularityapi-dev": "https://api.singularityapi.dev/v1",
  "singularityapi-tech": "https://api.singularityapi.tech/v1",
  "modal": "https://inference.us-west.modal.direct/v1"
};

// OMP has engine compatibility rules, but no credentials or model seeds for these frontends.
// Only contact a loopback server after the user selects it. Each port can be changed via *_BASE_URL.
export const engines = {
  "dynamo": ["NVIDIA Dynamo",8000], "koboldcpp": ["KoboldCpp",5001], "lmdeploy": ["LMDeploy",23333],
  "localai": ["LocalAI",8080], "mistral.rs": ["mistral.rs",1234], "mlx-lm": ["MLX LM",8080],
  "sglang": ["SGLang",30000], "tabbyapi": ["TabbyAPI",5000], "tensorrt-llm": ["TensorRT-LLM",8000],
  "xinference": ["Xinference",9997],
};
const loopbacks = {
  "ollama": 11434, "lm-studio": 1234, "llama.cpp": 8080, "vllm": 8000, "litellm": 4000, "bifrost": 8080,
  ...Object.fromEntries(Object.entries(engines).map(([id,[,port]])=>[id,port])),
};

// Public API models, separate from Perplexity's consumer service.
// https://docs.perplexity.ai/docs/agent-api/models
const agentModels = [
  "openai/gpt-6-luna",
  "anthropic/claude-fable-5-2",
  "anthropic/claude-opus-5-6",
  "anthropic/claude-opus-5-5",
  "anthropic/claude-opus-5",
  "anthropic/claude-sonnet-5-6",
  "anthropic/claude-sonnet-5-5",
  "anthropic/claude-sonnet-5",
  "anthropic/claude-haiku-5-5",
  "anthropic/claude-opus-4-8",
  "anthropic/claude-opus-4-7",
  "anthropic/claude-opus-4-6",
  "anthropic/claude-sonnet-4-6",
  "anthropic/claude-haiku-4-5",
  "openai/gpt-6.3-astra",
  "openai/gpt-6.2-sol",
  "openai/gpt-6.2-astra",
  "openai/gpt-6.1-sol",
  "openai/gpt-6.1-terra",
  "openai/gpt-6-astra",
  "openai/gpt-6-sol",
  "openai/gpt-5.6-sol",
  "openai/gpt-5.6-terra",
  "openai/gpt-5.6-luna",
  "openai/gpt-5.5",
  "openai/gpt-5.4",
  "openai/gpt-5.4-mini",
  "openai/gpt-5.4-nano",
  "openai/gpt-5.3-codex",
  "openai/gpt-5.2",
  "openai/gpt-5.1",
  "google/gemini-4-argon",
  "google/gemini-4-carbon",
  "google/gemini-helium",
  "google/gemini-4-hydrogen",
  "google/gemini-4-neon",
  "google/gemini-3.8-flash",
  "google/gemini-3.7-flash",
  "google/gemini-3.6-flash",
  "google/gemini-3.5-flash",
  "google/gemini-3.5-flash-lite",
  "google/gemini-3.1-pro-preview",
  "google/gemini-3.1-flash-lite",
  "google/gemini-3-flash-preview",
  "xai/grok-4.7",
  "xai/grok-4.6",
  "xai/grok-4.5",
];

// See Oh My Pi packages/catalog/src/model-catalog-format.ts (MIT).
export function ompCatalog(checkout,aliases,pi) {
  const root = join(checkout,"packages/catalog/src");
  const read = path => readFileSync(join(root,path),"utf8");
  const a = JSON.parse(read("models.json"));
  assert.equal(a.version,1);
  function expand(value) {
    if (!Array.isArray(value)) return value;
    if (value[0] === -1) return undefined;
    const [type, pairs, shape, bits] = a.nodes[value[0]];
    if (type === 1) return pairs.map(expand);
    assert.equal(type,0);
    const object = Object.create(null);
    for(let i=0;i<pairs.length;i+=2) object[a.keys[pairs[i]]] = expand(pairs[i+1]);
    a.booleanShapes[shape].forEach((key,i) => {object[a.keys[key]] = Boolean(bits[i>>>5] & (1 << (i%32)));});
    return object;
  }
  function spec(m,api,endpoint) {
    const levels = (m.thinking?.efforts ?? []).filter(l=>["off","minimal","low","medium","high","xhigh","max"].includes(l));
    const map = Object.fromEntries(levels.filter(l=>typeof m.thinking?.effortMap?.[l]==="string" && m.thinking.effortMap[l]!==l).map(l=>[l,m.thinking.effortMap[l]]));
    const t=m.cost;
    const rate = (t?.input || t?.output) ? [t.input,t.cacheRead,t.cacheWrite,t.output] : [];
    const style = api==="messages" ? (["adaptive","anthropic-adaptive"].includes(m.thinking?.mode) ? "adaptive":"budget") : m.compatConfig?.thinkingFormat;
    const replay = m.compatConfig?.reasoningContentField==="reasoning_content";
    return {api,base:endpoint,context:m.contextWindow || 0,max:m.maxTokens || 0,
      levels:levels.length ? levels : ["off"],...(Object.keys(map).length && {map}),
      ...(style && {style}),...(replay && {replay:true}),...(rate.length && {rate})};
  }
  // Preserve Pi defaults when Oh My Pi exposes additional account routes.
  const additions = {"google-vertex":{},anthropic:{},xai:{}};
  for (const [id,base,rows] of a.providers) {
    if (!Object.hasOwn(additions,id) && id!=="xai-oauth") continue;
    for (const [key,data] of rows) {
      const m = {...expand(base),...expand(data)};
      if (id==="xai-oauth" || id==="xai") {
        if(id==="xai-oauth" && !pi.xai.models[key] && m.api==="openai-responses") {
          assert.equal(m.baseUrl,"https://api.x.ai/v1");
          assert.match(key,/^grok-[a-z0-9.-]+$/);
          const model=spec(m,"responses",m.baseUrl);
          if(m.compatConfig?.omitReasoningEffort) model.levels=["off"];
          additions.xai[key]={...model,requiresAccount:true};
        }
        continue;
      }
      if (id==="anthropic") {
        if (/^claude-mythos-5(?:-[12])?$/.test(key) && !pi.anthropic.models[key]) {
          assert.equal(m.api,"anthropic-messages");
          additions.anthropic[key]=spec(m,"messages","https://api.anthropic.com");
        }
        continue;
      }
      const api = {"anthropic-messages":"messages","openai-completions":"chat"}[m.api];
      if (!api) continue;
      const model = key.replace(/@default$/,"");
      assert.match(model,/^[a-z0-9][a-z0-9._-]*(?:@[0-9]{8}|\/[a-z0-9][a-z0-9._-]*)?$/i);
      assert.equal(m.baseUrl.split("/locations/{location}/").at(-1),api==="messages" ?
        "publishers/anthropic/models/"+key+":streamRawPredict" :
        key.includes("/") ? "endpoints/openapi" : "publishers/mistralai/models/"+key+":streamRawPredict");
      const partner=spec(m,api,"https://aiplatform.googleapis.com");
      // The Vertex Messages endpoint supports adaptive thinking without output_config.effort.
      if (partner.style==="adaptive") partner.levels=["medium"];
      additions[id][model]={...partner,requiresAccount:true};
    }
  }
  const lines = [];
  for(const id of [...Object.keys(hosts), ...Object.keys(loopbacks), "perplexity"].sort()) {
    const rule = id==="perplexity" ? "" : read("compat/rules/providers/"+id+".kdl");
    const engine = engines[id];
    if (engine) assert.match(rule,/endpoint-type "engine"/);
    const auth = engine ? "" : read("compat/rules/auth/"+id+".kdl");
    const name = engine?.[0] ?? (id==="perplexity" ? "Perplexity Agent API" : auth.match(/^\s*name "([^"]+)"/m)?.[1]?.replace(" (Local OpenAI-compatible)","") ?? id);
    const env = engine ? id.toUpperCase().replaceAll(/[-.]/g,"_")+"_API_KEY"
      : id==="qwen-portal" ? "QWEN_PORTAL_API_KEY" : (rule+"\n"+auth).match(/^\s*env "([A-Z0-9_]+)"/m)?.[1];
    const preferred = id==="perplexity" ? agentModels[0] : engine || id==="llama.cpp" ? "local" : rule.match(/^\s*default-model "([^"]+)"/m)?.[1];
    assert.ok(env && preferred,id);
    const [,base,rows] = a.providers.find(([key]) => key===id) ?? [];
    const models = new Map();
    const discovery = Boolean(loopbacks[id] || dynamic[id]);
    if (id==="perplexity") {
      for (const model of agentModels) models.set(model,{api:"responses",base:"https://api.perplexity.ai/v1",context:0,max:0,levels:["off"]});
    } else if (discovery) {
      // Only a seed for live-discovery providers. No fabricated context limit or price.
      models.set(preferred,{api:"chat",base:dynamic[id] ?? "http://127.0.0.1:"+loopbacks[id]+"/v1",context:0,max:0,levels:["off"]});
    }
    // Nexus Auto has a known effort ladder. A newly advertised open model need not support it.
    const advertised = id==="fireworks-nexus" ? models.get(preferred) : undefined;
    for(const [key,data] of (loopbacks[id] || id==="perplexity") ? [] : rows ?? []) {
      const m = {...expand(base),...expand(data)};
      const api = {"openai-completions":"chat","openai-responses":"responses","anthropic-messages":"messages","ollama-chat":"chat"}[m.api];
      if (!api || /(?:-|:)batch$/.test(key) || !/^[^\s\x00-\x1f]+$/.test(key)) continue;
      const endpoint = m.baseUrl.replace(/\/+$/,"") + (m.api==="ollama-chat"?"/v1":"");
      const url = new URL(endpoint.replace("{region}","us-east-1"));
      assert.equal(url.origin,"https://"+hosts[id].replace("{region}","us-east-1"),id);
      assert.ok(!url.username && !url.password && !url.search && !url.hash);
      // Step Plan and metered requests share a host. Never let a model update change billing.
      if (id.startsWith("stepfun")) {
        assert.equal(url.pathname, id.startsWith("stepfun-plan") ? "/step_plan/v1" : "/v1", id);
      }
      // The free Cline overlays can require official product identity. Use the public pass namespace only.
      if (id==="cline-pass" && key.includes("/")) continue;
      // The published Kilo Gateway accepts both issued tokens and personal keys.
      models.set(key,spec(m,api,id==="kilo" ? "https://ai-gateway.kilo.ai/api/v1" : endpoint));
    }
    if (id==="firepass") {
      // https://docs.fireworks.ai/firepass
      assert.match(rule,/wire-model-id-mode "firepass"/);
      models.set("kimi-fast-latest",{api:"chat",base:"https://api.fireworks.ai/inference/v1",context:1040000,max:131072,levels:["off"]});
    }
    if (id==="cline-pass") {
      // Additional current public API slugs from https://docs.cline.bot/getting-started/clinepass
      assert.match(rule,/wire-model-id-mode "cline-pass"/);
      for(const key of ["deepseek-v4.1-flash","muse-spark-1.3-contributor","minimax-m3","mimo-v2.6-pro","mimo-v2.6-flash","qwen3.7-max","qwen3.7-plus"]) {
        if(!models.has(key)) models.set(key,{api:"chat",base:"https://api.cline.bot/api/v1",context:0,max:0,levels:["off"]});
      }
    }
    assert.ok(models.size,id);
    if (id==="bedrock-mantle") {
      // AWS publishes the Mantle IDs independently of the Bedrock Runtime inference profiles.
      // https://docs.aws.amazon.com/bedrock/latest/userguide/models-endpoint-availability.html
      const rules=read("compat/rules/runtime/behavior.kdl");
      assert.match(rules,/api-routes provider="bedrock-mantle"[^{]*\{\s+route "anthropic-messages" prefix="anthropic\."/);
      const claude={...pi.anthropic.models,...additions.anthropic};
      for (const suffix of ["haiku-4-5","haiku-5-5","sonnet-5","sonnet-5-5","opus-4-7","opus-4-8","opus-5","opus-5-5","mythos-5","fable-5","fable-5-1"]) {
        const name="claude-"+suffix;
        const {rate,...model}=claude[name];
        const awsId="anthropic."+name;
        const pricing=pi["amazon-bedrock"].models[awsId]?.rate;
        models.set(awsId,{...model,base:"https://bedrock-mantle.{region}.api.aws/anthropic",...(pricing && {rate:pricing})});
      }
    }
    const initial=id==="firepass"?"kimi-fast-latest":models.has(preferred)?preferred:models.keys().next().value;
    const header=JSON.stringify({name:id==="fireworks-nexus"?"Fireworks Nexus Auto":name,env,initial,aliases:aliases[id],...(discovery && {discovery:true}),advertised,refresh:refreshable.has(id)||undefined,...(loopbacks[id] && {loopback:true})}).slice(0,-1);
    const modelRows=[...models].map(([key,data])=>"    "+JSON.stringify(key)+":"+JSON.stringify(data));
    lines.push('  "' + id + '": '+header+',"models":{\n'+modelRows.join(",\n")+'\n  }}');
  }
  // https://platform.claude.com/docs/en/build-with-claude/claude-in-microsoft-foundry
  assert.match(read("compat/rules/auth/anthropic.kdl"),/anthropic-foundry/);
  const foundry = {};
  for (const [id,model] of Object.entries({...pi.anthropic.models,...additions.anthropic})) {
    if (!/^claude-(?:(?:fable|mythos)-5(?:-[12])?|opus-(?:4-[5-8]|5(?:-[56])?)|sonnet-(?:4-6|5(?:-[56])?)|haiku-[45]-5)$/.test(id)) continue;
    // Azure prices depend on the deployment and region.
    const {rate,...rest}=model;
    foundry[id]={...rest,base:"https://services.ai.azure.com/anthropic",...(id.startsWith("claude-mythos-") && {requiresAccount:true})};
  }
  const render = models => Object.entries(models).map(([id,m])=>"    "+JSON.stringify(id)+":"+JSON.stringify(m)).join(",\n");
  lines.push('  "anthropic-foundry": {"name":"Claude in Microsoft Foundry","env":"ANTHROPIC_FOUNDRY_API_KEY","initial":"claude-haiku-5-5","models":{\n'+render(foundry)+'\n  }}');
  // Anthropic-managed Claude workspaces have their own catalogs and billing.
  const workspace = (id,name,env,models) => {
    assert.equal(models["claude-haiku-5-5"].api,"messages");
    lines.push('  "' + id + '": '+JSON.stringify({name,env,refresh:true,initial:"claude-haiku-5-5"}).slice(0,-1)+',"models":{\n'+render(models)+'\n  }}');
  };
  // https://platform.claude.com/docs/en/build-with-claude/claude-platform-on-aws
  const aws = Object.fromEntries(Object.entries(foundry)
    .filter(([id])=>!id.startsWith("claude-mythos-"))
    .map(([id,m])=>[id,{...m,base:"https://aws-external-anthropic.{region}.api.aws"}]));
  assert.equal(Object.keys(aws).length,16);
  workspace("anthropic-aws","Claude Platform on AWS","ANTHROPIC_AWS_API_KEY",aws);
  // https://platform.claude.com/docs/en/build-with-claude/claude-models-on-google-cloud/anthropic-managed
  const dated = {"claude-opus-4-5":"claude-opus-4-5-20251101","claude-haiku-4-5":"claude-haiku-4-5-20251001"};
  const google = Object.fromEntries(Object.entries(foundry)
    .map(([id,m])=>[dated[id] ?? id,{...m,base:"https://claude.googleapis.com",requiresAccount:true}]));
  assert.equal(Object.keys(google).length,19);
  workspace("anthropic-google","Claude on Google Cloud","ANTHROPIC_GOOGLE_CLOUD_ACCESS_TOKEN",google);
  return {
    providers: "{\n" + lines.join(",\n") + "\n}\n",
    models: "{\n"+Object.entries(additions).map(([id,models])=>'  "' + id + '": {\n'+render(models)+'\n  }').join(",\n")+"\n}\n",
  };
}
