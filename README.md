# OPPi

**A Rust coding assistant for your terminal.** Plan a change, inspect a patch and pick up the same conversation tomorrow. Connect ChatGPT, GitHub Copilot or a [local model](docs/windows-portable.md#configuration-and-troubleshooting).

[Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.1.0/OPPi-1.1.0-win32-x64.zip) · [Install with npm](#install-with-npm) · [Screenshots](#a-session-in-pictures) · [Release notes and checksums](https://github.com/RemindZ/oppi/releases/tag/v1.1.0)

![OPPi in a Windows terminal, with project shortcuts and the GitHub Copilot status bar](docs/images/oppi-home.png)

## Install the Rust app

**OPPi 1.1.0 for Windows x64** includes the Rust terminal and local server. [What’s new in 1.1.0](CHANGELOG.md#110---2026-12-22)

**OPPi 1.1.0 is unsigned.** We’re preparing for free Windows signing through SignPath Foundation. See our [Code signing policy](docs/code-signing.md) and [Privacy policy](docs/privacy.md).

### Install with npm

With x64 Node.js 20.6 or newer, run this in PowerShell to install **1.1.0** directly from the GitHub release.

```powershell
npm i -g https://github.com/RemindZ/oppi/releases/download/v1.1.0/oppiai-native-1.1.0.tgz
oppi-rs --version
oppi-rs
```

For the short command, check `npm view @oppiai/native version` first. Once it shows 1.1.0 or later, use `npm i -g @oppiai/native`. If it shows 1.0.0, use the URL above.

`oppi-native` launches the same app. Try `oppi-rs --mock "hello"` without signing in.

[View on npm](https://www.npmjs.com/package/@oppiai/native) · [Windows installation help](docs/cli-reference.md#if-an-npm-install-script-cannot-find-node-on-windows) · [Install from GitHub](#install-with-npm-from-github)

The 1.1.0 npm package includes the Rust terminal, local server and management commands. It installs without additional npm dependencies. [Dependency and credential details](docs/cli-reference.md#npm-dependencies)

### Portable ZIP

[Download the Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.1.0/OPPi-1.1.0-win32-x64.zip). Extract **all** files together. Open PowerShell in the extracted folder.

```powershell
$oppi = (Resolve-Path .\oppi.exe).Path
& $oppi --version
& $oppi --mock "hello"
```

In that PowerShell window, change to your project folder and run `& $oppi`. Keep `oppi.exe` and `oppi-server.exe` together. The unsigned portable build runs without Node.js, npm or a Rust toolchain. [Windows quick start](docs/windows-portable.md)

### Install with npm from GitHub

<details>
<summary>Install the exact 1.1.0 Rust package without changing global commands</summary>

With x64 Node.js 20.6 or newer, run this in PowerShell. It installs just the native package in your user folder.

```powershell
$release = "https://github.com/RemindZ/oppi/releases/download/v1.1.0"
$dir = Join-Path $env:LOCALAPPDATA "Programs\OPPi\1.1.0"
npm.cmd install --prefix "$dir" --ignore-scripts "$release/oppiai-native-1.1.0.tgz"
if ($LASTEXITCODE) { throw "OPPi installation failed" }
$oppi = Join-Path $dir "node_modules\.bin\oppi-native.cmd"
& $oppi --version
& $oppi --mock "hello"
```

Open a project you trust and run `& $oppi`. You can start OPPi again in a new PowerShell window with the same installed launcher.

```powershell
$oppi = "$env:LOCALAPPDATA\Programs\OPPi\1.1.0\node_modules\.bin\oppi-native.cmd"
& $oppi
```

</details>

## Your first session

1. Choose **ChatGPT** or **GitHub Copilot** in setup. You can skip sign-in and return with `/setup`. For Copilot, enter the device code on GitHub, then use `/model` to pick a model.
2. Choose `/permissions read-only` to explore. The usual `auto-review` mode can approve actions automatically.
3. Try **Where does this app start, and which test covers it?** Use `/plan` before editing, `/diff` to inspect changes and `/exit` to get a resume command.

With both accounts saved and the global npm launcher installed, run `oppi-rs --provider github-copilot` to choose Copilot. In a running session use `/login github-copilot`. [Provider options](docs/cli-reference.md#github-copilot)

## A session in pictures

These screenshots show a sample project using local model fixtures. Select any image to enlarge it.

| Choose an account with `/setup` | Search preferences with `/settings` |
| --- | --- |
| [![Setup with GitHub Copilot highlighted](docs/images/oppi-setup.png)](docs/images/oppi-setup.png) | [![General settings and sign-in controls](docs/images/oppi-settings.png)](docs/images/oppi-settings.png) |
| **Review a receipt formatter** | **Inspect the patch with `/diff`** |
| [![Example review of a currency formatter with a suggested test](docs/images/oppi-review.png)](docs/images/oppi-review.png) | [![Staged and unstaged files with additions and deletions](docs/images/oppi-diff.png)](docs/images/oppi-diff.png) |

**Optional project memory.** Hindsight stores notes and Hoppi shows how they connect. Try `/memory map` in the terminal or `/memory dashboard` in the browser. [Connect a memory bank](docs/memory.md)

![Hoppi's 3D memory map showing the project notes connected to a receipt design decision](docs/images/oppi-hoppi.png)

## Which command should I use?

| Distribution | Launcher | What opens |
| --- | --- | --- |
| [Windows ZIP](https://github.com/RemindZ/oppi/releases/tag/v1.1.0) | `oppi.exe` | Portable Rust terminal |
| [Rust package](#install-with-npm) | `oppi-rs` or `oppi-native` | Rust terminal with package management |
| [Pi client and extensions](docs/cli-reference.md#test-the-packages-without-changing-your-global-installation) | `oppi` | Pi client, Node.js 22.19 or later |

The [GitHub npm archive](#install-with-npm-from-github) puts both native launchers in `$dir\node_modules\.bin`. Native and Pi can share account settings. Each has its own conversation history. Use `--line` for plain text or `--no-ratatui` for the alternate native renderer.

## Inside the native shell

| Task | Action |
| --- | --- |
| Find a command | F1 or `/help`, then type to search |
| Show or hide the shortcut strip | Alt+K |
| Review preferences or repeat setup | `/settings` or `/setup` |
| Replay or disable the three-second intro | `/startup replay` or `/startup animation off` |
| Explore memory in 3D | `/memory map` in the terminal or `/memory dashboard` in a browser |
| Check or update local Hindsight | `/memory setup` for the installed version, `/memory update` for a preview |
| Pick model, effort and speed | `/model`, `/effort` and `/fast` |
| Check access before editing | `/permissions` |
| Respond to a pending operation | `/approve` or `/deny` |
| Queue a follow-up during a turn | Enter |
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

Project memory is optional. [Hindsight stores the notes and Hoppi visualizes them](docs/memory.md). Use `/memory setup` to check an existing service or `/memory start` to review local Docker setup. Connect explicitly before recall. Automatic saving is off initially. Existing stores stay separate. Starting an older service keeps its version. [Updates and rollback](docs/memory.md#update-a-local-installation) require confirmation.

The [command guide](docs/cli-reference.md#native-workspace-commands) includes shortcuts and line-mode examples. The [release notes comparison](docs/command-review.md) explains how the latest Claude Code and Codex terminal changes informed the native commands.

The status bar shows provider, model, effort and speed. Standard is the default. On eligible ChatGPT models, open `/fast` or run `/fast status` to compare plan usage and credits without switching. For Astra 6.3 and Sol 6.2, work that uses 1% of a limit on Standard normally uses about 2% on Fast. See [model rates and the temporary Business exception](docs/cli-reference.md#fast-mode-and-usage). Use `/fast off` and `/effort auto` to return to Standard and the model’s recommended effort.

The normal permission mode is `auto-review`. It can authorize actions automatically. Use `default` for interactive approval of ordinary project writes. Check the actual host sandbox status before relying on isolation. Provider calls may cost money. A cancelled request can continue at the provider while OPPi discards late results.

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
node packages/cli/dist/main.js doctor
node packages/native/dist/main.js doctor
node packages/native/dist/main.js smoke --mock --json
node packages/native/dist/main.js
```

On Windows, `./scripts/rust-dev-startup.ps1` builds and launches the native shell. Use `--no-build` for subsequent starts or `--pi-ui` for Pi. The [CLI reference](docs/cli-reference.md) covers settings, plugins, optional memory and provider integrations. The [runtime protocol](docs/runtime-jsonrpc.md) describes the experimental JSON-RPC interface.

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

Both session suites start local HTTP fixtures. They exercise the real clients, streaming parsers and extension loading without using a model account. For Windows x64 packaging run `pnpm package:windows` with PowerShell 7. The script writes the portable folder, ZIP, three npm archives and SHA-256 checksums under `output/`. It does not publish or install globally. Set `OPPI_HINDSIGHT_TEST_URL` only to a disposable Hindsight instance for the additional live storage cases. The tests write synthetic records. Set `OPPI_PLAYWRIGHT` to a Playwright module and use `pnpm run test:hoppi` to check the browser layout.

### Versioning and releases

OPPi uses [Semantic Versioning](https://semver.org/). Add user-visible changes to **Unreleased** in the [changelog](CHANGELOG.md). Before packaging, move those entries under a dated version heading and keep the Rust workspace, root manifest, three shipping packages and their dependency pins in sync. Tag the tested commit `vMAJOR.MINOR.PATCH`. Publish stable packages under `latest` and prereleases under `rc`, in dependency order from `@oppiai/pi-package` to `@oppiai/cli` to `@oppiai/native`.

Follow the [Windows signing procedure](docs/windows-signing.md) for a SignPath release. A local `pnpm package:windows` build is unsigned.

## Report issues

Use [GitHub Issues](https://github.com/RemindZ/oppi/issues). Include the version, terminal, steps and expected result. Remove credentials, private paths and project content from any logs. The Pi package also includes `/bug-report` and `/feature-request` for configured intake services.

[Changelog](CHANGELOG.md) · [License](LICENSE) · [Attributions](ATTRIBUTIONS.md)
