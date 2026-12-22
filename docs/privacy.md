# Privacy policy

OPPi is a terminal application that runs on your computer. You choose the model provider and the projects it can work in.

## Local data

- OPPi normally stores settings and provider credentials in `~/.oppi/agent`. Treat `auth.json` as a secret. It can contain readable API keys and refresh tokens. Keep the profile in a directory accessible only to your account, outside shared or synced folders.
- Native sessions, tool activity and recovery data can be stored in a project’s `.oppi` directory. Pi sessions, optional extensions and plugins can also store data under your agent profile. Session records and exports may include source code or sensitive command output.
- Local Hindsight uses a Docker data volume. A custom Hindsight service stores notes wherever its operator configured storage. Disconnecting or disabling capture leaves saved notes in place.
- Optional model setup for managed Hindsight can place provider credentials in active and saved Docker containers. Docker administrators can read them. ChatGPT uses a separate login folder mounted for refresh. Review [provider setup and rollback](memory.md#choose-a-model-for-facts) before enabling facts.

## Network access

- Signing in, listing available models and checking allowance can contact the provider you select. Requests to your model can include your prompt, project instructions, selected files, tool results and previous messages. Auto-review can authorize tools and send relevant context to a reviewer model without another prompt. Use `/permissions read-only` to limit actions while inspecting an unfamiliar project. Read access can still expose content to your provider.
- Optional memory can send queries and notes to your configured Hindsight endpoint. Recalled notes can go to your coding model. Hindsight can use its own provider for extraction. Keep turn capture off for manual saves only. Use `/memory disconnect` to stop automatic use. See [memory controls](memory.md).
- Package downloads, updates and optional Docker setup contact the relevant registries. The Pi launcher can check npm for updates daily. Set `OPPI_UPDATE_CHECK=0` to disable its automatic check. Set `PI_OFFLINE=1` to suppress Pi startup version and model catalog checks. This does not block explicit network requests or constrain shell commands.
- Plugins, MCP servers, tools and commands can access files and the network under their own permissions. Only enable software you trust. Feedback submitted via configured reporting tools may be forwarded to a public GitHub issue. Remove sensitive data before submitting.
- With file-based MCP trust, the selected stdio command can read user files and explicitly referenced variables. An HTTP server receives the referenced bearer token. MCP request metadata can include the client version, tool or prompt names, resource URIs and selected tool arguments in HTTP headers. Review the endpoint and its logging policy before connecting.

Each operator controls retention on its systems. Review the policies of services you use, including [GitHub and Copilot](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement), [OpenAI](https://openai.com/policies/privacy-policy/), [npm](https://docs.npmjs.com/policies/privacy), [Docker](https://www.docker.com/legal/privacy/), [Anthropic](https://www.anthropic.com/legal/privacy) and [Google](https://policies.google.com/privacy). Signing occurs during release preparation. OPPi does not send your prompts to SignPath for signing.

## Uninstall and remove data

Quit OPPi. Delete the extracted portable folder, or run `npm uninstall --global @oppiai/native` for the global Rust launcher. Remove a separately installed Pi launcher with `npm uninstall --global @oppiai/cli`. For an npm installation made with `--prefix`, use the same prefix when uninstalling.

Removing the app leaves profile data, sessions, exports and Hindsight volumes in place. Back up anything you need first. Review each location before removing it, especially if other clients share your profile. Revoke credentials through the provider if you no longer want access. Delete remote memory using the controls on that service. Deleting a local copy cannot erase data already sent elsewhere.
