import assert from "node:assert/strict";
import test from "node:test";
import { loadExtension } from "./load-extension.mjs";

test("only Windows Pi runtimes missing the libuv fix need a shutdown delay", () => {
  const { needsRpcShutdownDelay } = loadExtension("defaults", {
    "node:fs": {}, "node:path": {}, "@earendil-works/pi-coding-agent": {},
  });
  for (const version of ["22.19.0", "24.19.1", "25.9.0", "26.6.1"]) {
    assert.equal(needsRpcShutdownDelay("win32", version), true, version);
    assert.equal(needsRpcShutdownDelay("linux", version), false, version);
  }
  for (const version of ["24.20.0", "24.24.0", "26.7.0", "27.0.0"]) {
    assert.equal(needsRpcShutdownDelay("win32", version), false, version);
  }
});
