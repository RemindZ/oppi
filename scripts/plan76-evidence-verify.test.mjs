#!/usr/bin/env node
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import {
  REQUIRED_PLAN76_OBSERVATION_CHECKS,
  verifyPlan76EvidenceDir,
} from "./plan76-evidence-verify.mjs";

const repoRoot = resolve(import.meta.dirname, "..");

function writeJson(file, value) {
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, JSON.stringify(value, null, 2), "utf8");
}

function writeJsonl(file, values) {
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, values.map((value) => JSON.stringify(value)).join("\n") + "\n", "utf8");
}

function evidenceDir({ observations = {}, includeUiExit = true, includeEvents = true } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "oppi-plan76-evidence-"));
  const runtimeStore = join(dir, "runtime-store");
  mkdirSync(runtimeStore, { recursive: true });
  writeFileSync(join(dir, "manual-checklist.txt"), "checklist\n", "utf8");
  writeFileSync(join(dir, "evidence-summary.txt"), "Cargo target: target\nExit code: 0\n", "utf8");
  writeJson(join(dir, "operator-observations.json"), {
    schemaVersion: 1,
    plan: "76-rust-native-polish-rc-gate",
    checks: Object.fromEntries(REQUIRED_PLAN76_OBSERVATION_CHECKS.map((name) => [name, true])),
    freezeOutcome: "not-reproduced-with-logs",
    freezeEvidencePath: "runtime-store/shell-ui-loop/thread-1.jsonl",
    notes: "manual pass",
    ...observations,
  });
  const uiLoopEntries = [
    { component: "shell-ui-loop", state: "entered", mode: "ratatui" },
    { component: "shell-ui-loop", surface: "ratatui", state: "rendered", mode: "idle" },
    { component: "shell-ui-loop", state: "prompt", mode: "ratatui" },
  ];
  if (includeUiExit) uiLoopEntries.push({ component: "shell-ui-loop", state: "exiting", mode: "ratatui" });
  writeJsonl(join(runtimeStore, "shell-ui-loop", "thread-1.jsonl"), uiLoopEntries);
  if (includeEvents) {
    writeJsonl(join(runtimeStore, "threads", "thread-1", "events", "thread-1.jsonl"), [
      { kind: { type: "turnStarted" } },
      { kind: { type: "turnCompleted" } },
    ]);
  }
  return dir;
}

test("terminal evidence rejects a failed launch, a line-only run and an empty event log", () => {
  const dir = evidenceDir();
  const uiPath = join(dir, "runtime-store", "shell-ui-loop", "thread-1.jsonl");
  writeFileSync(uiPath, readFileSync(uiPath, "utf8").replace("surface\":\"ratatui", "surface\":\"line"));
  assert.equal(verifyPlan76EvidenceDir(dir).ok, false);
  const empty = evidenceDir();
  writeFileSync(join(empty, "runtime-store", "threads", "thread-1", "events", "thread-1.jsonl"), "");
  assert.equal(verifyPlan76EvidenceDir(empty).ok, false);
  const failed = evidenceDir();
  writeFileSync(join(failed, "evidence-summary.txt"), "Exit code: 1\n");
  assert.equal(verifyPlan76EvidenceDir(failed).ok, false);
});

test("Plan 76 evidence verifier accepts complete manual terminal evidence", () => {
  const report = verifyPlan76EvidenceDir(evidenceDir());

  assert.equal(report.ok, true);
  assert.deepEqual(report.missing, []);
  assert.equal(report.uiLoopLogs.length, 1);
  assert.equal(report.threadEventLogs.length, 1);
  assert.equal(
    report.checks.find((check) => check.id === "manual-observations")?.ok,
    true,
  );
});

test("Plan 76 evidence verifier rejects incomplete manual observations", () => {
  const report = verifyPlan76EvidenceDir(evidenceDir({
    observations: {
      checks: {
        startupQuiet: true,
        oppiIdentity: true,
        debugIncludesUiLoopPath: true,
        thinkingVisible: true,
        pendingQuestionEnter: true,
        queuedInputWhileBusy: false,
        ctrlCAfterBusy: null,
        exitCleanup: true,
      },
      freezeOutcome: "unknown",
      freezeEvidencePath: "",
    },
    includeUiExit: false,
    includeEvents: false,
  }));

  assert.equal(report.ok, false);
  assert.ok(report.missing.includes("operator check queuedInputWhileBusy is not true"));
  assert.ok(report.missing.includes("operator check ctrlCAfterBusy is not true"));
  assert.ok(report.missing.includes("freezeOutcome must be one of not-reproduced-with-logs, reproduced-visible-logged, reproduced-fixed"));
  assert.ok(report.missing.includes("no thread event JSONL logs found under runtime-store"));
  assert.ok(report.missing.includes("no shell UI-loop exiting state observed"));
});

test("Plan 76 evidence verifier accepts PowerShell UTF-8 BOM observation JSON", () => {
  const dir = evidenceDir();
  const observationsPath = join(dir, "operator-observations.json");
  writeFileSync(observationsPath, `\uFEFF${readFileSync(observationsPath, "utf8")}`, "utf8");

  const report = verifyPlan76EvidenceDir(dir);

  assert.equal(report.ok, true);
});

test("root package exposes Plan 76 evidence helper scripts", () => {
  const rootPackage = JSON.parse(readFileSync(join(repoRoot, "package.json"), "utf8"));

  assert.equal(rootPackage.scripts["plan76:evidence"], "node scripts/plan76-evidence-verify.mjs --summary");
  assert.equal(rootPackage.scripts["plan76:test"], "node --test scripts/plan76-evidence-verify.test.mjs");
});
