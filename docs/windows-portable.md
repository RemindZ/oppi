![OPPi startup logo](images/oppi-startup.png)

# OPPi for Windows x64

Extract the entire ZIP. Keep `oppi.exe` and `oppi-server.exe` together. You can move the folder anywhere. The two programs run the terminal and the local session server. The portable core needs no Node.js, Rust, npm or administrator install.

Version 1.4.0 is unsigned. See the [Code signing policy](https://github.com/RemindZ/oppi/blob/main/docs/code-signing.md) for the SignPath Foundation review process and signature checks. Read the [Privacy policy](https://github.com/RemindZ/oppi/blob/main/docs/privacy.md) before connecting services. To uninstall the portable app, close it and delete the extracted folder. This leaves your saved sessions and settings in place.

Open `providers.html` in the extracted ZIP to search model names, compare account options and copy sign-in commands offline. The [connection guide](providers.md) explains the billing choices.

## Choose a launcher

**Portable ZIP** · [Download the Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.4.0/OPPi-1.4.0-win32-x64.zip) and follow the steps below. [Screenshots](https://github.com/RemindZ/oppi/tree/v1.4.0#a-session-in-pictures) · [SHA-256 checksums](https://github.com/RemindZ/oppi/releases/tag/v1.4.0)

**npm** · With x64 Node.js 20.6 or newer, [install the native package](https://github.com/RemindZ/oppi/blob/main/README.md#install-with-npm) and run `oppi` in your project. To use the PowerShell examples below, set `$oppi = (Get-Command oppi.cmd).Source` instead of the ZIP’s `Resolve-Path` line. [Installation help](https://github.com/RemindZ/oppi/blob/main/docs/cli-reference.md#install-the-rust-app-with-npm) · [GitHub archives](https://github.com/RemindZ/oppi/blob/main/README.md#install-with-npm-from-github)

## First session

Open PowerShell in the folder containing the extracted files. This command checks the local shell and server with a scripted response. It uses no model account.

```powershell
$oppi = (Resolve-Path .\oppi.exe).Path
& $oppi --version
& $oppi --mock "hello"
```

Now switch to a project you trust. Substitute its path below. The working directory determines which files OPPi can work on.

```powershell
Set-Location 'C:\path\to\your-project'
& $oppi
```

The three-second logo plays on fresh interactive starts. Begin typing to go straight to your prompt, or press Esc to skip. Use `/startup replay` to see it again. Turn it off with `/startup animation off` or in **Settings → Display → Startup animation**. Resuming a session or passing a prompt skips it automatically.

1. Follow the setup guide. Choose your account, API or plan, or sign in later. For an existing profile, type `/setup` to review your preferences or `/login` to change accounts.
2. Try `/permissions read-only` and ask **Where does this program start? Show me the relevant files.**
3. For an edit, choose `/permissions default`. Read the proposed operation before using `/approve` or `/deny`. The usual startup mode is `auto-review`, which can approve actions automatically.
4. Type `/exit`. OPPi prints a command to resume. Run it from the same project folder. Use `& $oppi --list-sessions` to find earlier conversations.

Use Enter to send a message or accept a highlighted answer. While OPPi works, Enter queues your next request. Use `/steer <message>` to change the current request, or Ctrl+C to interrupt it. Page Up and Page Down scroll the conversation.

## Claude, OpenCode and other providers

Open `/login` for [accounts, private keys and cloud credentials](providers.md). See the [provider table](provider-parity.md) for supported methods. Choose a model with `/model`, check billing in `/usage` and save a startup choice with `/setup`.

- For a **Claude.ai subscription**, install [Claude Code](https://code.claude.com/docs/en/setup). Choose `/login subscription claude` to use your own Claude Code login with OPPi tools. Use `/login subscription claude status` to check sign-in. Choose `/model sonnet` or pick another model in `/model`.
- For [separate Claude.ai logins](providers.md#claude), choose **Add Claude.ai profile** in `/login claude` or run `/login subscription claude --name work`. Check `@work` in the status bar. For Google, install [Antigravity CLI](https://antigravity.google/docs/install/?tab=cli) and choose `/login subscription google`.
- For **Claude API billing**, `/login claude` offers a Claude Console profile, private key or workload identity. Use `/login api anthropic` for an existing `ANTHROPIC_API_KEY`. These use Anthropic API billing.
- For **OpenCode**, set `OPENCODE_API_KEY` privately. Use `& $oppi --provider opencode` for Zen or `& $oppi --provider opencode-go` for Go. In a session use `/login opencode` or `/login opencode-go`. Review Go’s **Use balance** setting to manage overage.

## GitHub Copilot

Open `/login copilot` for [Copilot CLI and direct profiles](providers.md#github-copilot). The standalone client supports browser approval with `/login subscription copilot-cli login --browser`. Add `--enterprise studio.ghe.com` to change the active CLI login to your organization’s host. Use `/login key github-copilot browser` with a fine-grained token that has **Copilot Requests** permission. For device flow set `OPPI_GITHUB_CLIENT_ID` to your registered client and choose `/login account github-copilot`. Enter the device code only on GitHub. See [connection requirements](providers.md#account-requirements).

- Open `/model` to choose a model for this session. Use `/setup` to save a default when the account list is available. If GitHub cannot supply a list, OPPi shows a built-in selection starting with `gpt-5.3-codex`. Access depends on your [plan and organization settings](https://docs.github.com/en/copilot/how-tos/copilot-on-github/set-up-copilot/configure-access-to-ai-models).
- Use `& $oppi --provider github-copilot --auth saved-key` for a saved token, `--auth saved-key:work` for a named token or `--auth account:main` for the main profile. Omit `--auth` to select an existing legacy login. Add `--model <id>` for a particular model.
- For a separate direct enterprise login use `/login account github-copilot work --enterprise studio.ghe.com`. Replace `studio` with your organization’s subdomain. Select with `--auth account:work` and renew with `/login account github-copilot work --force`.

## Google Gemini

- For the Gemini API, set `GEMINI_API_KEY` privately before you start OPPi. Run `& $oppi --provider gemini` or choose `/login api gemini`. If both keys are present, `GOOGLE_API_KEY` takes precedence. Choose a model with `/model`. Google bills this through the API.
- To use a saved key, developer account or cloud identity, review [Google setup](providers.md#account-requirements). Save `/setup` with Gemini selected to reuse the connection. Explicit launch options take precedence.
- For a Google AI plan, install the [Antigravity CLI](https://antigravity.google/docs/install/?tab=cli) and choose `/login subscription google`. Google runs the task through a custom agent. OPPi handles project tools and approvals. After sign-in you can also start with `& $oppi --provider gemini-subscription`.

See [subscription clients](providers.md#subscription-clients) for Meta, Kimi, Grok, GitHub Copilot, GitLab Duo, Kiro and Mistral Vibe, how to check billing and what each client stores. Install the official executables separately. Keep them on PATH outside your project folder. Restart the terminal if you just changed PATH.


## Find a command or change a setting

| Open | What to do |
| --- | --- |
| `/setup` | Use ↑ and ↓ to choose, Enter to continue and Esc to go back. Review your choices before **Save and finish**. Ctrl+C discards unfinished preferences. Account sign-in is saved separately. |
| F1 or `/help` | Browse by topic or just type a search. Try `/help memory`. Enter opens a page or prepares a command for you to finish. |
| Alt+K | Show or hide the shortcut strip under the prompt. For the full guide use F1. If your terminal intercepts a key, use `/help`. |
| `/settings` | Use ← and → or Tab to change section. Type to filter across sections. Use ↑ and ↓ to select, Enter or Space to change a value, and Esc to clear a filter or go back. |
| `/memory` | Enter or Space changes a switch in place. Choose **Guided setup**, **Service & updates**, **Recall & saving** or **Notes & map**. Esc returns to where you came from. |
| `/mcp help` | Use `/mcp list` to find configured servers, `/mcp trust <id>` to review access and `/mcp connect <id>` to discover tools. Type `/mcp disable <id>` to revoke file-based trust. |

## Attach a screenshot

In the Rust terminal, use **Alt+V** to paste a screenshot, or enter `/attach "C:\Design work\Start screen.png"`. Press Enter to send it with your message. **Alt+Delete** removes the last attachment and keeps your text.

Open `/settings images` to hide or show thumbnails in the prompt and chat history. Previews start on. **Block images** prevents uploads. Saved chats keep the thumbnail and filename. Reattach the original if you want the model to inspect it again.

![The draft and sent messages in an offline OPPi sample project](images/oppi-image-chat.png)

[Image settings](images/oppi-image-settings.png) · [Chat with previews hidden](images/oppi-image-labels.png)

## Plan, implement and undo

Start with `/plan Add a CSV export and check its formatting`. During drafting OPPi limits the model to reading, listing and searching project files. Type a correction to revise the proposal. Open `/plan` to review and choose **Implement** or **Discard**. The direct commands are `/plan approve` and `/plan cancel`. An approved plan starts a model turn under your current permissions. Read-only stays read-only.

Open `/rewind` to preview the files affected by a turn and the turns after it. Check the paths, sizes and any proposed removals. Confirm to restore the earlier content. Use `/rewind redo` to preview reapplying those changes. A successful new edit starts a new branch of file history.

- Checkpoints cover native write and edit tools in this conversation. They leave the chat and Git staging in place. Shell commands and other tools have no automatic undo.
- A changed file, protected path or linked path can block the whole selection. Save any outside work first. Avoid other writers while restoring.
- The private session store can contain full file copies. Limits are 32 editing turns, 8 MiB per file and 64 MiB per checkpoint journal.

Use `/cd` to choose another folder or `/cd "C:\work\other project"` to open one directly. Finish running work and pending decisions first. Each project has its own files, history and memory bank. Use `/cd -` to return.

## Review a change and reuse the answer

1. Open a trusted Git project and type `/diff`. Git must be on PATH. Use ← and → to switch between all changes, staged, unstaged and untracked files. Type part of a path to filter. Enter opens a patch with line numbers. Use [ and ] to jump between hunks. Tab moves to the next file. Esc returns to the list and F5 refreshes it. This view includes changes made outside OPPi.
2. Open `/status`. Use Tab to move through session details, usage, context and access. Enter copies the selected value. `/context` jumps to the last reported input size. `/pwd` shows the working directory.
3. Use `/tasks` to check the goal, to-dos, pending decisions, agents and project jobs. Use `/recap` for the latest exchange. Neither asks the model to summarize.
4. Type `/find checkout` to search saved messages. Enter opens a match, Tab advances, and E brings your own previous request into the editor. `/copy` lets you pick an earlier reply with ← or → and select a code block or quote with ↑ or ↓. Enter replaces the clipboard.
5. Give the conversation a name with `/rename`. Run `/export` to choose a new project file or the clipboard. The Markdown contains your prompts and OPPi replies, which can include private details. Check it before sharing.

### Save a favorite prompt

Open `/presets`, pick an empty slot and press Enter. Type **Check the changed files for regressions and suggest one test for each risk.** Press Enter to save. E edits an occupied slot and Delete clears it after confirmation. The slots are saved as plain text in your profile, so keep secrets out of them.

Next time, type `/presets 1` or select slot 1 in the menu. OPPi loads the text into the prompt. Edit it and press Enter when you are ready to send. This also works for a slash command like `/review`.

### Turn a repeated request into a skill

Try `/presets suggest` after several related requests in this project. For example, three requests to review different files for regressions can become `Review {input} for regressions`. The scan is local and runs on demand. Check the wording before saving. A suggestion can miss a meaningful distinction between requests.

- Press P to save a template in a profile slot. Enter values for `{input}` and `{input2}` when you load it, then check the filled prompt before sending.
- Press Enter on a suggestion to preview a project skill. Edit the instructions with E and change the name with N. Confirm creation to write `.agents/skills/<name>/SKILL.md`. Generated skills require manual invocation. Review the file before committing it.
- Run `/skill-doctor` to check for conflicting names, loading issues and context costs. Open a skill and press U to put its command in the composer.


## Model, effort and speed

The status bar shows the active settings together, for example **OpenAI - Astra 6.3 · Medium · Standard**. Use `/model` to change models. `/effort` lists the choices for that model. `/effort auto` follows its recommendation. For supported ChatGPT models, `/fast on` requests priority and `/fast off` restores standard speed.

After each conversation turn you can see token totals and available costs including tool follow-ups. ↑ means input and ↓ means output. Cache reads are included in input. Copilot shows credits and their dollar equivalent. An estimate is marked `est.`. ChatGPT subscriptions show the plan. Separate memory or background calls can add usage.

**Compare speed before switching.** Standard is the default. Open `/fast` to compare the same work on each speed. On Astra 6.3 or Sol 6.2, Fast normally uses twice as much of a plan limit or twice as many credits. A 1% task becomes about 2%, or a 10-credit task about 20 credits. ChatGPT Business keeps the Standard rate through 31 December 2026. Some other models have different multipliers. `/fast status` shows the rate without changing your preference. [Check current rates](https://learn.chatgpt.com/docs/pricing#speed-multipliers).

**Persistent** is a separate effort setting. It gives a task a longer time budget, capped at 24 hours and 256 model steps. It can finish earlier. Longer turns can use more tokens. Use Ctrl+C to stop the turn. Permissions still apply. The native shell remembers choices made in the menus. Use `--effort medium --no-fast` for a single launch with different settings.

## Configuration and troubleshooting

- If Git, PowerShell or `rustc` fails in a restricted command, see [Windows shell limits](providers.md#shell-tools-on-windows). File reads and edits use separate tools.

- For a new ChatGPT profile use `/login account openai`. `/model` shows available models. The existing Codex connection has a fallback list starting with `gpt-6.2-sol`.
- `--model <id>` overrides automatic selection on your saved provider. A custom `--base-url` uses API authentication unless you also specify the provider.
- For an OpenAI-compatible endpoint, set an API key in the environment, then launch with `& $oppi --provider openai-compatible --model <model-id> --base-url <api-base> --api-key-env OPPI_OPENAI_API_KEY`. Replace the placeholders. Pass the variable name only. Use endpoints you trust.
- To renew a ChatGPT profile, use `/login account openai main --force` with the correct profile name. The older `/login subscription codex --force` requires `OPPI_CODEX_CLIENT_ID`. Keep sign-in links, device codes and credential files private.
- If the full-screen display misbehaves, run `& $oppi --line` or `& $oppi --no-ratatui`. A missing server usually means the ZIP was opened in place or one executable was moved.
- Settings and sign-in state normally live in `~\.oppi\agent`. Project history lives under `.oppi\runtime-store`. Keep that directory private. It can contain prompts, project content, tool results and unfinished operations. The default store excludes itself from Git. One writer uses a store at a time.
- For automatic review, `/permissions timeout 30` sets a 30-second limit. A timeout blocks the proposed operation. Cancelling a turn during review discards any later approval. Changes already made before cancellation remain on disk.
- Use `/debug` for diagnostic paths. Check the contents before sharing logs. Report problems at [GitHub Issues](https://github.com/RemindZ/oppi/issues) with your OPPi version, terminal, steps and expected result.
- Providers may charge for real requests. Interrupting a turn stops OPPi from using late replies. A request already in flight can continue on the provider. Permission review and host sandbox support vary by operation and machine. Use a disposable checkout for unfamiliar projects.

## Optional project memory

Hindsight stores and recalls project notes. Hoppi visualizes them. You can use OPPi without either service. Nothing imports your old memory store or saves your earlier chats.

1. Run `/memory setup`. Choose **Install or start locally** with Docker Desktop running Linux containers, or use a running service. The default is `http://127.0.0.1:8888`.
2. Choose **Searchable text** for local embeddings on a new install or select a [model for extracting facts](memory.md#choose-a-model-for-facts).
3. Keep **Automatic** for short excerpts of completed tasks and replies or choose **Manual**. With **Related notes** enabled, new queries can reach Hindsight and matching notes can reach your coding model.
4. Review and confirm. A local install can download several GB. The first volume is `oppi-hindsight-data`. The service stays running after OPPi exits. Use `docker stop oppi-hindsight` to stop it. When you return, open `/memory list` to inspect notes. P pins, E edits and Delete forgets after confirmation.
5. Type `/memory map` and press ← or → to rotate, ↑ or ↓ to select, and Tab for the list. In `/memory dashboard` drag to orbit, scroll to zoom, or choose **2D**. Press M to expand the map. **Last recall** shows which passages the last lookup used. Keep the read-only dashboard address private and leave OPPi open.

To extract facts, review `/memory model` and then `/memory extraction`. A separate Hindsight provider can receive saved text and use quota. See [model setup and credential lifetime](memory.md#choose-a-model-for-facts).

### Update Hindsight

Run `/memory check` to check the running version. **Service & updates → Update Hindsight** offers 1.3.2 for OPPi-managed Docker installations. You can also preview `/memory update`, pause memory use in other sessions, then run `/memory update --yes`. Allow space for both databases. The old one stays on disk.

`/memory rollback` previews restoration. `/memory rollback --yes` returns to the saved version and database. Notes added after the update stay on the newer volume and do not appear in the restored one. See [update and recovery](memory.md#update-a-local-installation) for version selection and interrupted updates.

### Pause memory or use a different service

Use `/memory off` to pause memory or `/memory disconnect` to remove the connection preference. Both keep your data. Notes already present in an existing chat may still be visible there. Use `/new` for a fresh conversation.

To use an existing server, set `OPPI_HINDSIGHT_URL` to its API base before launch. Use HTTPS beyond this computer. Supply a key through `OPPI_HINDSIGHT_API_KEY` if required. Connect only to a service you trust. Other local programs can access a local unauthenticated service. See the [memory guide](memory.md) for configuration and legacy stores.
