import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";

export function loadExtension(name, deps = {}) {
  const src = readFileSync(new URL("../extensions/" + name + ".ts", import.meta.url), "utf8");
  const js = ts.transpileModule(src, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const exports = {};
  new Function("require", "exports", js)(id => {
    assert.ok(deps[id], "unmocked import " + id);
    return deps[id];
  }, exports);
  return exports;
}
