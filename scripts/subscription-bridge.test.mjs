// Real OPPi binaries, synthetic client executables and accounts. No real CLI or network.
import test from "node:test";
import assert from "node:assert/strict";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const suffix = process.platform === "win32" ? ".exe" : "";
const shell =
  process.env.OPPI_SHELL_BIN || resolve("target/debug/oppi-shell" + suffix);
const server =
  process.env.OPPI_SERVER_BIN || resolve("target/debug/oppi-server" + suffix);

test("OPPi subscription clients", { timeout: 180000 }, async (t) => {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "oppi-plans-")));
  const project = join(root, "Example Ω");
  mkdirSync(project);
  t.after(() => rmSync(root, { recursive: true, force: true }));
  writeFileSync(join(project, "note.txt"), "only-the-project-knows");
  const agent = join(root, "agent");
  mkdirSync(agent);
  const local = join(root, "claude" + suffix);
  // A real executable is required on Windows. The Rust client deliberately ignores shell shims.
  execFileSync("rustc", ["--edition=2021", "-o", local, "-"], {
    input:
      'fn main(){let status=std::process::Command::new(env!("FIXTURE_NODE")).arg(env!("FIXTURE_SCRIPT")).args(std::env::args_os()).status().unwrap();std::process::exit(status.code().unwrap_or(1));}',
    env: {
      ...process.env,
      FIXTURE_NODE: process.execPath,
      FIXTURE_SCRIPT: fileURLToPath(
        new URL("./fixtures/subscription-client.mjs", import.meta.url),
      ),
    },
    windowsHide: true,
  });
  for (const name of [
    "agy",
    "muse",
    "kimi",
    "grok",
    "vibe-acp",
    "copilot",
    "kiro-cli",
    "glab",
  ])
    copyFileSync(local, join(root, name + suffix));
  const env = {
    PATH: root,
    // The local stand-in has no publisher. Trust only the exact binary we just built.
    OPPI_CLAUDE_CODE_SHA256: createHash("sha256").update(readFileSync(local)).digest("hex"),
    HOME: root,
    USERPROFILE: root,
    APPDATA: root,
    LOCALAPPDATA: root,
    TEMP: root,
    TMP: root,
    TMPDIR: root,
    OPPI_HOME: root,
    OPPI_AGENT_DIR: agent,
    PI_CODING_AGENT_DIR: agent,
    OPPI_RUNTIME_STORE_DIR: join(root, "state"),
    OPPI_ROLE_PROFILES_PATH: join(agent, "settings.json"),
    OPPI_NO_ANIMATION: "1",
    OPPI_UPDATE_CHECK: "0",
    PI_OFFLINE: "1",
    OPPI_HINDSIGHT_URL: "http://127.0.0.1:1",
    OPPI_TEST_TOKEN: "fixture-secret",
    META_API_KEY: "fixture-secret",
    KIMI_API_KEY: "fixture-secret",
    KIRO_API_KEY: "fixture-secret",
    XAI_API_KEY: "fixture-secret",
    ANTHROPIC_API_KEY: "fixture-secret",
    GEMINI_API_KEY: "fixture-secret",
    MISTRAL_API_KEY: "fixture-secret",
    COPILOT_GITHUB_TOKEN: "fixture-secret",
    GITLAB_TOKEN: "fixture-secret",
    GITLAB_ACCESS_TOKEN: "fixture-secret",
    OAUTH_TOKEN: "fixture-secret",
    CI_JOB_TOKEN: "fixture-secret",
    GITLAB_API_HOST: "not-an-authorized-host.invalid",
    GLAB_API_PROTOCOL: "http",
    GLAB_DEBUG: "true",
    GLAB_SKIP_TLS_VERIFY: "true",
    COPILOT_PROVIDER_BASE_URL: "http://127.0.0.1:1",
    COPILOT_PROVIDER_API_KEY: "fixture-secret",
    GH_TOKEN: "fixture-secret",
    GITHUB_TOKEN: "fixture-secret",
    ANTHROPIC_BASE_URL: "http://127.0.0.1:1",
    GOOGLE_GEMINI_BASE_URL: "http://127.0.0.1:1",
  };
  for (const key of [
    "SystemRoot",
    "windir",
    "SystemDrive",
    "ComSpec",
    "PATHEXT",
    "OS",
  ])
    if (process.env[key]) env[key] = process.env[key];
  const calls = join(root, "calls"),
    state = join(root, "fixture-state");
  function run(mode, args, input = "", ok = true, overrides = {}) {
    writeFileSync(state, mode);
    writeFileSync(calls, "");
    const result = spawnSync(shell, ["--server", server, ...args], {
      cwd: project,
      env: { ...env, ...overrides },
      timeout: 20000,
      windowsHide: true,
      encoding: "utf8",
      input,
    });
    if (result.error)
      throw new Error(mode + " " + readFileSync(calls, "utf8"), {
        cause: result.error,
      });
    const output = result.stdout + result.stderr;
    assert.doesNotMatch(output, /NOT-FOR-CHAT|fixture-secret|OPPI_CALLS/);
    const log = readFileSync(calls, "utf8");
    // A broken stand-in must never satisfy a test that expects OPPi to refuse a request.
    assert.doesNotMatch(log, /fixture failure/, mode + " " + log);
    assert.equal(
      result.status === 0,
      ok,
      mode + " " + log + "\n" + output.slice(-2200),
    );
    assert.deepEqual(
      readdirSync(root).filter((n) => n.startsWith("oppi-bridge-")),
      [],
      mode + " client folder was left behind",
    );
    return { log, output };
  }
  await t.test(
    "GitLab CLI keeps account credentials in the client and stops on a refused grant",
    () => {
      const { output, log } = run(
        "ready",
        ["--mock", "--line"],
        [
          "/login subscription gitlab status",
          "/login subscription gitlab",
          "/model refresh",
          "/model duo-chat-gpt-5-2",
          "/usage",
          "/logout subscription gitlab",
          "/provider status",
          "/exit",
          "",
        ].join("\n"),
      );
      assert.match(log, /status/);
      assert.match(output, /GitLab Duo/);
      assert.match(output, /duo-chat-gpt-5-2/);
      assert.match(output, /Disconnected/);
      const denied = run(
        "rejected",
        ["--provider", "glab", "--json", "Check my note"],
        "",
        false,
      );
      assert.match(denied.log, /grant refused/);
      assert.match(denied.output, /could not obtain Duo access/);
      for (const mode of ["plaintext", "expired"]) {
        const fail = run(
          mode,
          [
            "--provider",
            "gitlab-duo",
            "--auth",
            "bridge",
            "--json",
            "Check my note",
          ],
          "",
          false,
        );
        assert.match(fail.log, /keyring/);
        assert.doesNotMatch(fail.log, /grant|login/);
      }
    },
  );
  for (const [id, provider, model, plan, alias] of [
    ["claude", "anthropic", "sonnet", "Claude.ai", "claude-subscription"],
    [
      "google",
      "google",
      "gemini-3.8-flash-medium",
      "Antigravity",
      "gemini-subscription",
    ],
    ["meta", "meta", "muse-spark-1.3", "Muse Code", "muse-code"],
    ["kimi", "kimi-code-global", "k3", "Kimi Code", "kimi-subscription"],
    ["kimi-cn", "kimi-coding", "k3", "Kimi Code", "kimi-cn-subscription"],
    ["grok", "xai", "grok-4.7", "Grok", "grok-subscription"],
    ["vibe", "mistral", "mistral-large-4-0", "Vibe", "mistral-vibe"],
    ["kiro", "kiro", "claude-sonnet-5.5", "Kiro", "kiro-cli"],
    [
      "copilot-cli",
      "github-copilot",
      "gpt-5.3-codex",
      "Copilot",
      "copilot-cli",
    ],
  ]) {
    await t.test(
      id + " login, discovery, model, tools, usage and disconnect",
      () => {
        writeFileSync(
          env.OPPI_ROLE_PROFILES_PATH,
          JSON.stringify({ oppi: { memory: { enabled: false } } }),
        );
        const { output, log } = run(
          "rotate",
          ["--mock", "--line"],
          [
            "/login subscription " + id + " status",
            "/login subscription " + id,
            "/model refresh",
            "/model " + model,
            "/permissions read-only",
            "Check my note",
            "/usage",
            "/logout subscription " + id,
            "/provider status",
            "/exit",
            "",
          ].join("\n"),
        );
        assert.match(log, /models/);
        assert.equal(
          log.split("turn " + model).length,
          id === "google" || id === "kiro" ? 2 : 3,
          log,
        );
        if (id === "google" || id === "kiro") assert.match(log, /mcp result/);
        if (id === "kiro") assert.match(log, /session\/delete/);
        assert.equal(readFileSync(state, "utf8"), "renewed");
        assert.match(output, /Verified reply/);
        assert.match(output, /38 tokens|total=38/);
        if (id === "google" || id === "kiro") {
          assert.match(output, /38 tokens · ↑24 ↓14/);
          assert.match(output, /total=38 input=24 output=14 providerCalls=1/);
          assert.doesNotMatch(output, /tokens \(partial\)|2 calls/);
        }
        assert.ok(output.includes(plan));
        assert.match(output, /Disconnected/);
        assert.doesNotMatch(
          output,
          /Claude Console API billing|Gemini API billing/,
        );
        if (id === "google") {
          assert.match(output, /72% remaining/);
          assert.match(output, /17 remaining/);
        }
        if (id === "meta") assert.match(output, /5h 83% left · week 54% left/);
        if (id === "claude") {
          assert.match(log, /replayed/);
          assert.equal(log.match(/plan usage/g)?.length, 1);
          assert.match(output, /5h 74% left reset=2h\d+m/);
          assert.match(output, /week 39% left reset=4d \d+h/);
          assert.match(output, /Opus week 19% left/);
          assert.match(output, /Usage credits (?:on · )?\$2\.35 of \$10\.00/);
          assert.doesNotMatch(output, /1001\.56/);
        }
        if (id === "copilot-cli") assert.match(output, /2\.50 AI credits/);
        if (id === "vibe") assert.match(log, /checked fallback/);
      },
    );
    await t.test(
      id + " startup reuses only the selected subscription and model",
      () => {
        writeFileSync(
          env.OPPI_ROLE_PROFILES_PATH,
          JSON.stringify({
            oppi: {
              memory: { enabled: false },
              startupProvider: { id: provider, authSource: "bridge" },
              ["defaultModel." + provider + ".bridge"]: model,
            },
          }),
        );
        const { output, log } = run("ok", ["--json", "Check my note"]);
        assert.equal(
          log.split("turn " + model).length,
          id === "google" || id === "kiro" ? 2 : 3,
          log,
        );
        if (id === "google" || id === "kiro") assert.match(log, /mcp result/);
        if (id === "kiro") assert.match(log, /session\/delete/);
        assert.match(output, /Verified reply/);
        assert.match(output, /"authSource":"bridge"/);
        assert.match(output, /"billing":"subscription"/);
        assert.doesNotMatch(output, /estimatedCostUsd/);
      },
    );
    if (["claude", "google", "kiro"].includes(id)) {
      await t.test(id + " keeps history and meters each task after tool calls", () => {
        const { output, log } = run(
          "history",
          ["--provider", alias, "--model", model, "--line"],
          "/permissions read-only\nCheck my note\nCheck again\n/usage\n/exit\n",
        );
        assert.match(log, /verified history/);
        const calls = id === "claude" ? 4 : 2;
        assert.equal(log.split("turn " + model).length - 1, calls, log);
        assert.ok(output.includes("total=76 input=48 output=28 providerCalls=" + calls));
        assert.doesNotMatch(output, /tokens \(partial\)/);
      });
    }
    await t.test(
      id + " OPPi approves or refuses writes before the client continues",
      () => {
        const args = ["--provider", alias, "--model", model, "--line"];
        for (const mode of ["deny", "read-only", "approve"]) {
          const name = join(project, mode + ".txt");
          if (existsSync(name)) rmSync(name);
          const command = mode === "read-only" ? "" : "/" + mode + "\n";
          const { output, log } = run(
            mode,
            args,
            "/permissions " +
              (mode === "read-only" ? mode : "default") +
              "\nCreate a file\n" +
              command +
              "/exit\n",
          );
          assert.equal(
            existsSync(name),
            mode === "approve",
            log + "\n" + output.slice(-800),
          );
          if (mode === "approve")
            assert.equal(readFileSync(name, "utf8"), "only-if-authorized");
          if (mode === "deny") {
            assert.match(output, /denied approval-\d+/);
            assert.doesNotMatch(output, /Verified reply/);
          } else
            assert.match(
              output,
              /Verified reply/,
              log + "\n" + output.slice(-800),
            );
          assert.equal(
            log.split("turn " + model).length,
            id === "google" || id === "kiro" || mode === "deny" ? 2 : 3,
            log,
          );
        }
      },
    );
    if (id === "vibe" || id === "copilot-cli")
      await t.test(id + " confirms the requested effort before sending", () => {
        const { output, log } = run("ok", [
          "--provider",
          alias,
          "--model",
          model,
          "--effort",
          "low",
          "Check my note",
        ]);
        assert.match(output, /Verified reply/);
        assert.match(log, /effort low/);
      });
    await t.test(
      id + " never falls through to an API key or runs a partial tool call",
      () => {
        const args = ["--provider", alias, "--model", model, "Check my note"];
        for (const mode of [
          "expired",
          "api",
          "truncated",
          "foreign",
          "overage",
          ...(id === "meta" ? ["change-billing", "mid-overage"] : []),
          ...(id === "kiro"
            ? [
                "wrong-model",
                "unrestricted",
                "native-tools",
                "other-mcp",
                "collect",
              ]
            : []),
          ...(id === "google"
            ? ["bad-quota", "usage-key", "usage-cloud"]
            : id === "claude"
              ? ["unlisted", "extra-frame"]
              : []),
          ...(id === "vibe"
            ? ["unrestricted", "wrong-error", "wrong-model"]
            : id === "copilot-cli"
              ? [
                  "unrestricted",
                  "wrong-model",
                  "old-client",
                  "change-mode",
                  "change-billing",
                ]
              : []),
          ...(id.startsWith("kimi")
            ? ["wrong-region", "wrong-model", "invalid-refresh"]
            : []),
        ]) {
          const { output, log } = run(mode, args, "", false);
          assert.doesNotMatch(output, /Verified reply|only-the-project-knows/);
          assert.ok(log.includes("status"), log);
          assert.ok(log.split("turn ").length <= 2, log);
          if (
            [
              "expired",
              "wrong-region",
              "wrong-model",
              "invalid-refresh",
              "usage-key",
              "usage-cloud",
              "bad-quota",
              "unrestricted",
              "native-tools",
              "other-mcp",
              "collect",
              "wrong-error",
              "old-client",
            ].includes(mode) ||
            (mode === "api" && id !== "google") ||
            (mode === "overage" && id === "meta")
          )
            assert.doesNotMatch(log, /turn /);
        }
        if (id === "google") {
          const denied = run(
            "usage-cloud",
            ["--mock", "--line"],
            "/login subscription google status\n/exit\n",
            false,
          );
          assert.match(denied.output, /different billing source/);
          assert.doesNotMatch(denied.log, /turn |models/);
        }
        if (id === "copilot-cli" || id === "google") {
          const settings =
            id === "google"
              ? join(
                  root,
                  ".oppi",
                  "antigravity",
                  ".gemini",
                  "antigravity-cli",
                  "settings.json",
                )
              : join(root, ".oppi", "copilot", "settings.json");
          mkdirSync(resolve(settings, ".."), { recursive: true });
          for (const data of id === "google"
            ? [{ modelProvider: "gemini" }]
            : [
                { hooks: {} },
                { modelProviderId: "custom" },
                { storeTokenPlaintext: true },
              ]) {
            writeFileSync(settings, JSON.stringify(data));
            assert.equal(run("ok", args, "", false).log, "");
          }
          rmSync(settings);
        }
        const bin =
          id === "kiro"
            ? "kiro-cli"
            : id === "google"
              ? "agy"
              : id.startsWith("kimi")
                ? "kimi"
                : id === "meta"
                  ? "muse"
                  : id === "vibe"
                    ? "vibe-acp"
                    : id === "copilot-cli"
                      ? "copilot"
                      : id;
        copyFileSync(local, join(project, bin + suffix));
        assert.equal(run("ok", args, "", false, { PATH: project }).log, "");
        assert.equal(
          run("ok", args, "", false, {
            TMP: project,
            TEMP: project,
            TMPDIR: project,
          }).log,
          "",
        );
        if (id === "claude")
          assert.equal(
            run("ok", args, "", false, { CLAUDE_CONFIG_DIR: project }).log,
            "",
          );
        assert.equal(
          run(
            "ok",
            ["--provider", alias, "--auth", "env", "invalid"],
            "",
            false,
          ).log,
          "",
        );
        assert.equal(
          run(
            "ok",
            ["--provider", alias, "--api-key-env", "GEMINI_API_KEY", "invalid"],
            "",
            false,
          ).log,
          "",
        );
        assert.equal(
          run(
            "ok",
            ["--provider", alias, "--model", "--unsafe", "invalid"],
            "",
            false,
          ).log,
          "",
        );
      },
    );
  }
  await t.test("Claude and Grok stop before replaying a tool result to another account", () => {
    for (const [provider, model, mode] of [
      ["claude-subscription", "sonnet", "switch-user"],
      ["claude-subscription", "sonnet", "switch-org"],
      ["grok-subscription", "grok-4.7", "switch-user"],
    ]) {
      const { output, log } = run(mode, ["--provider", provider, "--model", model, "Check my note"], "", false);
      assert.match(output, /changed/i);
      assert.equal(log.split("turn " + model).length, 2, log);
      assert.doesNotMatch(log, /replayed/);
      assert.match(output, /only-the-project-knows/);
      assert.doesNotMatch(output, /Verified reply/);
    }
  });
  await t.test("Claude effort follows the signed-in model inventory across refresh, selection and retries", () => {
    const { output, log } = run("rotate", ["--mock", "--line"], [
      "/login subscription claude",
      "/model refresh",
      "/model haiku",
      "/effort",
      "/effort max",
      "/effort xhigh",
      "/permissions read-only",
      "Check my note",
      "/exit",
      "",
    ].join("\n"), true, { OPPI_ROLE_PROFILES_PATH: join(root, "claude-effort.json") });
    assert.match(output, /Available\s+low, medium, xhigh/);
    assert.match(output, /does not support max effort/);
    assert.match(output, /Effort set to XHigh/i);
    assert.doesNotMatch(output, /not-an-effort/);
    assert.equal(log.split("effort xhigh").length, 3, log);
    assert.match(log, /replayed/);
  });
  await t.test("Muse still works when the response omits optional allowance details", () => {
    const { output } = run("no-allowance", ["--provider", "muse-code", "--model", "muse-spark-1.3", "Check my note"]);
    assert.match(output, /Verified reply/);
  });
  await t.test("Claude usage stays read-only and reports missing meters without guessing", () => {
    const { output, log } = run("no-meters", ["--mock", "--line"],
      "/login subscription claude\n/usage\n/exit\n");
    assert.match(log, /plan usage/);
    assert.doesNotMatch(log, /turn |replayed/);
    assert.match(output, /Claude Code did not report plan limits/);
    assert.doesNotMatch(output, /\d+% left/);
  });
  await t.test("Claude pins the selected executable before checking credentials", () => {
    const inspection = run("ok", ["--mock", "--line"], "/login claude check\n/exit\n");
    assert.match(inspection.output, /Client check passed/);
    assert.equal(inspection.log, "");
    const rejected = run("ok", ["--mock", "--line"], "/login claude check\n/exit\n", false, {
      OPPI_CLAUDE_CODE_SHA256: "0".repeat(64),
    });
    assert.match(rejected.output, /OPPI_CLAUDE_CODE_SHA256 must match/);
    assert.equal(rejected.log, "");
    const args = ["--provider", "claude-subscription", "--model", "sonnet", "--json", "Check my note"];
    const inside = join(project, "claude" + suffix);
    copyFileSync(local, inside);
    for (const overrides of [
      { OPPI_CLAUDE_CODE_CLI: "claude" + suffix },
      { OPPI_CLAUDE_CODE_CLI: join(root, "unavailable", "claude" + suffix) },
      { OPPI_CLAUDE_CODE_CLI: inside },
      { OPPI_CLAUDE_CODE_CLI: join(root, "agy" + suffix) },
      { OPPI_CLAUDE_CODE_SHA256: "0".repeat(64) },
      { OPPI_CLAUDE_CODE_SHA256: "invalid" },
      ...(process.platform === "win32" ? [{ OPPI_CLAUDE_CODE_SHA256: undefined }] : []),
    ]) {
      const { log, output } = run("ok", args, "", false, overrides);
      assert.equal(log, "");
      assert.match(output, /OPPI_CLAUDE_CODE_|signature/);
    }
    const explicit = { OPPI_CLAUDE_CODE_CLI: local, PATH: project };
    const chosen = run("ok", args, "", true, explicit);
    assert.match(chosen.log, /turn sonnet/);
    assert.match(chosen.output, /Verified reply/);
  });
  await t.test("Claude.ai named plans bind sign-in, discovery, replay and logout to the selected profile", () => {
    const plan = (name) => join(root, ".oppi", "claude-plan-" + name);
    const personal = join(root, "unrelated-claude");
    for (const dir of [personal, plan("home"), plan("work")]) {
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, "owner.txt"), "kept");
    }
    const explicit = { CLAUDE_CONFIG_DIR: personal };
    const { output, log } = run("rotate", ["--mock", "--line"], [
      "/login subscription claude --name work status",
      "/login subscription claude --name work",
      "/model refresh",
      "/model haiku",
      "/logout subscription claude --name home",
      "/permissions read-only",
      "Check my note",
      "/usage",
      "/logout subscription claude --name work",
      "/provider status",
      "/exit",
      "",
    ].join("\n"), true, explicit);
    assert.match(log, /models/);
    assert.match(log, /replayed/);
    assert.equal(log.split("turn haiku").length, 3, log);
    assert.doesNotMatch(log, /profile (?!claude-plan-work)/);
    assert.ok(log.match(/profile claude-plan-work/g).length >= 5, log);
    assert.match(output, /@work/);
    assert.match(output, /38 tokens[^\n]*Claude\.ai plan/);
    assert.doesNotMatch(output, /cost unavailable/);
    assert.match(output, /not active/);
    assert.match(output, /Verified reply/);
    assert.match(output, /Disconnected/);
    assert.doesNotMatch(output, /Claude Console API billing|unrelated-claude/);
    assert.equal(readFileSync(state, "utf8"), "renewed");
    const file = env.OPPI_ROLE_PROFILES_PATH;
    writeFileSync(file, JSON.stringify({ oppi: {
      memory: { enabled: false },
      startupProvider: { id: "anthropic", authSource: { "bridge-profile": "home" } },
      "defaultModel.anthropic.bridge:home": "haiku",
      "defaultModel.anthropic.bridge:work": "sonnet",
      "defaultModel.anthropic.bridge": "opus",
    } }));
    const saved = run("ok", ["--json", "Check my note"], "", true, explicit);
    assert.match(saved.output, /Verified reply/);
    assert.match(saved.output, /"authSource":"bridge:home"/);
    assert.match(saved.output, /"billing":"subscription"/);
    assert.doesNotMatch(saved.output, /estimatedCostUsd/);
    assert.match(saved.log, /profile claude-plan-home/);
    assert.doesNotMatch(saved.log, /profile (?!claude-plan-home)|turn (sonnet|opus)/);
    assert.equal(saved.log.split("turn haiku").length, 3);
    const args = ["--provider", "claude-subscription", "--auth", "bridge:work", "--model", "sonnet", "--json", "Check my note"];
    const chosen = run("ok", args, "", true, explicit);
    assert.match(chosen.log, /profile claude-plan-work/);
    assert.match(chosen.output, /"authSource":"bridge:work"/);
    assert.doesNotMatch(chosen.log, /profile (?!claude-plan-work)/);
    for (const dir of [personal, plan("home"), plan("work")])
      assert.equal(readFileSync(join(dir, "owner.txt"), "utf8"), "kept");
    for (const mode of ["expired", "api"]) {
      const bad = run(mode, args, "", false, explicit);
      assert.match(bad.log, /profile claude-plan-work/);
      assert.doesNotMatch(bad.log, /turn |profile (?!claude-plan-work)/);
      if (mode === "expired") assert.match(bad.output, /--name work/);
    }
    writeFileSync(file, JSON.stringify({ oppi: { memory: { enabled: false } } }));
  });
  await t.test("Claude Code sign-out requires confirmation and only affects the active profile", () => {
    const work = join(root, ".oppi", "claude-plan-work");
    mkdirSync(work, { recursive: true });
    writeFileSync(join(work, "owner.txt"), "kept");
    const args = ["--provider", "claude-subscription", "--auth", "bridge:work", "--line"];
    const action = "/logout subscription claude --name work --sign-out";
    const confirm = action + " --yes";
    const preview = run("ok", args, [
      "/logout subscription claude --sign-out --yes",
      "/logout subscription claude --name home --sign-out --yes",
      "/logout subscription claude --name work --yes --sign-out",
      action, "/exit", "",
    ].join("\n"));
    assert.match(preview.output, /Claude Code @work.*\r?\n.*\/logout subscription claude --name work --sign-out --yes/);
    assert.doesNotMatch(preview.log, /logout|profile (?!claude-plan-work)/);
    const done = run("ok", args, [confirm, "/provider status", "/exit", ""].join("\n"));
    assert.match(done.output, /Signed out of Claude Code/);
    assert.equal(done.log.split("logout").length, 2);
    assert.match(done.log, /status[\s\S]+logout[\s\S]+status/);
    assert.doesNotMatch(done.log, /profile (?!claude-plan-work)/);
    assert.equal(readFileSync(join(work, "owner.txt"), "utf8"), "kept");
    const defaultPlan = run("ok", ["--provider", "claude-subscription", "--line"],
      "/logout subscription claude --sign-out --yes\n/exit\n");
    assert.match(defaultPlan.output, /Signed out of Claude Code/);
    assert.match(defaultPlan.log, /logout/);
    assert.doesNotMatch(defaultPlan.log, /profile /);
    for (const mode of ["api", "logout-error", "logout-stale"]) {
      const failed = run(mode, args, confirm + "\n/exit\n", false);
      assert.doesNotMatch(failed.output, /Signed out of Claude Code/);
      assert.doesNotMatch(failed.log, /profile (?!claude-plan-work)/);
      if (mode === "api") {
        assert.doesNotMatch(failed.log, /logout/);
        assert.match(failed.output, /different billing method/);
      } else {
        assert.match(failed.output, /Could not confirm Claude Code sign-out/);
        assert.match(failed.output, /status --name work/);
      }
    }
  });
  await t.test("Shared and redirected client directories are refused before launch", () => {
    const home = mkdtempSync(join(root, "alternate-"));
    const target = join(root, "other-account");
    mkdirSync(target);
    const parent = join(home, ".oppi");
    const probe = () => run("ok", ["--provider", "gemini-subscription", "--json", "Check my note"], "", false, {HOME: home, USERPROFILE: home});
    for (const dir of [parent, join(parent, "antigravity")]) {
      if (dir !== parent) mkdirSync(parent);
      symlinkSync(target, dir, process.platform === "win32" ? "junction" : "dir");
      try {
        const { log, output } = probe();
        assert.equal(log, "");
        assert.match(output, /private directory without links/);
        assert.deepEqual(readdirSync(target), []);
      } finally {
        unlinkSync(dir);
      }
    }
  });
  await t.test("Missing and redirected plan profiles cannot use another account", () => {
    const dir = join(root, ".oppi", "claude-plan-missing");
    const probe = (provider, source) =>
      run("ok", ["--provider", provider, "--auth", source, "--json", "Check my note"], "", false);
    assert.equal(probe("claude-subscription", "bridge:missing").log, "");
    assert.equal(existsSync(dir), false);
    for (const source of ["bridge:../work", "bridge:WORK", "bridge:default", "bridge:--name"])
      assert.equal(probe("anthropic", source).log, "");
    for (const provider of ["gemini-subscription", "gitlab-duo", "kiro", "github-copilot"])
      assert.equal(probe(provider, "bridge:work").log, "");
    symlinkSync(join(root, ".oppi", "claude-plan-home"), dir, process.platform === "win32" ? "junction" : "dir");
    try {
      assert.equal(probe("claude-subscription", "bridge:missing").log, "");
    } finally {
      unlinkSync(dir);
    }
  });
  await t.test(
    "Kiro automation keys require an isolated profile, explicit source and non-interactive prompt",
    () => {
      const args = ["--provider", "kiro", "--auth", "token", "--json"];
      const envKey = { KIRO_API_KEY: "ksk_fixture-secret" };
      const { log, output } = run(
        "key-job",
        [...args, "Check my note"],
        "",
        true,
        envKey,
      );
      assert.match(log, /turn auto/);
      assert.match(output, /Verified reply/);
      assert.match(output, /"authSource":"token"/);
      assert.doesNotMatch(
        run("key-mismatch", [...args, "Check my note"], "", false, envKey).log,
        /turn /,
      );
      assert.equal(
        run("key-job", [...args, "Check my note"], "", false, {
          KIRO_API_KEY: "",
        }).log,
        "",
      );
      assert.equal(run("key-job", args, "/exit\n", false, envKey).log, "");
    },
  );
  async function withBridgeServer(kind, mode, check) {
    writeFileSync(state, mode);
    writeFileSync(calls, "");
    const child = spawn(server, ["--stdio"], {
      windowsHide: true,
      cwd: project,
      env,
    });
    const closed = once(child, "close");
    let error = "",
      seq = 0;
    child.stderr.on("data", (v) => (error += v));
    const reader = createInterface({ input: child.stdout })[
      Symbol.asyncIterator
    ]();
    const rpc = async (method, params) => {
      const id = ++seq;
      child.stdin.write(
        JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n",
      );
      for (;;) {
        const { value, done } = await reader.next();
        assert.equal(done, false, error);
        assert.doesNotMatch(
          value,
          /NOT-FOR-CHAT|fixture-secret|OPPI_CALLS/,
        );
        const msg = JSON.parse(value);
        if (msg.id !== id) continue;
        if (msg.error) throw new Error(JSON.stringify(msg.error));
        return msg.result;
      }
    };
    const deadline = setTimeout(() => child.kill(), 16000);
    try {
      const { thread } = await rpc("thread/start", {
        project: { id: mode + "-" + kind, cwd: project },
      });
      const threadId = thread.id;
      await check(rpc, threadId);
    } finally {
      child.stdin.end();
      await closed;
      clearTimeout(deadline);
      assert.doesNotMatch(error, /NOT-FOR-CHAT|fixture-secret|OPPI_CALLS/);
    }
  }

  for (const [kind, model] of [
    ["anthropic", "sonnet"],
    ["github-copilot", "gpt-5.3-codex"],
    ["kimi-code-global", "k3"],
    ["mistral", "mistral-large-4-0"],
    ["kiro", "claude-sonnet-5.5"],
  ]) {
    await t.test(kind + " forwards the image separately and keeps only the thumbnail in events", async () => {
      const data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
      const preview = { name: "card.png", width: 1, height: 1, thumbWidth: 1, thumbHeight: 1, rgb: "AAAA" };
      const turn = (rpc, threadId) => rpc("turn/run-agentic", {
        threadId,
        input: "Check my note",
        images: [{ data, mimeType: "image/png", preview }],
        modelProvider: { kind, authSource: "bridge", model, stream: true },
      });
      await withBridgeServer(kind, "images", async (rpc, threadId) => {
        const result = await turn(rpc, threadId);
        const log = readFileSync(calls, "utf8");
        assert.match(log, /image received/);
        assert.doesNotMatch(log, /fixture failure/);
        const stored = JSON.stringify(await rpc("events/list", { threadId, after: 0 }));
        assert.match(stored, /Verified reply/);
        assert.equal(stored.split("card.png").length, 2);
        assert(!stored.includes(data) && !JSON.stringify(result).includes(data));
      });
      if (kind === "github-copilot") {
        await withBridgeServer(kind, "no-images", async (rpc, threadId) => {
          await assert.rejects(turn(rpc, threadId), /did not advertise image support/);
          assert.doesNotMatch(readFileSync(calls, "utf8"), /turn |image received|fixture failure/);
        });
      }
    });
  }

  for (const [kind, model] of [
    ["anthropic", "sonnet"],
    ["google", "gemini-3.8-flash-medium"],
    ["kiro", "claude-sonnet-5.5"],
  ]) {
    await t.test(
      kind +
        " cancellation stops the waiting client and removes the working copy",
      () => withBridgeServer(kind, "stalled", async (rpc, threadId) => {
        const { turn } = await rpc("turn/run-agentic", {
          threadId,
          input: "Local cancellation fixture",
          executionMode: "background",
          modelProvider: { kind, authSource: "bridge", model, stream: true },
        });
        const start = Date.now();
        let delta = false;
        while (Date.now() - start < 5500 && !delta) {
          const { events } = await rpc("events/list", { threadId, after: 0 });
          delta = events.some((e) => e.kind.delta === "Partial reply");
          if (!delta) await sleep(35);
        }
        const log = readFileSync(calls, "utf8");
        assert.ok(delta, "No live delta from client: " + log);
        const pid = Number(log.match(/stalled (\d+)/)?.[1]);
        assert.ok(pid > 0);
        const { events } = await rpc("turn/interrupt", {
          threadId,
          turnId: turn.id,
          reason: "cancel stalled client",
        });
        assert.ok(events.some((e) => e.kind.type === "turnInterrupted"));
        const working = () =>
          readdirSync(root).some((n) => n.startsWith("oppi-bridge-"));
        for (let i = 0; i < 80 && working(); i++) await sleep(40);
        assert.equal(
          working(),
          false,
          "client working copy survived interruption",
        );
        if (process.platform === "win32")
          assert.throws(() => process.kill(pid, 0), { code: "ESRCH" });
      }),
    );
  }
  assert.ok(!existsSync(join(agent, "auth.json")));
});
