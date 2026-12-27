import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";
import { DefaultResourceLoader, SettingsManager } from "@earendil-works/pi-coding-agent";

test("Pi accepts both palettes, distinguishes prompts from results and scrolls the active setting into view", async t => {
  const cwd = mkdtempSync(join(tmpdir(), "oppi-themes-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const env = process.env;
  process.env = { ...env, PI_CODING_AGENT_DIR: cwd, OPPI_SETTINGS_PATH: join(cwd, "settings.json"), OPPI_MEMORY_BACKEND: "hindsight", PI_OFFLINE: "1" };
  t.after(() => { process.env = env; });
  const loader = new DefaultResourceLoader({
    cwd, agentDir: cwd, settingsManager: SettingsManager.inMemory(),
    noSkills: true, noPromptTemplates: true, noContextFiles: true,
    additionalExtensionPaths: [fileURLToPath(new URL("../extensions/memory.ts", import.meta.url))],
    additionalThemePaths: [fileURLToPath(new URL("../themes", import.meta.url))],
  });
  await loader.reload();
  const { themes, diagnostics } = loader.getThemes();
  assert.deepEqual(diagnostics, []);
  for (const name of ["oppi-cyan", "oppi-cyan-light"]) {
    const theme = themes.find(t => t.name === name);
    assert.ok(theme, name);
    const fills = ["userMessageBg", "toolPendingBg", "toolSuccessBg", "toolErrorBg"];
    assert.equal(new Set(fills.map(color => theme.bg(color, "x"))).size, fills.length, name);
  }

  const { extensions, errors } = loader.getExtensions();
  assert.deepEqual(errors, []);
  const settings = extensions.find(ext => ext.commands.has("settings:oppi")).commands.get("settings:oppi");
  let panel;
  const terminal = { rows: 20 };
  const ui = { custom: async create => {
    panel = create({ terminal, requestRender() {} }, themes[0], {}, () => {});
  }};
  await settings.handler("memory", { cwd, ui });
  const selected = () => {
    const lines = panel.render(60);
    assert.ok(lines.length <= terminal.rows - 2);
    return stripVTControlCharacters(lines.join("\n")).split("\n").find(line => line.startsWith("│ › "));
  };
  assert.match(selected(), /› Guided setup/);
  panel.handleInput("h");
  panel.handleInput("h");
  assert.match(selected(), /› Auto-compact/);
  for (let i = 0; i < 11; i++) panel.handleInput("j");
  assert.match(selected(), /› Quiet startup/);
  terminal.rows = 13;
  assert.match(selected(), /› Quiet startup/);
});
