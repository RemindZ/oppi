import { CombinedAutocompleteProvider } from "@earendil-works/pi-tui";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import ts from "typescript";

function loadExtension(name, deps = {}) {
  const src = readFileSync(new URL("../extensions/" + name + ".ts", import.meta.url), "utf8");
  const js = ts.transpileModule(src, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const exports = {};
  new Function("require", "exports", js)(id => {
    assert.ok(deps[id], "unmocked import " + id);
    return deps[id];
  }, exports);
  return exports;
}

function withRouting(current) {
  const handlers = {};
  const register = loadExtension("enter-routing", {
    "@earendil-works/pi-tui": {}, "./prompt-variant": {},
  }).default;
  register({ on(name, fn) { handlers[name] = fn; } });
  let provider = current;
  handlers.session_start({}, { hasUI: true, ui: {
    setStatus() {}, onTerminalInput() {},
    addAutocompleteProvider(wrap) { provider = wrap(current); },
  } });
  return provider;
}

test("Pi completes the shortest slash prefix and preserves arguments and cursor position", async () => {
  const values = ["startup-recall off", "startup-recall on", "status", "start"];
  const commands = ["memory-maintenance", "memory", "mem"].map(name => ({
    name, getArgumentCompletions: text => values.filter(value => value.startsWith(text))
      .map(value => ({ value, label: value })),
  }));
  const provider = withRouting(new CombinedAutocompleteProvider(commands, process.cwd()));
  const get = text => provider.getSuggestions([text], 0, text.length, { signal: new AbortController().signal });
  for (const prefix of ["/memory sta", "/memory start"]) {
    const { items, prefix: match } = await get(prefix);
    assert.equal(items[0].value, "start");
    assert.equal(items.at(-1).value, "startup-recall off");
    const result = provider.applyCompletion([prefix + " more"], 0, prefix.length, items[0], match);
    assert.deepEqual(result.lines, ["/memory start more"]);
    assert.equal(result.cursorCol, "/memory start".length);
  }
  assert.equal((await get("/me")).items[0].value, "mem");
  assert.deepEqual((await get("/memory ")).items.map(item => item.value), values);
});

test("Pi preserves file results, ties and fuzzy ranking after the literal matches", async () => {
  const original = ["list", "synced", "stop", "step", "x", "s"].map(value => ({ value, label: value }));
  const result = { prefix: "s", items: original };
  const provider = withRouting({ getSuggestions: () => result, shouldTriggerFileCompletion: () => false });
  const get = (text, force = false) => provider.getSuggestions([text], 0, text.length, { force });
  assert.deepEqual((await get("/tool s")).items.map(i => i.value), ["s", "stop", "step", "synced", "list", "x"]);
  assert.equal(original[0].value, "list");
  assert.equal(await get("/tool s", true), result);
  assert.equal(await get("text s"), result);
  assert.equal(await get("/tool @s"), result);
  result.prefix = "@s";
  assert.equal(await get("/tool @s"), result);
  assert.equal(provider.shouldTriggerFileCompletion([""], 0, 0), false);
});
