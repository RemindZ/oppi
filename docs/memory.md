# Project memory in OPPi

**Hindsight** stores the notes and retrieves related information. **Hoppi** is OPPi’s read-only view of that bank. The terminal, the Pi extension and the Hoppi browser view use the same local OPPi server adapter. The browser never needs a Hindsight API key.

## Choose a service

You can skip memory entirely. Nothing installs at startup. Existing Hoppi and embedded stores stay in place. Connecting does not import their contents.

### Guided setup

In the terminal, open **Guided setup** from `/memory` or run `/memory setup`. On a fresh profile, the **Use Hindsight** choice in `/setup` takes you here after you save your other preferences.

1. Choose **Install or start locally** for Docker or **Use a running service** for the configured endpoint. For a remote server, set `OPPI_HINDSIGHT_URL` before launch.
2. Choose **Searchable text** for local embeddings on the default install. For structured facts, pick a [separate model](#choose-a-model-for-facts). With a running service, you can use the model configured there or leave processing unchanged.
3. Choose **Automatic** to save short excerpts of future tasks and final answers. This is preselected for a new connection. Choose **Manual** to save only on request. Existing connections keep their saving preference.
4. Review the destination, model and saving mode. Confirm to apply them. Esc goes back. Leaving the guide before confirmation makes no changes.

Saving and recall apply to this profile. Each project has a separate bank. The model for a managed Docker service is shared. Check the [data that leaves your machine](#decide-what-is-sent) before enabling a hosted service or model.

### Other commands

| I want to… | In the native terminal |
| --- | --- |
| Check reachability and the reported API version | `/memory check` |
| Preview a local update | `/memory update` |
| Preview a return to the saved database | `/memory rollback` |
| Start one on this computer | Review `/memory start`, then use `/memory start --yes` |
| Connect directly with manual saving on a new profile | `/memory connect` |
| Pause automatic memory use | `/memory off` |
| Resume the saved connection | `/memory on` |
| Unlink the service and turn off capture | `/memory disconnect` |

The default is `http://127.0.0.1:8888`. The **Start locally** option needs Docker running with Linux containers. In a native session, finish planning and leave read-only mode before requesting installation. You can also review the setup from PowerShell with `.\oppi.exe --start-hindsight`.

It can download several GB. A new OPPi-managed installation uses the official [Hindsight 1.3.2](https://hindsight.ai/oss/blog/2026/12/10/version-1-3-2) image pinned by digest, a loopback-only port, local embeddings and a named volume. The searchable text option uses chunk retention with automatic observations disabled and needs no model credentials. Your project directory is never mounted. See [Hindsight installation](https://hindsight.ai/oss/developer/installation) and [retention modes](https://hindsight.ai/oss/developer/retain).

| Resource | Name |
| --- | --- |
| Container | `oppi-hindsight` |
| Initial Docker volume | `oppi-hindsight-data` |
| Host address | `127.0.0.1:8888` |

The container stays up when OPPi closes. Use `docker stop oppi-hindsight` to stop it. Repeat the start command to reuse it. OPPi refuses remote Docker contexts or conflicting resources it cannot verify. Keep the volume private and back it up before changing your Docker installation. Programs running locally can access an unauthenticated local service.

### Choose a model for facts

A new managed installation saves chunks with local embeddings. This works without an LLM. If you want Hindsight to extract short facts from new and edited notes, give it its own [provider connection](https://hindsight.ai/oss/1.3/developer/models). OPPi keeps your coding login separate.

1. Open `/memory model`. The guide marks a choice for the active provider. Review the matching command below. You can append an exact model ID allowed on your account.
2. Follow the preview to set up the separate login or key. Set environment variables privately before launching OPPi. Keep secrets out of commands, screenshots and project files.
3. Add `--yes` to apply the model. For example, `/memory model chatgpt gpt-6-luna --yes`. This installs or switches the **shared** local service. Pause other sessions. Existing projects using facts will use the new model. OPPi checks the container and data without sending a test prompt, so the first save can still reveal an account or model error.
4. Use `/memory connect`, then `/memory extraction` to check this project. Preview `/memory extraction facts` and apply with `/memory extraction facts --yes`. Future saves, edits and any enabled turn capture can send text to this provider and use allowance or incur charges. Automatic observations stay off. Earlier notes are left alone.

| Preview | Starting model | Hindsight connection |
| --- | --- | --- |
| `/memory model chatgpt` | `gpt-6-luna` | Run `uvx --from hindsight-api-slim==1.3.2 hindsight-admin chatgpt login` separately. Docker needs write access to `~/.hindsight/chatgpt` for refresh. |
| `/memory model openai` | `gpt-6-luna` | `OPPI_HINDSIGHT_OPENAI_KEY` |
| `/memory model anthropic` | `claude-haiku-5-5` | `OPPI_HINDSIGHT_ANTHROPIC_KEY` |
| `/memory model gemini` | `gemini-3.1-flash-lite` | `OPPI_HINDSIGHT_GEMINI_KEY` |
| `/memory model copilot` | Luna or an available small model in the native Copilot catalog | `OPPI_HINDSIGHT_COPILOT_TOKEN` for Hindsight’s GitHub Copilot connection |
| `/memory model ollama` | `gemma3:12b` | Make the model available to the container at `host.docker.internal:11434`. Verify that the selected model runs locally if you require offline processing. |

To stop fact extraction, run `/memory extraction chunks --yes` **in each affected project**. You can then remove the shared service model with `/memory model off --yes`. A bank with a named Hindsight strategy must be changed on that service.

**Credential lifetime.** Docker administrators can inspect credentials in active and saved containers. Keep the chosen environment variable available for upgrades. A rollback restores the earlier database and model together. Revoke any key you no longer want a saved container to use. The provider login belongs to Hindsight and stays separate from `OPPI_HINDSIGHT_API_KEY`, which protects the connection to Hindsight itself.

For a service you manage elsewhere, configure its provider on that host. The per-project extraction commands work against a connected bank with permission to change its settings.

### Update a local installation

**Starting OPPi never updates your database.** `/memory start --yes` reuses a managed installation, including an older one. To update it, open **Memory → Hindsight setup → Update Hindsight** or use these steps.

1. Run `/memory check`. A compatible service reports its API version. If the server omits version information, the rest of the check still works.
2. Run `/memory update` to check Docker, the installed release and the target. An update applies to **all projects** in the local service. A hosted or independently managed service must be updated at its host.
3. Allow space for the new image and another copy of the database. Back up important data separately. Start the existing service and pause writes in other sessions. Run `/memory update --yes`.
4. OPPi verifies the image, records bank and fact counts, stops the service and copies the data to a new Docker volume. It checks the new service and compares the counts before completing the switch. Check `/memory setup` again and try a familiar `/memory recall` query.

The default target is 1.3.2. To select a later published patch in the same 1.3 series, append the exact three-part version to `/memory update`, review the preview and repeat with `--yes`. An explicit later patch has not been tested with this build. OPPi checks the version on the official image and pins the resolved digest. Floating tags and downgrades are rejected.

**Restore** with **Service & updates → Restore previous** or review `/memory rollback` and confirm with `/memory rollback --yes`. This switches back to the saved version **and its database at update time**. Notes saved since then remain on a separate volume. They are not merged. Saved containers and volumes take disk space and are kept for recovery. After a successful update the active data volume has a unique `oppi-hindsight-data-` suffix. Check the active container's mount before backing it up.

If a switch fails, OPPi tries to restore the earlier service. After an interruption check `/memory rollback` for a pending switch and confirm recovery if offered. If the original container was only stopped, use `/memory start --yes`. Keep the saved containers and volumes intact if Docker reports a conflict.

From the Windows folder, use `.\oppi.exe mem install`, `.\oppi.exe mem update` or `.\oppi.exe mem rollback`. The equivalent native flags are `--start-hindsight`, `--update-hindsight` and `--rollback-hindsight`. Add `--yes` to confirm. Administrative commands run locally. They never go to the model.

### Existing or hosted service

Set environment variables in the terminal that launches OPPi. Point the URL at the API base, without a bank ID. HTTP is accepted only on loopback. Redirects and credentials in URLs are rejected.

| Variable | Purpose |
| --- | --- |
| `OPPI_HINDSIGHT_URL` | API base such as `https://memory.example.org`. Changing the endpoint requires a new connection through `/memory setup` or `/memory connect`. |
| `OPPI_HINDSIGHT_API_KEY` | Optional bearer credential for the service. Supply it through the environment and keep it out of commands, prompts and shared settings. |
| `OPPI_HINDSIGHT_MODE` | `chunks` by default for new banks. Set `server` to use the service defaults. Existing banks keep their configuration. A service can use external models and incur costs. Check its [configuration](https://hindsight.ai/oss/developer/configuration). |
| `OPPI_MEMORY_BACKEND` | Unset, `auto` and `hindsight` select Hindsight. Explicit `embedded` selects the legacy local Rust store in native OPPi. Explicit `node` selects the legacy Node adapter if installed. |

The saved connection is a fingerprint of the endpoint. It applies to this OPPi profile across projects. Each canonical project folder gets its own bank, created on the first write. Moving a project or using a different worktree can select a different bank. The bank name is derived from the path. Separate names alone do not control access on a shared server.

## Decide what is sent

In `/memory` open **Recall & saving**. Select a row with ↑ or ↓ and change it with Enter or Space. Esc goes back.

- **Pinned notes** brings up to four pinned items into context.
- **Related notes** lets OPPi query the configured service with the current request. Matching notes can reach your model. Turn it off to use pinned context alone.
- **Save turn notes** follows your choice in guided setup. `/memory capture on` saves excerpts of future completed tasks and answers. It skips past sessions and tool logs. `/memory capture off` returns to manual saving. Direct `/memory connect` keeps manual saving on a new profile.

OPPi treats recalled notes as background information. The service and the model are separate destinations. Keep private details out of shared services. OPPi skips some obvious credentials, but a text filter cannot identify every secret. Turning off memory does not remove previously recalled content from existing chats, logs or exports. Start a new session when you need a fresh context.

## Save and inspect a note

```text
/memory remember #checkout #receipt Use two decimals for receipt totals.
/memory remember #receipt A receipt follows the order language.
/memory recall How should I format the receipt?
/memory list
/memory map
/memory dashboard
```

Start tags with `#` before the note. Repeating identical content reuses the saved document. In a list or terminal map, type to filter. Enter opens a note. P pins or unpins, E edits, Delete asks before forgetting and B opens the browser. Confirm each operation on the intended note. F5 reloads a list.

### Explore Hoppi in 3D

| Action | Native `/memory map` | Browser `/memory dashboard` |
| --- | --- | --- |
| Browse notes | ↑ and ↓ | ↑ and ↓, click a dot or tap a note |
| Rotate and tilt | ← and →, PgUp and PgDn | Drag, or use ← and →, then Shift with ↑ or ↓ |
| Reset the view | Home | 0 or the compass |
| Change view | Tab switches to the list | Choose **2D** or **3D**. Press M to expand and Esc to return. |
| Filter | Type, then Esc to clear | Press / to find text or an exact `#tag` |
| Show time links | Shift+Tab | Select **Temporal** in the legend |
| Reload | F5 | R |

Narrow and plain terminals use the list. In the browser, scroll or pinch to zoom, hold Shift while dragging to pan, or use the play button to rotate hands-free. **Focus** isolates the selected note and up to nine neighbors. In the expanded view select the passage at the bottom to read the full note.

**Pinned** shows saved priorities. **Last recall** shows items used by the most recent lookup in this OPPi server session. Numbers indicate recall order. A long note can have several dots, one for each passage. **Full note** opens the saved original and highlights the selected passage when the text still matches. Esc closes the reader and keeps your filters. Retrieval scores rank results. They have no percentage interpretation. Toggle connection types in the legend, then select a connected note to inspect it. The view shows up to 180 facts. The map can change as Hindsight indexes new information.

Hoppi runs on a temporary loopback address. Keep the link private. The page uses a short-lived access token and has no write route. The session ends when the serving process stops or the link expires after 45 minutes of inactivity. Close the page on shared screens. Opening `/memory dashboard` again obtains a usable link.

## Line mode and Pi

- In native `--line` mode use `/memory list pinned` or `/memory list` to find IDs. Examples include `/memory pin <id> --yes`, `/memory edit <id> content <revised text> --yes`, `/memory supersede <old-id> <new-id> --yes` and `/memory forget <id> --yes`. Supply real IDs and review the target first.
- The Pi-based `oppi` launcher needs an accompanying compatible `@oppiai/native` package or a trusted absolute `OPPI_SERVER_BIN` path. Use `oppi mem setup` to check access, `oppi mem install` to review local setup and `oppi mem dashboard` to keep a browser map open. In an interactive Pi session use `/memory setup` for the guide. In native line mode, `/memory setup` and `/memory check` only check the service. Pi and native conversation histories stay separate. Use `oppi mem update` or `oppi mem rollback` to preview maintenance. For local Docker controls in stock Pi, also set `OPPI_SHELL_BIN` to the absolute path of a trusted OPPi shell.
- A slow lookup is optional. Automatic use backs off after a service failure. Run `/memory check` and retry explicitly. There is no automatic switch to another store.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Memory shows Setup | Open **Guided setup**, review the endpoint and confirm your preferences. The project-memory switch alone grants no connection. |
| No matching notes | Check `/pwd`, `/memory status` and `/memory list`. The bank is specific to the folder. Save one short note and try a related phrase. |
| Browser is disconnected | Leave OPPi open and use `/memory dashboard` again. Verify the service is still running. |
| Missing original data | Check the original backend and project path. Old stores remain separate. Use the explicit legacy backend if needed. You can copy individual notes you want to keep after reviewing them. |
| Authentication failed | Check the service host, key and access to the project bank. Never paste the credential in chat or a bug report. |
