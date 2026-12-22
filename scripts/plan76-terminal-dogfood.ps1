param(
  [switch]$NoBuild,
  [switch]$Release,
  [switch]$Mock,
  [switch]$DryRun,
  [switch]$Help,
  [switch]$NoObservationPrompt,
  [switch]$NoEvidenceVerify,
  [switch]$ShowBuildWarnings,
  [string]$EvidenceRoot = "",
  [string]$CargoTargetDir = "",
  [Parameter(ValueFromRemainingArguments = $true)]
  [string[]]$ShellArgs
)

$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$timestamp = Get-Date -Format "yyyyMMdd-HHmmss"
if (-not $EvidenceRoot) {
  $EvidenceRoot = ".validation/plan76-terminal-dogfood"
}

function Resolve-RepoPath($Path) {
  if ([System.IO.Path]::IsPathRooted($Path)) {
    return [System.IO.Path]::GetFullPath($Path)
  }
  return [System.IO.Path]::GetFullPath((Join-Path $repoRoot $Path))
}

function Invoke-Step($Name, $ScriptBlock) {
  Write-Host "==> $Name" -ForegroundColor Cyan
  & $ScriptBlock
  if ($LASTEXITCODE -ne 0) {
    throw "$Name failed with exit code $LASTEXITCODE"
  }
}

function Test-LaunchArg($ArgsList, $Names) {
  foreach ($arg in $ArgsList) {
    foreach ($name in $Names) {
      if ($arg -eq $name -or $arg.StartsWith("$name=")) {
        return $true
      }
    }
  }
  return $false
}

function Format-RedactedArgs($ArgsList) {
  $redacted = @()
  $redactNext = $false
  foreach ($arg in $ArgsList) {
    if ($redactNext) {
      $redacted += "<redacted>"
      $redactNext = $false
      continue
    }
    if ($arg -match "(?i)(api[-_]?key|token|secret|password)=") {
      $redacted += ($arg -replace "=.*$", "=<redacted>")
      continue
    }
    $redacted += $arg
    if ($arg -match "(?i)^(--api-key|--api-key-env|--token|--secret|--password)$") {
      $redactNext = $true
    }
  }
  return ($redacted -join " ")
}

function New-ChecklistContent($RuntimeStore, $ArgsText) {
  @"
Plan 76 real-terminal dogfood checklist
Generated: $(Get-Date -Format o)
Runtime store: $RuntimeStore
Launch args: $ArgsText

Manual actions:
1. Confirm startup/status is quiet.
   Expect: no routine info chatter in the main transcript before interaction.
2. Run: who are you
   Expect: assistant identifies as OPPi, not a generic API assistant.
3. Run: /debug
   Expect: debug output includes UI-loop/runtime log paths.
4. Run: /thinking
   Expect: compact effort settings; no hidden chain-of-thought claims.
5. Run: oppi-dogfood-ask-user
   Then answer: safe
   Expect: Enter answers the question, same turn resumes, UI returns from waiting.
6. Start a busy turn and type a follow-up while it is busy.
   Suggested live prompt: write a short three-step checklist, pausing briefly between steps
   Expect: visible running/waiting state, typed follow-up queues instead of freezing.
7. Press Ctrl+C once during a busy turn.
   Expect: interrupt requested/handled, terminal remains usable, /debug still works.
8. Run: /exit
   Expect: terminal cleanup restores the prompt normally.

If a freeze happens:
- Wait 10 seconds so watchdog/UI-loop logs can flush.
- Capture the last visible state in words.
- Press Ctrl+C once. If the shell recovers, run /debug and then /exit.
- Close the terminal if needed.
- Preserve this evidence directory, especially shell-ui-loop/*.jsonl and any events/*.jsonl.
"@
}

function Write-Checklist($Path, $RuntimeStore, $ArgsText) {
  $content = New-ChecklistContent $RuntimeStore $ArgsText
  Set-Content -LiteralPath $Path -Value $content -Encoding UTF8
  return $content
}

function Write-ChecklistDiff($Path, $ChecklistContent) {
  $lines = @($ChecklistContent -split "\r?\n")
  $diff = @(
    "diff --git a/plan76-terminal-dogfood-checklist.txt b/plan76-terminal-dogfood-checklist.txt",
    "new file mode 100644",
    "index 0000000..0000000",
    "--- /dev/null",
    "+++ b/plan76-terminal-dogfood-checklist.txt",
    "@@ -0,0 +1,$($lines.Count) @@"
  )
  foreach ($line in $lines) {
    $diff += "+$line"
  }
  Set-Content -LiteralPath $Path -Value ($diff -join "`n") -Encoding UTF8
}

function Show-LaunchInstructions($ChecklistPath, $ChecklistDiffPath) {
  Write-Host "==> Manual true-terminal dogfood" -ForegroundColor Cyan
  Write-Host "This runner does not automate the remaining Plan 76 checks." -ForegroundColor Yellow
  Write-Host "It launches OPPi in this terminal so you can exercise retained/Ratatui behavior." -ForegroundColor Yellow
  Write-Host "After you run /exit, this script prompts for observations and runs the evidence verifier." -ForegroundColor Yellow
  Write-Host ""
  Write-Host "Checklist files:" -ForegroundColor Cyan
  Write-Host "  $ChecklistPath"
  Write-Host "  $ChecklistDiffPath"
  Write-Host ""
}

function Write-ObservationTemplate($Path, $RuntimeStore) {
  $content = [ordered]@{
    schemaVersion = 1
    plan = "76-rust-native-polish-rc-gate"
    generatedAt = Get-Date -Format o
    runtimeStore = $RuntimeStore
    checks = [ordered]@{
      startupQuiet = $null
      oppiIdentity = $null
      debugIncludesUiLoopPath = $null
      thinkingVisible = $null
      pendingQuestionEnter = $null
      queuedInputWhileBusy = $null
      ctrlCAfterBusy = $null
      exitCleanup = $null
    }
    freezeOutcome = "unknown"
    freezeEvidencePath = ""
    notes = ""
  }
  Set-Content -LiteralPath $Path -Value ($content | ConvertTo-Json -Depth 4) -Encoding UTF8
}

function Read-ObservationBool($Prompt) {
  while ($true) {
    $answer = (Read-Host "$Prompt [y/n]").Trim().ToLowerInvariant()
    if ($answer -eq "y" -or $answer -eq "yes") {
      return $true
    }
    if ($answer -eq "n" -or $answer -eq "no") {
      return $false
    }
    Write-Host "Please answer y or n." -ForegroundColor Yellow
  }
}

function Read-FreezeOutcome() {
  Write-Host ""
  Write-Host "Freeze outcome:" -ForegroundColor Cyan
  Write-Host "  1. not-reproduced-with-logs"
  Write-Host "  2. reproduced-visible-logged"
  Write-Host "  3. reproduced-fixed"
  Write-Host "  4. unknown"
  while ($true) {
    $answer = (Read-Host "Choose 1, 2, 3, or 4").Trim()
    switch ($answer) {
      "1" { return "not-reproduced-with-logs" }
      "2" { return "reproduced-visible-logged" }
      "3" { return "reproduced-fixed" }
      "4" { return "unknown" }
      default { Write-Host "Please choose 1, 2, 3, or 4." -ForegroundColor Yellow }
    }
  }
}

function Write-ObservationsFromPrompt($Path) {
  if ([Console]::IsInputRedirected) {
    Write-Warning "Skipping observation prompts because input is redirected. Fill $Path manually."
    return
  }

  $existing = Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json
  Write-Host ""
  Write-Host "==> Record Plan 76 observations" -ForegroundColor Cyan
  Write-Host "Answer y only for behavior you personally observed in this terminal run." -ForegroundColor Yellow

  $checks = [ordered]@{
    startupQuiet = (Read-ObservationBool "Startup/status stayed quiet in the main transcript")
    oppiIdentity = (Read-ObservationBool "'who are you' identified the assistant as OPPi")
    debugIncludesUiLoopPath = (Read-ObservationBool "/debug showed UI-loop/runtime log paths")
    thinkingVisible = (Read-ObservationBool "/thinking exposed backed effort controls without hidden chain-of-thought claims")
    pendingQuestionEnter = (Read-ObservationBool "Pending ask_user question accepted Enter answer and resumed")
    queuedInputWhileBusy = (Read-ObservationBool "Input while busy queued instead of freezing or corrupting the turn")
    ctrlCAfterBusy = (Read-ObservationBool "Ctrl+C during/after a busy turn left the terminal usable")
    exitCleanup = (Read-ObservationBool "/exit restored the terminal prompt cleanly")
  }
  $freezeOutcome = Read-FreezeOutcome
  $freezeEvidencePath = Read-Host "Freeze evidence path or note (optional unless outcome is reproduced-visible-logged)"
  $notes = Read-Host "Additional notes (optional)"

  $content = [ordered]@{
    schemaVersion = 1
    plan = "76-rust-native-polish-rc-gate"
    generatedAt = $existing.generatedAt
    completedAt = Get-Date -Format o
    runtimeStore = $existing.runtimeStore
    checks = $checks
    freezeOutcome = $freezeOutcome
    freezeEvidencePath = $freezeEvidencePath
    notes = $notes
  }
  Set-Content -LiteralPath $Path -Value ($content | ConvertTo-Json -Depth 4) -Encoding UTF8
}

function Write-EvidenceSummary($Path, $RuntimeStore, $ChecklistPath, $ChecklistDiffPath, $CargoTarget, $ArgsText, $ExitCode, $FailureMessage, $DryRunOnly) {
  $allJsonl = @()
  if (Test-Path -LiteralPath $RuntimeStore) {
    $allJsonl = @(Get-ChildItem -LiteralPath $RuntimeStore -Recurse -Filter "*.jsonl" -ErrorAction SilentlyContinue |
      Sort-Object LastWriteTime -Descending)
  }
  $uiLoopLogs = @($allJsonl | Where-Object { $_.FullName -like "*shell-ui-loop*" })
  $eventLogs = @($allJsonl | Where-Object { $_.FullName -like "*events*" })

  $summary = @()
  $summary += "Plan 76 terminal dogfood summary"
  $summary += "Generated: $(Get-Date -Format o)"
  $summary += "Exit code: $ExitCode"
  $summary += "Dry run: $DryRunOnly"
  if ($FailureMessage) {
    $summary += "Failure: $FailureMessage"
  }
  $summary += "Runtime store: $RuntimeStore"
  $summary += "Cargo target: $CargoTarget"
  $summary += "Checklist: $ChecklistPath"
  $summary += "Checklist diff: $ChecklistDiffPath"
  $summary += "Launch args: $ArgsText"
  $summary += ""
  $summary += "Shell UI-loop logs:"
  if ($uiLoopLogs.Count -gt 0) {
    $summary += $uiLoopLogs | ForEach-Object { "  $($_.FullName)" }
  } else {
    $summary += "  none found"
  }
  $summary += ""
  $summary += "Thread event logs:"
  if ($eventLogs.Count -gt 0) {
    $summary += $eventLogs | ForEach-Object { "  $($_.FullName)" }
  } else {
    $summary += "  none found"
  }
  $summary += ""
  $summary += "All JSONL logs:"
  if ($allJsonl.Count -gt 0) {
    $summary += $allJsonl | Select-Object -First 50 | ForEach-Object { "  $($_.FullName)" }
  } else {
    $summary += "  none found"
  }
  Set-Content -LiteralPath $Path -Value ($summary -join "`n") -Encoding UTF8
}

if ($Help) {
  Write-Host @"
Plan 76 real-terminal dogfood runner

Usage:
  powershell -NoLogo -NoProfile -ExecutionPolicy Bypass -File scripts/plan76-terminal-dogfood.ps1 [options] [oppi shell args]

Options:
  -NoBuild       Reuse existing Rust and CLI build outputs.
  -Release       Build/use release Rust binaries.
  -Mock          Use local scripted provider mode instead of live openai-codex.
  -DryRun        Print resolved command and evidence paths without launching OPPi.
  -NoObservationPrompt
                 Do not prompt for operator observations after OPPi exits.
  -NoEvidenceVerify
                 Do not run the Plan 76 evidence verifier after OPPi exits.
  -ShowBuildWarnings
                 Keep Rust compiler warnings visible during the runner build.
  -EvidenceRoot  Evidence folder root. Defaults to .validation/plan76-terminal-dogfood.
  -CargoTargetDir
                 Cargo target dir. Defaults to an isolated folder under the
                 evidence run when building; -NoBuild reuses CARGO_TARGET_DIR
                 or the repo target unless this option is supplied.

This intentionally launches in the current terminal. The remaining Plan 76 checks
need real retained/Ratatui console behavior for freeze, queued input, Ctrl+C, and
terminal cleanup evidence.
"@
  exit 0
}

$evidenceRootPath = Resolve-RepoPath $EvidenceRoot
$runDir = Join-Path $evidenceRootPath $timestamp
$runtimeStoreDir = Join-Path $runDir "runtime-store"
$notesPath = Join-Path $runDir "manual-checklist.txt"
$checklistDiffPath = Join-Path $runDir "manual-checklist.diff"
$observationsPath = Join-Path $runDir "operator-observations.json"
$summaryPath = Join-Path $runDir "evidence-summary.txt"
$cargoTargetDirPath = if ($CargoTargetDir) {
  Resolve-RepoPath $CargoTargetDir
} elseif ($NoBuild) {
  if ($env:CARGO_TARGET_DIR) {
    Resolve-RepoPath $env:CARGO_TARGET_DIR
  } else {
    Join-Path $repoRoot "target"
  }
} else {
  Join-Path $runDir "cargo-target"
}

$previousRuntimeLoopMode = $env:OPPI_RUNTIME_LOOP_MODE
$previousRuntimeStore = $env:OPPI_RUNTIME_STORE_DIR
$previousCargoTargetDir = $env:CARGO_TARGET_DIR
$previousRustflags = $env:RUSTFLAGS
$previousNativeShellBin = $env:OPPI_NATIVE_SHELL_BIN
$previousNativeServerBin = $env:OPPI_NATIVE_SERVER_BIN
$previousShellBin = $env:OPPI_SHELL_BIN
$previousServerBin = $env:OPPI_SERVER_BIN

$exitCode = 0
$failureMessage = ""
$dryRunOnly = [bool]$DryRun
$argsText = ""

Push-Location $repoRoot
try {
  New-Item -ItemType Directory -Path $runDir -Force | Out-Null
  New-Item -ItemType Directory -Path $runtimeStoreDir -Force | Out-Null
  New-Item -ItemType Directory -Path $cargoTargetDirPath -Force | Out-Null

  $profileDir = if ($Release) { "release" } else { "debug" }
  $exe = if ($env:OS -eq "Windows_NT" -or [System.IO.Path]::DirectorySeparatorChar -eq "\") { ".exe" } else { "" }
  $shellBin = Join-Path $cargoTargetDirPath "$profileDir/oppi-shell$exe"
  $serverBin = Join-Path $cargoTargetDirPath "$profileDir/oppi-server$exe"
  $cli = Join-Path $repoRoot "packages/cli/dist/main.js"
  $env:CARGO_TARGET_DIR = $cargoTargetDirPath
  if (-not $ShowBuildWarnings -and -not $env:RUSTFLAGS) {
    $env:RUSTFLAGS = "-Awarnings"
  }

  $launchArgs = @("tui")
  if ($Mock) {
    if (-not (Test-LaunchArg $ShellArgs @("--mock"))) {
      $launchArgs += "--mock"
    }
  }
  $launchArgs += $ShellArgs
  $argsText = "node $cli $(Format-RedactedArgs $launchArgs)"
  $checklistContent = Write-Checklist $notesPath $runtimeStoreDir $argsText
  Write-ChecklistDiff $checklistDiffPath $checklistContent
  Write-ObservationTemplate $observationsPath $runtimeStoreDir

  Write-Host "==> Plan 76 evidence directory" -ForegroundColor Cyan
  Write-Host "    $runDir"
  Write-Host "==> Manual checklist" -ForegroundColor Cyan
  Write-Host "    $notesPath"
  Write-Host "==> Manual checklist diff" -ForegroundColor Cyan
  Write-Host "    $checklistDiffPath"
  Write-Host "==> Runtime store" -ForegroundColor Cyan
  Write-Host "    $runtimeStoreDir"
  Write-Host "==> Cargo target" -ForegroundColor Cyan
  Write-Host "    $cargoTargetDirPath"
  Write-Host "==> Operator observations" -ForegroundColor Cyan
  Write-Host "    $observationsPath"
  Write-Host ""

  if ($DryRun) {
    Write-Host "Dry run command:" -ForegroundColor Cyan
    Write-Host "  $argsText"
  } else {
    if ([Console]::IsInputRedirected -or [Console]::IsOutputRedirected) {
      Write-Warning "This runner is meant for an interactive terminal; redirected input/output can hide the retained/Ratatui failure mode."
    }

    if (-not $NoBuild) {
      $cargoArgs = @("build", "--locked", "-p", "oppi-server", "-p", "oppi-shell")
      if ($Release) {
        $cargoArgs = @("build", "--locked", "--release", "-p", "oppi-server", "-p", "oppi-shell")
      }
      Invoke-Step "Build Rust runtime" { cargo @cargoArgs }
      Invoke-Step "Build @oppiai/cli wrapper" { pnpm --filter "@oppiai/cli" build }
    }

    if (-not (Test-Path -LiteralPath $shellBin)) {
      throw "Missing $shellBin. Run without -NoBuild first, or pass -CargoTargetDir for an existing build."
    }
    if (-not (Test-Path -LiteralPath $serverBin)) {
      throw "Missing $serverBin. Run without -NoBuild first, or pass -CargoTargetDir for an existing build."
    }
    if (-not (Test-Path -LiteralPath $cli)) {
      throw "Missing $cli. Run without -NoBuild first."
    }

    $env:OPPI_RUNTIME_STORE_DIR = $runtimeStoreDir
    if (-not $env:OPPI_RUNTIME_LOOP_MODE) {
      $env:OPPI_RUNTIME_LOOP_MODE = "default-with-fallback"
    }
    $env:OPPI_NATIVE_SHELL_BIN = $shellBin
    $env:OPPI_NATIVE_SERVER_BIN = $serverBin
    $env:OPPI_SHELL_BIN = $shellBin
    $env:OPPI_SERVER_BIN = $serverBin

    Show-LaunchInstructions $notesPath $checklistDiffPath
    Write-Host "Launching OPPi now." -ForegroundColor Yellow
    Write-Host ""

    node $cli @launchArgs
    $exitCode = $LASTEXITCODE

    if (-not $NoObservationPrompt) {
      Write-ObservationsFromPrompt $observationsPath
    } else {
      Write-Host "Skipping operator observation prompts; fill $observationsPath manually." -ForegroundColor Yellow
    }
  }
} catch {
  $failureMessage = $_.Exception.Message
  if ($exitCode -eq 0) {
    $exitCode = 1
  }
  Write-Host "ERROR: $failureMessage" -ForegroundColor Red
} finally {
  Write-EvidenceSummary $summaryPath $runtimeStoreDir $notesPath $checklistDiffPath $cargoTargetDirPath $argsText $exitCode $failureMessage $dryRunOnly
  Write-Host ""
  Write-Host "==> Evidence summary" -ForegroundColor Cyan
  Write-Host "    $summaryPath"

  if (-not $DryRun -and -not $NoEvidenceVerify) {
    $verifier = Join-Path $repoRoot "scripts/plan76-evidence-verify.mjs"
    if (Test-Path -LiteralPath $verifier) {
      Write-Host ""
      Write-Host "==> Verify Plan 76 evidence" -ForegroundColor Cyan
      node $verifier --evidence-dir $runDir
      $verifyExitCode = $LASTEXITCODE
      if ($verifyExitCode -ne 0 -and $exitCode -eq 0) {
        $exitCode = $verifyExitCode
      }
    } else {
      Write-Warning "Plan 76 verifier not found: $verifier"
    }
  }

  if ($null -eq $previousRuntimeLoopMode) {
    Remove-Item Env:OPPI_RUNTIME_LOOP_MODE -ErrorAction SilentlyContinue
  } else {
    $env:OPPI_RUNTIME_LOOP_MODE = $previousRuntimeLoopMode
  }
  if ($null -eq $previousRuntimeStore) {
    Remove-Item Env:OPPI_RUNTIME_STORE_DIR -ErrorAction SilentlyContinue
  } else {
    $env:OPPI_RUNTIME_STORE_DIR = $previousRuntimeStore
  }
  if ($null -eq $previousCargoTargetDir) {
    Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
  } else {
    $env:CARGO_TARGET_DIR = $previousCargoTargetDir
  }
  if ($null -eq $previousRustflags) {
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
  } else {
    $env:RUSTFLAGS = $previousRustflags
  }
  if ($null -eq $previousNativeShellBin) {
    Remove-Item Env:OPPI_NATIVE_SHELL_BIN -ErrorAction SilentlyContinue
  } else {
    $env:OPPI_NATIVE_SHELL_BIN = $previousNativeShellBin
  }
  if ($null -eq $previousNativeServerBin) {
    Remove-Item Env:OPPI_NATIVE_SERVER_BIN -ErrorAction SilentlyContinue
  } else {
    $env:OPPI_NATIVE_SERVER_BIN = $previousNativeServerBin
  }
  if ($null -eq $previousShellBin) {
    Remove-Item Env:OPPI_SHELL_BIN -ErrorAction SilentlyContinue
  } else {
    $env:OPPI_SHELL_BIN = $previousShellBin
  }
  if ($null -eq $previousServerBin) {
    Remove-Item Env:OPPI_SERVER_BIN -ErrorAction SilentlyContinue
  } else {
    $env:OPPI_SERVER_BIN = $previousServerBin
  }
  Pop-Location
}

exit $exitCode
