# Changelog

OPPi follows [Semantic Versioning](https://semver.org/) for its documented commands, settings and JSON-RPC interface. Breaking changes raise the major version, compatible features raise the minor version and compatible fixes raise the patch version.

## Unreleased

## 1.4.0 - 2026-12-29

### Added

- The Rust terminal previews attached images in the prompt and saved conversation. Use Alt+V on Windows or `/attach <file>`, then Alt+Delete or `/detach` to remove one.
- **Image previews** in `/settings images` defaults to on. Hiding thumbnails leaves filenames visible. **Block images** controls uploads.
- Native model requests carry image blocks on compatible connections. Saved messages retain small thumbnails, filenames and dimensions. Reopening a chat never reloads the source file.

## 1.3.0 - 2026-12-29

### Launcher migration

- `@oppiai/native` now installs `oppi` for the Rust terminal, alongside `oppi-native` and `oppi-rs`. If the old Pi wrapper owns `oppi`, run `npm uninstall -g @oppiai/cli` before installing the new native package. Existing settings, credentials and session files stay in place. Pi sessions and extensions are not converted.
- The Windows release now contains the portable ZIP and a single npm package. `oppi update` targets `@oppiai/native`. The JSON diagnostics list all three Rust commands in `bins`. The old `legacyCli` entry now reports `preserved: false`. The Pi wrapper and extension stay in the repository for shared code and tests.

### Added

- Open browser sign-in links yourself from **/login → Add another profile** or with `/login account <provider> --no-browser`. The private field accepts the full redirect URL from a trusted browser. OpenRouter and Claude Console keep their code prompts.
- Choose global or mainland China billing for StepFun. The new `stepfun-plan` and `stepfun-plan-cn` connections use Step Plan credits. `stepfun` and `stepfun-cn` use pay-as-you-go billing. Each has a separate key, model list and worker configuration.
- See separate five-hour and weekly balances for Claude.ai in the footer. Open `/usage` for reset times, model-specific limits and usage credits when Claude Code reports them. Checking usage sends no model prompt.
- Review a Claude Code sign-out with `/logout subscription claude --sign-out`. Confirm only when the intended profile is active. Normal `/logout` keeps the client signed in.

### Changed

- Updated the bundled models from Oh My Pi. If you saved the [retired Umans GLM 5.4 lab model](https://app.umans.ai/status), select a replacement with `/model` and check its billing before continuing.

### Fixed

- OPPi checks for a changed login before retrying a rejected request or returning a tool result, including after restoring a paused turn. Claude Code and Grok use the account details reported by the client.
- Muse Code keeps rolling and weekly balances separate. OPPi stops before running a tool if the client switches to API billing or reports overage mid-turn.
- The Rust launcher [checks Claude Code on Windows](docs/cli-reference.md#claude-and-anthropic). It recognizes a verified Any Buddy pet change and lets you review other digest mismatches in `/login claude check`. Use `/login claude forget` to revoke a file approval. Explicit Claude Code handoff now checks the same billing fields as the subscription bridge.

## 1.2.0 - 2026-12-27

### Added

- `/memory setup` walks through installing or connecting Hindsight, choosing a model and saving memories. New connections suggest automatic turn notes. Existing connections keep their saving preference. `/memory check` reports service health and version.
- Native `/login`, `/setup`, settings and workers share named accounts, private keys, cloud credentials, managed tokens and local servers. See the [connection guide](docs/providers.md) and [provider comparison](docs/provider-parity.md).
- Press **Tab** on an API key row to keep separate work and personal keys. Workers can select one with `--auth saved-key:work`. A rejected key does not switch the billing source.
- Sign in with ChatGPT, OpenRouter, Radius, Otari and Kilo. OpenRouter also supports code entry from another device. Registered apps can also use GitHub Copilot, Kimi Code, xAI, Google, Entra, GitLab Duo and Stencil. Snowflake supports local application OAuth.
- Claude Console profiles, API keys and federated identities use the Rust Messages client with OPPi tools, streaming and token receipts. Choose browser or code sign-in with the optional Anthropic helper. Organization-scoped keys stay paired with the selected workspace.
- [Subscription clients](docs/providers.md#subscription-clients) let you use Claude Code, Google Antigravity, Muse Code, Kimi Code, Grok, Copilot CLI, GitLab Duo, Kiro and Mistral Vibe from Rust OPPi. Sign in through the official client. Choose models, approve project tools and check usage inside OPPi. A missing login stops the turn. Wide terminals show billing details next to the account list. Use `/logout subscription <name>` to disconnect while keeping the client signed in.
- Switch between [Claude.ai profiles](docs/providers.md#claude) in `/login claude`. Each plan has its own Claude Code login. The status bar shows the name, and workers can select it with `--provider anthropic --auth bridge:work`.
- The subscription picker offers Claude SSO, Google sign-in from another device and Copilot CLI browser or enterprise login. [Direct GitHub Copilot profiles](docs/providers.md#github-copilot) keep personal and enterprise credentials separate.
- `/model refresh` reads each Claude model’s effort choices from Claude Code. `/effort` distinguishes `xhigh` and `max` when available.
- `/usage` shows Otari’s shared USD budget when the key grants usage access. xAI API receipts use the provider’s reported charge when available.
- Claude on Microsoft Foundry supports resource keys and Microsoft Entra ID. Google Vertex accounts support Claude and other enabled partner models. Google Cloud profiles support a single delegated service account.
- `/model refresh` and **Shift+Tab** in the model picker support 95 providers. Refresh preserves the selected model, effort and billing method. Bedrock Mantle includes Claude Messages and xAI account connections include Grok Build.
- Added Gemini and Vertex streaming, AWS request signing and ConverseStream, OpenCode Zen and Go, provider-specific tool replay and optional search and decision tools.

### Changed

- Shell commands no longer inherit known provider and cloud credentials. On Windows each job receives only its own standard streams. Long PATH values keep the first complete entries that fit the Windows command interpreter. See the [Windows shell limits](docs/providers.md#shell-tools-on-windows).
- Type a profile name in `/login` to find a saved connection. `/login claude` marks the active profile. Reconnecting retains explicit model, effort and speed choices. Claude browser sign-in requires a fresh name to protect existing credentials. Review a changed Claude Console workspace in `/login manage` before relinking.
- `PI_OFFLINE=1` defers automatic model discovery and usage checks. Use `/model refresh` or `/usage` for an explicit check.
- The Windows app protects new account records with DPAPI. Saved credentials and worker selections stay bound to the selected provider and billing method. Existing Codex and Copilot logins remain separate.
- `/usage` identifies the active connection and distinguishes plan use, provider-reported cost and estimates. The status bar shows the selected profile. Eligible GitHub user tokens can read account-wide AI credit totals. Antigravity and Kiro receipts count usage once per agent task, including pauses for tool approvals.
- Kilo can show your personal or organization balance in `/usage` with optional profile permission. The default login requests inference alone.
- `/model refresh` follows Claude, Gemini and Fireworks model pages. `/usage` can read an individual Fireworks Nexus estimate for the current month.
- Claude Platform on AWS supports a workspace-specific key, IAM or a named AWS SDK profile. Region and workspace stay attached to the saved connection.
- Claude on Google Cloud supports Google browser login, named or default ADC and externally renewed access tokens for Anthropic-managed workspaces.
- Command Code receives its required per-conversation header across tool calls and resume. Stencil Cloud uses bearer authentication on every inference route.
- Pi’s effort picker follows the selected model’s supported levels. Usage includes Claude, OpenCode and other configured providers. Turn receipts identify plan keys separately from metered requests.
- The Rust terminal frames your prompts in inset bubbles and gives OPPi replies and tool results separate backgrounds. Wrapped lines keep their role markers, including in the plain theme.

### Fixed

- The Windows terminal checks pasted key events together before drawing the prompt. Editing a recognized sign-in secret can no longer expose a fragment.
- Native workers keep the selected connection’s model when automatic discovery is offline or temporarily unavailable. An explicit model still wins.
- Fire Pass and ClinePass use the correct model IDs on requests. Fireworks Nexus Auto shows API billing. Incompatible Fire Pass keys stop before a request.
- Model lists reject echoed credentials and misleading terminal controls. A refresh no longer puts a removed model back in the picker.
- Claude Console browser sign-in uses a separate SDK directory. Linked profiles check the credential owner and permissions again after renewal.
- Older GitHub Copilot connections retry once after an early token rejection. Codex and Copilot keep extra profile fields during renewal and stop if a different account takes over.
- Antigravity checks the account’s quota before sending a prompt. OPPi stops on missing quota or reported API billing. Incomplete GitHub token renewals leave the saved profile intact. Older Copilot profiles recognize enterprise hosts regardless of capitalization. Conflicting hosts stop the request.
- Switching providers clears stale account limits. The footer shows token totals separately from measured quotas and prioritizes a weekly limit on narrow screens.
- Both OPPi palettes load under Pi’s strict theme validation. Tool and permission states use the active theme’s success, warning and error colors.
- Pi settings scroll with the selection on smaller terminals and preserve the header-only startup option and maximum thinking level.
- On Windows, Pi RPC gives older Node.js releases extra time to close pending work after streaming. For the upstream shutdown fix, use [Node.js 24.20](https://nodejs.org/en/blog/release/v24.20.0) or later in the 24.x line, or [26.7](https://nodejs.org/en/blog/release/v26.7.0) or later in the 26.x line.
- Pi’s `image_gen` keeps the selected billing method after a failed request. Separate image billing uses `OPPI_IMAGE_API_KEY`. Pi’s `shell_exec` also filters provider credentials from its child environment.
- Credential filters for Hindsight, tool arguments, rendered text and feedback now recognize common Google key formats.
- Updated the Rust TLS, certificate, JSON and URL libraries to address published security advisories. The terminal now uses Ratatui 0.30.2 and no longer depends on the unmaintained `paste` crate.

### Windows release

- The [portable x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.2.0/OPPi-1.2.0-win32-x64.zip) includes the offline model guide and account screenshots. [Checksums and npm archives](https://github.com/RemindZ/oppi/releases/tag/v1.2.0) are available on GitHub.
- The [Windows executables are unsigned](docs/code-signing.md). On some Windows 11 installations, restricted commands can fail to start Git, PowerShell or Rust. [Details and limitations](docs/providers.md#shell-tools-on-windows).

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
