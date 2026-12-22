"use strict";
// This view is local and read-only. Never interpret note content as markup.
const byId=id=>document.getElementById(id);
const svgNS="http://www.w3.org/2000/svg";
const search=byId("query"), stage=byId("stage"), scene=byId("scene"), detail=byId("detail");
const key=location.hash.slice(1);
const state={data:null,selected:null,filter:"all",focus:false,hidden:new Set(["temporal"]),scale:1,x:0,y:0};
const edgeColors={entity:"amber",semantic:"cyan",temporal:"lilac",causal:"pink",related:"blue"};
const kinds={semantic:["Knowledge","cyan"],episodic:["Experience","lilac"],trace:["Trace","blue"],
  buffer:["Recent","green"],world:["Fact","cyan"],observation:["Observation","pink"],experience:["Experience","lilac"]};
const kind=n=>kinds[n.layer]||kinds[n.type]||kinds.world;
const color=t=>"var(--"+t+")";
const tone=n=>color(n.pinned?"amber":kind(n)[1]);
const label=s=>s?s[0].toUpperCase()+s.slice(1):"Related";
const clip=(s,n)=>s.length>n?s.slice(0,n-1).trimEnd()+"…":s;
const brief=(note,n=72)=>clip(note.content.replace(/\s+/g," ").trim(),n);
const el=(tag,cls="",text="")=>{
  const out=document.createElement(tag);out.className=cls;out.textContent=text;return out;
};
function svg(tag,attrs={},text){
  const node=document.createElementNS(svgNS,tag);
  for(const [k,v] of Object.entries(attrs))node.setAttribute(k,v);
  if(text!==undefined)node.textContent=text;
  return node;
}
function icon(name){
  const root=svg("svg",{class:"icon","aria-hidden":true});
  root.append(svg("use",{href:"#"+name}));
  return root;
}
function action(text,run,cls="",pic=""){
  const button=el("button",cls,text);button.onclick=run;
  if(pic)button.prepend(icon(pic));
  return button;
}
const shortDate=new Intl.DateTimeFormat(undefined,{month:"short",day:"numeric"});
const fullDate=new Intl.DateTimeFormat(undefined,{dateStyle:"medium",timeStyle:"short"});
function date(note,short=false){
  const d=new Date(note.updatedAt||note.date||note.createdAt);
  if(!Number.isFinite(d.getTime()))return "";
  return (short?shortDate:fullDate).format(d);
}
let toastTimer;
function notify(s){
  if(byId("sourceReader").open){byId("readerStatus").textContent=s;return;}
  clearTimeout(toastTimer);
  byId("toast").textContent=s;
  toastTimer=setTimeout(()=>byId("toast").textContent="",2700);
}
async function copy(text,node){
  try{await navigator.clipboard.writeText(text);notify("Copied");}
  catch{
    const area=el("textarea");area.value=text;area.readOnly=true;
    area.setAttribute("aria-label","Text to copy");
    node.after(area);area.select();
    area.addEventListener("blur",()=>area.remove());
    notify("Press Ctrl+C or ⌘C to copy");
  }
}
function empty(title,body,button,run){
  const area=byId("empty");area.hidden=false;
  area.querySelector("h2").textContent=title;
  area.querySelector("p").textContent=body;
  byId("emptyAction").textContent=button;
  byId("emptyAction").onclick=run;
}
function reset(){
  state.filter="all";state.focus=false;state.hidden=new Set(["temporal"]);search.value="";
  fit();render();
}
function indexed(){
  const terms=search.value.toLowerCase().trim().split(/\s+/);
  return state.data.nodes.filter(n=>{
    if(state.filter==="pinned"&&!n.pinned||state.filter==="recalled"&&!n.rank)return false;
    const field=[n.content,n.source,n.recordId,n.layer,n.type,n.entities,...n.tags].join(" ").toLowerCase();
    return terms.every(t=>t.startsWith("#")&&t.length>1 ? n.tags.some(tag=>tag.toLowerCase()===t.slice(1)) : field.includes(t));
  }).sort((a,b)=>state.filter==="recalled"?a.rank-b.rank:
    (a.rank||999)-(b.rank||999)||Number(b.pinned)-Number(a.pinned)||String(b.date).localeCompare(String(a.date)));
}
const expandMap=byId("expandMap"),quickNote=byId("quickNote");
let expanded=false;
function expand(wide){
  if(wide===expanded||wide&&expandMap.disabled)return;
  expanded=wide;
  document.body.classList.toggle("expanded",wide);
  const title=wide?"Restore panels":"Expand map";
  expandMap.title=title+(wide?" (Esc)":" (M)");
  expandMap.setAttribute("aria-label",title);
  expandMap.setAttribute("aria-expanded",String(wide));
  expandMap.querySelector("use").setAttribute("href",wide?"#shrink":"#grow");
  // Keep the camera orientation and selection, including across a rotation
  // of the device. Never leave focus inside a collapsed panel.
  expandMap.focus({preventScroll:true});
  if(!wide&&!matchMedia("(max-width:690px)").matches){
    byId("list").querySelector("[aria-current]")?.scrollIntoView({block:"nearest"});
  }
}
expandMap.onclick=()=>expand(!expanded);
function updatePreview(note){
  if(!note)expand(false);
  expandMap.disabled=!note;
  quickNote.onclick=note?()=>openSource(note):null;
  if(!note){
    byId("quickKind").textContent=byId("quickText").textContent="";
    return;
  }
  quickNote.style.setProperty("--tone",tone(note));
  byId("quickKind").textContent=(note.pinned?"Pinned":kind(note)[0])+(note.rank?" · №"+note.rank:"");
  byId("quickText").textContent=brief(note,280);
}

function selected(id,scroll=true){
  if(id===state.selected){
    if(scroll&&!expanded&&matchMedia("(max-width:690px)").matches)detail.scrollIntoView({block:"start"});
    return;
  }
  camera.stop();
  const point=layout?.projected.get(id);
  state.selected=id;
  if(state.focus)fit();
  else if(point){
    const dx=point.x*state.scale+state.x,dy=point.y*state.scale+state.y;
    if(Math.abs(dx)>stage.clientWidth/2-28)state.x-=dx;
    if(Math.abs(dy)>stage.clientHeight/2-28)state.y-=dy;
  }
  render(true,!state.focus);
  if(scroll&&!expanded&&matchMedia("(max-width:690px)").matches)byId("detail").scrollIntoView({block:"start"});
}
function renderList(notes,scroll,preserve){
  const list=byId("list");
  const previous=list.scrollTop;
  const active=list.contains(document.activeElement);
  if(preserve){
    list.querySelector("[aria-current]")?.removeAttribute("aria-current");
    const i=notes.findIndex(n=>n.id===state.selected);
    list.children[i]?.setAttribute("aria-current","true");
  }else{
  const items=notes.map(n=>{
    const button=action("",()=>selected(n.id));
    if(n.id===state.selected)button.setAttribute("aria-current","true");
    button.style.setProperty("--tone",tone(n));
    const meta=el("div","meta");
    if(n.pinned)meta.append(icon("pin"));
    meta.append(el("span","kind",n.pinned?"Pinned":kind(n)[0]));
    if(n.rank)meta.append(el("span","rank","№"+n.rank));
    meta.append(el("time","",date(n,true)));
    button.append(meta,el("span","summary",brief(n,126)));
    button.title=brief(n,250);
    return button;
  });
  const max=state.data.status.memoryCount;
  byId("count").textContent=notes.length===max?String(max):notes.length+" shown";
  list.replaceChildren(...items);
  if(!notes.length)list.append(el("p","quiet",max?"No notes match this view.":"No project notes yet."));
  list.scrollTop=previous;
  }
  const current=list.querySelector("[aria-current]");
  if(current&&active)current.focus({preventScroll:true});
  if(current&&scroll&&!matchMedia("(max-width:690px)").matches)current.scrollIntoView({block:"nearest"});
}
function connections(note,edges){
  const found=new Map();
  for(const link of edges){
    const target=link.source===note.id?link.target:link.target===note.id?link.source:null;
    if(!target)continue;
    if(!found.has(target))found.set(target,{id:target,links:[],strength:0});
    const item=found.get(target);
    item.links.push(link);
    const strength=Number(link.weight)||0;
    item.strength=Math.max(item.strength,strength*(link.type==="temporal"?.16:1));
  }
  return [...found.values()].sort((a,b)=>b.strength-a.strength);
}
// Fetch the original only on request. The map can contain several indexed
// passages for a single note, each with a separate retrieval rank.
const reader=byId("sourceReader"),sourceText=byId("sourceText"),sourceInfo=byId("sourceInfo");
const jumpSource=byId("jumpSource"),copySource=byId("copySource");
let opened=0;
byId("closeSource").onclick=()=>reader.close();
reader.addEventListener("close",()=>{
  ++opened;
  sourceText.replaceChildren();
  copySource.onclick=jumpSource.onclick=null;
  reader.querySelectorAll("textarea").forEach(node=>node.remove());
});
async function openSource(note){
  camera.stop();
  const run=++opened;
  sourceInfo.textContent="Reading from Hindsight…";
  sourceText.replaceChildren();
  byId("readerStatus").textContent="";
  copySource.hidden=jumpSource.hidden=true;
  reader.showModal();
  try{
    const response=await fetch("/source/"+encodeURIComponent(note.recordId),{
      headers:{Authorization:"Bearer "+key},cache:"no-store",redirect:"error",signal:AbortSignal.timeout(12000),
    });
    if(!response.ok)throw new Error(response.status===404?"The note changed or was removed. Refresh the map.":"Check the current project in OPPi and refresh the map.");
    const saved=await response.json();
    if(run!==opened||!reader.open)return;
    if(saved.id!==note.recordId||typeof saved.content!=="string")throw new Error("Check this note in OPPi with /memory list.");
    const text=saved.content,passage=note.content.trim();
    const start=passage&&text!==passage?text.indexOf(passage):-1;
    const hint=start>=0?"Selected passage highlighted":text===passage?"Complete note":"Current source · passage may be an extracted fact";
    sourceInfo.textContent=[date(saved),hint].filter(Boolean).join(" · ");
    if(start>=0){
      const mark=el("mark","",passage);
      sourceText.append(document.createTextNode(text.slice(0,start)),mark,document.createTextNode(text.slice(start+passage.length)));
      jumpSource.hidden=false;
      jumpSource.onclick=()=>{sourceText.scrollTop=mark.getBoundingClientRect().top-sourceText.getBoundingClientRect().top+sourceText.scrollTop-34;};
      jumpSource.onclick();
    }else{
      sourceText.textContent=text;
      sourceText.scrollTop=0;
    }
    copySource.hidden=false;
    copySource.onclick=()=>copy(text,copySource);
  }catch(error){
    if(run!==opened||!reader.open)return;
    sourceInfo.textContent="Source unavailable";
    sourceText.textContent=error instanceof TypeError||error.name==="TimeoutError"?"Reconnect to OPPi and refresh the map.":error.message;
  }
}

function inspector(n,links,nodes){
  detail.replaceChildren();
  detail.scrollTop=0;
  if(!n){
    detail.append(el("h2","","Memory details"),el("p","quiet","Choose a note to inspect its contents and connections."));
    return;
  }
  detail.style.setProperty("--tone",tone(n));
  const top=el("div","noteTop");
  const copyText=action("",e=>copy(n.content,e.currentTarget),"","copy");
  copyText.title="Copy selected passage";copyText.setAttribute("aria-label",copyText.title);
  if(n.pinned)top.append(icon("pin"));
  const source=action("Full note",()=>openSource(n),"readSource");
  source.title="Read the original saved note";
  top.append(el("span","",(n.pinned?"Pinned · ":"")+kind(n)[0]),source,copyText);
  detail.append(top,el("p","noteBody",n.content));
  const tags=el("div","tags");
  n.tags.forEach(tag=>tags.append(action("#"+tag,()=>{
    state.focus=false;state.filter="all";search.value="#"+tag;fit();render(true);
  })));
  detail.append(tags);
  if(n.rank){
    const recall=el("div","recall","Used in last recall · №"+n.rank);
    recall.append(el("p","",typeof n.score==="number"?"Hindsight retrieval score "+Number(n.score.toPrecision(3)):"Included with the pinned project notes."));
    detail.append(recall);
  }
  const facts=el("dl");
  const rows=[["Saved", date(n)],["Source", n.source||"OPPi"],["Confidence",n.confidence],["Record",n.recordId.slice(-10)]];
  for(const [name,value] of rows){
    if(!value)continue;
    const dd=el("dd","",value);
    if(name==="Record")dd.title=n.recordId;
    facts.append(el("dt","",name),dd);
  }
  detail.append(facts);
  const actions=el("div","actions");
  actions.append(action("Copy ID",e=>copy(n.recordId,e.currentTarget),"noteCmd"));
  const pinCommand="/memory "+(n.pinned?"unpin ":"pin ")+n.recordId;
  const pin=action("Copy "+(n.pinned?"unpin":"pin")+" command",e=>copy(pinCommand,e.currentTarget),"noteCmd");
  pin.title=pinCommand;
  actions.append(pin);detail.append(actions);
  const section=el("section");
  const h3=el("h3","","Connected notes");
  h3.append(el("span","",String(links.length)));section.append(h3);
  if(!links.length)section.append(el("p","quiet","No connections in this view. Clear filters or choose another note."));
  for(const {id,links:edges} of links.slice(0,20)){
    const other=nodes.get(id);
    const button=action(brief(other,82),()=>selected(other.id),"connection");
    const link=edges.find(e=>e.type==="entity")||edges[0];
    const reason=link.entity||label(link.type);
    button.style.setProperty("--tone",color(edgeColors[link.type]||"blue"));
    button.prepend(el("span","",reason+(edges.length>1?" + "+(edges.length-1):"")));
    button.title=edges.map(e=>label(e.type)+(e.entity?" · "+e.entity:"")).join(", ");
    section.append(button);
  }
  detail.append(section);
}
// Deterministic layout. Related notes attract; pinned and frequently linked
// notes have a larger radius. Unrelated notes stay available at the boundary.
function topic(n,limit){
  const words=brief(n,180).replace(/^(?:at [^,]{1,14},\s+)?(?:(?:the|an?|please|use|test|check|review|run|prefer|enable|choose|make|keep|always) )+/i,"")
    .split(/[.,;!?]/,1)[0].split(/\s+/);
  const title=[];
  for(const word of words){
    if(title.length>=4||title.length&&(/^(is|are|should|uses?|show|before|and|to|for|in|by|of|has|at|with|on|must|the|when|based|from|changes)$/i.test(word)||[...title,word].join(" ").length>limit))break;
    title.push(word);
  }
  return label(clip(title.join(" ")||brief(n,limit),limit));
}

function arrange(notes,edges,w,h){
  const count=notes.length;
  const spatial=camera.spatial;
  const maxDepth=spatial&&count>1?Math.max(28,Math.min(w,h)*.40):0;
  const lens=HoppiCamera.lens(w,h);
  const degree=new Map(notes.map(n=>[n.id,0]));
  const springs=new Map();
  for(const e of edges){
    const pair=[e.source,e.target].sort().join("/");
    const weight=e.type==="temporal"?.15:e.type==="entity"?1:Math.max(.25,e.weight||.5);
    if((springs.get(pair)?.weight||0)<weight)springs.set(pair,{...e,weight});
  }
  for(const s of springs.values()){
    for(const id of [s.source,s.target])degree.set(id,degree.get(id)+1);
  }
  // A note selection must not rearrange the map on the next resize or mode switch.
  const center=state.focus?state.selected:notes[0].id;
  const order=[...notes].sort((a,b)=>Number(b.id===center)-Number(a.id===center)||degree.get(b.id)-degree.get(a.id)||a.id.localeCompare(b.id));
  const size=Math.max(2.8,Math.min(14,Math.sqrt(w*h/Math.max(count,1))/12));
  const points=new Map(order.map((n,i)=>{
    const angle=i*2.39996323+.45;
    const ring=count===2?.47:Math.sqrt(i/Math.max(1,count-1))*.87;
    const x=count===2?(i?1:-1)*.39:Math.cos(angle)*ring;
    const y=count===2?(i?1:-1)*.27:Math.sin(angle)*ring;
    const radius=size*(.55+Math.min(.5,Math.log1p(degree.get(n.id))*.16)+(n.pinned?.16:0));
    // The irrational step avoids stacking disconnected notes or siblings at one depth.
    const z=count===2?(i?1:-1)*maxDepth*.48:i?(((i*.754877666)%1)*2-1)*maxDepth:0;
    return [n.id,{...n,radius,x:x*w*.45,y:y*h*.45,z,level:z,depth:0,vx:0,vy:0,vz:0}];
  }));
  const items=[...points.values()];
  // Three-dimensional springs connect actual Hindsight neighbours. The
  // z anchor keeps the entire graph from collapsing into a flat disc.
  // A soft edge keeps crowded networks from flattening into a rectangle.
  // Limit long range repulsion so adding notes doesn't drive every group
  // against the outer wall. Reserve space below for the active label.
  const dense=count>=24;
  const maxX=Math.max(35,w/2-(dense?22:Math.min(88,w*.19)));
  const maxY=Math.max(28,h/2-(dense?43:Math.min(54,h*.18)));
  const spacing=Math.sqrt(4*maxX*maxY/count);
  const gap=dense?spacing*.84:Math.min(192,Math.sqrt(w*h/Math.max(count,1))*.88);
  const links=[...springs.values()].map(e=>[points.get(e.source),points.get(e.target),
    dense?e.weight/Math.sqrt(Math.max(1,degree.get(e.source),degree.get(e.target))):e.weight]);
  const limit=gap*gap*(dense?10:48);
  for(let turn=0;turn<90&&count>2;turn++){
    for(let i=0;i<count;i++){
      const a=items[i];
      for(let j=i+1;j<count;j++){
        const b=items[j];
        const dx=b.x-a.x,dy=b.y-a.y,dz=b.z-a.z,d2=dx*dx+dy*dy+dz*dz+1;
        const boost=d2<gap*gap*.45?1.8:1;
        const f=boost*Math.min(.24,.037*gap*gap/d2)/(1+d2/limit);
        a.vx-=dx*f;a.vy-=dy*f;b.vx+=dx*f;b.vy+=dy*f;
        a.vz-=dz*f;b.vz+=dz*f;
      }
    }
    for(const [a,b,weight] of links){
      const dx=b.x-a.x,dy=b.y-a.y,dz=b.z-a.z;
      const f=weight*.052*Math.max(0,1-gap*.53/Math.max(1,Math.hypot(dx,dy,dz)));
      a.vx+=dx*f;a.vy+=dy*f;b.vx-=dx*f;b.vy-=dy*f;
      a.vz+=dz*f;b.vz-=dz*f;
    }
    for(const p of items){
      if(p.id===center){p.x=0;p.y=0;p.z=0;p.vx=p.vy=p.vz=0;continue;}
      const gravity=dense?.012:.035;
      p.vx=(p.vx-p.x*gravity)*.59;
      p.vy=(p.vy-p.y*gravity)*.59;
      p.vz=(p.vz+(p.level-p.z)*.22)*.59;
      p.z=Math.min(maxDepth,Math.max(-maxDepth,p.z+p.vz));
      const central=Math.min(107,gap*.78);
      const distance=Math.max(1,Math.hypot(p.x,p.y));
      if(distance<central){p.vx+=p.x*(central/distance-1)*.52;p.vy+=p.y*(central/distance-1)*.52;}
      p.x+=p.vx;p.y+=p.vy;
      p.x-=Math.sign(p.x)*Math.max(0,Math.abs(p.x)-maxX*.92)*.26;
      p.y-=Math.sign(p.y)*Math.max(0,Math.abs(p.y)-maxY*.92)*.26;
    }
  }
  // Resolve projected collisions once at the home angle. Then undo that
  // projection so orbiting always moves a rigid constellation of 3D points.
  if(spatial)for(const p of items){
    const perspective=HoppiCamera.perspective(p.z,lens);
    p.x*=perspective;p.y*=perspective;
  }
  const minimum=Math.max(13,Math.min(65,spacing*(dense?.76:.6)));
  for(let turn=0;turn<22&&count>1;turn++){
    let corrected=false;
    for(let i=0;i<count;i++){
      const a=items[i];
      for(let j=i+1;j<count;j++){
        const b=items[j];
        let dx=b.x-a.x,dy=b.y-a.y;
        const d2=dx*dx+dy*dy;
        if(d2>=minimum*minimum)continue;
        if(!d2){dx=Math.cos(i+j);dy=Math.sin(i+j);}
        const f=.51*(minimum/Math.sqrt(d2||1)-1);
        a.x-=dx*f;a.y-=dy*f;b.x+=dx*f;b.y+=dy*f;
        corrected=true;
      }
    }
    for(const p of items){
      p.x=Math.max(-maxX,Math.min(maxX,p.x));
      p.y=Math.max(-maxY,Math.min(maxY,p.y));
    }
    if(!corrected)break;
  }
  if(spatial)for(const p of items){
    const perspective=HoppiCamera.perspective(p.z,lens);
    p.x/=perspective;p.y/=perspective;
  }
  return points;
}
let view=null,layout=null;
const camera=new HoppiCamera(draw);
const widths=new Map();
const context=document.createElement("canvas").getContext("2d");
function measure(text,active){
  const key=Number(active)+text;
  if(!widths.has(key)){
    if(widths.size>1400)widths.clear();
    context.font=(active?"680 15px":"545 13px")+' "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif';
    widths.set(key,Math.ceil(context.measureText(text).width));
  }
  return widths.get(key);
}
// A slot lives in the note's own screen space. Only the radius changes
// with perspective; the side, alignment and leader stay put during orbit.
function captionSlots(extended,priority){
  const slots=[[0,1],[0,-1],[1,0],[-1,0]];
  if(extended){
    for(const extra of [0,14,30,48,68]){
      if(extra>30&&!priority)break;
      for(const side of [1,-1]){
        if(extra)slots.push([0,side,extra]);
        for(const fraction of [.45,-.45,.95,-.95])slots.push([fraction,side,extra]);
      }
    }
  }
  return slots;
}
// Signed distance to the nearest obstacle along either axis. As another
// note crosses the text, fade in place instead of jumping to an empty slot.
function clearance(box,obstacles){
  let room=Infinity;
  for(const b of obstacles){
    room=Math.min(room,Math.max(b[0]-box[2],box[0]-b[2],b[1]-box[3],box[1]-b[3]));
    if(room<=-2)break;
  }
  return room;
}

// Avoid the outer ring while choosing a spot. Once anchored, let a ring
// cross the margin and fade the caption as the dot itself approaches.
function locateCaption(m,sx,sy,offset,w,h,avoid,centers,boxes){
  const half=m.width/2;
  for(const slot of m.anchor?[m.anchor]:m.slots){
    const [u,v,extra=0]=slot;
    const dx=v?u*half:u*(half+offset-4),dy=v?v*(offset+extra):2;
    const x=sx+dx,y=sy+dy;
    const box=[x-half,y-14,x+half,y+11];
    const edge=Math.min(box[0]+w/2,w/2-box[2],box[1]+h/2,h/2-box[3]);
    let opacity=1;
    if(m.anchor){
      opacity=Math.min(1,(edge+1)/5,clearance(box,centers)/7,(clearance(box,boxes)+2)/5);
      if(opacity<=0)return null;
    }else{
      if(edge<0||clearance(box,avoid)<0||clearance(box,boxes)<0)continue;
      if(camera.spatial)m.anchor=slot;
    }
    return {dx,dy,box,connect:extra>0||!!(u&&v),opacity};
  }
  return null;
}

// Keep SVG objects while the camera turns. Only their transforms, captions
// and the curved paths change per frame, even in a full 180-note bank.
function graphScene(notes,links,neighbors,w,h){
  const active=state.selected;
  const nearby=new Set(neighbors.map(n=>n.id));
  const connections=svg("g",{"pointer-events":"none"});
  const leaders=svg("g",{"pointer-events":"none"});
  const vertices=svg("g");
  const segments=[];
  const combos=new Map(),drawn=new Map();
  // Budget the background lines per note so smaller groups stay visible.
  // Show every connection for the selection.
  for(const {source,target,type} of links){
    const related=source===active||target===active;
    const key=[source,target].sort().join();
    const pair=combos.get(key)||0;
    combos.set(key,pair+1);
    if(!related){
      const inA=drawn.get(source)||0,inB=drawn.get(target)||0;
      if(pair||(inA>=4&&inB>=4))continue;
      drawn.set(source,inA+1);drawn.set(target,inB+1);
    }
    const bend=(pair%2?-.15:.12)*(1+pair*.28)*(source>target?1:-1);
    segments.push({source,target,bend,type,related});
  }
  const paths=new Map();
  function curves(nodes){
    // Share a path for all arcs with the same paint, width and depth.
    for(const p of paths.values())p.d="";
    for(const {source,target,bend,type,related} of segments){
      const a=nodes.get(source),b=nodes.get(target);
      const light=1+Math.round((a.depth+b.depth)*1.6)*.14;
      const key=type+":"+related+":"+light;
      let p=paths.get(key);
      if(!p){
        const line=svg("path",{stroke:color(edgeColors[type]||"blue"),fill:"none",
          "stroke-opacity":Math.min(.9,light*(related?(type==="temporal"?.36:.7):notes.length>25?.09:.21)),
          "stroke-dasharray":type==="temporal"?"4 6":"none","stroke-width":related?1.7*light:light,"vector-effect":"non-scaling-stroke"});
        if(related)connections.append(line);else connections.prepend(line);
        paths.set(key,p={line,d:""});
      }
      const dx=b.x-a.x,dy=b.y-a.y;
      p.d+="M"+a.x+" "+a.y+"Q"+((a.x+b.x)/2-dy*bend)+" "+((a.y+b.y)/2+dx*bend)+" "+b.x+" "+b.y;
    }
    for(const p of paths.values())p.line.setAttribute("d",p.d);
  }
  const crowded=notes.length>=24;
  const budget=crowded?Math.max(4,Math.min(32,Math.ceil(w*h/25700))):notes.length;
  const marks=new Map();
  for(const n of notes){
    const main=n.id===active,near=nearby.has(n.id),ink=tone(n);
    const short=topic(n,main?Math.min(32,Math.max(14,Math.floor(w/12))):w<460?14:crowded?18:22);
    const width=measure(short,main)+14;
    const g=svg("g",{class:"vertex"});
    g.dataset.id=n.id;
    const body=svg("g");
    const orbit=svg("circle",{fill:ink,"fill-opacity":main?.2:.09,stroke:ink,class:"orbit","stroke-width":main?1.7:1,"stroke-opacity":main?1:.42});
    const halo=main?svg("circle",{fill:camera.spatial?"url(#halo)":ink,opacity:camera.spatial?1:.073}):null;
    const pulse=main?svg("circle",{fill:"none",stroke:ink,"stroke-width":1,"stroke-dasharray":"2 5",opacity:.78}):null;
    g.append(svg("title",{},brief(n,180)));
    if(main){
      halo.setAttribute("pointer-events","none");
      pulse.setAttribute("pointer-events","none");
      g.append(halo,pulse);
    }
    body.append(svg("circle",{r:1,fill:ink,stroke:ink,"vector-effect":"non-scaling-stroke"}));
    if(camera.spatial){
      body.append(svg("circle",{r:1,fill:"url(#glass)",class:"orb",opacity:main?.82:1}),
        svg("ellipse",{cx:-.31,cy:-.47,rx:.25,ry:.106,fill:"#fff",opacity:.48,transform:"rotate(-25)"}));
    }else if(!main&&!n.rank&&!n.pinned){
      body.append(svg("circle",{cx:-.25,cy:-.25,r:.36,fill:"var(--ink)",opacity:.2}));
    }
    const pin=main||n.pinned?svg("circle",{r:.39,fill:"var(--map)"}):null;
    if(pin)body.append(pin);
    g.append(orbit,body);
    const rank=n.rank?svg("text",{class:"number","text-anchor":"middle",y:4},n.rank):null;
    if(rank)g.append(rank);
    const hit=svg("circle",{fill:"transparent"});
    g.append(hit);
    vertices.append(g);
    const caption=svg("g");
    const plate=svg("rect",{x:-width/2+3,y:-12,width:width-6,height:21,rx:4,fill:"var(--map)","fill-opacity":.91});
    if(crowded)caption.append(plate);
    if(main&&camera.spatial){
      plate.setAttribute("stroke",ink);
      plate.setAttribute("stroke-opacity",.48);
      plate.setAttribute("rx",8);
    }
    caption.append(svg("text",{y:3,"text-anchor":"middle",class:main?"chosen":"label"},short));
    const leader=svg("line",{stroke:ink,"stroke-opacity":main?.85:.58,"stroke-width":1,"vector-effect":"non-scaling-stroke"});
    const slots=captionSlots(crowded||main&&!camera.spatial,main||near||n.pinned);
    marks.set(n.id,{g,body,orbit,hit,halo,pulse,pin,rank,main,near,short,width,caption,plate,leader,slots,anchor:null,docked:main&&crowded&&camera.spatial});
  }
  const order=[...notes].sort((a,b)=>Number(b.id===active)-Number(a.id===active)||
    Number(nearby.has(b.id))-Number(nearby.has(a.id))||
    (a.rank||999)-(b.rank||999)||Number(b.pinned)-Number(a.pinned)||
    layout.points.get(b.id).radius-layout.points.get(a.id).radius);
  const horizon=camera.spatial&&!crowded&&notes.length>1?[0,1].map(near=>svg("path",{
    fill:"none",stroke:"var(--cyan)","stroke-width":near?1.05:1,"stroke-opacity":near?.16:.085,
    "stroke-dasharray":near?"2 5":"1 6","vector-effect":"non-scaling-stroke","pointer-events":"none"
  })):[];
  scene.replaceChildren(...horizon,connections,leaders,vertices);
  return {curves,marks,crowded,budget,order,vertices,leaders,view,horizon,owners:new Map()};
}
function draw(){
  if(!view||!view.notes.length){scene.replaceChildren();layout=null;camera.stop();return;}
  const {notes,links,neighbors}=view;
  const w=stage.clientWidth,h=stage.clientHeight;
  if(!w||!h)return;
  camera.compass();
  if(!layout||layout.w!==w||layout.h!==h)layout={w,h,points:arrange(notes,links,w,h)};
  if(layout.scene?.view!==view)layout.scene=graphScene(notes,links,neighbors,w,h);
  const {curves,marks,crowded,budget,order,vertices,leaders,horizon}=layout.scene;
  const nodes=layout.projected=camera.project(layout.points,w,h);
  if(horizon.length)camera.grid(w,h).forEach((path,i)=>horizon[i].setAttribute("d",path));
  curves(nodes);
  const active=state.selected;
  // A repeated short name must not migrate between two different dots.
  const owners=camera.spatial?layout.scene.owners:new Map();
  const scale=state.scale;
  const avoid=[],centers=[];
  for(const n of nodes.values()){
    const x=n.x*scale+state.x,y=n.y*scale+state.y;
    const r=(n.id===active?Math.max(13,n.radius*1.23):n.radius)*scale+5;
    avoid.push([x-r,y-r,x+r,y+r]);
    centers.push([x,y,x,y]);
  }
  const boxes=[];
  if(camera.spatial){
    const compass=[-w/2,h/2-55,-w/2+60,h/2];
    avoid.push(compass);centers.push(compass);
  }
  for(const {id} of order){
    const n=nodes.get(id);
    const m=marks.get(id);
    const {main,near,short,width:labelWidth,g,body,rank,pin,caption,leader}=m;
    const r=Math.max(main?13:3,n.radius*(main?1.23:1));
    g.setAttribute("transform","translate("+n.x+" "+n.y+")");
    body.setAttribute("transform","scale("+r+")");
    if(camera.spatial&&!main)body.setAttribute("opacity",Math.min(1,(near?.92:.82)+n.depth*.34));
    if(!camera.spatial&&!main)body.setAttribute("opacity",near?.94:.75);
    if(main){
      m.halo.setAttribute("r",r+30);
      m.pulse.setAttribute("r",r+11);
    }
    m.orbit.setAttribute("r",r+(order.length>60&&!main?2.5:5));
    m.hit.setAttribute("r",order.length>60&&!main?Math.max(6,r+3):Math.max(13,r+5));
    if(rank){
      rank.setAttribute("display",r>7?"inline":"none");
      if(pin)pin.setAttribute("display",r>7?"none":"inline");
    }
    const sx=n.x*scale+state.x,sy=n.y*scale+state.y;
    let place=null;
    const owner=owners.get(short);
    if(!m.docked&&(main||boxes.length<budget&&(owner===undefined||owner===id))&&Math.abs(sx)<w/2&&Math.abs(sy)<h/2){
      place=locateCaption(m,sx,sy,r*scale+(main?30:19),w,h,avoid,centers,boxes);
    }
    // Reserve a title strip for the selection if it won't fit next to its
    // dot. The choice lasts for the whole view, even as new gaps open.
    if(main&&!place&&!m.anchor){
      m.docked=camera.spatial;
      place={dx:-sx,dy:h/2-16-sy,box:[-labelWidth/2,h/2-31,labelWidth/2,h/2],opacity:1};
      if(!crowded&&!m.plate.parentNode)caption.prepend(m.plate);
    }else if(main&&!crowded)m.plate.remove();
    if(place){
      const {dx:x,dy:y,connect,opacity}=place;
      boxes.push(place.box);owners.set(short,id);
      if(!caption.parentNode)g.append(caption);
      caption.setAttribute("opacity",opacity);
      caption.setAttribute("transform","scale("+1/scale+") translate("+x+" "+y+")");
      if(connect){
        if(!leader.parentNode)leaders.append(leader);
        leader.setAttribute("opacity",opacity);
        leader.setAttribute("x1",n.x);
        leader.setAttribute("y1",n.y);
        leader.setAttribute("x2",n.x+x/scale);
        leader.setAttribute("y2",n.y+y/scale);
      }
    }else caption.remove();
    if(!place?.connect)leader.remove();
  }
  // Sorting changes only the nodes that actually cross in depth.
  const sorted=[...nodes.values()].sort((a,b)=>Number(a.id===active)-Number(b.id===active)||a.depth-b.depth);
  let next=vertices.firstChild;
  for(const n of sorted){
    const g=marks.get(n.id).g;
    if(g===next)next=next.nextSibling;
    else vertices.insertBefore(g,next);
  }
  transform(w,h);
}
function transform(w=stage.clientWidth,h=stage.clientHeight){
  scene.setAttribute("transform","translate("+(w/2+state.x)+" "+(h/2+state.y)+") scale("+state.scale+")");
}
function fit(){camera.reset();state.scale=1;state.x=state.y=0;transform();}
function zoom(factor,x=0,y=0){
  const next=Math.min(3.2,Math.max(.6,state.scale*factor));
  state.x=x-(x-state.x)*next/state.scale;state.y=y-(y-state.y)*next/state.scale;
  state.scale=next;draw();
}
function render(scroll=false,preserve=false){
  if(!state.data)return;
  const notes=indexed();
  const ids=new Map(notes.map(n=>[n.id,n]));
  const edges=state.data.edges.filter(e=>ids.has(e.source)&&ids.has(e.target));
  const links=edges.filter(e=>!state.hidden.has(e.type));
  const n=ids.get(state.selected)||notes.find(n=>n.rank===1)||notes[0];
  state.selected=n?.id;
  const neighbors=n?connections(n,links):[];
  if(state.focus)neighbors.splice(9);
  const neighborhood=new Set([n?.id,...neighbors.map(o=>o.id)]);
  view={notes:state.focus?notes.filter(n=>neighborhood.has(n.id)):notes,
    links:state.focus?links.filter(e=>(e.source===n?.id||e.target===n?.id)&&neighborhood.has(e.source)&&neighborhood.has(e.target)):links,neighbors};
  camera.setCount(view.notes.length);
  if(!preserve)layout=null;
  document.querySelectorAll("[data-filter]").forEach(b=>b.setAttribute("aria-pressed",b.dataset.filter===state.filter));
  byId("focusButton").setAttribute("aria-pressed",state.focus);
  byId("focusButton").disabled=!n;
  const types=[...new Set(edges.map(e=>e.type))].sort();
  const legend=byId("legend");
  const controls=types.map(type=>{
    const button=action(label(type),()=>{
      if(state.hidden.has(type))state.hidden.delete(type);else state.hidden.add(type);
      render();
      [...legend.children].find(b=>b.dataset.edge===type)?.focus({preventScroll:true});
    });
    button.style.setProperty("--tone",color(edgeColors[type]||"blue"));
    button.setAttribute("aria-pressed",!state.hidden.has(type));button.dataset.edge=type;
    return button;
  });
  legend.replaceChildren(...controls);
  const a=view.notes.length,b=view.links.length;
  const limited=state.data.totalUnits>state.data.nodes.length||state.data.totalEdges>state.data.edges.length;
  byId("subtitle").textContent=a+" "+(a===1?"note":"notes")+" · "+b+" "+(b===1?"link":"links")+(limited?" · recent selection":"");
  byId("empty").hidden=true;
  const max=state.data.status.memoryCount;
  if(!max){
    const command="/memory remember ";
    empty("A new project bank","Save a decision in OPPi to start the map. Add a sentence after the command.","Copy remember command",e=>copy(command,e.currentTarget));
  }else if(!n){
    const missing=state.filter==="recalled"&&!search.value;
    empty(missing?"No recall in this view":"No matching notes",missing?"Recall a note from OPPi, then refresh this page.":"Try a different phrase or clear your filters.","Show all notes",reset);
  }
  updatePreview(n);
  renderList(notes,scroll,preserve);
  inspector(n,neighbors,ids);
  draw();
}
async function refresh(){
  const button=byId("refreshButton");
  if(button.disabled)return;
  button.disabled=true;
  try{
    if(!key)throw new Error("Open /memory dashboard in OPPi for a fresh session link.");
    const response=await fetch("/snapshot",{headers:{Authorization:"Bearer "+key},cache:"no-store",redirect:"error",signal:AbortSignal.timeout(25000)});
    if([401,403].includes(response.status))throw new Error("Reopen /memory dashboard in OPPi for a new session link.");
    const data=await response.json();
    if(!response.ok)throw new Error(data.message||"Check Hindsight in /memory setup.");
    if(!Array.isArray(data.nodes)||!Array.isArray(data.edges))throw new Error("Unable to read the map. Check /memory setup.");
    const first=!state.data;
    state.data=data;
    byId("warning").hidden=true;
    byId("health").textContent=data.local?"Local Hindsight":"Remote Hindsight";
    byId("health").classList.add("live");
    byId("project").textContent=data.project||"Current project";
    document.title=byId("project").textContent+" · Hoppi";
    byId("bank").textContent=data.bank;
    byId("time").textContent="Updated "+new Date().toLocaleTimeString(undefined,{hour:"2-digit",minute:"2-digit",second:"2-digit"});
    render(true);
    if(first&&view.notes.length>1)camera.enter();
  }catch(error){
    const message=error instanceof TypeError?"OPPi is offline. Reopen /memory dashboard in the active terminal.":error.message;
    byId("health").classList.remove("live");byId("health").textContent="Disconnected";
    if(!state.data) {
      byId("subtitle").textContent="Waiting for OPPi";empty("Map unavailable",message,"Try again",refresh);
    }else{
      byId("warning").textContent=message+" Showing the last loaded map.";byId("warning").hidden=false;
    }
  }finally{button.disabled=false;}
}

const network=byId("network");
let drag=null,pinch=null,scheduled=0;
const fingers=new Map();
function panTo(x,y){
  state.x=x;state.y=y;
  if(camera.spatial)requestPaint();
  else transform();
}
function requestPaint(){
  if(!scheduled)scheduled=requestAnimationFrame(()=>{scheduled=0;draw();});
}
function pair(){
  const [a,b]=fingers.values(), box=network.getBoundingClientRect();
  return {x:(a.x+b.x-box.width)*.5-box.left,y:(a.y+b.y-box.height)*.5-box.top,
    distance:Math.max(1,Math.hypot(a.x-b.x,a.y-b.y))};
}
function beginDrag(e){
  const down={x:e.clientX,y:e.clientY};
  fingers.set(e.pointerId,down);
  if(fingers.size>1){
    drag=null;
    pinch={...pair(),z:state.scale,dx:state.x,dy:state.y};
    return;
  }
  drag={...down,dx:state.x,dy:state.y,pan:e.shiftKey||!camera.spatial,from:camera.yaw,tilt:camera.pitch,
    id:e.target.closest(".vertex")?.dataset.id,time:e.timeStamp,last:down,vx:0,vy:0,moved:false};
}
network.onpointerdown=e=>{
  if(e.button!==0)return;
  camera.stop();
  network.setPointerCapture(e.pointerId);
  beginDrag(e);
};
network.onpointermove=e=>{
  if(!fingers.has(e.pointerId))return;
  fingers.set(e.pointerId,{x:e.clientX,y:e.clientY});
  if(pinch&&fingers.size===2){
    const p=pair();
    const z=state.scale=Math.min(3.2,Math.max(.6,pinch.z*p.distance/pinch.distance));
    panTo(p.x-(pinch.x-pinch.dx)*z/pinch.z,p.y-(pinch.y-pinch.dy)*z/pinch.z);
    requestPaint();
    return;
  }
  if(!drag)return;
  const dx=e.clientX-drag.x,dy=e.clientY-drag.y;
  if(!drag.moved&&Math.hypot(dx,dy)<5)return;
  drag.moved=true;
  if(drag.pan){panTo(drag.dx+dx,drag.dy+dy);return;}
  const sensitivity=Math.PI/Math.max(280,Math.min(stage.clientWidth,stage.clientHeight));
  const dt=Math.max(.012,(e.timeStamp-drag.time)/1000);
  const speed=d=>Math.max(-3,Math.min(3,d*sensitivity/dt));
  drag.vx=speed(e.clientX-drag.last.x);
  drag.vy=speed(drag.last.y-e.clientY);
  drag.time=e.timeStamp;drag.last=fingers.get(e.pointerId);
  camera.turn(drag.from+dx*sensitivity,drag.tilt-dy*sensitivity);
  requestPaint();
};
function release(e){
  if(!fingers.delete(e.pointerId))return;
  if(fingers.size<2)pinch=null;
  const gesture=drag;
  drag=null;
  if(scheduled){cancelAnimationFrame(scheduled);scheduled=0;}
  if(gesture&&!gesture.moved&&e.type==="pointerup"){
    if(gesture.id)selected(gesture.id,false);
    return;
  }
  draw();
  if(gesture&&!gesture.pan&&e.type==="pointerup"&&e.timeStamp-gesture.time<80){
    camera.coast(gesture.vx,gesture.vy);
  }
}
network.onpointerup=network.onpointercancel=network.onlostpointercapture=release;
network.addEventListener("wheel",e=>{
  if(e.ctrlKey||e.metaKey)return;
  e.preventDefault();
  camera.stop();
  const r=network.getBoundingClientRect();
  zoom(e.deltaY<0?1.13:1/1.13,e.clientX-r.left-r.width/2,e.clientY-r.top-r.height/2);
},{passive:false});
new ResizeObserver(draw).observe(stage);
byId("zoomIn").onclick=()=>{camera.stop();zoom(1.22);};
byId("zoomOut").onclick=()=>{camera.stop();zoom(1/1.22);};
byId("orient").onclick=byId("resetZoom").onclick=()=>{fit();draw();};
function dimensions(spatial){
  camera.spatial=spatial;
  fit();layout=null;draw();
}
byId("mode3d").onclick=()=>dimensions(true);
byId("mode2d").onclick=()=>dimensions(false);
byId("themeButton").onclick=()=>document.documentElement.classList.toggle("light");
byId("refreshButton").onclick=refresh;
byId("focusButton").onclick=()=>{state.focus=!state.focus;fit();render();};
search.oninput=()=>{fit();state.focus=false;render(true);};
for(const b of document.querySelectorAll("[data-filter]")){
  b.onclick=()=>{state.filter=b.dataset.filter;state.focus=false;state.selected=null;fit();render(true);};
}
window.addEventListener("keydown",ev=>{
  if(reader.open||ev.altKey||ev.metaKey||ev.ctrlKey||ev.isComposing)return;
  const k=ev.key;
  if(k==="Escape"){
    if(expanded){ev.preventDefault();expand(false);}
    else {reset();search.blur();}
    return;
  }
  if(!ev.target.matches("input,textarea")){
    if(k==="0"){ev.preventDefault();fit();draw();return;}
    if(k==="+"||k==="-"||k==="="){ev.preventDefault();camera.stop();zoom(k==="-"?1/1.22:1.22);return;}
    if(camera.spatial&&(k==="ArrowLeft"||k==="ArrowRight"||ev.shiftKey&&(k==="ArrowUp"||k==="ArrowDown"))){
      ev.preventDefault();camera.stop();
      const direction=k==="ArrowLeft"||k==="ArrowDown"?-1:1;
      if(k==="ArrowLeft"||k==="ArrowRight")camera.turn(camera.yaw+direction*.22,camera.pitch);
      else camera.turn(camera.yaw,camera.pitch+direction*.22);
      draw();return;
    }
  }
  if(k==="ArrowDown"||k==="ArrowUp"){
    if(!state.data)return;
    const notes=indexed();if(!notes.length)return;
    const index=notes.findIndex(n=>n.id===state.selected);
    selected(notes[(index+(k==="ArrowDown"?1:-1)+notes.length)%notes.length].id,false);
    ev.preventDefault();return;
  }
  if(ev.target.matches("input,textarea"))return;
  if(k==="/"){ev.preventDefault();expand(false);search.focus();}
  if(k==="m"&&!ev.repeat)expand(!expanded);
  if(k==="r")refresh();
  if(k==="f")byId("focusButton").click();
});
camera.reset();
refresh();
