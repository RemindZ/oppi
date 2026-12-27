import assert from "node:assert/strict";
import test from "node:test";
import * as os from "node:os";
import * as path from "node:path";
import { Type } from "typebox";
import { loadExtension } from "./load-extension.mjs";

function imageTool(t, provider, response) {
  const keys = ["OPENAI_API_KEY", "OPPI_IMAGE_API_KEY", "OPENAI_BASE_URL", "OPPI_IMAGE_API_BASE_URL"];
  for (const key of keys) {
    const saved = process.env[key];
    delete process.env[key];
    t.after(() => { if (saved === undefined) delete process.env[key]; else process.env[key] = saved; });
  }
  const requests = [], lookups = [], updates = [];
  const original = globalThis.fetch;
  globalThis.fetch = async (url, options) => {
    requests.push({ url, options });
    return response ?? new Response('{"error":{"message":"untrusted provider response"}}', { status: 401 });
  };
  t.after(() => { globalThis.fetch = original; });
  let tool;
  const extension = loadExtension("image-gen", {
    "node:fs/promises": { stat: async () => ({isFile: () => true, size: 2}), readFile: async () => Buffer.from([8, 1, 2, 9]).subarray(1, 3), mkdir() {}, writeFile() {} }, "node:path": path, "node:os": os, "typebox": { Type },
    "@earendil-works/pi-tui": {}, "./prompt-variant": { readPromptVariantSurface: () => ({text:"test"}) },
  });
  extension.default({ registerTool: t => { tool = t; } });
  const ctx = { cwd: process.cwd(), model: { provider, id: "local" }, modelRegistry: {
    isUsingOAuth: () => provider === "openai-codex",
    async getApiKeyForProvider(name) {
      lookups.push(name);
      const data = Buffer.from(JSON.stringify({"https://api.openai.com/auth":{chatgpt_account_id:"fixture"}})).toString("base64url");
      return name === "openai-codex" ? "test." + data + ".fixture" : "fixture-api-only";
    }
  } };
  const run = args => tool.execute("test", { prompt: "local fixture", ...args }, undefined, event => updates.push(event), ctx);
  return { run, ctx, lookups, requests, updates, schema: tool.parameters };
}

test("a failed Codex image call never retries against a paid key", async t => {
  const {run, lookups, requests, updates, schema} = imageTool(t, "openai-codex");
  process.env.OPPI_IMAGE_API_KEY = "fixture-dedicated";
  await assert.rejects(run({}), err => /401/.test(err.message) && !/untrusted/.test(err.message));
  assert.deepEqual(lookups, ["openai-codex"]);
  assert.equal(requests.length, 1);
  assert.equal(requests[0].options.headers.get("originator"), "oppi");
  assert.equal(requests[0].options.redirect, "error");
  assert.ok(updates.length && updates.every(e => Object.hasOwn(e, "details")));
  assert.deepEqual(schema.properties.backend.enum, ["auto", "codex_native", "image_api"]);
  await assert.rejects(run({n:2}), /API billing/);
  assert.equal(requests.length, 1);
});

test("Pi image billing follows the active provider and isolates a dedicated endpoint", async t => {
  const {run, ctx, lookups, requests} = imageTool(t, "openai");
  await assert.rejects(run({}), /401/);
  assert.deepEqual(lookups, ["openai"]);
  assert.equal(requests[0].options.headers.Authorization, "Bearer fixture-api-only");
  await assert.rejects(run({backend:"codex_native"}), /Codex/);
  process.env.OPENAI_BASE_URL = "https://separate.invalid/v1";
  await assert.rejects(run({}), /OPPI_IMAGE_API/);
  ctx.model.provider = "anthropic";
  delete process.env.OPENAI_BASE_URL;
  process.env.OPENAI_API_KEY = "fixture-unrelated";
  await assert.rejects(run({backend:"image_api"}), /OPPI_IMAGE_API_KEY/);
  assert.equal(requests.length, 1);
  process.env.OPPI_IMAGE_API_KEY = "fixture-dedicated";
  process.env.OPPI_IMAGE_API_BASE_URL = "http://example.invalid/v1";
  await assert.rejects(run({backend:"image_api"}), /HTTPS/);
  process.env.OPPI_IMAGE_API_BASE_URL = "http://127.0.0.1:8080/v1/";
  await assert.rejects(run({backend:"image_api"}), /401/);
  assert.equal(requests.length, 2);
  assert.equal(requests[1].url, "http://127.0.0.1:8080/v1/images/generations");
  assert.equal(requests[1].options.headers.Authorization, "Bearer fixture-dedicated");
  assert.deepEqual(lookups, ["openai"]);
});

test("a streamed error stops without copying private provider details", async t => {
  const reply = new Response('data: {"type":"response.failed","response":{"error":{"message":"private"}}}\n\n');
  const {run, requests} = imageTool(t, "openai-codex", reply);
  await assert.rejects(run({}), err => /rejected/.test(err.message) && !/private/.test(err.message));
  assert.equal(requests.length, 1);
});

test("an edit sends only the selected input bytes and reports the API source", async t => {
  const {run, requests} = imageTool(t, "openai", new Response('{"data":[{"b64_json":"AQI="}]}'));
  const result = await run({images:["input.png"], overwrite:true});
  assert.equal(result.details.backend, "image_api");
  assert.equal(requests.length, 1);
  assert.equal(requests[0].options.redirect, "error");
  const part = requests[0].options.body.get("image");
  assert.deepEqual([...new Uint8Array(await part.arrayBuffer())], [1, 2]);
});
