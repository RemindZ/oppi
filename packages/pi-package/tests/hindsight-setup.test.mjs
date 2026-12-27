import test from "node:test";
import assert from "node:assert/strict";
import { loadExtension } from "./load-extension.mjs";
import * as tui from "@earendil-works/pi-tui";

function session({ local = false, previous, permission = "default", confirm = true, fail = false, mode = "tui" } = {}) {
  let prefs = { enabled: false, taskStartRecall: true, startupRecall: false, hindsightCapture: false, ...previous };
  const writes = [], ops = [], steps = [], messages = [];
  const { HindsightControls } = loadExtension("lib/hindsight-controls", {
    "@earendil-works/pi-tui": tui,
    "../permissions": { readPermissionConfig: () => ({mode: permission}) },
    "./hindsight.mjs": {
      memoryBackend: () => "hindsight",
      connectionId: () => "here",
      endpointLabel: () => local ? "http://127.0.0.1:8888" : "https://memory.example",
      HindsightSession: class {
        async run(op, data) {
          ops.push([op, data]);
          if (fail) throw new Error("offline");
          return {memoryCount: 0, pinnedCount: 0};
        }
        close() {}
      },
      manageHindsight: async (cwd, action, parts) => {
        ops.push([action, ...parts]);
        return JSON.stringify({ models: [{ provider:"gemini", id:"flash", suggested:true }] });
      },
    },
  });
  const control = new HindsightControls(() => prefs, value => writes.push(prefs = value), () => {}, () => {});
  const ctx = { cwd:"sample", mode, ui: {
    select: async (title, items) => {
      steps.push(items);
      return items.find(item => item.startsWith("gemini")) ?? items[0];
    },
    custom: async create => {
      let result;
      const theme = { bg: (_, text) => text, fg: (_, text) => text };
      const box = create({terminal:{rows:10},requestRender(){}}, theme, {}, ok => result = ok);
      for (let i = 0; i < 10 && result === undefined; ++i) {
        const view = box.render(46);
        assert.ok(view.length <= 8 && view.every(line => tui.visibleWidth(line) <= 46));
        assert.match(view.at(-1), /Esc cancel/);
        box.handleInput(confirm ? "\r" : "\x1b");
        if (view.at(-1).includes("Enter more") && confirm) assert.equal(result, undefined);
      }
      assert.equal(result, confirm);
      return result;
    },
    notify: text => messages.push(text),
  }};
  return { writes, ops, steps, messages, run: () => control.command(ctx, "setup") };
}

test("guided install uses the native model catalog and only acts after review", async () => {
  const s = session({local:true});
  await s.run();
  assert.deepEqual(s.ops, [["model","--json"], ["model","gemini","flash"], ["model","gemini","flash","--yes"],
    ["status",undefined], ["extraction",{mode:"facts", confirmed:true}]]);
  assert.deepEqual(s.writes, [{enabled:true, taskStartRecall:true, startupRecall:false, hindsightConnection:"here", hindsightCapture:true}]);
  for (const options of [{confirm:false}, {permission:"read-only"}]) {
    const cancelled = session({local:true,...options});
    await cancelled.run();
    assert.deepEqual(cancelled.ops, [["model","--json"], ["model","gemini","flash"]]);
    assert.deepEqual(cancelled.writes, []);
  }
});

test("hosted setup preserves manual saving, never invokes Docker and leaves failed checks unlinked", async () => {
  const s = session({previous:{hindsightConnection:"here"}});
  await s.run();
  assert.equal(s.writes[0].hindsightCapture, false);
  assert.deepEqual(s.ops, [["status",undefined]]);
  const error = session({fail:true});
  await error.run();
  assert.deepEqual(error.writes, []);
  assert.match(error.messages[0], /offline/);
  const rpc = session({mode:"rpc"});
  await rpc.run();
  assert.deepEqual(rpc.steps, []);
  assert.deepEqual(rpc.writes, []);
  assert.deepEqual(rpc.ops, [["status",{includeVersion:true}]]);
});
