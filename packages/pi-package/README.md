# @oppiai/pi-package

This package supplies extensions, skills, prompts and themes for Pi. To use the **Rust terminal on Windows x64**, install [@oppiai/native](https://www.npmjs.com/package/@oppiai/native) with `npm install --global @oppiai/native` and run `oppi-native`.

The Pi client includes the matching OPPi extensions. It requires Node.js 22.19 or later and uses the `@earendil-works` Pi packages. For Pi RPC on Windows, update to the latest 24.x or 26.x release. [Node.js 24.20](https://nodejs.org/en/blog/release/v24.20.0) and [26.7](https://nodejs.org/en/blog/release/v26.7.0) include a fix for a crash when the client disconnects after streaming.

```bash
npm install -g @oppiai/cli
oppi doctor
oppi
```

For direct Pi debugging or package development:

```bash
pi --no-extensions -e ./packages/pi-package
```

The package registers OPPi defaults, model-facing feature routing guidance, docked UI, `/prompt-variant` A/B prompt selection, `/effort`, `/fast`, `/permissions`, `/review`, `/init`, `/agents`, `/runtime-loop`, `/independent @plan.md`, `/exit`, `/clear`/`/reset`, `todo_write`, `ask_user`, `suggest_next_message`, `shell_exec`/`shell_task`, feedback intake, `image_gen`, `render_mermaid`, themes, terminal setup, configurable usage/footer bars, follow-up chain context, Hindsight memory controls, the Hoppi map and compaction helpers.

The `image_gen` tool uses the selected Codex or OpenAI API connection. Failed calls stop without trying another account. Set `OPPI_IMAGE_API_KEY` for separate image billing. Pair it with `OPPI_IMAGE_API_BASE_URL` to use a custom service.

Use `/fast status` to compare priority and Standard usage on eligible ChatGPT models before switching with `/fast on` or `/fast off`. For Astra 6.3 and Sol 6.2, 1% of a plan limit normally becomes about 2%, or 10 credits become 20. See [OpenAI’s rates and temporary Business offer](https://learn.chatgpt.com/docs/pricing#speed-multipliers).

`/agents` browses built-in personalities (`general-purpose`, `Explore`, `Plan`, `oppi-code-guide`, `statusline-setup`, `verification`) and manages OPPi agent definition markdown files in `.oppi/agents` and the personal OPPi agent dir, while also listing compatible `.claude/agents` files as read-only imports. Project/personal agents can override built-ins by name. It manages definitions only; full AgentTool runtime dispatch belongs to the Rust runtime spine.

The Rust-loop bridge now defaults to `default-with-fallback`: normal Pi turns keep using Pi as the primary runtime while redacted lifecycle events are mirrored into `oppi-server` and finalized through Rust's 11-phase `turn/run-agentic` path when the server is available. `/runtime-loop <prompt>` still forces a single mirrored turn, `/runtime-loop status` reports the last capture, and `/runtime-loop cancel` stops the bridge capture while leaving Pi's stable runtime fallback alone. Set `OPPI_RUNTIME_LOOP_MODE=command` for opt-in-only mirroring or `off` to disable the bridge. Separately, the CLI-level `oppi runtime-worker smoke --json` exercises the direct Rust provider worker path with a local OpenAI-compatible mock, including streaming chunks, compact transcript seeding, a provider-requested Rust tool call, Rust-owned text file tools, and approval-resume support. `oppi runtime-worker <prompt>` is now the opt-in direct-worker dogfood command for credentialed provider runs. It uses Hindsight for connected profiles with recall enabled. Saving turn notes requires separate consent. The direct worker now also honors the same prompt A/B variant setting (`--prompt-variant`, `OPPI_SYSTEM_PROMPT_VARIANT`, stored `oppi.promptVariant`), Rust owns `oppi__todo_write` state with `todos/list` for the backend half of `/todos` parity, and Rust applies host-supplied follow-up chain context to direct-provider prompts while Pi/native clients own the visible queue UI. It reports stable Pi fallback guidance when provider auth or `oppi-server` is unavailable, and supports `--no-memory` / `OPPI_RUNTIME_WORKER_MEMORY=off` for runs without memory. Precise tool schemas, a generalized Rust memory broker for non-CLI clients, native `/todos` UI, native follow-up queue UI, and persisted provider snapshots remain future direct-worker slices.

## Claude and OpenCode

Run `/login anthropic` to see the choices in your installed Pi runtime. Review [Anthropic’s credential rules](https://code.claude.com/docs/en/legal-and-compliance) and your API billing settings. The Rust client has a separate [Claude Console setup](https://github.com/RemindZ/oppi/blob/main/docs/providers.md#claude).

OpenCode Zen and Go share `OPENCODE_API_KEY`. Choose `/login opencode` for Zen or `/login opencode-go` for Go, then pick the corresponding provider in `/model`. Check **Use balance** in Console before exceeding a Go allowance. [Compare providers](https://github.com/RemindZ/oppi/blob/main/docs/provider-parity.md).

## Google Gemini

Run `/login google` for Gemini API billing or `/login google-ai-ultra` for an eligible [Google AI Ultra pilot](https://ai.dev/connect) account in Pi. Pick a model under the corresponding provider with `/model`. See [Gemini access in the native terminal](https://github.com/RemindZ/oppi/blob/main/docs/cli-reference.md#google-gemini) for the Windows executable.

## Optional project memory

Use a matching `@oppiai/native` package with the CLI. If loading this extension directly in Pi, set `OPPI_SERVER_BIN` to the absolute path of a trusted OPPi server. `/memory setup` guides you through Hindsight storage, model choice and automatic or manual saving. `/memory check` checks reachability. `/memory dashboard` opens the read-only 3D Hoppi view. `/memory off` pauses memory use. New connections suggest automatic turn notes during review. Use `/memory capture off` for manual saves only. An older Node store requires an explicit `OPPI_MEMORY_BACKEND=node`. For an OPPi-managed Docker service, use `/memory update` or `/memory rollback` to review local maintenance. Confirm with `--yes`. Stock Pi also needs a trusted, absolute `OPPI_SHELL_BIN` for these operations.

`/memory model` previews a separate model connection for Hindsight. Review `/memory extraction facts` before enabling provider processing for this project. New installations retain chunks locally by default. Completed turns show available token counts and labeled costs.

`/independent @plan.md` starts a reusable plan-runner workflow: it loads the `independent` skill, reads the referenced plan document, maintains todos, asks only blocking clarification questions, and continues through implementation plus validation instead of stopping at a proposal.

`shell_exec` gives the model a bounded Bash/PowerShell execution tool with cwd tracking, timeouts, output logs under `output/shelltool`, and optional background execution. Use `shell_task` to list, read, or kill background shell tasks.
