# Changelog

OPPi follows [Semantic Versioning](https://semver.org/) for its documented commands, settings and JSON-RPC interface. Breaking changes raise the major version, compatible features raise the minor version and compatible fixes raise the patch version.

## Unreleased

## 1.1.0 - 2026-12-22

### Added

- The native terminal connects to [MCP 2026-07-28 and earlier servers](docs/cli-reference.md#connect-an-mcp-server). Review a configured server with `/mcp trust <id>`. File-based grants are limited to the current thread until restart.
- [Turn usage](docs/cli-reference.md#turn-usage) now combines model requests, tokens and available costs. Copilot shows AI credits. Estimates are labeled.
- [Hindsight can extract facts](docs/memory.md#choose-a-model-for-facts) using a separately configured provider. Review `/memory model` for the shared service and `/memory extraction` for the current project. New installations still work without an LLM.

### Changed

- The Windows npm package bundles its management commands and installs without runtime dependencies. [Install 1.1.0 directly from GitHub](https://github.com/RemindZ/oppi/releases/tag/v1.1.0).
- The optional Pi client uses `@earendil-works/pi-coding-agent` and now requires Node.js 22.19 or later. Native credential files on Unix are private from the first write. See [dependency and credential details](docs/cli-reference.md#npm-dependencies).
- Both Windows executables include product and version metadata. [OPPi 1.1.0 is unsigned](docs/code-signing.md). The optional [SignPath workflow](docs/windows-signing.md) verifies signatures and the contents of both distribution archives for future signed builds.

[Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.1.0/OPPi-1.1.0-win32-x64.zip) · [Release files and checksums](https://github.com/RemindZ/oppi/releases/tag/v1.1.0)

## 1.0.0 - 2026-12-22

This is the first stable release of the Rust terminal for Windows x64. It includes the features tested in RC8. Existing RC8 users can keep their settings and session history.

### Added

- Install the Rust terminal and local server together, or use the [portable ZIP](https://github.com/RemindZ/oppi/releases/download/v1.0.0/OPPi-1.0.0-win32-x64.zip) without Node.js. The Pi client keeps the `oppi` command.
- Choose ChatGPT or GitHub Copilot in guided setup, or connect an OpenAI-compatible endpoint. The status bar shows your provider, model, effort and speed. Use `/fast status` to check usage on supported models.
- Review a plan with `/plan`, inspect a patch with `/diff` and preview recovery with `/rewind`. Use `/tasks`, `/recap`, `/find`, `/rename` and `/export` to return to work.
- Turn recurring prompts into reusable skills with `/presets suggest`. Suggestions use local prompt history and require review before saving.

### Changed

- [Hindsight](docs/memory.md) stores optional project memory. Hoppi visualizes it in 3D. Connect a bank explicitly. Existing notes stay where they are and automatic capture is a separate choice.
- Search settings and help, toggle shortcuts with Alt+K and change memory preferences in place. Slash completion prefers the shortest match.

### Fixed

- A paused turn retains its provider and pending approvals. Cancelling a review prevents a late decision from starting a write.
- Hoppi labels stay attached to their notes while rotating. Duplicate weekly usage indicators no longer crowd the terminal footer.

[Installation and screenshots](README.md#install-the-rust-app) · [Release files and checksums](https://github.com/RemindZ/oppi/releases/tag/v1.0.0)

## 1.0.0-rc.8 - 2026-12-22

- Choose GitHub Copilot during setup or use `/login github-copilot`. The Windows model picker checks your Copilot account and keeps your Copilot and ChatGPT model choices separate.
- Copilot GPT-5 and GPT-6 models use the Responses API. Other compatible models use Chat Completions. Tool calls, approval reviews and resumed turns stay on the selected provider.
- The Pi launcher and headless worker accept `--provider github-copilot`. See [GitHub Copilot](docs/cli-reference.md#github-copilot) for sign-in and model selection.

## 1.0.0-rc.7

- `/fast`, settings and first-time setup show how much of a plan limit or credit balance the same work would use at each speed. `/fast status` shows the source. The comparison covers eligible ChatGPT models and the temporary Business rate.
- Fast suggestions show usage before selection. Enter on a partial `/fast o` completes `/fast on` so you can review it before applying it.
- Pi and the headless worker share the native app’s [usage rates](docs/cli-reference.md#fast-mode-and-usage). Eligible models without a verified rate are marked explicitly.

## 1.0.0-rc.6

- Slash suggestions put the shortest matching command or argument first. Try `/memory sta` and press Tab to complete `/memory start`. The longer `startup-recall` commands are still one arrow key away.
- Hoppi keeps titles anchored to their notes as you orbit in the browser and the terminal. In the browser, crowded titles fade in place and return when the view clears.
- Model suggestions use the available account list before you first open the picker. A single weekly usage limit appears once in the status bar.

## 1.0.0-rc.5

- A three-second animation assembles the OPPi mark on a fresh interactive start. Type to skip, press Esc or try `/startup replay`. Turn it off under **Settings → Display**.
- Hoppi opens in 3D. Orbit, zoom, switch to 2D or expand the map and read the selected note. The terminal map also rotates and keeps your selection as you filter, switch views or pin notes.
- New local installations use Hindsight 1.3.2. `/memory setup` checks the running version when available. `/memory update` previews a Docker update on a separate copy of the database. `/memory rollback` previews a return to the saved version. Both require confirmation. [Update and recovery guide](docs/memory.md#update-a-local-installation).
- Help recognizes `intro`, `orbit` and `memory rollback`. Search for `rollback` alone to find file recovery first.

## 1.0.0-rc.4

- Native OPPi now opens with project shortcuts, a compact session header and readable Markdown. Help prioritizes command names and includes practical examples. The patch reader shows old and new line numbers and jumps between hunks with [ and ].
- `/plan` produces a read-only proposal. Revise it, discard it or explicitly start implementation under your current permissions. `/rewind` previews file checkpoints, checks for intervening edits and offers redo. `/cd` opens another project with separate session state.
- `/presets suggest` looks for repeated tasks locally. Fill a reusable template or review and save a manual project skill. `/skill-doctor` shows usage, conflicts and estimated context cost.
- Hindsight is the default storage and recall engine for project memory. Hoppi visualizes related notes, pins and the latest recall. Connect explicitly. No old notes are copied. Automatic capture is a separate choice. See the [memory guide](docs/memory.md).
- Failed writes preserve redo history. Conversation rendering removes terminal decoration before redaction. The native terminal and the Pi extension back off on a failed automatic memory request.


## 1.0.0-rc.3

The native terminal now has eleven local commands for reviewing work and reusing a conversation.

- Browse staged, unstaged and untracked changes with `/diff`. Open a patch and switch files without leaving the keyboard. Long paths, quoted filenames, new repositories and protected paths have dedicated handling.
- Use `/status`, `/context`, `/tasks` and `/pwd` to see which session, project, model, tools and work are active.
- Search messages with `/find`, catch up with `/recap` and copy a reply, code block or quotation with `/copy`.
- Save ten prompts or commands with `/presets`. Loading one puts it in the editor for review.
- Use `/rename` for an editable title suggestion and `/export` to save a new Markdown file or copy the conversation.
- Discover these commands in F1 help. The footer menu also opens from `/statusline`.


## 1.0.0-rc.2

- Set up a fresh native profile with a guided walkthrough. Revisit it with `/setup` to choose a model, effort, speed, permissions, memory and appearance.
- See the active provider, readable model name, effort and speed together. Choose Fast, Max or Persistent on supported ChatGPT models. The Pi extension also exposes these options for the current session.
- Browse high-contrast settings and help by topic, or type to search. F1 opens the guide. Alt+K toggles the shortcut strip even when it starts hidden.
- Change memory settings with Space or Enter. Values update in place. Esc returns to the menu or prompt you came from. Installation, manual sync and cleanup ask for confirmation in the menu.
- Keep a paused Persistent turn’s original deadline and speed through approval and restart. Auxiliary reviewers and memory jobs use ordinary requests.


## 1.0.0-rc.1

The first V1 release candidate targets Windows x64. The portable ZIP includes the native terminal, local server, quick start and licenses. The npm packages preserve the Pi-based `oppi` command and add `oppi-native` and `oppi-rs`.

### Native sessions

- Stream model replies, queue follow-ups, redirect a turn with `/steer` and interrupt a stalled response with Ctrl+C.
- Browse commands with `/`, scroll history with Page Up and Page Down, and edit multiline input. Resizing uses terminal events to avoid delays on every key in VS Code.
- Use project instructions, review prompts, multi-question prompts, tasks, tool approvals and session replay. Pausing mid-response preserves the remaining tools and their individual approval checks.
- Use the signed-in Codex model list, honor explicit model selections and refresh a prematurely expired token once before asking for sign-in.
- Connect to an OpenAI-compatible endpoint, ChatGPT/Codex or GitHub Copilot. Optional Hoppi memory supports a Node backend or an opt-in embedded store. Background summaries require an available backend.

### Reliability

- Enforce automatic review timeouts. Discard reviewer replies after cancellation so a late approval cannot start a write.
- Report provider errors, truncated streams, empty replies, locked history and failed smoke tests visibly.
- Keep project history out of Git by default. Allow one writer per store. Keep the provider used for a paused operation when resuming.
- Check artifact versions and dependency notices during packaging. Bundle the prompt catalog with the Pi package and test both interfaces with local providers.

## 0.2.11 - 2026-05-11

### Added

- Began the standalone native/Rust preview line: native evidence gates and packaging groundwork toward the `@oppiai/native` (`oppi-native`) preview build.

## 0.2.4 - 0.2.9 - 2026-04-30

Consolidated same-day publish series. Versions 0.2.2, 0.2.3, and 0.2.10 were never published; the entries below cover everything that shipped between 0.2.1 and 0.2.9.

### Added

- Added Stage 3 plugin marketplace support.
- Added staged Hoppi memory maintenance, a memory-clear handoff path, and a legacy-maintenance note.
- Added an independent plan-runner skill.
- Added an OPPi npm update notice that points users at this changelog.

### Changed

- Updated bundled Pi dependencies to 0.70.6.
- General OPPi CLI polish.

### Fixed

- Fixed the `@oppiai/cli` package `dist` file list so global installs ship the intended files.

## 0.2.1 - 2026-04-29

### Added

- Added `/exit` as OPPi's graceful shutdown command so session shutdown cleanup, Hoppi exit recaps, and exit sync can run before the process closes.
- Added `suggest_next_message`, a high-confidence ghost reply/prediction tool that can show a grey next-message suggestion in the input box.

### Fixed

- Fixed Windows global npm installs by removing Meridian as a hard install-time dependency; `/meridian start` still supports an installed `meridian` command or npx fallback.
- Fixed `ask_user` timeout visibility by rendering a live `m:ss` countdown from the selected timeout value.

### Changed

- Updated the footer hint line while a ghost suggestion is visible: `Enter` sends it, `→` accepts it into the editor, and typing replaces it.
- Updated docs and prompt catalog entries for `/exit` and `suggest_next_message`.

## 0.2.0 - 2026-04-29

### Added

- First public npm release of `@oppiai/cli` and `@oppiai/pi-package`.
- Stage 2 `oppi` CLI wrapper with OPPi package launch defaults, isolated agent dir, `doctor`, and memory helper commands.
