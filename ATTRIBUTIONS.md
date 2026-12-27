# Attributions

OPPi is built on and inspired by open-source agent projects and modern coding-agent workflows.

## Core upstreams and references

- [Pi](https://github.com/earendil-works/pi) supplies the runtime, SDK, extension model, TUI primitives and the model metadata used to generate the Rust catalog. The [MIT notice](crates/oppi-protocol/src/pi-providers.LICENSE) ships in the native third-party notices.
- [Pi Claude Code](https://github.com/earendil-works/pi-claude-code/tree/53f46bb5f05ac97c01f077b5bc7b6bb765ce415f) by Armin Ronacher supplies the Claude Code stream and tool inventory design adapted in Rust. Its [MIT notice](crates/oppi-core/src/core_parts/bridge/pi-claude-code.LICENSE) ships with the native binaries.
- [Oh My Pi](https://github.com/can1357/oh-my-pi) supplies additional provider metadata, authentication and wire protocol references. The [MIT notice](crates/oppi-protocol/src/omp-providers.LICENSE) ships in the native third-party notices.
- [OpenAI Codex CLI](https://github.com/openai/codex) — review flow, app-server concepts, permission UX inspiration, image-generation behavior, Rust architecture references, and Windows sandbox/WFP design references. License: Apache-2.0.
- [Caveman](https://github.com/juliusbrussee/caveman) by Julius Brussee — prompt-strategy reference for OPPi system prompt experiments and possible future prompt architecture. License: MIT.
- [Meridian](https://github.com/rynfar/meridian) provides an optional local Anthropic-compatible bridge under the MIT license.
- [Ratatui](https://github.com/ratatui/ratatui) — planned Rust-native TUI rendering/layout foundation for OPPi's standalone native UI direction. License: MIT.
- [beautiful-mermaid](https://www.npmjs.com/package/beautiful-mermaid) — Mermaid-to-ASCII rendering used by OPPi's `render_mermaid` tool. License: MIT.

## Behavioral inspiration

OPPi is also informed by user experience patterns from modern AI coding CLIs, including our favorite orange CLI tool. No source from non-open/proprietary leaks should be copied or inspected for implementation.
