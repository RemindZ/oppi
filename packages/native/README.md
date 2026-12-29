![OPPi startup logo](https://raw.githubusercontent.com/RemindZ/oppi/v1.4.0/docs/images/oppi-startup.png)

# @oppiai/native

Run `oppi` to open the Rust terminal. This package includes the terminal and local server for **Windows x64**.

## Install on Windows x64

Use x64 Node.js 20.6 or newer. Open PowerShell in a project you trust. If you have the old Pi launcher, run `npm.cmd uninstall -g @oppiai/cli` first to free the `oppi` command. Your OPPi settings, logins and session files stay in place.

```powershell
npm install --global @oppiai/native
oppi --version
oppi --mock "hello"
oppi
```

The mock runs a local test without using your model account. The last command opens the terminal, with guided setup on first launch. If PowerShell requires signed scripts, use `npm.cmd` and `oppi.cmd`. Use `/model` to select a model. With two accounts saved, start with `oppi --provider github-copilot` for Copilot.

![OPPi 1.4.0 showing image previews in the prompt and chat history](https://raw.githubusercontent.com/RemindZ/oppi/v1.4.0/docs/images/oppi-image-chat.png)

*Sample project with a simulated reply. [How to attach screenshots](#images-in-the-terminal).*

Run `oppi update --check` to check for updates. Use `oppi update` to install a newer stable release.

[Download the portable Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.4.0/OPPi-1.4.0-win32-x64.zip) to run without Node.js. See [screenshots](https://github.com/RemindZ/oppi/tree/v1.4.0#a-session-in-pictures), [checksums](https://github.com/RemindZ/oppi/releases/tag/v1.4.0) and [installation help](https://github.com/RemindZ/oppi/blob/main/docs/cli-reference.md#install-the-rust-app-with-npm).

## Commands

```bash
oppi --version
oppi doctor --json
oppi smoke --mock --json
oppi            # launches the Ratatui native UI
oppi --mock     # launches the Ratatui native UI with the mock provider
oppi resume     # list sessions in this project
oppi resume thread-1 --mock "Continue the example"
oppi --line --mock # line-mode fallback for pipes/debugging
oppi server --stdio  # runs the bundled server over stdio
```

`oppi-rs` and `oppi-native` are aliases for `oppi`.

Run `/setup` to review account, model, permissions and appearance. Use `/settings` to search preferences, `/memory` to adjust project memory, F1 to search help, and Alt+K to toggle shortcuts. The status bar shows model, effort and speed. Use `/fast` to compare plan usage and credits before switching. On Astra 6.3 or Sol 6.2, a 1% task on Standard normally uses about 2% on Fast. `/fast status` shows the [published rate](https://learn.chatgpt.com/docs/pricing#speed-multipliers) and any applicable Business offer. `--effort auto --no-fast` selects recommended effort and standard speed for one launch.

## Images in the terminal

Use **Alt+V** to paste a screenshot on Windows or type `/attach "Start screen.png"` and press Enter. Send the message with Enter or remove the last attachment with **Alt+Delete**. Choose **Image previews** in `/settings images` to show thumbnails or filenames in the prompt and saved chats. Previews default to on. **Block images** controls uploads separately.

Saved sessions retain a thumbnail and filename, even when previews are hidden. [Check supported connections, image limits and storage](https://github.com/RemindZ/oppi/blob/v1.4.0/docs/cli-reference.md#image-attachments).

## Management commands

These commands run with the bundled tools.

```bash
oppi plugin list --json
oppi marketplace list --json
oppi mem status
oppi sandbox status --json
oppi runtime-worker smoke --json
```

Enabled local or materialized plugins can supply skills, templates and themes. `oppi plugin materialize <name> --yes` copies a trusted local package. Executable native plugins require a `jsonRpcSubprocess` manifest and explicit project trust in `.oppi/plugin-runners.json`. The Rust client does not execute Pi extensions.

## Binary resolution

The launcher verifies the bundled manifest against its own version and platform. Both executables must be present in the package.

```text
bin/<platform>-<arch>/oppi-shell[.exe]
bin/<platform>-<arch>/oppi-server[.exe]
```

The launcher resolves binaries in this order:

1. explicit env overrides: `OPPI_NATIVE_SHELL_BIN` / `OPPI_NATIVE_SERVER_BIN` (or legacy `OPPI_SHELL_BIN` / `OPPI_SERVER_BIN`)
2. `OPPI_NATIVE_BIN_DIR`
3. package-bundled `bin/<platform>-<arch>/` or `prebuilds/<platform>-<arch>/`
4. separately installed platform packages such as `@oppiai/native-win32-x64` if present
5. monorepo development builds under `target/debug` or `target/release`

For local development before packaging binaries:

```powershell
.\scripts\rust-dev-startup.ps1              # build Rust, then open the proper Ratatui native UI
.\scripts\rust-dev-startup.ps1 --no-build   # reuse existing builds, then open the Ratatui native UI
```

Provider auth:

- `/login subscription codex` uses your saved ChatGPT/Codex login or opens a browser when it needs renewing. Use `/login subscription codex --force` to sign in again. Escape cancels a pending sign-in in the terminal.
- `/login api openai env <ENV>` configures an OpenAI-compatible API provider by env-reference only.
- `/login copilot` offers Copilot CLI, tokens and [personal or enterprise device login](https://github.com/RemindZ/oppi/blob/main/docs/providers.md#github-copilot). Use `/login subscription copilot-cli login --browser` with the standalone client. Direct profiles require `OPPI_GITHUB_CLIENT_ID`. Existing `auth.json` connections remain available with `/login github-copilot`.
- `/login subscription claude` uses your Claude Code login with OPPi's own interface, project tools and permissions. Install the official client separately. To keep a work login separate, use `/login subscription claude --name work`. For Google, use `/login subscription google` with Antigravity CLI. For GitHub, GitLab Duo or Mistral, use `/login subscription copilot-cli`, `/login subscription gitlab` or `/login subscription vibe`. See [subscription setup](https://github.com/RemindZ/oppi/blob/main/docs/providers.md#subscription-clients) for supported clients and billing. For Claude API billing, use `/login api anthropic` with `ANTHROPIC_API_KEY`.
- Set `OPENCODE_API_KEY` for `/login opencode` (Zen) or `/login opencode-go` (Go plan). The two endpoints bill differently. For Gemini use `/login api gemini` with `GEMINI_API_KEY`.
- Open `/login api` to see the other named providers. Use `/provider validate` for a local configuration check, then `/setup` to save a startup choice. See the [provider comparison](https://github.com/RemindZ/oppi/blob/main/docs/providers.md).

Fresh interactive starts play a three-second logo. Begin typing or press Esc to skip it. Try `/startup replay`, `/startup animation off` or `OPPI_NO_ANIMATION=1`.

### Project memory

Use `/memory setup` to check Hindsight and `/memory connect` to enable recall. `/memory start` previews optional local setup with Docker. `/memory remember <text>` saves an explicit note. `/memory map` opens the 3D view in the native terminal. `/memory dashboard` opens Hoppi in a browser. Drag to rotate or press M to expand. Use `/memory update` to preview an update for a managed Docker install. Existing data stays on a separate volume. Review `/memory rollback` to return to the saved notes and version. Add `--yes` to confirm either operation.

Use `/memory model` for a separate Hindsight connection and `/memory extraction` for each project. Review allowance and privacy before enabling facts. Run `/mcp help` for MCP 2026-07-28 and earlier servers. Conversation turns include reported tokens and available costs, with estimates marked.

- `OPPI_MEMORY_BACKEND=auto`, `hindsight` or unset selects Hindsight. There is no implicit fallback. Choose `node` or `embedded` explicitly to access older stores.
- The API base defaults to `http://127.0.0.1:8888`. For an existing service set `OPPI_HINDSIGHT_URL` and, if needed, `OPPI_HINDSIGHT_API_KEY` before launch. Use HTTPS for remote services.
- When connected, related recall sends queries to that service. Saved matches can reach your model. New turn excerpts are saved only with capture enabled. Old records stay in place.

Manual equivalent:

```bash
cargo build -p oppi-server -p oppi-shell
pnpm --filter @oppiai/native build
node packages/native/dist/main.js doctor
node packages/native/dist/main.js smoke --mock --json
```

To check a development build before packaging, run these commands at the repository root.

```bash
pnpm --filter @oppiai/native build:binaries
pnpm --filter @oppiai/native verify:pack
pnpm --dir packages/native pack
```

`verify:pack` checks the executable versions, platform manifest, third-party notices and npm package contents. On Windows, `build:binaries` remaps local Rust source paths. Package verification rejects executables that still contain the build user’s profile directory. The optional helper package `@oppiai/natives` provides separate module probes and benchmarks.
