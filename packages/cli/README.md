# @oppiai/cli

The `oppi` command starts Pi with the OPPi extensions, settings and plugins. Use Node.js 22.19 or later. Install it with `npm install --global @oppiai/cli` and run `oppi`.

For Pi RPC on Windows, update to the latest 24.x or 26.x release. [Node.js 24.20](https://nodejs.org/en/blog/release/v24.20.0) and [26.7](https://nodejs.org/en/blog/release/v26.7.0) include a fix for a crash when the client disconnects after streaming.

Use Pi’s `/login` and `/model` for its built-in providers. `/login anthropic` shows the installed Pi runtime’s account and API-key options. OpenCode uses separate `opencode` (Zen) and `opencode-go` (Go plan) provider IDs. See the [Pi and Rust provider table](https://github.com/RemindZ/oppi/blob/main/docs/provider-parity.md).

With a matching Rust server, `oppi runtime-worker "Explain the tests" --provider openai --auth account:work` uses the named profile from the Rust app. This sends a prompt. See [worker authentication](https://github.com/RemindZ/oppi/blob/main/docs/providers.md#workers).

## Rust terminal on Windows x64

With x64 Node.js 20.6 or newer, install [@oppiai/native](https://www.npmjs.com/package/@oppiai/native) separately. It includes the Rust terminal and local server.

```powershell
npm install --global @oppiai/native
oppi-native --mock "hello"
oppi-native
```

`oppi-rs` is an alias for `oppi-native`. Both clients can stay installed.

[Download the Windows x64 ZIP](https://github.com/RemindZ/oppi/releases/download/v1.2.0/OPPi-1.2.0-win32-x64.zip) for the native interface. The [CLI reference](https://github.com/RemindZ/oppi/blob/v1.2.0/docs/cli-reference.md) explains how to try the matching npm archives in a separate directory.

## Run locally

For this source build, use Node.js 22.19 or later and pnpm.

```bash
git clone https://github.com/RemindZ/oppi.git
cd oppi
pnpm install --frozen-lockfile
pnpm --filter @oppiai/cli build
node packages/cli/dist/main.js doctor
```

## Development

```bash
pnpm --filter @oppiai/cli check
pnpm --filter @oppiai/cli build
pnpm --filter @oppiai/cli test
```

After build:

```bash
node packages/cli/dist/main.js --version
node packages/cli/dist/main.js --help
node packages/cli/dist/main.js doctor
node packages/cli/dist/main.js -p "Reply ok"
pnpm --filter @oppiai/cli start doctor
```

## Behavior

- resolves the Pi CLI from `@earendil-works/pi-coding-agent` or `OPPI_PI_CLI`
- resolves the OPPi Pi package from `@oppiai/pi-package`, the monorepo layout, or `OPPI_PI_PACKAGE`
- launches Pi as `pi --no-extensions -e <oppi-pi-package> ...` by default
- uses `~/.oppi/agent` for Pi/OPPi settings and sessions by default
- honors `OPPI_AGENT_DIR` and `--agent-dir <dir>`
- runs `oppi doctor` probes against `OPPI_AGENT_DIR` or the current repo's `.oppi/agent` by default, so sandboxed repo sessions do not fail on a read-only user-profile agent dir
- checks npm at most daily before interactive launches and shows a Pi-style OPPi update banner with `oppi update` and the changelog link when a newer `@oppiai/cli` is available (`OPPI_UPDATE_CHECK=0` disables it)
- passes ordinary Pi flags and messages through unchanged
- provides `oppi doctor [--json]`
- provides `oppi update [--check] [--json]`
- provides safe Hoppi bridge commands: `oppi mem status|install|setup|dashboard [--json]`
- installs optional Hoppi backend explicitly with `oppi mem install`; OPPi never installs `@oppiai/hoppi-memory` silently
- provides native-session resume helpers when the Rust shell is available: `oppi resume <thread-id>` resumes directly, while bare `oppi resume` lists project sessions
- manages plugins with `oppi plugin list|add|install|enable|disable|remove|materialize|doctor`
- manages marketplace catalogs with `oppi marketplace list|add|remove`
- loads enabled OPPi plugins as extra Pi package sources (`-e <source>`) after the built-in OPPi package

Use `--with-pi-extensions` to allow normal Pi extension discovery in addition to OPPi.

## Plugins

Plugins are disabled by default when added. Enabling a plugin requires explicit trust with `--yes` because Pi packages can execute extension code.

```bash
oppi plugin add ./my-pi-package --local
oppi plugin doctor my-pi-package
oppi plugin enable my-pi-package --yes
oppi plugin list
```

Global plugin state lives in `~/.oppi/plugin-lock.json` (or `OPPI_HOME/plugin-lock.json`). Project plugins use `.oppi/plugins.json` when `--local` is passed.

Marketplace catalogs are JSON files or URLs shaped like:

```json
{
  "name": "local-dev",
  "plugins": [
    { "name": "demo", "source": "./plugins/demo", "description": "Demo Pi package" }
  ]
}
```

```bash
oppi marketplace add ./catalog.json
oppi plugin add demo --enable --yes
```

Claude-store compatibility is intentionally conservative for now. If a catalog entry looks Claude-specific (for example MCP server config, hooks, agents, or slash commands) but does not expose a Pi/OPPi package source, `oppi plugin add <name>` fails with a compatibility report and a copy/paste `oppi "Port ..."` handoff prompt so the agent can adapt it into a local Pi-compatible plugin instead of loading it blindly.
