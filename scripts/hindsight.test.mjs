// Real oppi-server, no model credentials or user stores. Set OPPI_HINDSIGHT_TEST_URL
// only for a throwaway local service. A fresh, random project owns every bank.
import {spawn} from "node:child_process";
import {createServer} from "node:http";
import {mkdtempSync, rmSync, mkdirSync, existsSync, readdirSync, readFileSync} from "node:fs";
import {once} from "node:events";
import {createInterface} from "node:readline";
import {tmpdir} from "node:os";
import {join, resolve} from "node:path";
import {test} from "node:test";
import assert from "node:assert/strict";

const live=process.env.OPPI_HINDSIGHT_TEST_URL;
const serverBin=process.env.OPPI_SERVER_BIN||resolve("target","debug",process.platform==="win32"?"oppi-server.exe":"oppi-server");
const key="fixture-do-not-display";
async function fixture(t,url,backend="auto"){
  const root=mkdtempSync(join(tmpdir(),"oppi-hindsight-"));
  const store=join(root,"store");
  const child=spawn(serverBin,["--stdio"],{windowsHide:true,cwd:root,env:{
    ...process.env,OPPI_HOME:root,OPPI_AGENT_DIR:root,OPPI_RUNTIME_STORE_DIR:store,OPPI_MEMORY_BACKEND:backend,
    OPPI_HINDSIGHT_URL:url,OPPI_HINDSIGHT_API_KEY:key,OPPI_HINDSIGHT_MODE:"chunks",OPPI_HOPPI_MODULE:"",
    OPPI_RUNTIME_WORKER_MODEL:"",OPENAI_API_KEY:"",OPPI_OPENAI_API_KEY:""
  }});
  let error="",seq=0;
  child.stderr.setEncoding("utf8").on("data",s=>error+=s);
  const closed=once(child,"close");
  t.after(async()=>{
    child.stdin.end();
    await closed;
    rmSync(root,{recursive:true,force:true});
    assert.ok(!error.includes(key),"Credential appeared in stderr");
  });
  const reader=createInterface({input:child.stdout})[Symbol.asyncIterator]();
  async function rpc(method,params={}){
    const id=++seq;
    child.stdin.write(JSON.stringify({jsonrpc:"2.0",id,method,params})+"\n");
    for(;;){
      const {value,done}=await reader.next();
      assert.equal(done,false,error);
      assert.ok(!value.includes(key),"Credential appeared in RPC output");
      const msg=JSON.parse(value);
      if(msg.id!==id)continue;
      if(msg.error)throw new Error(msg.error.message);
      return msg.result;
    }
  }
  async function project(name){
    const cwd=join(root,name);
    mkdirSync(cwd,{recursive:true});
    const {thread}=await rpc("thread/start",{project:{id:"same-alias",cwd}});
    return async (op,params={})=>{
      const raw=await rpc("memory/backend/"+op,{threadId:thread.id,...params});
      if(op==="map"||op==="document"||op==="extraction")return raw;
      assert.equal(raw.backend,"hindsight");
      return raw.normalized;
    };
  }
  return {root,store,rpc,project,run:await project("Alpha")};
}

async function fake(t,handler){
  const server=createServer(handler);
  server.listen(0,"127.0.0.1");
  await once(server,"listening");
  t.after(()=>server.close());
  return "http://127.0.0.1:"+server.address().port;
}

test("native extraction previews stay read-only and settings belong to a single Hindsight bank", async t => {
  const banks = new Map(), writes = [];
  let refuse = false;
  const url = await fake(t, async (req, res) => {
    const [, id, config] = /^\/v1\/default\/banks\/([^/]+)(\/config)?$/.exec(req.url);
    const send = (payload, code = 200) => res.writeHead(code, { "content-type": "application/json" }).end(JSON.stringify(payload));
    if (req.method === "GET" && config) {
      return banks.has(id) ? send({ config: banks.get(id), private: key }) : send({ detail: "Bank not found" }, 404);
    }
    let raw = "";
    for await (const chunk of req) raw += chunk;
    const body = JSON.parse(raw);
    writes.push({ id, method: req.method, body });
    if (!refuse) banks.set(id, { ...banks.get(id), ...(body.updates || body) });
    return send({ success: true });
  });
  const { run, project } = await fixture(t, url);
  const beta = await project("Beta");
  const set = mode => run("extraction", { mode, confirmed: true });
  assert.equal((await run("extraction")).mode, "chunks");
  assert.match((await run("extraction", { mode: "facts" })).message, /API charges/);
  await assert.rejects(set("unknown"));
  assert.equal(writes.length, 0);
  assert.equal((await set("facts")).mode, "facts");
  assert.equal(writes[0].method, "PUT");
  assert.equal(writes[0].body.retain_extraction_mode, "concise");
  assert.equal((await beta("extraction")).mode, "chunks");
  assert.equal((await run("extraction")).mode, "facts");
  assert.equal((await set("chunks")).mode, "chunks");
  assert.deepEqual(writes[1].body, { updates: { retain_extraction_mode: "chunks", enable_observations: false } });
  assert.equal(writes[1].method, "PATCH");
  refuse = true;
  await assert.rejects(set("facts"), /verify/);
  banks.get(writes[0].id).retain_default_strategy = "custom";
  await assert.rejects(set("chunks"), /strategy/);
  assert.equal(writes.length, 3);
});

test("Only explicit service checks request the version. An unsupported or untrusted response never breaks status",async t=>{
  const paths=[];
  let version="1.3.2";
  const url=await fake(t,(req,res)=>{
    paths.push(req.url.split("?")[0]);
    const data=payload=>res.writeHead(200,{"content-type":"application/json"}).end(JSON.stringify(payload));
    if(req.url.startsWith("/gateway/v1/default/banks/")&&req.url.includes("/documents?"))return data({total:0,items:[]});
    if(req.url==="/gateway/version"&&version)return data({api_version:version,features:{private:key}});
    res.writeHead(404).end();
  });
  const {run}=await fixture(t,url+"/gateway");
  assert.equal((await run("status")).backendVersion,undefined);
  assert.equal(paths.length,1);
  const check=()=>run("status",{includeVersion:true});
  assert.equal((await check()).backendVersion,"1.3.2");
  assert.equal(paths.at(-1),"/gateway/version");
  for(version of [null, key, "1.3.2\n", "a.b.c", "1.3.2.0", "99999999999999.0.0", {}, ["1.3.2"]]){
    const result=await check();
    assert.equal(result.backendVersion,undefined);
    assert.equal(result.memoryCount,0);
  }
});

test("one server keeps cached notes and scoped status separate even with the same project alias",async t=>{
  const {root,rpc}=await fixture(t,"http://127.0.0.1:1");
  async function thread(name){
    const cwd=join(root,name);
    mkdirSync(cwd,{recursive:true});
    return (await rpc("thread/start",{project:{id:"same-alias",cwd}})).thread.id;
  }
  const a=await thread("Alpha"),b=await thread("Beta"),c=await thread("Alpha");
  async function set(threadId,projectId,content){
    await rpc("memory/records/set",{threadId,source:"fixture",
      status:{enabled:true,initialized:true,backend:"hindsight",projectId,scope:"project",memoryCount:1},
      records:[{id:"note",content,tags:["receipt"],pinned:true}]});
  }
  await set(a,"alpha","Only for Alpha");
  assert.equal((await rpc("memory/list",{threadId:b})).totalCount,0);
  assert.equal((await rpc("memory/status",{threadId:b})).projectId,undefined);
  await set(b,"beta","Only for Beta");
  for(const threadId of [a,b,c,b]){
    const isB=threadId===b;
    assert.equal((await rpc("memory/status",{threadId})).projectId,isB?"beta":"alpha");
    const result=await rpc("memory/list",{threadId,query:"#receipt"});
    assert.equal(result.items.length,1);
    assert.equal(result.items[0].content,isB?"Only for Beta":"Only for Alpha");
  }
  await assert.rejects(rpc("memory/status",{threadId:"missing"}),/not found|unknown/i);
});

test("memory controls advertise the installed Hindsight adapter even before connecting",async t=>{
  let hits=0;
  const {root,rpc}=await fixture(t,await fake(t,(_req,res)=>{hits++;res.writeHead(500).end();}));
  const {thread}=await rpc("thread/start",{project:{id:"alias",cwd:root}});
  for(const action of ["settings","status","maintenance"]){
    const panel=await rpc("memory/control",{threadId:thread.id,action});
    assert.match(panel.summary,/Hindsight/);
    const commands=panel.controls.map(item=>item.command);
    assert.ok(commands.includes("/memory setup")&&commands.includes("/memory dashboard")&&commands.includes("/memory map"));
    assert.ok(!commands.some(line=>line.includes("maintenance")||line.includes("compact")));
    assert.equal(panel.diagnostics[0].metadata.adapterKind,"hindsight-rest-v1");
  }
  assert.equal(hits,0);
});

test("automatic recall preserves pins and reports a degraded semantic search", async t=>{
  const id="oppi-abcde12345abcde12345abcd", text="Use navy and cream.";
  const url=await fake(t,(req,res)=>{
    const data=payload=>res.writeHead(200,{"content-type":"application/json"}).end(JSON.stringify(payload));
    if(req.url.includes("/documents?"))return data({total:1,items:[]});
    if(req.url.includes("/memories/list?"))return data({items:[{document_id:id,text,tags:["oppi:active","oppi:record","oppi:pinned"]}]});
    if(req.url.includes("/memories/recall"))return res.writeHead(503).end("Retry later");
    res.writeHead(404).end();
  });
  const {run}=await fixture(t,url);
  const query={prompt:"Choose a colour",includeStartup:true,includeTask:true};
  const partial=await run("recall",{...query,automatic:true});
  assert.equal(partial.items[0].id,id);
  assert.match(partial.contextMarkdown,/navy and cream/);
  assert.match(partial.omittedReason,/pinned/i);
  await assert.rejects(run("recall",query),/503/);
});

test("oversized or empty edits are rejected before contacting Hindsight",async t=>{
  let reads=0;
  const url=await fake(t,(_,res)=>{reads++;res.writeHead(400).end();});
  const {run}=await fixture(t,url);
  const id="oppi-abcde12345abcde12345abcd";
  await assert.rejects(run("update",{id,patch:{content:"x".repeat(16001)}}),/16,?000/);
  await assert.rejects(run("update",{id,patch:{content:"   "}}),/empty/);
  await assert.rejects(run("remember",{content:"x".repeat(16001)}),/16,?000/);
  assert.equal(reads,0);
});


test("Hindsight fails closed on redirects and never exposes auth or an untrusted error body",async t=>{
  let hits=0;
  const url=await fake(t,(req,res)=>{
    hits++;
    assert.equal(req.headers.authorization,"Bearer "+key);
    if(hits===1)res.writeHead(307,{Location:"/untrusted"}).end();
    else res.writeHead(401).end("Request rejected for "+key);
  });
  const {run,root}=await fixture(t,url);
  await assert.rejects(run("status"),/redirect|307/i);
  assert.equal(hits,1);
  await assert.rejects(run("status"),/401|authentication/i);
  assert.equal(existsSync(join(root,"memory","embedded-memory.json")),false);
});

test("Hindsight requires HTTPS off loopback and rejects credentials embedded in URLs",async t=>{
  for(const url of ["http://untrusted.invalid","https://user:"+key+"@untrusted.invalid","https://example.invalid/?access="+key]){
    const {run}=await fixture(t,url,"hindsight");
    await assert.rejects(run("status"),/endpoint|https|url/i);
  }
});

test("Hindsight explicitly skips likely credentials and path traversal in record IDs",async t=>{
  let hits=0;
  const {run}=await fixture(t,await fake(t,(_req,res)=>{hits++;res.writeHead(500).end();}));
  await assert.rejects(run("remember",{content:"The production password=not-for-history",tags:[]}),/credential|sensitive|secret/i);
  await assert.rejects(run("remember",{content:"Test key="+"AIza"+"x".repeat(34),tags:[],automatic:true}),/credential/i);
  await assert.rejects(run("forget",{id:"../config"}),/id|record/i);
  await assert.rejects(run("update",{id:"oppi-../config",patch:{content:"x"}}),/id|record/i);
  await assert.rejects(run("document",{id:"../config"}),/id|record/i);
  assert.equal(hits,0);
});

test("opening a memory rejects an unrelated or mislabelled document",async t=>{
  const id="oppi-"+"0".repeat(24);
  for(const doc of [{id,tags:[]},{id:id.replaceAll("0","1"),tags:["oppi:record"]}]){
    const {run}=await fixture(t,await fake(t,(_req,res)=>{
      res.writeHead(200,{"content-type":"application/json"}).end(JSON.stringify({...doc,original_text:"unrelated"}));
    }));
    await assert.rejects(run("document",{id}),/outside|invalid/i);
  }
});

test("Hoppi serves a private read-only map without putting the session key in history", {timeout:14000},async t=>{
  const url=await fake(t,(req,res)=>{
    assert.match(req.url,/\/documents\?/);
    res.writeHead(200,{"content-type":"application/json"}).end(JSON.stringify({items:[],total:0}));
  });
  const {run,store}=await fixture(t,url);
  const dashboard=await run("dashboard");
  assert.equal(dashboard.available,true);
  const page=new URL(dashboard.url);
  assert.equal(page.hostname,"127.0.0.1");
  const token=page.hash.slice(1);
  assert.ok(token.length>=32);
  assert.equal((await run("dashboard")).url,page.href);
  const index=await fetch(page);
  assert.match(index.headers.get("content-security-policy"),/connect-src 'self'/);
  const html=await index.text();
  assert.match(html,/Hoppi/);
  assert.ok(!html.includes(key)&&!html.includes(token));
  const map=new URL("/snapshot",page);
  assert.equal((await fetch(map)).status,401);
  const auth={Authorization:"Bearer "+token};
  assert.equal((await fetch(map,{headers:{...auth,Origin:"https://other.invalid"}})).status,403);
  assert.equal((await fetch(map,{method:"POST",headers:auth})).status,404);
  assert.deepEqual((await (await fetch(map,{headers:auth})).json()).nodes,[]);
  for(const item of readdirSync(store,{recursive:true}).filter(x=>x.endsWith(".json")||x.endsWith(".jsonl"))){
    assert.ok(!readFileSync(join(store,item),"utf8").includes(token),"dashboard secret persisted");
  }
});

function useLocal(){
  const url=new URL(live);
  assert.ok(url.protocol==="http:" && ["localhost","127.0.0.1","[::1]"].includes(url.hostname));
  return url.origin;
}
test("Hindsight live storage, semantic recall, scoped pins, editing, superseding and deletion", {skip:!live,timeout:60000},async t=>{
  const {project,run}=await fixture(t,useLocal());
  const empty=await run("status");
  const checked=await run("status",{includeVersion:true});
  if(checked.backendVersion!==undefined)assert.match(checked.backendVersion,/^\d+\.\d+\.\d+$/);
  assert.equal(empty.memoryCount,0);
  assert.match(empty.projectId,/^oppi-[a-f0-9]+$/);
  const a=await run("remember",{content:"Use marigold on the receipt header.",tags:["design","checkout"],layer:"semantic"});
  const b=await run("remember",{content:"The counter surface is cherry wood.",tags:["checkout","store"]});
  const first=a.record.id,second=b.record.id;
  assert.notEqual(first,second);
  assert.equal((await run("remember",{content:a.record.content,tags:["design","checkout"]})).record.id,first);
  assert.equal((await run("status")).memoryCount,2);
  const miss=await run("recall",{prompt:"wireless access point",includeStartup:false,includeTask:true});
  assert.equal(miss.items?.length??0,0);
  const recalled=await run("recall",{prompt:"What colour is the invoice heading?",includeStartup:false,includeTask:true});
  assert.equal(recalled.items[0].id,first);
  assert.match(recalled.contextMarkdown,/marigold/);
  assert.ok((await run("map")).nodes.some(n=>n.recordId===first&&n.rank===1));
  const beta=await project("Beta");
  assert.notEqual((await beta("status")).projectId,empty.projectId);
  assert.equal((await beta("list")).items?.length??0,0);
  await assert.rejects(beta("pin",{id:first,pinned:true}),/found|missing/i);
  await assert.rejects(beta("document",{id:first}),/found|missing/i);
  await run("pin",{id:second,pinned:true});
  const pins=await run("list",{pinnedOnly:true});
  assert.deepEqual(pins.items.map(r=>r.id),[second]);
  const startup=await run("recall",{prompt:"",includeStartup:true,includeTask:false});
  assert.match(startup.contextMarkdown,/cherry/);
  const edit=await run("update",{id:second,patch:{content:"Use linseed on the birch counter.",tags:["checkout","wood"]}});
  assert.equal(edit.record.pinned,true);
  assert.equal(edit.record.id,second);
  assert.deepEqual(edit.record.tags.sort(),["checkout","wood"]);
  assert.doesNotMatch(JSON.stringify((await run("list")).items),/cherry/);
  const view=await run("map");
  assert.ok(view.nodes.some(node=>node.recordId===second&&node.pinned));
  assert.ok(view.edges.every(edge=>edge.source!==edge.target));
  await run("supersede",{id:second,supersededBy:first});
  assert.deepEqual((await run("list")).items.map(r=>r.id),[first]);
  assert.equal((await run("list",{includeSuperseded:true})).items.length,2);
  assert.doesNotMatch((await run("recall",{prompt:"birch",includeStartup:true,includeTask:true})).contextMarkdown||"",/birch/);
  await run("forget",{id:second});
  await run("forget",{id:first});
  assert.equal((await run("status")).memoryCount,0);
});

test("long project notes retain their full text when reopened and edited", {skip:!live,timeout:60000},async t=>{
  const {run}=await fixture(t,useLocal());
  const content=Array.from({length:140},(_,i)=>"Receipt item "+i+" keeps its tax code, original label and an independent quantity.").join("\n\n")+"\n\nLast paragraph stands alone.";
  const added=await run("remember",{content,tags:["receipt","example"]});
  const id=added.record.id;
  assert.equal(added.record.content.length,content.length);
  const source=await run("document",{id});
  assert.equal(source.id,id);
  assert.equal(source.content.length,content.length);
  assert.equal(source.content,content);
  const items=(await run("list")).items;
  assert.equal(items.length,1);
  assert.equal(items[0].content.length,content.length);
  assert.equal(items[0].content,content);
  const next=items[0].content.replace("Receipt item 0 ","First item ");
  const result=await run("update",{id,patch:{content:next}});
  assert.equal(result.record.content,next);
  const hits=await run("recall",{prompt:"What does the last paragraph stand for?",includeStartup:false,includeTask:true});
  assert.equal(hits.items[0].id,id);
  const view=await run("map"), passages=view.nodes.filter(n=>n.recordId===id);
  assert.ok(passages.length>1);
  assert.equal(passages.filter(n=>n.rank).length,1);
  assert.equal(passages.find(n=>n.rank===1).content,hits.items[0].content);
  assert.equal((await run("list")).items[0].content,next);
  const other=await run("remember",{content:"Always include the retailer code.",tags:["checkout","receipts"]});
  const third=await run("remember",{content:"Citrus on the invoice heading.",tags:["design"]});
  const all=(await run("list")).items;
  assert.equal(all.length,3);
  assert.equal(all.find(item=>item.id===id).content,next);
  assert.equal(all.find(item=>item.id===other.record.id).content,other.record.content);
  assert.deepEqual((await run("list",{query:"Last paragraph"})).items.map(item=>item.id),[id]);
  assert.deepEqual((await run("list",{query:"#receipt"})).items.map(item=>item.id),[id]);
  const page=new URL((await run("dashboard")).url);
  const headers={Authorization:"Bearer "+page.hash.slice(1)};
  const original=new URL("/source/"+id,page);
  assert.equal((await fetch(original)).status,401);
  assert.equal((await fetch(original,{headers})).status,404,"Limit browser access to the open snapshot");
  assert.equal((await fetch(new URL("/snapshot",page),{headers})).status,200);
  assert.equal((await fetch(original,{headers,method:"POST"})).status,404);
  assert.equal((await fetch(original,{headers:{...headers,Origin:"https://other.invalid"}})).status,403);
  const full=await fetch(original,{headers});
  assert.equal(full.status,200);
  assert.equal((await full.json()).content,next);
  const stale=new URL("/source/"+third.record.id,page);
  await run("forget",{id:other.record.id});
  await run("forget",{id:third.record.id});
  assert.equal((await fetch(stale,{headers})).status,404);
  await run("forget",{id});
});
