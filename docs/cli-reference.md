# OPPi CLI reference

`@oppiai/cli` provides the Pi-based `oppi` command, package management and native runtime diagnostics. For the standalone Windows build, see the [portable guide](windows-portable.md). Use a trusted project and inspect plugins before enabling them. Pi extensions run code with the permissions of your user account.

## Install the Rust app with npm

[`@oppiai/native`](https://www.npmjs.com/package/@oppiai/native) bundles the Rust terminal and server for **Windows x64**. Use x64 Node.js 20.6 or newer. In PowerShell, open a project you trust.

```powershell
npm i -g https://github.com/RemindZ/oppi/releases/download/v1.1.0/oppiai-native-1.1.0.tgz
oppi-rs --version
oppi-native doctor --json
oppi-native --mock "hello"
oppi-native
```

The mock uses a local scripted response. The final command opens setup. Use `/settings` to change preferences and `/help` for shortcuts.

`oppi-native` and `oppi-rs` start the same Rust client. Installing the Rust package keeps your existing `oppi` command intact. For the separate `oppi` command on Node.js 22.19 or later, [install the matching Pi packages](#test-the-packages-without-changing-your-global-installation).

If npm reports an unsupported platform, run `node -p "process.platform + ' ' + process.arch"`. This package expects `win32 x64`. To install locally from GitHub, follow the [PowerShell instructions](../README.md#install-with-npm-from-github).

- **Update** with the GitHub URL above to get 1.1.0. If `npm view @oppiai/native version` reports 1.1.0 or later, you can also use `npm i -g @oppiai/native@latest`.
- **Remove the global launcher** with `npm uninstall --global @oppiai/native`. This leaves your OPPi sessions and preferences in place.
- **If a command is missing**, open a fresh PowerShell window. Run `npm prefix -g` and check that directory is on your PATH. If PowerShell blocks a script shim, try `oppi-native.cmd --version`.

### npm dependencies

`@oppiai/native` 1.1.0 bundles its management commands and has no npm runtime dependencies. The [portable ZIP](https://github.com/RemindZ/oppi/releases/tag/v1.1.0) needs no Node.js installation.

The older 1.0.0 npm package includes the Pi dependency tree. An audit on 22 December 2026 flagged upstream advisories including [Pi credential storage](https://github.com/advisories/GHSA-r95r-rj6r-c39x) and [extract-zip](https://github.com/advisories/GHSA-jmr9-qjv8-65gv). [Upgrade to 1.1.0](#install-the-rust-app-with-npm) to run the Rust client without those packages.

The separate Pi client uses `@earendil-works/pi-coding-agent` 1.11 with Node.js 22.19 or later. On 22 December the workspace audit passed with semver 7.8.6. A separate npm install of the Pi packages still reported the [semver advisory](https://github.com/advisories/GHSA-rfgr-cjwv-66j6) through Pi's pinned dependency. The workspace override applies only to builds using this lockfile.

Keep `~/.oppi/agent/auth.json` private. On Unix, the native app creates credential files with owner-only access before writing and replacing them. Windows updates the existing file in place to preserve access permissions. New Windows files inherit permissions from the profile folder. Check access on shared computers and revoke exposed keys or logins through the provider. See the [privacy policy](privacy.md).

### If an npm install script cannot find Node on Windows

If `node --version` works in PowerShell but an install script says **'node' is not recognized**, a long Windows PATH can cause the problem. [Command Prompt limits the length of environment variables](https://learn.microsoft.com/en-us/troubleshoot/windows-client/shell-experience/command-line-string-limitation). npm adds directories while scripts run.

Use the [portable ZIP](windows-portable.md) or retry with a shorter PATH just for this install. These commands restore the original PATH when the install finishes or fails.

```powershell
$npm = (Get-Command npm.cmd).Source
$nodeDir = Split-Path -Parent (Get-Command node.exe).Source
$previousPath = $env:Path
try {
    $env:Path = "$nodeDir;$env:SystemRoot\System32;$env:SystemRoot"
    & $npm i -g https://github.com/RemindZ/oppi/releases/download/v1.1.0/oppiai-native-1.1.0.tgz
} finally {
    $env:Path = $previousPath
}
```

Open a fresh PowerShell window and run `oppi-rs --mock "hello"` to verify the launcher.

## Test the packages without changing your global installation

With Node.js 22.19 or later, download the three `.tgz` files from the [release page](https://github.com/RemindZ/oppi/releases/tag/v1.1.0) into `output/npm`, or build them with `pnpm package:windows` from the repository root. This example installs all three local release packages into a separate directory. npm downloads upstream dependencies.

```powershell
$install = Join-Path $env:TEMP "oppi-1.1.0"
npm install --prefix $install .\output\npm\oppiai-pi-package-1.1.0.tgz .\output\npm\oppiai-cli-1.1.0.tgz .\output\npm\oppiai-native-1.1.0.tgz
$bin = Join-Path $install 'node_modules\.bin'
& "$bin\oppi.cmd" doctor --json
& "$bin\oppi-native.cmd" smoke --mock --json
```

In the examples below, replace `oppi` with `& "$bin\oppi.cmd"` when using this local installation.

## Using the CLI

The `@oppiai/cli` package installs the `oppi` command. It is a thin wrapper around Pi that automatically loads the OPPi Pi package and isolates OPPi state by default.

```bash
oppi --help
oppi doctor
oppi -p "Reply ok"
```

### How the wrapper runs Pi

- launches Pi with `--no-extensions -e <@oppiai/pi-package>` so unrelated global Pi extensions do not conflict
- loads enabled OPPi plugins as additional Pi package sources with `-e <source>`
- stores Pi/OPPi sessions and settings under `~/.oppi/agent`
- honors `OPPI_AGENT_DIR` and `--agent-dir <dir>`
- checks npm at most daily before interactive launches and shows a Pi-style OPPi update banner with `oppi update` and the changelog link when a newer `@oppiai/cli` is available (`OPPI_UPDATE_CHECK=0` disables it)
- passes normal Pi flags/messages through unchanged, including `-p`, `--model`, `--provider`, `--continue`, and `--resume`
- supports `--with-pi-extensions` as an escape hatch for normal Pi extension discovery

### Common commands

```bash
oppi --version
oppi doctor [--json]
oppi update [--check] [--json]
oppi mem status [--json]
oppi mem install [--yes] [--json]
oppi mem setup
oppi mem dashboard
oppi natives status
oppi natives benchmark --json
oppi server --stdio --experimental
oppi plugin list
oppi plugin add ./my-pi-package --local
oppi plugin enable my-pi-package --yes
oppi plugin materialize my-pi-package --yes
oppi plugin disable my-pi-package
oppi plugin remove my-pi-package
oppi marketplace add ./catalog.json
oppi marketplace remove local-dev
```

When developing before the bin is linked globally, use `node packages/cli/dist/main.js ...` or `pnpm --filter @oppiai/cli start <args>`, for example `pnpm --filter @oppiai/cli start --version`.

The Pi CLI accepts `oppi shell` for `oppi tui`, `oppi worker` for `oppi runtime-worker`, `oppi runtime` for `oppi runtime-loop`, and `oppi mem open` for `oppi mem dashboard`. The singular `oppi native` is an alias for the optional `oppi natives` helper commands. Use `oppi tui` or `oppi-native` to open the native terminal.

## Plugins and marketplaces

OPPi keeps the plugin list separate from Pi’s global settings. A new plugin is disabled unless you explicitly enable it. Use `--local` to scope an entry to your current project.

```bash
oppi plugin add ./plugins/my-plugin --local   # records disabled by default
oppi plugin doctor my-plugin                  # show source/capability/risk notes
oppi plugin enable my-plugin --yes            # explicit trust gate
oppi plugin list --json
```

### Plugin state

- global: `~/.oppi/plugin-lock.json` or `OPPI_HOME/plugin-lock.json`
- project-local: `.oppi/plugins.json` when `--local` is used
- launch: enabled plugins are appended after OPPi's package as extra `-e <source>` Pi package sources

### Marketplace catalogs

Use a local JSON file or a trusted URL.

```bash
oppi marketplace add ./catalog.json
oppi marketplace list
oppi plugin add demo-from-catalog --enable --yes
```

A minimal catalog looks like this.

```json
{
  "name": "local-dev",
  "plugins": [
    { "name": "demo-from-catalog", "source": "./plugins/demo", "description": "Demo Pi package" }
  ]
}
```

OPPi accepts compatible Pi package sources from Claude-style catalogs. If a listing requires Claude-specific hooks, agents or MCP configuration, the CLI explains how to port it.

## GitHub Copilot

In the Windows app or Pi, run `/login github-copilot` and enter the device code on GitHub. Open `/model` to select a model. See [Pi subscriptions](https://docs.earendil.com/pi/latest/subscriptions) and [GitHub model access](https://docs.github.com/en/copilot/how-tos/copilot-on-github/set-up-copilot/configure-access-to-ai-models).

| Interface | Start with Copilot |
| --- | --- |
| Portable Windows | `.\oppi.exe --provider github-copilot` |
| Native npm | `oppi-rs --provider github-copilot` |
| Pi | `oppi --provider github-copilot` |
| Headless worker | `oppi runtime-worker "Explain the tests" --provider github-copilot --no-memory` |

The Windows app checks GitHub’s account catalog and filters out disabled models and incompatible endpoints. Use `/setup` to save a Copilot default independently of ChatGPT. With both logins saved, pass `--provider github-copilot` to select Copilot explicitly. The native shell also accepts `/login copilot` and `/login subscription copilot --force`.

The native client and worker read the `github-copilot` OAuth entry in the OPPi agent’s `auth.json`. Use `OPPI_GITHUB_COPILOT_AUTH_PATH` for a separate store or `OPPI_GITHUB_COPILOT_MODEL` for a model override. An explicit `--model` takes precedence. The worker uses `gpt-5.3-codex` by default. Fast and Persistent are specific to supported ChatGPT models.

## Connect an MCP server

**Native terminal.** OPPi 1.1 speaks [MCP 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) over stdio and Streamable HTTP. This is the protocol used by the [TypeScript SDK v2](https://ts.sdk.modelcontextprotocol.io/v2/get-started/first-server). You can keep servers that use the older initialization handshake. OPPi picks the protocol and shows the negotiated date in `/mcp list`.

Put a server in the project's `.mcp.json` or `OPPI_HOME/mcp.json`. Replace the paths or URL in this example. Use an absolute command path for executables you control. Keep credentials out of arguments and URLs.

```json
{
  "mcpServers": {
    "notes": {
      "command": "node",
      "args": ["C:/tools/notes/server.mjs"],
      "env": { "NOTES_TOKEN": "env:MY_NOTES_TOKEN" }
    },
    "docs": {
      "url": "https://mcp.example.org/mcp",
      "authRef": "env:MY_DOCS_TOKEN"
    }
  }
}
```

1. Set the referenced variables privately before launching OPPi. Run `/mcp list` to see the imported servers. Listing does not run them.
2. Run `/mcp trust notes`. Check the source file, executable, arguments, working directory and environment references. A local command can read files or use the network with your permissions. An HTTP server receives the referenced bearer token and request content.
3. If you trust the entry, run `/mcp trust notes --yes`, then `/mcp connect notes`. The grant covers that configuration in this thread until restart. Repeat with `docs` for HTTP. A plugin uses `/mcp trust-plugin <plugin-id> <server-id>`.
4. Try `/mcp resources notes`, `/mcp templates notes` or `/mcp prompts notes`. Add the returned cursor to fetch the next page. Use `/mcp read notes <uri>` or `/mcp prompt notes <name> key=value`. Connected tools are available to the model under normal permission checks.
5. Use `/mcp reload notes` to rediscover tools. To change the command or endpoint, first run `/mcp disable notes`, review the file and grant trust again. Run `/mcp help` for the full list.

HTTP requires HTTPS or loopback HTTP and an `env:VARIABLE` bearer token. OPPi rejects redirects. For stdio imports OPPi passes basic launch variables and the configured environment. An `env:VARIABLE` reference resolves when the process starts. The command still runs as you. Keep project configs under review.

OPPi supports tools, resources, templates and prompts. It can capture notifications during active requests. Persistent subscriptions, browser OAuth for MCP, sampling, interactive input requests and deferred tasks are unsupported in 1.1. A request that needs additional input stops without repeating the action.

## Native runtime

The native shell runs `oppi-server` over standard input and output. It owns its own threads, tools, approvals and provider requests. Pi can mirror turns to this runtime when a local server is available. Use `oppi doctor` to check availability. The [JSON-RPC reference](runtime-jsonrpc.md) lists the protocol, authentication options and error codes.

The following commands use the Pi CLI bridge with a native runtime available. With the Rust npm package alone, start with `oppi-native` or run `oppi-native smoke --mock --json`.

```sh
oppi tui
oppi tui smoke --mock --json
oppi tui dogfood --mock --json
oppi resume
oppi resume <thread-id> [shell options] [prompt]
oppi runtime-loop smoke --json
oppi runtime-worker smoke --json
oppi server --stdio --experimental
```

Use `--mock` for an offline shell check. Without it, `tui smoke` uses the selected model account. For local builds run `cargo build --locked -p oppi-server -p oppi-shell` or set `OPPI_SHELL_BIN` and `OPPI_SERVER_BIN` to absolute paths. The optional `@oppiai/natives` module provides diagnostics and a search benchmark through `oppi natives status` and `oppi natives benchmark --json`.

For a direct model request outside the UI, use `oppi runtime-worker "summarize this repository" --json`. Hindsight recall follows your saved connection and memory settings. An explicit `--memory` allows recall for that run. Saving requires an enabled connection and a separate capture preference. Use `--no-memory` or `OPPI_RUNTIME_WORKER_MEMORY=off` for a memory-free worker.

The headless worker accepts `--effort persistent` on Codex Astra 6.3 and `--fast` or `--effort max` on Codex Astra 6.3 and Sol 6.2. These options require a compatible account. For example, `oppi runtime-worker "Explain the tests" --provider codex --model gpt-6.3-astra --effort medium --no-fast` uses standard speed. Use the native model picker to see account-specific options.

## Native workspace commands

These commands are available in the native Windows build and the native npm launcher. Use F1 to search them. Tab completes supported arguments. Esc first leaves a detail view, then clears a filter or returns to the parent screen. The reports use saved session data, local Git and cached provider information. Local reports start no model turn. Asking for a plan, revising it or starting implementation uses the selected provider.

| Command | Behavior |
| --- | --- |
| `/plan [task]` | Draft using only file reads, searches and directory listings. Open the plan to review, request changes, approve or discard. `/plan revise <changes>`, `/plan approve` and `/plan cancel` also work in line mode. Approval starts implementation under the current permissions. |
| `/rewind [turn-id]` | Preview file changes from a turn onwards. `/rewind redo` previews reapplying them. Restoration covers native file writes and edits only. User edits or unsafe paths block a batch. |
| `/cd [folder]` | Switch to a project after pending work finishes. `/cd -` resumes the previous one. Extra path grants and full access do not carry over. |
| `/skill-doctor [name]` | Review name conflicts, loads and context usage for skills in this project. Character counts come from recorded loads. Tokens are estimates. Earlier sessions can lack usage events. |
| `/diff [stage] [path]` | Browse the whole Git worktree. Choose `staged`, `unstaged` or `untracked`. Type to filter and use Enter to inspect a file. Use [ and ] to jump between hunks. Tab and Shift+Tab go to the next and previous files in that list. Return to the list with Esc and use F5 to refresh. |
| `/status` | Switch tabs with ←, → or Tab. Enter copies the selected value. C copies the report, including the project path and session ID. `/usage` requests updated limits where available. |
| `/mcp help` | [Connect and review servers](#connect-an-mcp-server), then browse resources and prompts. |
| `/memory model` | Review a separate [Hindsight model connection](memory.md#choose-a-model-for-facts). Use `/memory extraction` for the current project's setting. |
| `/context` | Open the context tab directly. Input share compares the last reported input to the model window. It does not predict the size of the next request. |
| `/tasks` | See the current conversation’s goal, to-dos, approvals, questions, queued work and agents. Background jobs are scoped to this project. F5 refreshes the report. |
| `/recap` | Inspect the latest saved request and its corresponding answer, goal and open tasks. F5 refreshes it. |
| `/find [text]` | Search this conversation, newest first. Enter reads a message. Tab advances between results. C copies the displayed message. For one of your prompts, E returns it to an empty editor. |
| `/copy` | Choose a reply with ← or → and a whole response, fenced code block or quote with ↑ or ↓. Enter copies it. Direct forms include `/copy last`, `/copy prompt`, `/copy code 2`, `/copy quote 1` and `/copy status`. Numbering starts at 1 in the latest reply. |
| `/presets` | Ten slots shared by projects in this profile. Use ↑, ↓ or 1–9 and 0 for slot 10. Enter edits an empty slot or loads a saved item. E edits, Shift+Enter adds a line and Delete asks before clearing. The menu confirms replacement and deletion. |
| `/rename [title]` | Review a title suggested from your latest request, edit an existing title, or pass a new title directly. Alias `/name`. |
| `/export [file.md]` | Save Markdown to a new visible file in an existing project directory. Paths are relative to the project. Double quotes around a path with spaces are optional. `/export clipboard` replaces the clipboard. |
| `/pwd` | Print the active project directory. Alias `/cwd`. |

For example, `/presets set 3 /review` fills an empty slot. `/presets 3` inserts it into the editor. Run `/presets replace 3 /review` or `/presets clear 3` only when you intend to change a saved slot. Direct commands take effect immediately. Slots live in `oppi.presets` in the native settings file as ordinary text.

Use `/presets suggest` or Tab from `/presets` to look for recurring tasks in up to 512 completed user prompts in the current project. The local matcher looks for common wording across at least three examples. It omits slash commands, many sensitive-looking inputs and verbatim retries in one conversation. Review the template for private or overly specific content.

- Enter previews a skill. E edits its instructions and N its name. Confirm to create `.agents/skills/<name>/SKILL.md` for manual invocation. Existing files are kept. Invoke with `/skill:<name> <input>`, or open `/skill-doctor` and press U on a skill.
- P saves a template to a free preset slot. A template such as `Review {input} and check {input2}` asks for each value before returning the completed draft to the editor.
- Line mode accepts `/presets save 1 4` to save suggestion 1 to slot 4 and `/presets skill 1 my-review` to preview a skill. Check the draft, then use the displayed confirmation including its digest. Changed drafts need another preview.

Native OPPi looks for project skills, prompt templates and themes from the working directory up to the nearest Git root. Outside a repository it checks just the working directory for project resources. User and enabled plugin resources are still available. Automatic skill matching uses whole words and topic phrases. Use `/skill:<name>` to choose a skill directly.


`/config`, `/branch`, `/ps` and `/statusline` are aliases for `/settings`, `/fork`, `/background` and `/footer`. A fork creates a conversation branch. Git files are unchanged.

### Line mode and privacy

Use `/rewind <turn-id>` to inspect a restore and `/rewind restore <turn-id> --yes` to request it. Use `/rewind redo` and `/rewind redo --yes` for the reverse operation. Preflight checks run again before each write. Avoid concurrent editors during restoration. Shell commands, Git staging and chat remain in place. The project session store includes private file snapshots. Limits are 32 editing turns, 8 MiB per file and 64 MiB per journal.

With `--line`, `/diff` lists files. Include an exact worktree-relative path for a patch, for example `/diff staged src/main.rs`. Use `--` before a filename that is also a stage name. The preview limit per patch is 256 KiB. Protected paths show a placeholder. Git must be installed. Only run Git in projects you trust.

In line mode use `/find <text>` for results, `/rename` for a suggestion, `/presets N` to print a saved item and `/export` to print Markdown. `--line --json` returns the selected text for copy operations without changing the clipboard. An explicit export filename still writes a file.

Search, copy, recap and export use saved prompts and replies. They exclude raw tool records, internal instructions and reasoning streams. Messages can still contain secrets or excerpts of tool output. Review exports, clipboard text and status reports before sharing.

## OPPi Pi package features

The following features belong to the Pi interface.

- `/effort` offers the current model’s reasoning choices, including Max and Persistent on compatible Codex models. Use `/effort auto` to reset. Advanced overrides apply to the Pi session and clear on a model change.
- `/fast` and `/fast status` compare Standard and Fast for the current model. Use `/fast on` or `/fast off` to change speed for this Pi session. See [Fast mode and usage](#fast-mode-and-usage).
- `image_gen` for Codex-native image generation with OpenAI Images API fallback
- `/review` for Codex-style prioritized code review prompts
- `/init` for AGENTS.md contributor-guide generation
- `/agents` to browse built-in personalities (`general-purpose`, `Explore`, `Plan`, `oppi-code-guide`, `statusline-setup`, `verification`) and create/edit/delete OPPi agent definition markdown files under `.oppi/agents` or the personal OPPi agent dir, with read-only compatibility listing for `.claude/agents`; this manages definitions while full AgentTool dispatch remains Rust-runtime work
- `/independent @plan.md` for a reusable plan-runner mode that reads a plan document, keeps `todo_write` active, asks only blocking clarification questions, and continues through implementation plus validation
- `todo_write` plus `/todos` for visible multi-step task tracking; OPPi maintains the list proactively, docks active todos directly above the input, and prunes completed items once their outcomes have been reported or archived
- `ask_user` for batched structured clarification questions
- `suggest_next_message` for high-confidence ghost next-message suggestions; when shown, `Enter` sends it, `→` accepts it into the editor, and typing replaces it
- `/prompt-variant` for A/B testing system-prompt overlays (`a`/`promptname_a`, `b`/`promptname_b`/`caveman`, or `off`), with `OPPI_SYSTEM_PROMPT_VARIANT` for non-interactive runs
- `/permissions` with `read-only`, `default`, `auto-review`, and `full-access` modes; `auto-review` is the OPPi default, avoids Meridian/Claude Code-backed reviewer sessions, records review history, and color-codes risk/authorization in the tool UI
- cyan themes selectable with `/theme` or the docked live-preview `/themes` picker: `oppi-cyan` dark mode and `oppi-cyan-light` light mode
- `shell_exec` and `shell_task` for bounded Bash/PowerShell commands with cwd tracking, timeouts, background tasks, output logs, and model guidance to prefer dedicated file tools for ordinary reads/edits
- collapsible, digest-first tool rendering with one-line recaps, grouped completed read/search/list/shell batches, and quieter hidden-thinking placeholders before tool-only turns
- `/usage` for unified model/subscription/context usage across connected non-Claude providers, including live ChatGPT/Codex buckets, plus `/stats` as an OPPi alias
- a configurable custom footer below the chat input with session/weekly usage display levels, selected-model, permission, memory `mem:*`, context usage, and a toggleable second hotkey-help bar (`Alt+K`; `Ctrl+Alt+K` remains an alias)
- OPPi defaults for Pi settings: steering mode `all`, follow-up mode `all`, and collapsed changelog
- todo-aware scoped compaction: during long todo-driven runs, OPPi evaluates context after `todo_write` checkpoints; by default at 65% context it compacts around remaining todos, stores completed todo outcomes in compaction metadata, and carries them into the final response alongside post-compaction work/validation. After that archive point, future todo updates can prune completed items from the visible list. This is separate from idle compaction.
- optional Meridian integration for using a Claude subscription through the official Claude Code SDK bridge (`/meridian start|stop|status`, provider `meridian`)
- docked command panels: selection/input/custom command UIs render directly above the text input and push chat content upward instead of floating over it
- `/settings:oppi` opens the unified OPPi settings panel for General, Footer, Memory, Compaction, Permissions, and Theme; Stage 1 uses this namespaced command until the OPPi wrapper can own `/settings`
- `/exit` shuts down the current OPPi session
- `/clear` and `/reset` start a fresh visible conversation
- `/oppi-terminal-setup` installs VS Code/Cursor terminal forwarding for Shift+Enter, Ctrl+Enter, and Alt+Up
- normal terminal mouse selection/copy behavior is preserved; use Shift+Enter for newlines and Alt+Up to edit queued messages
- feedback intake commands/tools: `/bug-report`, `/feature-request`, and `oppi_feedback_submit`
- a `mermaid-diagrams` skill plus `render_mermaid` tool for concise Mermaid diagrams and terminal ASCII previews

## Claude subscription via Meridian

OPPi does not scrape Claude's web usage endpoints. For Claude subscription access, the Pi package registers a `meridian` provider that points at a local [Meridian](https://github.com/rynfar/meridian) server.

```bash
# one-time Claude Code auth
claude login

# from OPPi interactive mode
/meridian start
/model meridian/claude-sonnet-4-6
```

You can also run Meridian externally and let OPPi connect to it:

```bash
meridian
```

To keep global OPPi installs Windows-safe, Meridian is not installed as a hard npm dependency. `/meridian start` uses an embedded/dev package when available, then a `meridian` command on PATH, then an `npx @rynfar/meridian` fallback.

Configuration:

- `OPPI_MERIDIAN_BASE_URL` / `MERIDIAN_BASE_URL` — default `http://127.0.0.1:3456`
- `OPPI_MERIDIAN_API_KEY` / `MERIDIAN_API_KEY` — optional when Meridian auth is enabled
- `OPPI_MERIDIAN_PROFILE` / `MERIDIAN_DEFAULT_PROFILE` — optional Meridian profile selection

## Native preferences

Run `/setup` to choose the defaults for your native terminal. It opens automatically on a fresh interactive ChatGPT or GitHub Copilot profile. Sign-in is optional and saves separately. The review step lets you revisit any choice before saving. Setup leaves existing profiles and scripted launches alone.

- In `/settings` and `/help`, use the left and right arrows or Tab to change sections. Type to search, then press Enter. Esc clears the search or returns to the previous screen. F1 toggles the guide and Alt+K toggles the shortcut strip.
- Use `/memory` or `/settings memory`. Space and Enter change switches in place. For new profiles, connect explicitly under **Hindsight setup**. Choose what to send under **Recall & saving**. Inspect and edit notes under **Notes & map**.
- `/memory map` opens Hoppi in the native terminal. Use ← and → to rotate or Tab for the list. `/memory dashboard` opens a browser map with orbit, zoom and 2D controls. Press M for an expanded map.
- `/memory setup` checks the running service. Preview `/memory update` or `/memory rollback` before confirming with `--yes`. For OPPi-managed Docker installations you can also run `oppi mem install`, `oppi mem update` or `oppi mem rollback`. See the [update and recovery guide](memory.md#update-a-local-installation).
- `/model`, `/effort` and `/fast` show the active options. A saved setup model is used when available. `--model <id>`, `--effort <level>`, `--fast` and `--no-fast` override defaults for one launch.
- `/effort auto` follows the recommended effort for each model. Max and Persistent are distinct choices on compatible models. The native shell saves the advanced choice in `oppi.reasoningEffort` and a compatible fallback in `defaultThinkingLevel` for Pi.
- `/fast on` saves `oppi.fastMode` and requests [priority service](https://learn.chatgpt.com/docs/agent-configuration/speed) on eligible ChatGPT models. Use `/fast off` for Standard. Persistent is a separate effort setting. Its longer runs can use more tokens. Native Persistent turns have a maximum budget of 24 hours and 256 model steps, including steps after an approval. A shorter account budget takes precedence.

## Turn usage

Each completed conversation turn shows input ↑, output ↓, total tokens and available cache reads. Tool follow-ups count toward the same turn. Cached input is included in the input count. Independent subagents, background processing, memory extraction and separate review calls can consume extra allowance.

| Connection | What the amount means |
| --- | --- |
| GitHub Copilot | [Reported AI credits](https://docs.github.com/en/copilot/how-tos/copilot-sdk/features/usage-and-billing) and their USD equivalent. One credit equals $0.01. Included allowance can cover the charge. If the provider omits it, a known [model rate](https://docs.github.com/en/copilot/reference/copilot-billing/models-and-pricing) yields an estimate. |
| Direct API | The provider’s reported USD cost, or an estimate from the matching provider, model and token counts. |
| ChatGPT subscription | The plan label and available token counts. Use `/usage` to check limits. |

`est.` marks a calculation from [published rates](../packages/pi-package/extensions/lib/token-rates.json) or configured prices. Rates can change. OPPi shows partial usage or unavailable cost when data is missing. For a compatible custom endpoint, specify the model's `cost` fields in `models.json`. The fields `input`, `cacheRead`, `cacheWrite` and `output` are USD per million tokens. Match the endpoint and ID exactly. Avoid putting a secret in the URL.

## Fast mode and usage

Open `/fast` to compare speeds for the selected model. `/fast status` shows the rate and its source without changing the speed. The comparison uses the **same work on the same model**. If Standard uses 1% of a weekly limit on Astra 6.3, Fast normally uses about 2%. If the work costs 10 credits instead, expect about 20. The columns are alternatives. A 2× usage rate makes no promise about the time saved.

| ChatGPT model when Fast is available | Included plan usage | Credits or pay as you go |
| --- | ---: | ---: |
| Standard on any eligible model | 1× | 1× |
| Fast on Astra 6.3, Astra 6.2 or Sol 6.2 | 2× | 2× |
| Fast on Sol 6.1, Terra 6.1, Astra 6, Sol 6 or Luna 6 | 2.5× | 2× |

**ChatGPT Business** uses the Standard rate for Fast through 31 December 2026. When the usage report identifies a Business plan, the native picker applies the exception. When the plan is unknown, OPPi labels the usual rate and shows the exception until it expires. Opening the comparison sends no prompt.

OPPi currently supports Fast through ChatGPT sign-in (`openai-codex`). The account’s model catalog determines availability in the native shell. Pi and the headless worker support Astra 6.3 and Sol 6.2. OPPi shows an unverified rate for an eligible model missing from the table. These rates do not apply to API keys or other providers. The bundled comparison was checked on 13 December 2026. See [OpenAI’s current speed multipliers](https://learn.chatgpt.com/docs/pricing#speed-multipliers) if prices change.

## Pi editor and shared settings

Newline entry uses Pi's normal editor behavior: press `Shift+Enter`. If your terminal does not forward Shift+Enter, type a trailing `\` before Enter to insert a newline.

Message routing defaults:

- `Enter` sends normally while idle and queues a follow-up while the agent is busy.
- `Ctrl+Enter` uses Pi's normal submit path, which steers while the agent is busy.
- `Alt+Enter` also queues a follow-up.
- Native `/follow-up mode all|one-at-a-time` persists the Pi-compatible `followUpMode`; `all` groups the current queue into one native turn, while `one-at-a-time` keeps queued prompts as separate turns.
- Native `/steer mode all|one-at-a-time` persists the Pi-compatible `steeringMode`; `all` sends every steering message to the mutable turn, while `one-at-a-time` sends the first steering message immediately and queues later ones as separate native turns.
- `/startup replay` previews the three-second native animation. Use `/startup animation on|off` to save a preference, or set `OPPI_NO_ANIMATION=1` before launch. The animation runs on fresh starts in the default color terminal. Esc or Enter skips it. Typing or pasting goes straight to the editor.
- `/startup quiet on|off` controls `quietStartup`. Quiet mode skips the animation, welcome screen and first-run guide. Open `/setup` to see the guide again.
- Native `/skills commands on|off` persists Pi-compatible `enableSkillCommands`; when enabled, the slash palette suggests active `/skill:name` commands from Rust `skills/list`, and `/skill:name [args]` expands the active skill body through Rust `skills/expand` before starting or queueing the turn.
- Native `/autocomplete items <3..20>` persists Pi-compatible `autocompleteMaxVisible`; retained and Ratatui slash palettes use that count for visible command suggestions.
- Native `/cursor hardware on|off` persists Pi-compatible `showHardwareCursor`; when enabled, native TUI loops leave the terminal hardware cursor visible for IME-oriented terminals.
- Native `/editor padding <0|1|2|3>` persists Pi-compatible `editorPaddingX`; retained and Ratatui editors use it as horizontal input padding.
- Native `/editor double-escape tree|fork|none` persists Pi-compatible `doubleEscapeAction`; idle empty-editor double Escape opens the session tree, prepares `/fork`, or disables the shortcut while active turns still treat Escape as interrupt.
- Native `/tree filter default|no-tools|user-only|labeled-only|all` persists Pi-compatible `treeFilterMode`; native session-tree views use it to control archived/all/titled-session visibility, and `/tree entries [after <event-id>] [limit <1..5000>]` applies the same filter to completed transcript items from the active thread while carrying runtime event anchors, filter-relative parent/child anchors, completion timestamps, item labels, and next-cursor hints for future Pi-style point-in-history navigation. `/tree label <event-id> <label>` and `/tree unlabel <event-id>` update replayable runtime labels that feed `labeled-only`.
- Native `/terminal progress on|off` persists Pi-compatible `terminal.showTerminalProgress`; when enabled, native turns emit OSC 9;4 active/clear progress indicators outside JSON output.
- Native `/terminal clear-on-shrink on|off` persists Pi-compatible `terminal.clearOnShrink`; retained TUI redraws only full-clear after a shrinking frame when that stale-row cleanup toggle is enabled.
- Queued follow-ups are tracked as a chain tied to the original standalone request. Hidden chain context tells the model when a later follow-up should produce the combined final answer for the initial request plus all follow-up tasks, including follow-ups queued while another follow-up is already running.
- `Alt+Up` restores queued follow-up/steering messages into the editor so you can edit them before they are sent. OPPi reserves Alt+Up for this queue restore in the main editor; if it behaves like history-up in a VS Code/Cursor terminal, run `/oppi-terminal-setup`.

In Cursor/VS Code terminals, run this from OPPi to install the Shift+Enter/Ctrl+Enter/Alt+Up forwarding rules automatically:

```text
/oppi-terminal-setup
```

On startup, OPPi detects Cursor/VS Code integrated terminals and offers to install the setup if it is missing. The setup writes:

- `Shift+Enter` → `\u001b[13;2u`
- `Ctrl+Enter` → `\u001b[13;5u`
- `Alt+Up` → `\u001b[1;3A`

Check the setup with:

```text
/oppi-terminal-setup status
```

## Pi extension settings

When launched through `oppi`, OPPi-specific settings live under the `oppi` key in `~/.oppi/agent/settings.json` by default. Direct package launches through raw `pi --no-extensions -e ./packages/pi-package` still use Pi's configured agent directory.

Open `/settings:oppi` to choose a settings tab.

- `⚙️ General` — command/status notes for OPPi settings
- `🧭 Footer` — main bottom-bar elements, usage display level (`session + weekly`, `session`, `weekly`, `off`), and the toggleable hotkey-help bar
- `🧠 Memory` — project memory, recall and saving preferences and Hindsight setup
- `🗜️ Compaction` — idle compaction and todo-aware smart compact thresholds
- `🔐 Permissions` — OPPi permission mode, auto-review timeout, review history, and session cache reset
- `🎨 Theme` — OPPi theme switching and live preview

Pi’s own settings remain available under `/settings`.

In the Pi launcher, use `/memory setup` to check the configured Hindsight service, `/memory connect` to link it, and `/memory remember #tag <text>` to save a note. Try `/memory recall <query>` or `/memory dashboard`. Install the matching `@oppiai/native` package alongside the CLI, or provide an absolute `OPPI_SERVER_BIN`. Running the extension in stock Pi also needs this path for memory. The extension also accepts `/memory update` and `/memory rollback` when it can access the matching native shell. For stock Pi, supply a trusted absolute `OPPI_SHELL_BIN`.

`oppi mem install` shows the managed Docker setup. Add `--yes` to start it. The original Node storage and maintenance features are available through `OPPI_MEMORY_BACKEND=node`. The default installation never launches the old worker.

Open `/permissions` to choose tool-call policy from a list or use `/settings:oppi permissions`:

- `read-only` — read/search/list only
- `default` — ask before risky actions
- `auto-review` — isolated Guardian reviewer for risky actions; default; does not prompt directly
- `full-access` — allow most actions, while protected files still require approval

Auto-review decisions are visible in the tool UI with theme-controlled colors:

- risk: low = green, medium = yellow, high/critical = orange/red
- authorization: high = green, medium = yellow, low/unknown = orange/red
- auto-approved, cached, denied, and circuit-blocked calls use distinct themed backgrounds

Useful subcommands:

```text
/permissions history
/permissions status
/permissions clear-session
```

OPPi caches only exact auto-approved calls when risk is low, authorization is medium/high, and no protected path is involved. Similar denied calls trip a session circuit breaker after repeated denials.

Use `/prompt-variant` to A/B test prompt overlays:

```text
/prompt-variant a         # agentic-loop overlay
/prompt-variant b         # Caveman-compressed overlay
/prompt-variant caveman   # alias for b
/prompt-variant off       # normal OPPi/Pi prompt
```

Canonical names `promptname_a` and `promptname_b` still work. Set `OPPI_SYSTEM_PROMPT_VARIANT=a` or `b` for fixed non-interactive benchmark runs.

Use `/settings:oppi compaction` to configure compaction:

- idle compaction: runs only after OPPi has been left unattended for the configured idle period; default 5 minutes at 70% context
- idle enabled/disabled
- idle time: `2`, `5`, or `10` minutes
- idle context threshold: `50`, `60`, `70`, or `80` percent
- smart compact threshold: `50`, `55`, `60`, `65`, `70`, or `75` percent; default `65`
