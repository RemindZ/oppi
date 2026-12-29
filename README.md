# ![OPPi](docs/images/oppi-startup.png)

**A Rust coding assistant for your terminal.** Plan a change, inspect a patch and pick up the same conversation tomorrow. Connect Claude, ChatGPT, Gemini, GitHub Copilot or a [local model](docs/windows-portable.md#configuration-and-troubleshooting).

[Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.4.0/OPPi-1.4.0-win32-x64.zip) · [Install with npm](#install-with-npm) · [Screenshots](#a-session-in-pictures) · [Images in chat](#images-in-chat) · [Release notes and checksums](https://github.com/RemindZ/oppi/releases/tag/v1.4.0) · [Compare providers](docs/provider-parity.md)

**New in 1.4.0** · [Attach screenshots](#images-in-chat) and see them as you type, scroll back or reopen a chat.

## Install the Rust app

**OPPi 1.4.0 for Windows x64** includes the Rust terminal and local server. [What’s new in 1.4.0](CHANGELOG.md#140---2026-12-29)

**OPPi 1.4.0 is unsigned.** We’re preparing for free Windows signing through SignPath Foundation. See our [Code signing policy](docs/code-signing.md) and [Privacy policy](docs/privacy.md).

### Install with npm

Use x64 Node.js 20.6 or newer. Open PowerShell in a project you trust.

**Upgrading from the Pi wrapper?** Run `npm.cmd uninstall -g @oppiai/cli` first to free the `oppi` command. Your OPPi settings, logins and session files stay in place. The Rust client has its own conversation history.

```powershell
npm i -g @oppiai/native
oppi
```

Check the version with `oppi --version`. Try `oppi --mock "hello"` without signing in. The previous Rust commands `oppi-rs` and `oppi-native` still work. If PowerShell requires signed scripts, use `npm.cmd` and `oppi.cmd`. To update, run `oppi update`.

[View on npm](https://www.npmjs.com/package/@oppiai/native) · [Windows installation help](docs/cli-reference.md#if-an-npm-install-script-cannot-find-node-on-windows) · [Install from GitHub](#install-with-npm-from-github)

The 1.4.0 npm package includes the Rust terminal, local server and management commands. It installs without additional npm dependencies. [Dependency and credential details](docs/cli-reference.md#npm-dependencies)

### Portable ZIP

[Download the Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.4.0/OPPi-1.4.0-win32-x64.zip). Extract **all** files together. Open PowerShell in the extracted folder.

```powershell
$oppi = (Resolve-Path .\oppi.exe).Path
& $oppi --version
& $oppi --mock "hello"
```

In that PowerShell window, change to your project folder and run `& $oppi`. Keep `oppi.exe` and `oppi-server.exe` together. The unsigned portable build runs without Node.js, npm or a Rust toolchain. [Windows quick start](docs/windows-portable.md)

### Install with npm from GitHub

<details>
<summary>Install the exact 1.4.0 Rust package without changing global commands</summary>

With x64 Node.js 20.6 or newer, run this in PowerShell. It installs just the native package in your user folder.

```powershell
$release = "https://github.com/RemindZ/oppi/releases/download/v1.4.0"
$dir = Join-Path $env:LOCALAPPDATA "Programs\OPPi\1.4.0"
npm.cmd install --prefix "$dir" --ignore-scripts "$release/oppiai-native-1.4.0.tgz"
if ($LASTEXITCODE) { throw "OPPi installation failed" }
$oppi = Join-Path $dir "node_modules\.bin\oppi.cmd"
& $oppi --version
& $oppi --mock "hello"
```

Open a project you trust and run `& $oppi`. You can start OPPi again in a new PowerShell window with the same installed launcher.

```powershell
$oppi = "$env:LOCALAPPDATA\Programs\OPPi\1.4.0\node_modules\.bin\oppi.cmd"
& $oppi
```

</details>

## Your first session

1. Choose an account in setup or skip sign-in and return with `/setup`. For Copilot, enter the device code on GitHub and use `/model` to pick a model.
2. Choose `/permissions read-only` to explore. The usual `auto-review` mode can approve actions automatically.
3. Try **Where does this app start, and which test covers it?** Use `/plan` before editing, `/diff` to inspect changes and `/exit` to get a resume command.

## Images in chat

[![OPPi showing two game backgrounds in a sent message and a third preview beside the next draft](docs/images/oppi-image-chat.png)](docs/images/oppi-image-chat.png)

*A sample project with a simulated reply. The two images above the reply are in the chat history. The image below is attached to the next draft.*

Choose a model that supports images. You can attach up to four PNG, JPEG, WebP, GIF or BMP files to a message.

Copy a screenshot and press **Alt+V** on Windows, or type `/attach "Moon lake.png"` and press Enter. OPPi shows the image in the prompt while you type. Press Enter again to send it. The thumbnail stays with your message when you scroll back or reopen the chat.

To remove a specific image, enter `/detach 2` for the second attachment or `/detach all` to clear the set. Your caption stays in place.

**Alt+Delete** removes the last attachment without clearing your text. Open **`/settings images` → Image previews** to switch between thumbnails and filenames. Previews are on by default. **Block images** prevents uploads separately.

| Image settings | Previews switched off |
| --- | --- |
| [![Image previews selected in the Images settings, with resize and upload controls below](docs/images/oppi-image-settings.png)](docs/images/oppi-image-settings.png) | [![The sent message and draft show filenames in place of thumbnails](docs/images/oppi-image-labels.png)](docs/images/oppi-image-labels.png) |

Saved chats keep a small thumbnail and the filename even when previews are hidden. Reattach the original to have the model inspect it again. See [image formats, connection support and storage](docs/cli-reference.md#image-attachments).

## Connect a provider

See the [account guide](docs/providers.md) and [Pi / Oh My Pi comparison](docs/provider-parity.md). The Windows ZIP includes `providers.html`, a searchable offline guide to 121 model connections.

Open `/login` to choose a saved connection, browser login, private key or local server. Confirm the provider and billing method in `/usage`, then choose a model with `/model`. Press **Shift+Tab** in the picker or use [`/model refresh`](docs/providers.md#model-lists) to check availability. Save a startup choice through `/setup`. Never paste a key into the chat.

| Connect | In the Rust terminal |
| --- | --- |
| ChatGPT | `/login account openai` or select an existing Codex connection |
| Claude.ai plan | Install [Claude Code](https://code.claude.com/docs/en/setup). On Windows, [check its signature](docs/cli-reference.md#claude-and-anthropic). Then use `/login subscription claude` and `/model sonnet`. Use `/login claude` → **Add Claude.ai profile** for [separate work and personal logins](docs/providers.md#claude). OPPi runs the tools and checks permissions. |
| Google AI, Muse Code, Kimi, Grok, Copilot CLI, GitLab Duo, Kiro or Mistral Vibe | Choose a [subscription client](docs/providers.md#subscription-clients) in `/login`. For Google, install Antigravity CLI and run `/login subscription google`. |
| Claude API | `/login claude` for a Console profile, developer key or workload identity. [Sign in by browser or code](docs/providers.md#claude) with the optional Anthropic helper. |
| Claude through a cloud account | [Choose the billed workspace](docs/providers.md#claude-through-a-cloud-provider) in `/login claude`. Foundry, Claude on Google Cloud, Vertex, Claude Platform on AWS and Bedrock use separate connections. |
| GitHub Copilot | `/login copilot` for Copilot CLI, a fine-grained token or [personal and enterprise device login](docs/providers.md#github-copilot) |
| Gemini API | `/login key google browser` or connect your Google Cloud project |
| Kimi Code | `/login key kimi-code-global` or `/login key kimi-coding` for China |
| Meta or xAI API | `/login key meta browser` or `/login key xai browser` |
| OpenRouter | `/login account openrouter` to authorize a key with a spending limit. Add `--no-browser` to sign in on another device. |
| OpenCode | `/login key opencode` for Zen or `/login key opencode-go` for Go |
| Ollama | `/login local ollama` with your local server running |

To keep work and personal keys separate, press **Tab** on a provider in `/login key`. For example, `/login key anthropic --name studio` saves a key. `/login saved anthropic studio` selects it again. Workers can use `--provider anthropic --auth saved-key:studio`.

| First-time account setup | Review usage after a tool call |
| --- | --- |
| [![Connect a provider in OPPi for Windows](docs/images/oppi-account-setup.png)](docs/images/oppi-account-setup.png) | [![Copilot CLI usage from two simulated calls](docs/images/oppi-usage.png)](docs/images/oppi-usage.png) |

## A session in pictures

These screenshots show a sample project using local model fixtures. Select any image to enlarge it.

![OPPi in a Windows terminal, with project shortcuts and the GitHub Copilot status bar](docs/images/oppi-home.png)

| Choose an account with `/setup` | Search preferences with `/settings` |
| --- | --- |
| [![Setup with account, plan and API choices](docs/images/oppi-setup.png)](docs/images/oppi-setup.png) | [![General settings and sign-in controls](docs/images/oppi-settings.png)](docs/images/oppi-settings.png) |
| **Follow a conversation and its tool calls** | **Inspect the patch with `/diff`** |
| [![User bubbles, read tool and OPPi replies in a sample project](docs/images/oppi-review.png)](docs/images/oppi-review.png) | [![Staged and unstaged files with additions and deletions](docs/images/oppi-diff.png)](docs/images/oppi-diff.png) |

**Optional project memory.** Run `/memory setup` to install or connect Hindsight. Choose searchable text or a separate model for facts. **Automatic** is preselected for a new connection. Review and confirm to start saving short excerpts of completed tasks and replies per project. [Read the setup guide and privacy controls](docs/memory.md).

| Choose a memory model | Inspect the automatically saved note |
| --- | --- |
| [![Hindsight model choices in OPPi](docs/images/oppi-hindsight-setup.png)](docs/images/oppi-hindsight-setup.png) | [![One completed task and answer in the project bank](docs/images/oppi-memory-turn.png)](docs/images/oppi-memory-turn.png) |

![Hoppi's 3D memory map showing the project notes connected to a receipt design decision](docs/images/oppi-hoppi.png)

## Which command should I use?

| Distribution | Launcher | What opens |
| --- | --- | --- |
| [Windows ZIP](https://github.com/RemindZ/oppi/releases/tag/v1.4.0) | `oppi.exe` | Portable Rust terminal |
| `npm i -g @oppiai/native` | `oppi` | Rust terminal with package management |
| Previous command names | `oppi-rs` or `oppi-native` | The same Rust terminal |

The [GitHub npm archive](#install-with-npm-from-github) puts launchers in `$dir\node_modules\.bin`. Use `--line` for plain text or `--no-ratatui` for the alternate native renderer. The Rust client has its own conversation history.

## Inside the native shell

| Task | Action |
| --- | --- |
| Find a command | F1 or `/help`, then type to search |
| Show or hide the shortcut strip | Alt+K |
| Review preferences or repeat setup | `/settings` or `/setup` |
| Replay or disable the three-second intro | `/startup replay` or `/startup animation off` |
| Explore memory in 3D | `/memory map` in the terminal or `/memory dashboard` in a browser |
| Set up, check or update Hindsight | `/memory setup` for the guide, `/memory check` for the version, `/memory update` for a preview |
| Pick model, effort and speed | `/model`, `/effort` and `/fast` |
| Check access before editing | `/permissions` |
| Respond to a pending operation | `/approve` or `/deny` |
| Queue a text follow-up during a turn | Enter |
| Redirect a running turn | `/steer <message>` |
| Stop a running turn | Ctrl+C or Escape |
| Draft a read-only proposal and choose whether to implement | `/plan` |
| Inspect or restore file checkpoints | `/rewind` and `/rewind redo` |
| Change project or return to the last one | `/cd` and `/cd -` |
| Read earlier output | Page Up and Page Down |
| See session, usage, context and access | `/status`, `/context` and `/pwd` |
| Inspect local Git changes | `/diff`, then Enter to open a patch |
| Ask the model for a review | `/review` |
| See work in progress or catch up | `/tasks`, `/todos` and `/recap` |
| Search messages or copy part of an answer | `/find` and `/copy` |
| Find recurring requests and preview a project skill | `/presets suggest` |
| Check skill usage, problems and approximate cost | `/skill-doctor` |
| Reuse a prompt | `/presets`, then Enter to load it for editing |
| Name a session and save it as Markdown | `/rename` and `/export` |
| Diagnose an issue | `/debug` shows session log paths |
| Leave and return | `/exit`, then use the printed command in the same project |

Manage recall and saving in `/memory`. Pause automatic saving with `/memory capture off` or switch memory off with `/memory off`. Your old stores stay separate. [Updates and rollback](docs/memory.md#update-a-local-installation) require confirmation.

The [command guide](docs/cli-reference.md#native-workspace-commands) includes shortcuts and line-mode examples. The [release notes comparison](docs/command-review.md) explains how the latest Claude Code and Codex terminal changes informed the native commands.

The status bar shows provider, model, effort and speed. Standard is the default. On eligible ChatGPT models, open `/fast` or run `/fast status` to compare plan usage and credits without switching. For Astra 6.3 and Sol 6.2, work that uses 1% of a limit on Standard normally uses about 2% on Fast. See [model rates and the temporary Business exception](docs/cli-reference.md#fast-mode-and-usage). Use `/fast off` and `/effort auto` to return to Standard and the model’s recommended effort.

The normal permission mode is `auto-review`. It can authorize actions automatically. Use `default` for interactive approval of ordinary project writes. Check the actual host sandbox status before relying on isolation. Provider calls may cost money. A cancelled request can continue at the provider while OPPi discards late results.

## New in 1.3

- Run `oppi` to open Rust OPPi. The Windows ZIP still runs without Node.js.
- Check a modified Claude Code file with `/login claude check`. OPPi [recognizes verified Any Buddy changes](docs/providers.md#claude) and asks before trusting other digest mismatches.
- See Claude.ai usage by time window, choose a Step Plan connection or [sign in from a different browser](docs/providers.md#sign-in-from-another-machine).

## New in 1.2

- Use [Claude Code or Antigravity](docs/providers.md#subscription-clients) in the background. OPPi keeps the conversation, tool approvals and memory in your terminal.
- Keep separate work and personal accounts. Check the active profile and billing method in `/usage` before your first turn.
- Follow `/memory setup` to connect Hindsight and choose how to save project memories. [Review the data each service receives](docs/privacy.md).
- Read the [Windows shell limits](docs/providers.md#shell-tools-on-windows) if Git or PowerShell fails in a restricted process.

## New in 1.1

- [Connect MCP servers](docs/cli-reference.md#connect-an-mcp-server) over stdio or Streamable HTTP. Run `/mcp list` and review a server with `/mcp trust <id>` before allowing it to run.
- Review [turn usage](docs/cli-reference.md#turn-usage) below each reply. OPPi labels estimates and distinguishes Copilot credits from ChatGPT plan usage.
- Use `/memory model` and `/memory extraction` to opt into [Hindsight fact extraction](docs/memory.md#choose-a-model-for-facts). This can send saved text to a separate provider.

## Run from source

Use a current stable Rust toolchain, Node.js 22.19 or later and the pnpm version pinned in `package.json`.

```sh
pnpm install --frozen-lockfile
pnpm -r --if-present build
cargo build --locked -p oppi-server -p oppi-shell
node packages/native/dist/main.js doctor
node packages/native/dist/main.js smoke --mock --json
node packages/native/dist/main.js
```

On Windows, `./scripts/rust-dev-startup.ps1` builds and launches the native shell. Use `--no-build` for subsequent starts. The [CLI reference](docs/cli-reference.md) covers settings, plugins, optional memory and provider integrations. The [runtime protocol](docs/runtime-jsonrpc.md) describes the experimental JSON-RPC interface.

## Test and package

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
pnpm -r --if-present check
pnpm -r --if-present build
pnpm -r --if-present test
pnpm run test:native-session
pnpm run test:pi-session
pnpm run test:hindsight
```

Both session suites start local HTTP fixtures. They exercise the real clients, streaming parsers and extension loading without using a model account. For Windows x64 packaging run `pnpm package:windows` with PowerShell 7. The script writes the portable folder, ZIP, one native npm archive and SHA-256 checksums under `output/`. It does not publish or install globally. Set `OPPI_HINDSIGHT_TEST_URL` only to a disposable Hindsight instance for the additional live storage cases. The tests write synthetic records. Set `OPPI_PLAYWRIGHT` to a Playwright module and use `pnpm run test:hoppi` to check the browser layout.

### Versioning and releases

OPPi uses [Semantic Versioning](https://semver.org/). Add user-visible changes to **Unreleased** in the [changelog](CHANGELOG.md). Before packaging, move those entries under a dated version heading and keep the Rust workspace, root manifest and `@oppiai/native` version in sync. Tag the tested commit `vMAJOR.MINOR.PATCH`. Publish only `@oppiai/native`, using `latest` for stable releases and `rc` for prereleases. The Pi workspaces are private.

To check for known dependency advisories, run `pnpm audit --prod` and [`cargo deny --locked --workspace check advisories`](https://embarkstudios.github.io/cargo-deny/checks/advisories/). The first command checks the JavaScript packages. The second checks the Rust dependencies in `Cargo.lock`.

Follow the [Windows signing procedure](docs/windows-signing.md) for a SignPath release. A local `pnpm package:windows` build is unsigned.

## Report issues

Use [GitHub Issues](https://github.com/RemindZ/oppi/issues). Include the version, terminal, steps and expected result. Remove credentials, private paths and project content from any logs.

[Changelog](CHANGELOG.md) · [License](LICENSE) · [Attributions](ATTRIBUTIONS.md)
