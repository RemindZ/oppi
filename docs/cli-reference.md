# OPPi CLI reference

`oppi` opens the Rust terminal and launches its bundled server. For the standalone Windows build, see the [portable guide](windows-portable.md). Use a trusted project and inspect plugins before enabling them.

## Install the Rust app with npm

[`@oppiai/native`](https://www.npmjs.com/package/@oppiai/native) bundles the Rust terminal and server for **Windows x64**. Use x64 Node.js 20.6 or newer. If the old Pi wrapper owns `oppi`, run `npm.cmd uninstall -g @oppiai/cli` first. This leaves your OPPi data in place.

```powershell
npm i -g @oppiai/native
oppi --version
oppi doctor --json
oppi --mock "hello"
oppi
```

The mock uses a local scripted response. The final command opens the terminal, with guided setup on first launch. Use `/settings` to change preferences and `/help` for shortcuts.

`oppi-native` and `oppi-rs` remain aliases for `oppi`. Use `Get-Command oppi -All` to check for other launchers. `oppi --version --json` should identify `@oppiai/native`. If npm reports that a launcher already exists, confirm which package owns it before removing that package.

If npm reports an unsupported platform, run `node -p "process.platform + ' ' + process.arch"`. This package expects `win32 x64`. To install locally from GitHub, follow the [PowerShell instructions](../README.md#install-with-npm-from-github).

- **Update** with `oppi update`. To install this exact release, use `npm i -g @oppiai/native@1.4.0`.
- **Remove the global launcher** with `npm uninstall --global @oppiai/native`. This leaves your OPPi sessions and preferences in place.
- **If a command is missing**, open a fresh PowerShell window. Run `npm prefix -g` and check that directory is on your PATH. If Windows PowerShell requires signed scripts, use `npm.cmd` for installation and `oppi.cmd` to launch. These are the standard npm command files. You can leave the execution policy in place.

### npm dependencies

`@oppiai/native` 1.4.0 bundles its management commands and has no npm runtime dependencies. The [portable ZIP](https://github.com/RemindZ/oppi/releases/tag/v1.4.0) needs no Node.js installation.

The older 1.0.0 npm package includes the Pi dependency tree. An audit on 22 December 2026 flagged upstream advisories including [Pi credential storage](https://github.com/advisories/GHSA-r95r-rj6r-c39x) and [extract-zip](https://github.com/advisories/GHSA-jmr9-qjv8-65gv). [Upgrade to 1.4.0](#install-the-rust-app-with-npm) to run the Rust client without those packages.

Keep the OPPi agent directory private. Existing `auth.json` entries can contain readable secrets. New native accounts use `oppi-accounts.dat` protected by Windows DPAPI or owner-only file permissions on Unix. See [credential storage and revocation](providers.md#remember-renew-or-disconnect) and the [privacy policy](privacy.md).

### If an npm install script cannot find Node on Windows

If `node --version` works in PowerShell but an install script says **'node' is not recognized**, a long Windows PATH can cause the problem. [Command Prompt limits the length of environment variables](https://learn.microsoft.com/en-us/troubleshoot/windows-client/shell-experience/command-line-string-limitation). npm adds directories while scripts run.

Use the [portable ZIP](windows-portable.md) or retry with a shorter PATH just for this install. These commands restore the original PATH when the install finishes or fails.

```powershell
$npm = (Get-Command npm.cmd).Source
$nodeDir = Split-Path -Parent (Get-Command node.exe).Source
$previousPath = $env:Path
try {
    $env:Path = "$nodeDir;$env:SystemRoot\System32;$env:SystemRoot"
    & $npm i -g @oppiai/native
} finally {
    $env:Path = $previousPath
}
```

Open a fresh PowerShell window and run `oppi --mock "hello"` to verify the launcher.

## Try the release without a global install

```powershell
$install = Join-Path $env:TEMP "oppi-1.4.0"
npm.cmd install --prefix $install --ignore-scripts @oppiai/native@1.4.0
$bin = Join-Path $install 'node_modules\.bin'
& "$bin\oppi.cmd" doctor --json
& "$bin\oppi.cmd" smoke --mock --json
```

## Using the CLI

In a trusted project, run `oppi` to open the terminal. Use `oppi --help` for launcher commands or `oppi shell --help` for the Rust options. Use `oppi --mock "hello"` for a local test. An ordinary prompt without `--mock` can use your configured model account.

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
oppi server --stdio
oppi plugin list
oppi plugin add ./my-pi-package --local
oppi plugin enable my-pi-package --yes
oppi plugin materialize my-pi-package --yes
oppi plugin disable my-pi-package
oppi plugin remove my-pi-package
oppi marketplace add ./catalog.json
oppi marketplace remove local-dev
```

For a local build, run `pnpm --filter @oppiai/native build` and `node packages/native/dist/main.js doctor`. The launcher accepts `oppi shell`, `oppi tui` and `oppi run` to start the terminal. Use `oppi resume` to list sessions.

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

## Choosing a provider

See the [setup guide](providers.md) and [provider comparison](provider-parity.md) for registrations, billing and key names. A configured variable does not prove access. `/provider validate` checks the configuration. `/provider smoke` sends a request and may cost money.

| In the Rust terminal | Action |
| --- | --- |
| `/login`, `/login account <id> [profile]` | Choose a connection or authorize a named account |
| `/login account <id> [profile] --no-browser` | [Open the sign-in link yourself](providers.md#sign-in-from-another-machine). Use the private prompt in the interactive terminal |
| `/login account openrouter [profile] --no-browser` | Approve a key on a trusted device, then paste the one-time code into the private field |
| `/login key <id> [browser] [--name <profile>]` | Enter a key privately. Press **Tab** on a key row to add a named key |
| `/login saved <id> [profile]`, `/login api <id>` | Select a saved key or environment key |
| `/login cloud <id> [profile]`, `/login token <id>`, `/login local <id>` | Use a workload identity, managed token or local server. Named profiles support AWS and Google. |
| `/model`, [`/model refresh`](providers.md#model-lists) | Search the active connection or request its current list. **Shift+Tab** also refreshes in the picker. Set `PI_OFFLINE=1` to defer automatic model and usage checks. |
| `/logout provider` | Leave this session disconnected and keep saved credentials |
| `/logout key <id> [profile]`, `/logout account <id> [profile]` | Remove the specified credential |
| `/logout cloud <id> <profile>` | Unlink the named cloud profile and keep the original credentials |
| `/logout tool <id>` | Disable a connected search or decision tool |

Type a profile name in `/login` to filter saved connections. `/login claude` opens on the active Console profile. If its SDK workspace changes, choose **Relink Claude** in `/login manage` and review where future calls will be billed. The screenshots use local test profiles.

| Choose a connection | Check Claude billing |
| --- | --- |
| [![Subscription choices in the Windows app](images/oppi-accounts.png)](images/oppi-accounts.png) | [![Claude.ai plan, Console and API options](images/oppi-claude.png)](images/oppi-claude.png) |

| OpenCode account | Select in either client | Start the Rust terminal |
| --- | --- | --- |
| [Zen / Console](https://opencode.ai/docs/console/models/) | `/login opencode` | `oppi --provider opencode` |
| [Go plan](https://opencode.ai/docs/console/go/) | `/login opencode-go` | `oppi --provider opencode-go` |

Both use `OPENCODE_API_KEY` with different endpoints. Go can draw from your Console balance beyond plan limits if **Use balance** is enabled. Choose a model with `/model`. For the Rust worker use `oppi runtime-worker "Explain the tests" --provider opencode-go --no-memory` with a current `oppi-server`.

## GitHub Copilot

On Windows, open `/login copilot`. Choose [Copilot CLI or a direct profile](providers.md#github-copilot). For CLI browser login use `/login subscription copilot-cli login --browser`. To switch the CLI to an enterprise account add `--enterprise studio.ghe.com`. For private token entry use `/login key github-copilot browser` with a fine-grained token and **Copilot Requests** access. `/login account github-copilot` uses device flow with `OPPI_GITHUB_CLIENT_ID`. Existing `/login github-copilot` connections remain available. See [GitHub authentication](https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/authenticate) and [model access](https://docs.github.com/en/copilot/how-tos/copilot-on-github/set-up-copilot/configure-access-to-ai-models).

| Interface | Start with Copilot |
| --- | --- |
| Portable Windows | `.\oppi.exe --provider github-copilot` |
| Native npm | `oppi --provider github-copilot` |
| Headless worker | `oppi runtime-worker "Explain the tests" --provider github-copilot --no-memory` |

The Windows app checks GitHub’s account catalog and filters out disabled models and incompatible endpoints. Use `/setup` to save a Copilot default independently of ChatGPT. With both logins saved, pass `--provider github-copilot` to select Copilot explicitly. For a separate enterprise device login, use `/login account github-copilot work --enterprise studio.ghe.com`. Replace the host with your organization’s GitHub Enterprise Cloud host. Reconnect with `/login account github-copilot work --force`. Workers select that profile with `--provider github-copilot --auth account:work`.

The launch examples use the existing `github-copilot` entry in `auth.json`. Set `OPPI_GITHUB_COPILOT_AUTH_PATH` for a separate legacy store. To select a new connection, add `--auth saved-key`, `--auth saved-key:work`, `--auth account:main` or `--auth token` for `COPILOT_GITHUB_TOKEN`. An explicit `--model` takes precedence. Fast and Persistent require supported ChatGPT models.

## Google Gemini

| Access | How to start | Where tools run |
| --- | --- | --- |
| [Gemini API](https://ai.google.dev/gemini-api/docs/oauth) | Open `/login key google browser`, `/login api gemini`, `/login account google` or `/login cloud google` with the [required credentials](providers.md#account-requirements). | Native OPPi tools, permissions and memory |
| Google AI plan through [Antigravity CLI](https://antigravity.google/docs/install/?tab=cli) | Install Google's `agy` on PATH. Use `/login subscription google` or start with `oppi --provider gemini-subscription`. Choose your personal plan in Google's login. | Google's agent requests OPPi project tools over MCP. OPPi enforces the selected permissions. |

**Remember a provider.** Run `/setup` and review **Save and finish** to store the provider, credential source and model. Secrets stay out of settings. An explicit provider, endpoint or key option takes precedence on launch.

**API billing.** A Gemini API key uses your [Google API account](https://ai.google.dev/gemini-api/docs/pricing). With both variables present, the Rust app prefers `GOOGLE_API_KEY`. To select explicitly, pass `--api-key-env GEMINI_API_KEY`. Never paste a key into a prompt or a command. OPPi fixes the API endpoint to Google. Use `/provider validate` for a local check and `/model` for Helium, Hydrogen, Neon, Carbon or 3.5 Flash-Lite. Receipts show estimates when usage and rates are available.

**Plan billing.** [Antigravity](https://antigravity.google/docs/faq/) manages sign-in, model availability and plan usage. Run `/login subscription google status` to check the login and availability of plan quota. For manual sign-in use `/login subscription google login --no-browser`. Paste the code only in Antigravity. Pick an available model in `/model` or use `/model refresh`. A prompt like `oppi --provider gemini-subscription "Explain the tests"` requires an existing login. The [subscription guide](providers.md#subscription-clients) covers quotas, permissions and privacy.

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

The native shell runs `oppi-server` over standard input and output. It owns its own threads, tools, approvals and provider requests. Use `oppi doctor` to check availability. The [JSON-RPC reference](runtime-jsonrpc.md) lists the protocol, authentication options and error codes.

The npm launcher includes the following commands. The portable ZIP runs the Rust executables directly.

```sh
oppi
oppi smoke --mock --json
oppi resume
oppi resume <thread-id> [shell options] [prompt]
oppi runtime-loop smoke --json
oppi runtime-worker smoke --json
oppi server --stdio
```

Use `--mock` for an offline shell check. Without it, `oppi smoke` uses the selected model account. For local builds run `cargo build --locked -p oppi-server -p oppi-shell` or set `OPPI_SHELL_BIN` and `OPPI_SERVER_BIN` to absolute paths. The optional `@oppiai/natives` module provides diagnostics and a search benchmark through `oppi natives status` and `oppi natives benchmark --json`.

For a direct model request outside the UI, use `oppi runtime-worker "summarize this repository" --json`. Hindsight recall follows your saved connection and memory settings. An explicit `--memory` allows recall for that run. Saving requires an enabled connection and a separate capture preference. Use `--no-memory` or `OPPI_RUNTIME_WORKER_MEMORY=off` for a memory-free worker.

Both the Rust executable and `runtime-worker` accept `--provider <id> --auth env|saved-key[:name]|account[:name]|cloud[:name]|token|local`. With a saved connection try `oppi runtime-worker "Explain the tests" --provider anthropic --auth account:work --no-memory`. The [worker guide](providers.md#workers) covers precedence and billing.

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
| `/memory setup` | Install or connect Hindsight, choose how it processes notes and review automatic saving. `/memory check` only checks the service. |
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

## Legacy Pi package features

The following features describe the retired wrapper through 1.2.0. They are listed for users of older installations. Current commands appear under [native workspace commands](#native-workspace-commands).

The following features belong to the Pi interface.

- `/effort` offers the current model’s reasoning choices, including Max and Persistent on compatible Codex models. Use `/effort auto` to reset. Advanced overrides apply to the Pi session and clear on a model change.
- `/fast` and `/fast status` compare Standard and Fast for the current model. Use `/fast on` or `/fast off` to change speed for this Pi session. See [Fast mode and usage](#fast-mode-and-usage).
- `image_gen` uses the selected Codex or OpenAI API connection. A failed request stops there. Set `OPPI_IMAGE_API_KEY` for separate image billing. Pair it with `OPPI_IMAGE_API_BASE_URL` for a custom image service over HTTPS or loopback HTTP.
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
- `shell_exec` and `shell_task` for bounded Bash/PowerShell commands with cwd tracking, timeouts, background tasks, output logs, and model guidance to prefer dedicated file tools for ordinary reads/edits. OPPi filters provider keys, tokens and cloud credentials from these shell jobs. Other Pi tools and extensions can have their own launchers.
- collapsible, digest-first tool rendering with one-line recaps, grouped completed read/search/list/shell batches, and quieter hidden-thinking placeholders before tool-only turns
- `/usage` for the active connection, per-model session totals and available rate limits. Some [providers](providers.md#workers) return account or key balances. Legacy Codex supports ChatGPT usage windows. `/login account kilo [name] --usage` also asks for permission to check Kilo credits. `/stats` is an alias.
- a configurable custom footer below the chat input with session/weekly usage display levels, selected-model, permission, memory `mem:*`, context usage, and a toggleable second hotkey-help bar (`Alt+K`; `Ctrl+Alt+K` remains an alias)
- OPPi defaults for Pi settings: steering mode `all`, follow-up mode `all`, and collapsed changelog
- todo-aware scoped compaction: during long todo-driven runs, OPPi evaluates context after `todo_write` checkpoints; by default at 65% context it compacts around remaining todos, stores completed todo outcomes in compaction metadata, and carries them into the final response alongside post-compaction work/validation. After that archive point, future todo updates can prune completed items from the visible list. This is separate from idle compaction.
- Pi’s own `/login anthropic` choices and an optional local Meridian integration (`/meridian start|stop|status`)
- docked command panels: selection/input/custom command UIs render directly above the text input and push chat content upward instead of floating over it
- `/settings:oppi` opens the unified OPPi settings panel for General, Footer, Memory, Compaction, Permissions, and Theme; Stage 1 uses this namespaced command until the OPPi wrapper can own `/settings`
- `/exit` shuts down the current OPPi session
- `/clear` and `/reset` start a fresh visible conversation
- `/oppi-terminal-setup` installs VS Code/Cursor terminal forwarding for Shift+Enter, Ctrl+Enter, and Alt+Up
- normal terminal mouse selection/copy behavior is preserved; use Shift+Enter for newlines and Alt+Up to edit queued messages
- feedback intake commands/tools: `/bug-report`, `/feature-request`, and `oppi_feedback_submit`
- a `mermaid-diagrams` skill plus `render_mermaid` tool for concise Mermaid diagrams and terminal ASCII previews

## Claude and Anthropic

**Check Claude Code on Windows before signing in.** In PowerShell, check the installed client from a folder outside your project. This reads the signature without running Claude Code.

```powershell
$client = (Get-Command claude.exe -CommandType Application -ErrorAction Stop).Source
Get-AuthenticodeSignature -LiteralPath $client | Format-List Path, Status, SignerCertificate
```

**For older versions through 1.2.0**, check for `Valid` and an Anthropic signing certificate manually. If you see `HashMismatch` or an unexpected signer, [check Anthropic’s signed manifest or reinstall from the official source](https://code.claude.com/docs/en/setup#binary-integrity-and-code-signing) before signing in.

**Since OPPi 1.3.0**, `/login claude check` inspects the selected file without starting it. OPPi checks the Windows signature and the publisher `Anthropic, PBC` before launch using local trust information with no online revocation lookup. It accepts a [verified Any Buddy pet change](providers.md#claude) automatically. Other digest mismatches require interactive confirmation for that exact path and SHA-256. Use `/login claude forget` to revoke approval. An unexpected publisher stops the connection. OPPi does not try the next executable or an API key.

To select another verified copy for the current PowerShell session, set `$env:OPPI_CLAUDE_CODE_CLI` to the absolute path of `claude.exe` outside the project before starting OPPi. On Linux and macOS the filename is `claude`. Leave the variable unset to search PATH. The separate `OPPI_ANTHROPIC_CLI` setting selects the Console helper `ant`.

For a fixed release, you can also set `OPPI_CLAUDE_CODE_SHA256` to the 64 hexadecimal digits from the **independently verified release manifest**. A pin must match on every platform and must be updated after a client upgrade. Windows accepts an unsigned file only with an exact pin. A pin never overrides a failed signature or unexpected publisher. Never use a hash taken from a suspect file as proof of authenticity.

**Use the Claude API.** Open `/login claude` for a private API key, [Claude Console profile, workload identity or cloud deployment](providers.md#claude). Claude Console requests go through [Anthropic Messages](https://platform.claude.com/docs/en/api/messages/create), including streaming, tool calls and cache-aware token counts. Use `/login account anthropic work --browser` with a trusted `OPPI_ANTHROPIC_CLI` for a new developer profile. Choose an unused name. On another device use `/login account anthropic work --no-browser` and paste the code only into the masked prompt. Omit both flags to select an existing profile.

**Organization keys.** Run `/login key anthropic workspace` to save a `wrkspc_…` ID with an organization-scoped developer key. For environment keys, set `ANTHROPIC_WORKSPACE_ID` with `ANTHROPIC_API_KEY` when needed. Check `/usage` for the workspace and review your API spend limit.

**Cloud accounts.** [Claude through a cloud provider](providers.md#claude-through-a-cloud-provider) covers `anthropic-foundry`, `anthropic-aws`, `anthropic-google`, `google-vertex`, `amazon-bedrock` and `bedrock-mantle`. A saved key or named cloud profile stays tied to its selected deployment settings.

**Use a Claude.ai account.** Install [Claude Code](https://code.claude.com/docs/en/cli-reference) on PATH and run `/login subscription claude`. Append `status` to check the account or `login` to sign in or switch. Run `/model sonnet` and check `/usage`. [The Rust bridge](providers.md#claude) keeps your tools, permissions and memory in OPPi. The official client manages its login under [Anthropic's rules](https://code.claude.com/docs/en/legal-and-compliance). Use `/logout subscription claude` to disconnect in OPPi. To run a separate Claude Code session with its own tools, choose `/login subscription claude open`.

**Switch Claude.ai plans.** Choose **Add Claude.ai profile** in `/login claude`, or use `/login subscription claude --name work`. Use `/login subscription claude login --sso --name work` for organization SSO and `/login subscription claude status --name work` to check the login. After `/model refresh`, `/effort` lists the levels offered for the selected model by Claude Code. For a worker, specify `--provider anthropic --auth bridge:work`. The similarly named `account:work` uses Claude Console API billing. `/logout subscription claude --name work` disconnects the active plan for this session. Claude Code retains its login.

**Sign out of Claude Code.** Run `/logout subscription claude --name work --sign-out` to review the active profile. Omit `--name work` for the default login. Confirm by appending `--yes` only if you intend to sign out other sessions using that login too. OPPi disconnects, checks for Claude.ai billing, asks the client to sign out and checks the result.

[![A local Claude.ai fixture requesting the OPPi read tool and using the file contents](images/oppi-subscription.png)](images/oppi-subscription.png)

*Windows terminal with a simulated account and model. OPPi reads the sample file locally.*

**Other subscription clients.** Use `/login subscription google`, `meta`, `kimi`, `kimi-cn`, `grok`, `copilot-cli`, `kiro` or `vibe` with the corresponding [official client](providers.md#subscription-clients). `/login subscription copilot` is the separate direct GitHub connection. Choose one connection explicitly and check `/usage` for its billing source.

For GitLab Duo, connect the GitLab.com account in `glab` with `/login subscription gitlab`. Both `/login account gitlab-duo` and `/login subscription gitlab-duo` keep the separate registered browser flow. Use `oppi --provider glab "Check the tests"` for a worker. See [subscription setup](providers.md#subscription-clients) for sign-in and billing.

For Kiro automation, set `KIRO_API_KEY` privately, then run `oppi --provider kiro --auth token "Check the tests"`. Interactive sessions require `/login subscription kiro`.

**Older Pi installations.** `/login anthropic` uses the installed Pi runtime’s choices. Review [Anthropic’s credential rules](https://code.claude.com/docs/en/legal-and-compliance). OPPi does not scrape the Claude web dashboard.

### Optional Meridian bridge

Existing [Meridian](https://github.com/rynfar/meridian) users can select the `meridian` provider separately. In Pi, use `/meridian status`, `/meridian start` or `/meridian stop`. In Rust, select **Separate clients** in `/login claude` or use `/meridian status`. Use `/meridian login` for sign-in without changing the active provider. It is independent of the two native paths above. Check your provider terms and account billing before connecting an external service.

The bridge supports these settings.

- `OPPI_MERIDIAN_BASE_URL` / `MERIDIAN_BASE_URL` — default `http://127.0.0.1:3456`
- `OPPI_MERIDIAN_API_KEY` / `MERIDIAN_API_KEY` — optional when Meridian auth is enabled
- `OPPI_MERIDIAN_PROFILE` / `MERIDIAN_DEFAULT_PROFILE` — optional Meridian profile selection

## Native preferences

Run `/setup` to choose the defaults for your native terminal. It opens automatically on a fresh interactive profile without a connected account. Sign-in is optional and saves separately. The review step lets you revisit any choice before saving. Use `/login` for a session switch and save `/setup` when you want to launch with that provider.

- In `/settings` and `/help`, use the left and right arrows or Tab to change sections. Type to search, then press Enter. Esc clears the search or returns to the previous screen. F1 toggles the guide and Alt+K toggles the shortcut strip.
- Use `/memory` or `/settings memory`. Space and Enter change switches in place. For new profiles, select **Guided setup** to connect. Choose what to send under **Recall & saving**. Inspect and edit notes under **Notes & map**.
- `/memory map` opens Hoppi in the native terminal. Use ← and → to rotate or Tab for the list. `/memory dashboard` opens a browser map with orbit, zoom and 2D controls. Press M for an expanded map.
- `/memory check` checks the running service. Preview `/memory update` or `/memory rollback` before confirming with `--yes`. For OPPi-managed Docker installations you can also run `oppi mem install`, `oppi mem update` or `oppi mem rollback`. See the [update and recovery guide](memory.md#update-a-local-installation).
- `/model`, `/effort` and `/fast` show the active options. A saved setup model is used when available. `--model <id>`, `--effort <level>`, `--fast` and `--no-fast` override defaults for one launch.
- `/effort auto` follows the recommended effort for each model. Max and Persistent are distinct choices on compatible models. The native shell saves the advanced choice in `oppi.reasoningEffort` and a compatible fallback in `defaultThinkingLevel` for Pi.
- `/fast on` saves `oppi.fastMode` and requests [priority service](https://learn.chatgpt.com/docs/agent-configuration/speed) on eligible ChatGPT models. Use `/fast off` for Standard. Persistent is a separate effort setting. Its longer runs can use more tokens. Native Persistent turns have a maximum budget of 24 hours and 256 model steps, including steps after an approval. A shorter account budget takes precedence.

## Image attachments

In the native interactive terminal, use `/attach path/to/screenshot.png` or `/attach "C:\Design work\Start screen.png"`. Relative paths start in the active project directory. On Windows, **Alt+V** or `/attach` with no path reads a clipboard image. Ctrl+V works when the terminal forwards the key to OPPi. Ordinary pasted text stays text.

| Action | How |
| --- | --- |
| Add one or more images | Attach one at a time, up to four. Wait for each preview before adding the next. |
| Remove an image | Alt+Delete removes the last image while keeping your text. Backspace in an empty prompt also removes the last image. Use `/detach 2` for the second or `/detach all` to clear the set. |
| Send | Press Enter with or without a caption. If a turn is active, wait for it to finish. Image drafts stay in the composer during that turn. |
| Show or hide thumbnails | Open `/images` or `/settings images` and press Space or Enter on **Image previews**. `/images show off` and `/images show on` save the same setting, `oppi.images.showImages`. The default is on. |
| Prevent sending | Turn on **Block images** or run `/images block on`. Hiding previews only changes their appearance. |

OPPi reads PNG, JPEG, GIF, WebP and BMP files up to 48 MiB, 32 megapixels and 16,384 pixels per side. It takes the first frame, applies orientation and sends a PNG or JPEG up to 4 MiB. **Auto-resize images** fits larger images within 2,000 pixels per side by default. The original file stays untouched. Truecolor terminals show small previews using colored cells. Very small layouts and plain themes show labels. The graphics protocol setting applies to generated files.

Choose a model with image input. Direct API connections, ChatGPT and the Claude Code connection can carry images. Copilot CLI, Kimi Code, Mistral Vibe and Kiro require the connected client to advertise image support. The Antigravity, Muse Code and Grok CLI connections currently accept text only. OPPi keeps the selected billing method.

The local chat stores filenames, dimensions and thumbnails, even with previews hidden. Later turns and sessions reopened from disk do not automatically send the original images again. Reattach a file for a fresh inspection. See [privacy](privacy.md#local-data).

## Turn usage

Each completed conversation turn shows input ↑, output ↓, total tokens and available cache reads. Tool follow-ups count toward the same turn. Cached input is included in the input count. Independent subagents, background processing, memory extraction and separate review calls can consume extra allowance.

| Connection | What the amount means |
| --- | --- |
| GitHub Copilot | [Reported AI credits](https://docs.github.com/en/copilot/how-tos/copilot-sdk/features/usage-and-billing) and their USD equivalent. One credit equals $0.01. Included allowance can cover the charge. If the provider omits it, a known [model rate](https://docs.github.com/en/copilot/reference/copilot-billing/models-and-pricing) yields an estimate. |
| Direct API | The provider’s reported USD cost, or an estimate from the matching provider, model and token counts. |
| ChatGPT subscription | The plan label and available token counts. Use `/usage` to check limits. |
| OpenCode Go, Z.AI Coding, Qwen and Xiaomi Token Plans | Tokens and the plan name. Check the provider for allowances and any overage. |
| Anthropic in Pi with an account | Tokens and an extra-usage warning. Any estimate uses model rates. Your account determines the actual charge. |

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

## Shared settings and legacy Pi editor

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

## Legacy Pi extension settings

In the retired Pi launcher through 1.2.0, OPPi-specific settings live under the `oppi` key in `~/.oppi/agent/settings.json` by default. Direct package launches through raw `pi --no-extensions -e ./packages/pi-package` still use Pi's configured agent directory.

Open `/settings:oppi` to choose a settings tab.

- `⚙️ General` — command/status notes for OPPi settings
- `🧭 Footer` — main bottom-bar elements, usage display level (`session + weekly`, `session`, `weekly`, `off`), and the toggleable hotkey-help bar
- `🧠 Memory` — project memory, recall and saving preferences and Hindsight setup
- `🗜️ Compaction` — idle compaction and todo-aware smart compact thresholds
- `🔐 Permissions` — OPPi permission mode, auto-review timeout, review history, and session cache reset
- `🎨 Theme` — OPPi theme switching and live preview

Pi’s own settings remain available under `/settings`.

In the Pi launcher, use `/memory setup` to configure Hindsight, `/memory check` to test it, and `/memory remember #tag <text>` to save a note. Try `/memory recall <query>` or `/memory dashboard`. Install the matching `@oppiai/native` package alongside the CLI, or provide an absolute `OPPI_SERVER_BIN`. Running the extension in stock Pi also needs this path for memory. The extension also accepts `/memory update` and `/memory rollback` when it can access the matching native shell. For stock Pi, supply a trusted absolute `OPPI_SHELL_BIN`.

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
