# OPPi

**1.0.0-rc.8** · A coding assistant for the terminal. Open a project, ask about the code, review proposed edits, run checks and come back to the same conversation later.

## Try the Windows release candidate

[Download the Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.0.0-rc.8/OPPi-1.0.0-rc.8-win32-x64.zip). Extract the whole folder and keep the two executables together. Open PowerShell in the extracted folder.

```powershell
$oppi = (Resolve-Path .\oppi.exe).Path
& $oppi --version
& $oppi --mock "hello"
```

The mock runs a local scripted turn. For a real session, change to a project you trust and run `& $oppi`. Follow the setup guide to connect an account, choose the defaults and review permissions. Existing profiles can run `/setup` anytime. With ChatGPT, OPPi selects a model from your account’s list. Type `/model` to change it. Start with `/permissions read-only` and try **Which files should I read first to understand how this project starts?**

**GitHub Copilot** is available in setup. In an existing session, use `/login github-copilot`, enter the device code on GitHub and open `/model`. With both ChatGPT and Copilot saved, start the Windows app with `& $oppi --provider github-copilot`. See [provider selection](docs/cli-reference.md#github-copilot) for Pi and the headless worker.

The native shell and local server run without a Node.js or Rust installation. Optional integrations can require other software. See the [Windows quick start](docs/windows-portable.md) for sign-in, API endpoints, session storage and troubleshooting.

## Which command should I use?

| Distribution | Command | Purpose |
| --- | --- | --- |
| Windows x64 ZIP | `oppi.exe` by path | Recommended way to evaluate the native V1 candidate. Leaves existing global commands alone. |
| `@oppiai/native` | `oppi-native` or `oppi-rs` | Same native UI plus package management through the CLI. The archive must match your platform. |
| `@oppiai/cli` | `oppi` | Existing Pi-based route, with the OPPi extension package. Use this for Pi extensions and Pi sessions. |
| Native fallback | `--line` or `--no-ratatui` | Plain text or the alternate terminal renderer. |

The [GitHub release](https://github.com/RemindZ/oppi/releases/tag/v1.0.0-rc.8) includes the Windows ZIP, npm archives and SHA-256 checksums. Native and Pi can share account settings. Each has its own conversation history.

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

## Run from source

Use a current stable Rust toolchain, Node.js 22 or 24 and the pnpm version pinned in `package.json`.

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

## Report issues

Use [GitHub Issues](https://github.com/RemindZ/oppi/issues). Include the version, terminal, steps and expected result. Remove credentials, private paths and project content from any logs. The Pi package also includes `/bug-report` and `/feature-request` for configured intake services.

[Changelog](CHANGELOG.md) · [License](LICENSE) · [Attributions](ATTRIBUTIONS.md)
