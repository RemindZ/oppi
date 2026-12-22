// Optional browser contract. No credentials, real service, or network access.
// Set OPPI_PLAYWRIGHT to a Playwright install and OPPI_CHROME to a Chromium
// binary if the package's default Chromium isn't installed.
import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

function bank(count) {
  const names = ["Rounding invoice totals", "Étiquettes d’expédition", "Typography and whitespace", "注文確認", "Pickup at the counter"];
  const nodes = Array.from({ length: count }, (_, i) => ({
    id: String(i + 1), recordId: "oppi-" + String(i).padStart(24, "0"),
    content: names[i % names.length] + " " + (i + 1) + ". Check the order preview.",
    layer: ["semantic", "episodic", "buffer", "trace"][i % 4],
    tags: [i % 2 ? "tax" : "taxation"], pinned: i % 23 === 0,
    rank: i < 4 ? i + 1 : undefined, date: new Date(1700000000000 + i * 3600000).toISOString(),
  }));
  const edges = nodes.flatMap(({ id }, i) => nodes.slice(i + 1, i + 9).map((other, j) => ({
    source: id, target: other.id, type: j % 3 === 0 ? "entity" : "semantic", weight: 1 - j / 12,
  })));
  return { bank: "oppi-qa", local: true, project: "Invoice design", status: { memoryCount: count }, nodes, edges };
}

function metrics() {
  const nodes = [...document.querySelectorAll(".vertex .orbit")].map(node => {
    const rect = node.getBoundingClientRect();
    return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2, id: node.parentElement.dataset.id };
  });
  const labels = [...document.querySelectorAll(".vertex text:not(.number)")].map(el => el.getBoundingClientRect());
  let closest = Infinity, overlaps = 0;
  nodes.forEach((a, i) => {
    for (const b of nodes.slice(i + 1)) closest = Math.min(closest, Math.hypot(a.x - b.x, a.y - b.y));
    for (const b of labels) if (a.x >= b.left && a.x <= b.right && a.y >= b.top && a.y <= b.bottom) overlaps++;
  });
  for (const [i, a] of labels.entries()) {
    for (const b of labels.slice(i + 1)) if (a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom) overlaps++;
  }
  return { closest: Math.round(closest * 10) / 10, overlaps, labels: labels.length,
    positions: Object.fromEntries(nodes.map(n => [n.id, [n.x, n.y]])), width: document.body.scrollWidth };
}

// Compare the projected sizes as well as positions. A flat pan or a
// transform of a single plane should never satisfy this test.
async function checkCamera(page, t) {
  const view = page.locator("#stage");
  const mode = page.getByRole("button", { name: "3D", exact: true });
  assert.equal(await mode.count(), 1);
  assert.equal(await mode.getAttribute("aria-pressed"), "true");
  const positions = () => page.evaluate(() => Object.fromEntries([...document.querySelectorAll(".vertex")].map(node => {
    const rect=node.querySelector(".orbit").getBoundingClientRect();
    return [node.dataset.id, [rect.x + rect.width/2, rect.y + rect.height/2, rect.width]];
  })));
  const before = await positions();
  async function checkPose(expected) {
    const actual = await positions();
    assert.equal(Object.keys(actual).length, Object.keys(expected).length);
    for(const id in expected) assert.deepEqual(actual[id],expected[id],"Camera moved at note "+id);
  }
  const bounds = await view.boundingBox();
  const drag = async (delta=100) => {
    const x = bounds.x + bounds.width/2, y = bounds.y + bounds.height*.42;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x+delta,y-44,{steps:6});
    await page.mouse.up();
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  };
  const chosen = await page.locator(".noteBody").textContent();
  const activeTitle = page.locator(".vertex .chosen");
  const titleStart = await activeTitle.boundingBox();
  assert.ok(titleStart, "Selected title must have room even in a dense view");
  await drag();
  assert.equal(await page.locator(".noteBody").textContent(),chosen);
  const titleTurned = await activeTitle.boundingBox();
  assert.ok(titleTurned && Math.hypot(titleStart.x-titleTurned.x, titleStart.y-titleTurned.y) < 1,
    "The selected title should stay in place in a dense view");
  const turned=await positions();
  let bigger=0, smaller=0, moved=0;
  for (const [id,[x,y,r]] of Object.entries(before)) {
    const [u,v,a]=turned[id];
    if (Math.hypot(u-x,v-y)>10) moved++;
    if (r>a+.4) smaller++;
    if (r<a-.4) bigger++;
  }
  t.diagnostic(JSON.stringify({moved,bigger,smaller}));
  assert.ok(moved>80 && bigger>20 && smaller>20);
  assert.equal((await page.evaluate(metrics)).overlaps,0);
  await page.locator("#resetZoom").click();
  await checkPose(before);
  await page.keyboard.press("ArrowRight");
  assert.notDeepEqual(await positions(),before);
  await page.keyboard.press("0");
  await checkPose(before);
  await page.getByRole("button",{name:"2D",exact:true}).click();
  assert.equal(await mode.getAttribute("aria-pressed"), "false");
  const flat=await positions();
  await drag(52);
  const panned=await positions();
  for (const [id,[x,y,r]] of Object.entries(flat)) {
    const [u,v,a]=panned[id];
    assert.ok(Math.abs((u-x)-52)<1 && Math.abs((v-y)+44)<1 && Math.abs(a-r)<.1);
  }
  await mode.click();
  await checkPose(before);
  assert.equal(await page.locator(".noteBody").textContent(),chosen);
  const orbit=page.locator("#spin");
  await orbit.click();
  await page.waitForFunction(prev => [...document.querySelectorAll(".vertex")].some(node=>{
    const rect=node.querySelector(".orbit").getBoundingClientRect();
    return Math.abs(rect.x+rect.width/2-prev[node.dataset.id][0])>3;
  }),before);
  const frameTime = await page.evaluate(async () => {
    const times=[];
    for (let i=0;i<11;i++) times.push(await new Promise(resolve=>requestAnimationFrame(resolve)));
    return times.slice(1).map((v,i)=>Math.round(v-times[i])).sort((a,b)=>a-b)[4];
  });
  t.diagnostic("Orbit median interval on this machine "+frameTime+" ms");
  await orbit.click();
  const stopped=await positions();
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await checkPose(stopped);
  await page.locator("#resetZoom").click();
}

async function checkExpanded(page, width) {
  const grow = page.locator("#expandMap");
  const stage = page.locator("#stage");
  const summary = page.locator("#quickNote");
  const before = await stage.boundingBox();
  const note = await page.locator(".noteBody").textContent();
  await grow.click();
  await summary.waitFor();
  const map = await stage.boundingBox();
  assert.ok(width > 690 ? map.width > before.width : map.height > before.height, "map grows with the available space");
  assert.equal(await page.locator("#index").isVisible(), false);
  assert.equal(await page.locator("#detail").isVisible(), false);
  assert.ok((await summary.textContent()).includes(note.slice(0,20)));
  await page.keyboard.press("ArrowDown");
  const next = await page.locator(".noteBody").textContent();
  assert.notEqual(next,note);
  assert.ok((await summary.textContent()).includes(next.slice(0,20)));
  await summary.click();
  await page.locator("dialog mark").waitFor();
  assert.equal(await page.locator("dialog mark").textContent(),next);
  await page.keyboard.press("Escape");
  assert.equal(await summary.isVisible(),true);
  await page.keyboard.press("Escape");
  assert.equal(await summary.isVisible(),false);
  assert.equal(await page.locator(".noteBody").textContent(),next);
  assert.equal(await page.locator("#index .tools").isVisible(),true);
  await page.keyboard.press("m");
  await summary.waitFor();
  const viewport=await page.evaluate(()=>[innerWidth,innerHeight,document.body.scrollWidth,document.body.scrollHeight]);
  if (process.env.OPPI_HOPPI_SHOTS) {
    await page.screenshot({path:join(process.env.OPPI_HOPPI_SHOTS,"expanded-"+width+".png")});
  }
  assert.ok(viewport[2]<=viewport[0]+1&&viewport[3]<=viewport[1]+1,"expanded viewport and content "+viewport.join(" "));
  if(width===320){
    await page.setViewportSize({width:620,height:320});
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth+1&&document.body.scrollHeight<=innerHeight+1));
    assert.ok((await stage.boundingBox()).height>155);
    assert.ok(await summary.isVisible());
    await page.setViewportSize({width,height:620});
  }
  await page.keyboard.press("/");
  assert.ok(await page.locator("#query").evaluate(el=>document.activeElement===el));
  assert.equal(await summary.isVisible(),false);
  await page.keyboard.press("Escape");
}

// Screen motion is expected. Measure each caption *relative to its own dot*
// so a left-to-right flip cannot hide behind an otherwise correct projection.
async function checkLabelMotion(page, t) {
  const box = await page.locator("#stage").boundingBox();
  const x = box.x + box.width * .1, y = box.y + box.height * .45;
  let previous = new Map(), largest = 0, tracked = 0, jumps = 0, lost = 0;
  const owners = new Map();
  let minimum = Infinity, swaps = 0;
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let frame = 0; frame <= 64; frame++) {
    await page.mouse.move(x + box.width * .8 * frame / 64, y + Math.sin(frame / 10) * 55);
    const labels = await page.evaluate(async () => {
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      return [...document.querySelectorAll(".vertex text:not(.number)")].map(text => {
        const node = text.closest(".vertex");
        const dot = node.querySelector(".orbit").getBoundingClientRect();
        const rect = text.getBoundingClientRect();
        return [node.dataset.id, {
          title: text.textContent,
          x: rect.x + rect.width / 2 - dot.x - dot.width / 2,
          y: rect.y + rect.height / 2 - dot.y - dot.height / 2,
        }];
      });
    });
    const now = new Map(labels);
    for (const [id, point] of now) {
      if (owners.has(point.title) && owners.get(point.title) !== id) swaps++;
      owners.set(point.title, id);
    }
    minimum = Math.min(minimum, now.size);
    for (const [id, point] of previous) {
      const current = now.get(id);
      if (!current) { lost++; continue; }
      const change = Math.hypot(current.x - point.x, current.y - point.y);
      largest = Math.max(largest, change);
      if (change > 6) jumps++;
      tracked++;
    }
    previous = now;
  }
  await page.mouse.up();
  t.diagnostic(JSON.stringify({ minimum, tracked, lost, jumps, swaps, largest }));
  assert.ok(tracked > 250 && minimum >= 3, "Readable captions should follow the moving notes");
  assert.equal(jumps, 0, "A caption jumped between anchors during a continuous orbit");
  assert.equal(swaps, 0, "The same short title moved to a different dot");
  assert.ok(lost < tracked * .08, "Captions should not flicker on and off");
}

test("Hoppi keeps dense notes selectable and stable across selection, zoom, exact tags and empty views", {
  skip: !process.env.OPPI_PLAYWRIGHT, timeout: 45000,
}, async t => {
  const { chromium } = createRequire(import.meta.url)(process.env.OPPI_PLAYWRIGHT);
  const browser = await chromium.launch({ executablePath: process.env.OPPI_CHROME || undefined, headless: true,
    args: ["--disable-background-networking", "--disable-sync", "--no-first-run"] });
  t.after(() => browser.close());
  const page = await browser.newPage({ reducedMotion: "reduce" });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", err => errors.push(err.message));
  let sample = bank(180);
  let lastSource;
  const fixture = route => {
    const { pathname } = new URL(route.request().url());
    if (pathname === "/snapshot") return route.fulfill({ json: sample });
    if (pathname.startsWith("/source/")) {
      const row = sample.nodes.find(node => "/source/" + node.recordId === pathname);
      if (!row || route.request().headers().authorization !== "Bearer fixture") return route.fulfill({ status: 404 });
      lastSource = "Before <i>literal</i>\n\n" + row.content + "\n\nAfter " + "x".repeat(640);
      return route.fulfill({ json: { id: row.recordId, content: lastSource, tags: row.tags } });
    }
    const asset = { "/": "hoppi.html", "/hoppi.css": "hoppi.css", "/space.js":"space.js", "/hoppi.js": "hoppi.js" }[pathname];
    return asset ? route.fulfill({ path: resolve("crates/oppi-server/src/hindsight", asset) }) : route.abort();
  };
  await page.route("**/*", fixture);
  await page.goto("http://127.0.0.1:7777/#fixture");
  await page.locator("#list button").first().waitFor();
  const issues = [];
  for (const [width, height] of [[1440, 900], [980, 740], [390, 844], [320, 620]]) {
    await page.setViewportSize({ width, height });
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const before = await page.evaluate(metrics);
    if (process.env.OPPI_HOPPI_SHOTS) {
      await page.screenshot({path:join(process.env.OPPI_HOPPI_SHOTS, "dense-" + width + ".png")});
    }
    await page.keyboard.press("ArrowDown");
    const after = await page.evaluate(metrics);
    const stable = Object.keys(after.positions).every(key => {
      const [x,y] = after.positions[key], [a,b] = before.positions[key];
      return Math.hypot(x - a, y - b) < 1;
    });
    const { positions, ...reading } = before;
    t.diagnostic(JSON.stringify({ width, stable, ...reading }));
    if (!stable || Object.keys(positions).length !== 180 || before.width > width + 1 ||
        before.closest < 10 || before.overlaps || after.overlaps ||
        Math.min(before.labels,after.labels) < (width >= 1200 ? 9 : width > 690 ? 5 : 2)) issues.push(width);
    if (width===1440 || width===320) await checkExpanded(page,width);
  }
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await checkCamera(page,t);
  await page.setViewportSize({ width: 1400, height: 900 });
  const zoom = page.getByRole("button", { name: "Zoom in" });
  await zoom.click();
  await zoom.click();
  await page.keyboard.press("ArrowDown");
  const transform = await page.locator("#scene").getAttribute("transform");
  t.diagnostic(transform);
  assert.deepEqual(issues, [], "Dense map has a layout or selection problem");
  assert.doesNotMatch(transform, /scale\(1\)$/);
  await page.locator("#query").fill("#tax");
  assert.equal(await page.locator("#list button").count(), 90);
  const sourceButton = page.getByRole("button", { name: "Full note", exact: true });
  for (const width of [1400, 320]) {
    await page.setViewportSize({ width, height: 660 });
    const text = await page.locator(".noteBody").textContent();
    await sourceButton.click();
    const modal = page.getByRole("dialog");
    await modal.locator("mark").waitFor();
    assert.equal(await modal.locator("mark").textContent(), text);
    assert.equal(await modal.locator("#sourceText").textContent(), lastSource);
    assert.equal(await modal.locator("i").count(), 0);
    assert.ok(await modal.evaluate(e=>e.scrollWidth<=e.clientWidth+1&&e.clientWidth<=innerWidth));
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Escape");
    await modal.waitFor({state:"hidden"});
    assert.equal(await page.locator(".noteBody").textContent(), text);
    assert.equal(await page.locator("#query").inputValue(), "#tax");
  }
  await page.setViewportSize({ width: 1400, height: 900 });
  await page.keyboard.press("Escape");
  assert.equal(await page.locator("#list button").count(), 180);
  const beforeClick=await page.locator(".noteBody").textContent();
  await page.locator("#detail .connection").first().click();
  assert.notEqual(await page.locator(".noteBody").textContent(),beforeClick);
  await page.locator("#focusButton").click();
  assert.ok(await page.locator(".vertex").count() <= 10);
  sample = bank(0);
  await page.locator("#refreshButton").click();
  await page.locator("#empty").waitFor();
  assert.equal(await page.locator(".vertex").count(), 0);
  assert.equal(await page.locator("#spin").isDisabled(),true);

  sample=bank(15);
  await page.locator("#refreshButton").click();
  await page.locator(".vertex").first().waitFor();
  await checkLabelMotion(page,t);
  const mobile=await browser.newPage({ viewport:{width:390,height:844},hasTouch:true,isMobile:true,reducedMotion:"reduce" });
  mobile.setDefaultTimeout(5000);
  mobile.on("pageerror",err=>errors.push(err.message));
  await mobile.route("**/*",fixture);
  await mobile.goto("http://127.0.0.1:7777/#fixture");
  await mobile.locator(".vertex").first().waitFor();
  const cdp=await mobile.context().newCDPSession(mobile);
  const touch=async (type,points=[])=>cdp.send("Input.dispatchTouchEvent",{
    type,touchPoints:points.map(([x,y],id)=>({x,y,id}))
  });
  const scene=mobile.locator("#scene");
  const point=await mobile.locator(".vertex").first().locator(".orbit").boundingBox();
  const current=await mobile.locator(".noteBody").textContent();
  await mobile.touchscreen.tap(point.x+point.width/2,point.y+point.height/2);
  assert.notEqual(await mobile.locator(".noteBody").textContent(),current);
  const saved=await mobile.locator(".noteBody").textContent();
  const prior=(await mobile.evaluate(metrics)).positions;
  const {y,height}=await mobile.locator("#stage").boundingBox();
  const center=y+height/2;
  await touch("touchStart",[[160,center]]);
  await touch("touchMove",[[254,center-40]]);
  await touch("touchEnd");
  assert.notDeepEqual((await mobile.evaluate(metrics)).positions,prior);
  assert.equal(await mobile.locator(".noteBody").textContent(),saved);
  await touch("touchStart",[[150,center],[230,center]]);
  await touch("touchMove",[[100,center],[280,center]]);
  await touch("touchEnd");
  assert.match(await scene.getAttribute("transform"),/scale\(2\.25\)/);
  assert.equal(await mobile.locator(".noteBody").textContent(),saved);
  await mobile.locator("#resetZoom").tap();
  assert.match(await scene.getAttribute("transform"),/scale\(1\)/);
  assert.equal(await mobile.evaluate(()=>window.scrollY),0);
  await mobile.close();
  assert.deepEqual(errors, []);
});
