#!/usr/bin/env node
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const REQUIRED_PLAN76_OBSERVATION_CHECKS = [
  "startupQuiet",
  "oppiIdentity",
  "debugIncludesUiLoopPath",
  "thinkingVisible",
  "pendingQuestionEnter",
  "queuedInputWhileBusy",
  "ctrlCAfterBusy",
  "exitCleanup",
];

export const ACCEPTED_PLAN76_FREEZE_OUTCOMES = [
  "not-reproduced-with-logs",
  "reproduced-visible-logged",
  "reproduced-fixed",
];

function check(id, ok, evidence, missing = []) {
  return { id, ok, evidence, missing };
}

function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8").replace(/^\uFEFF/, ""));
}

function walkFiles(root, predicate) {
  const files = [];
  const stack = [root];
  while (stack.length > 0) {
    const dir = stack.pop();
    let entries = [];
    try {
      entries = readdirSync(dir, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      const fullPath = join(dir, entry.name);
      if (entry.isDirectory()) {
        stack.push(fullPath);
      } else if (entry.isFile() && predicate(fullPath)) {
        files.push(fullPath);
      }
    }
  }
  return files.sort();
}

function parseJsonl(path) {
  try {
    return readFileSync(path, "utf8")
      .replace(/^\uFEFF/, "")
      .split(/\r?\n/)
      .filter((line) => line.trim())
      .map((line) => JSON.parse(line));
  } catch {
    return [];
  }
}

function relativeEvidencePath(root, path) {
  return path.startsWith(root) ? path.slice(root.length).replace(/^[\\/]/, "") : path;
}

function collectUiLoopStates(files) {
  const states = new Set();
  for (const file of files) {
    for (const entry of parseJsonl(file)) {
      if (entry?.component === "shell-ui-loop" && typeof entry.state === "string") {
        if (entry.state !== "rendered" || entry.surface === "ratatui") states.add(entry.state);
      }
    }
  }
  return states;
}

export function verifyPlan76EvidenceDir(inputDir) {
  const evidenceDir = resolve(inputDir);
  const runtimeStore = join(evidenceDir, "runtime-store");
  const checklistPath = join(evidenceDir, "manual-checklist.txt");
  const summaryPath = join(evidenceDir, "evidence-summary.txt");
  const observationsPath = join(evidenceDir, "operator-observations.json");

  const requiredFiles = [
    ["manual-checklist.txt", checklistPath],
    ["evidence-summary.txt", summaryPath],
    ["operator-observations.json", observationsPath],
  ];
  const missingFiles = [];
  if (!existsSync(evidenceDir)) missingFiles.push(`missing evidence dir ${evidenceDir}`);
  if (!existsSync(runtimeStore)) missingFiles.push("missing runtime-store");
  for (const [label, path] of requiredFiles) {
    if (!existsSync(path)) missingFiles.push(`missing ${label}`);
  }
  if (existsSync(summaryPath) && !/^Exit code:\s*0\s*$/m.test(readFileSync(summaryPath, "utf8"))) {
    missingFiles.push("terminal runner did not report a successful exit");
  }

  let observations = {};
  const observationMissing = [];
  if (existsSync(observationsPath)) {
    try {
      observations = readJson(observationsPath);
    } catch (error) {
      observationMissing.push(`operator-observations.json is not valid JSON: ${error.message}`);
    }
  }

  const observationChecks = observations?.checks && typeof observations.checks === "object"
    ? observations.checks
    : {};
  for (const name of REQUIRED_PLAN76_OBSERVATION_CHECKS) {
    if (observationChecks[name] !== true) {
      observationMissing.push(`operator check ${name} is not true`);
    }
  }
  const freezeOutcome = typeof observations?.freezeOutcome === "string" ? observations.freezeOutcome : "";
  if (!ACCEPTED_PLAN76_FREEZE_OUTCOMES.includes(freezeOutcome)) {
    observationMissing.push(`freezeOutcome must be one of ${ACCEPTED_PLAN76_FREEZE_OUTCOMES.join(", ")}`);
  }
  if (freezeOutcome === "reproduced-visible-logged" && !String(observations?.freezeEvidencePath ?? "").trim()) {
    observationMissing.push("freezeEvidencePath is required when freezeOutcome is reproduced-visible-logged");
  }

  const allJsonl = existsSync(runtimeStore)
    ? walkFiles(runtimeStore, (path) => path.endsWith(".jsonl"))
    : [];
  const uiLoopLogs = allJsonl.filter(path => basename(dirname(path)) === "shell-ui-loop");
  const threadEventLogs = allJsonl.filter(path => basename(dirname(path)) === "events");
  const uiStates = collectUiLoopStates(uiLoopLogs);
  const uiMissing = [];
  if (uiLoopLogs.length === 0) uiMissing.push("no shell UI-loop JSONL logs found under runtime-store");
  if (!uiStates.has("entered")) uiMissing.push("no shell UI-loop entered state observed");
  if (!uiStates.has("rendered")) uiMissing.push("no Ratatui frame recorded");
  if (!uiStates.has("prompt")) uiMissing.push("no shell UI-loop prompt state observed");
  if (!uiStates.has("exiting")) uiMissing.push("no shell UI-loop exiting state observed");
  const eventMissing = threadEventLogs.length === 0
    ? ["no thread event JSONL logs found under runtime-store"]
    : [];
  if (threadEventLogs.length && !threadEventLogs.some(path => parseJsonl(path).some(entry => entry.kind?.type === "turnCompleted"))) {
    eventMissing.push("no completed turn in the runtime event log");
  }

  const checks = [
    check(
      "required-files",
      missingFiles.length === 0,
      `evidenceDir=${evidenceDir}`,
      missingFiles,
    ),
    check(
      "manual-observations",
      observationMissing.length === 0,
      `operator-observations.json checks=${Object.keys(observationChecks).length}`,
      observationMissing,
    ),
    check(
      "ui-loop-log",
      uiMissing.length === 0,
      `uiLoopLogs=${uiLoopLogs.length} states=${[...uiStates].sort().join(",") || "none"}`,
      uiMissing,
    ),
    check(
      "thread-event-log",
      eventMissing.length === 0,
      `threadEventLogs=${threadEventLogs.length}`,
      eventMissing,
    ),
  ];
  return {
    ok: checks.every((item) => item.ok),
    evidenceDir,
    runtimeStore,
    checklistPath,
    summaryPath,
    observationsPath,
    freezeOutcome: freezeOutcome || null,
    uiLoopLogs: uiLoopLogs.map((path) => relativeEvidencePath(evidenceDir, path)),
    threadEventLogs: threadEventLogs.map((path) => relativeEvidencePath(evidenceDir, path)),
    allJsonl: allJsonl.map((path) => relativeEvidencePath(evidenceDir, path)),
    checks,
    missing: checks.flatMap((item) => item.missing),
  };
}

function argValue(name) {
  const inline = process.argv.find((arg) => arg.startsWith(`${name}=`));
  if (inline) return inline.slice(name.length + 1);
  const index = process.argv.indexOf(name);
  return index >= 0 ? process.argv[index + 1] : undefined;
}

function latestEvidenceDir() {
  const root = resolve(argValue("--evidence-root") || join(".validation", "plan76-terminal-dogfood"));
  if (!existsSync(root)) throw new Error(`evidence root not found: ${root}`);
  const dirs = readdirSync(root)
    .map((name) => join(root, name))
    .filter((path) => {
      try {
        return statSync(path).isDirectory();
      } catch {
        return false;
      }
    })
    .sort((a, b) => basename(b).localeCompare(basename(a)));
  if (dirs.length === 0) throw new Error(`no evidence runs found under ${root}`);
  return dirs[0];
}

function printSummary(report) {
  console.log(`Plan 76 terminal evidence: ${report.ok ? "pass" : "blocked"}`);
  console.log(`Evidence: ${report.evidenceDir}`);
  for (const item of report.checks) {
    console.log(`- ${item.ok ? "ok" : "missing"} ${item.id}: ${item.evidence}`);
    for (const missing of item.missing) console.log(`  - ${missing}`);
  }
}

function main() {
  let report;
  try {
    const evidenceDir = argValue("--evidence-dir") || latestEvidenceDir();
    report = verifyPlan76EvidenceDir(evidenceDir);
  } catch (error) {
    console.error(`Plan 76 evidence error: ${error.message}`);
    process.exit(2);
  }

  if (process.argv.includes("--json")) {
    console.log(JSON.stringify(report, null, 2));
  } else {
    printSummary(report);
  }
  process.exit(report.ok ? 0 : 1);
}

if (resolve(fileURLToPath(import.meta.url)) === resolve(process.argv[1])) {
  main();
}
