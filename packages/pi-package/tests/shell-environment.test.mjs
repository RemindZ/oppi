import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { shellEnvironment } from "../extensions/lib/shell-environment.mjs";

test("Pi shell removes provider and cloud credentials without changing the parent", () => {
  const kept = { Path: "tools", OPPI: "1", LANG: "en_US.UTF-8", OPENAI_MODEL: "sample" };
  const names = ["oppi_image_api_key", "OPPI_SERVER_AUTH_TOKEN", "HINDSIGHT_API_KEY", "AWS_SECRET_ACCESS_KEY",
    "AZURE_CLIENT_SECRET", "GOOGLE_APPLICATION_CREDENTIALS", "ANTHROPIC_IDENTITY_TOKEN_FILE",
    "OPPI_WINDOWS_SANDBOX_PASSWORD", "OPPI_HOPPI_SYNC_PASSPHRASE"];
  for (const id of ["pi", "omp"]) {
    const file = new URL("../../../crates/oppi-protocol/src/" + id + "-providers.json", import.meta.url);
    for (const p of Object.values(JSON.parse(readFileSync(file, "utf8")))) names.push(p.env, ...(p.aliases ?? []));
  }
  const parent = { ...kept, ...Object.fromEntries(names.filter(Boolean).map(name => [name, "fixture"])) };
  assert.deepEqual(shellEnvironment(parent), kept);
  assert.equal(parent.oppi_image_api_key, "fixture");
});
