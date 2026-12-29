# Connect a model in Rust OPPi

This guide covers OPPi 1.3.0. Open `providers.html` in the Windows ZIP to search the catalog offline. The portable app needs only `oppi.exe` and `oppi-server.exe` together. The npm package installs `oppi`, `oppi-rs` and `oppi-native` for the same Rust client.

[Compare Pi, Oh My Pi and Rust OPPi](provider-parity.md) · [Subscription clients](#subscription-clients) · [Claude](#claude) · [Account requirements](#account-requirements) · [Workers](#workers) · [Privacy](privacy.md)

## Choose a connection

1. Open `/login` or **Accounts & keys** in `/setup`. Type to filter. Pick a browser account, a developer profile, a cloud identity, a private key, an existing environment variable or a loopback server.
2. Check the billing method before connecting. For **Save an API key**, press Enter for private entry or → to open the listed provider page when available. Paste only into the private field. Esc cancels. Avoid putting a secret in chat, arguments, project files or screenshots.
3. Pick a model with `/model`. Check the status bar and `/usage` before your first message. Use **Save and finish** in `/setup` to remember the connection. A missing or expired selection needs attention before OPPi can send a prompt with it.
4. Use `/provider validate` for a configuration check. Sign-in, discovery, model lists and allowance checks can contact the provider. A configured value or a model listing does not establish entitlement. **Sending a prompt or using `/provider smoke` can cost money.**

| What you have | First command | Who charges for requests |
| --- | --- | --- |
| ChatGPT plan | `/login account openai` | ChatGPT under the permissions you grant |
| Existing Codex login | `/login subscription codex` | The selected ChatGPT account |
| Claude.ai plan | `/login subscription claude` | Claude Code under your own login |
| Google AI plan | `/login subscription google` | Antigravity plan limits |
| Muse Code | `/login subscription meta` | Muse Code allowance |
| Kimi Code account | `/login subscription kimi` or `/login subscription kimi-cn` | Global or mainland China membership |
| Grok account | `/login subscription grok` | Grok Build under your login |
| Copilot CLI | `/login subscription copilot-cli` | GitHub Copilot plan and AI credits |
| Mistral Vibe | `/login subscription vibe` | Mistral account with Vibe allowance |
| Kiro | `/login subscription kiro` | Kiro account credits through Kiro CLI |
| GitLab Duo | `/login subscription gitlab` | GitLab.com account and Duo credits through `glab` |
| Anthropic developer account | `/login claude` | Claude Console workspace |
| Organization-scoped Claude API key | `/login key anthropic workspace` | Workspace ID you enter |
| Claude workspace on AWS | `/login cloud anthropic-aws` | Selected AWS Marketplace workspace |
| Claude workspace on Google Cloud | `/login cloud anthropic-google` | Selected Google Cloud project |
| [GitHub Copilot](#github-copilot) | `/login copilot` for the CLI, device sign-in or a token | GitHub according to the token and plan |
| Gemini API | `/login key google browser` | Google API project |
| Kimi Code membership | `/login key kimi-coding` or `/login key kimi-code-global` | Selected regional plan |
| Meta Model API | `/login key meta browser` | Meta Model API |
| xAI API | `/login key xai browser` | xAI API team |
| OpenRouter | `/login account openrouter` | OpenRouter credits |
| OpenCode Zen or Go | `/login key opencode` or `/login key opencode-go` | Zen balance or Go plan |
| Running local model | `/login local ollama` | Your server and any upstream it uses |

## Sign in from another machine

For browser accounts, open **/login → Add another profile** and select the provider’s **manual** row. You can also run `/login account openai work --no-browser`. Add `--force` when you want fresh consent for a saved profile.

1. In the interactive terminal, press **Ctrl+Y** to copy the sign-in link or **Tab** to show it. Open it in your own trusted browser. Keep both the link and the response private.
2. Check the account, workspace and billing choice. If the browser can reach OPPi, the sign-in finishes automatically. Otherwise, copy the **entire** final `http://127.0.0.1:…` address, even if the browser reports a connection error.
3. Paste it into OPPi’s masked **Full redirect URL** field within five minutes and press **Enter**. Esc cancels. OPPi checks the address and sign-in state. Never paste the response into chat.

OpenRouter and Claude Console return a **code** instead. Use `--device` separately for providers that offer device authorization. Sign in interactively once, then use `--auth account:work` in a worker. For a Claude.ai plan use `/login subscription claude` in the official client.

## Model lists

Open `/model` to search. Press **Shift+Tab** there or run `/model refresh` to ask the active provider for its current list. Look for **↻** in the [comparison](provider-parity.md). Refresh keeps the selected model, reasoning effort and billing method. If the provider removed your model, the picker offers the remaining choices and OPPi tells you. A failed refresh keeps your last list.

Set `PI_OFFLINE=1` to skip automatic model discovery and account usage checks in the Rust shell. OPPi uses bundled models and keeps a valid saved model for this connection, including a model discovered on a local server. Explicit commands such as `/model refresh`, `/usage`, sign-in and sending prompts can still contact providers. Memory and shell tools use their own network settings.

Some providers such as [OpenRouter](https://openrouter.ai/docs/api_reference/models) and [OpenCode](https://opencode.ai/docs/console/api/models) filter by account. Others publish a shared list. OPPi follows [Claude](https://platform.claude.com/docs/en/api/models/list), [Gemini](https://ai.google.dev/api/models) and [Fireworks](https://docs.fireworks.ai/api-reference/list-models) cursors on the original endpoint. Other providers use the first page. Refresh stops at 32 pages, 4 MiB or 4,096 entries and preserves the previous list on error. Fixed catalogs show compatible models from the bundled routes. Discovery connections can add IDs on their existing endpoint. The server cannot replace the endpoint or set local prices through the list.

## Subscription clients

Open `/login` and choose a subscription, or use one of the commands below. Install the official client separately and keep its executable on PATH outside your project. OPPi does not install a client or import its tokens. The Windows app uses the client executable directly. Neither OPPi program needs Node.js.

| Plan | Connect | Worker selector | What to expect |
| --- | --- | --- | --- |
| [Claude.ai](https://code.claude.com/docs/en/setup) | `/login subscription claude` | `claude-subscription` | Uses your existing Claude Code account. Try `/model sonnet`. [How the bridge works](#claude) |
| [Google AI via Antigravity](https://antigravity.google/docs/install/?tab=cli) | `/login subscription google` | `gemini-subscription` | Choose your personal Google plan in `agy`. The client runs the task and requests OPPi tools over MCP. |
| [Muse Code](https://dev.meta.ai/docs/muse-code/subscriptions) | `/login subscription meta` | `muse-code` | Device login in `muse`. Contributor mode stays off for OPPi requests, which can lower the allowance. |
| [Kimi Code](https://www.kimi.com/code/docs/en/kimi-code-cli/) | `/login subscription kimi` or `/login subscription kimi-cn` | `kimi-subscription` or `kimi-cn-subscription` | Separate global and mainland China profiles in `kimi`. Use a personal interactive session. [Usage guidelines](https://www.kimi.com/code/docs/en/kimi-code/community-guidelines.html) exclude unattended batch work. |
| [Grok Build](https://docs.grok.com/build/overview) | `/login subscription grok` | `grok-subscription` | `grok` uses its own account login. Check [on-demand usage](https://grok.com/help/account-and-billing/overages) before sending a task. |
| [Copilot CLI](https://github.com/github/copilot-cli/releases) | `/login subscription copilot-cli` | `copilot-cli` | Install the standalone executable, version 1.0.115 or newer. Complete the [device sign-in](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/authenticate-copilot-cli) for this profile. `/login subscription copilot` keeps using OPPi’s direct connection. |
| [Mistral Vibe](https://docs.mistral.ai/vibe/code/cli/api-keys-profiles) | `/login subscription vibe` | `mistral-vibe` | Install both `vibe` and `vibe-acp`. In setup, choose the browser sign-in and your workspace. Check your [Vibe allowance and pay-as-you-go settings](https://docs.mistral.ai/admin/billing-usage). |
| [Kiro CLI](https://kiro.dev/docs/getting-started/installation/) | `/login subscription kiro` | `kiro-cli` | Use Kiro CLI 3.14 or newer. Sign in through the client. Check [credits and overages](https://kiro.dev/pricing/) before sending. |
| [GitLab CLI](https://gitlab.com/gitlab-org/cli/-/releases) | `/login subscription gitlab` | `glab` | Connect your GitLab.com account with OS keyring storage. Check your namespace's Duo credits. |

1. Append `status` to check a connection without sending a model prompt. Append `login` to open the official client's sign-in explicitly. For example, `/login subscription claude login` starts Claude Code's own login. Complete it there. OPPi resumes when the client exits.
2. Select a model with `/model`. Use `/model refresh` for current choices, `/usage` for billing and `/setup` to remember the connection. OPPi can remember a different model for an API key on the same provider.
3. Use `/logout subscription claude` or the matching plan name to disconnect for this session. This leaves the client's login and any saved startup choice intact. To revoke access, use the provider's account settings. To change the startup choice, use `/setup`.

**Tool ownership.** The status bar and transcript stay in OPPi. The official client works in a temporary directory, with no inherited model keys or endpoint overrides. Start OPPi in a project folder separate from your home, client installation, profiles and temporary directory. OPPi rejects client executables inside your project. OPPi applies the same project tool policy as on a direct connection. `auto-review` may approve actions. Use `/permissions read-only` for inspection. This controls OPPi actions and does not sandbox the installed client.

- **Google** runs one [custom Antigravity agent](https://antigravity.google/docs/subagents/?tab=cli) per task. The [supported headless interface](https://antigravity.google/docs/faq/) drives the conversation. Project operations use a private, per-task OPPi MCP connection. A tool request waits for the OPPi decision. Long approval pauses or closing the app can end that client task. Check the project and transcript before retrying. This route uses [Antigravity allowances](https://antigravity.google/docs/plans/) and sets `useG1Credits` to false for this session. [Google’s direct Ultra pilot](https://aistudio.google.com/docs/google-ai-plan-in-other-apps) lists Pi and Oh My Pi as eligible apps. Rust OPPi is outside that list. Sign in through Antigravity for this connection.
- **Kiro** runs the [native Kiro agent](https://kiro.dev/docs/acp/) over ACP. OPPi selects a [custom agent](https://kiro.dev/docs/custom-agents/configuration-reference/) with Kiro’s built-in tools disabled. The client must confirm the selected model, supervised mode, content sharing off and the exact OPPi tool list before receiving the prompt. OPPi handles each project request over MCP. Use `/model auto` or choose a model from `/model refresh`. The receipt shows tokens only when the client reports them.
  For non-interactive jobs, supply `KIRO_API_KEY` in the environment and run `oppi-rs --provider kiro --auth token "Check the tests"`. A [stored login normally takes priority](https://kiro.dev/docs/cli/headless/) over a key. This command uses a new private Kiro profile for the job. OPPi stops unless the client confirms API key mode. Interactive sessions use the browser connection.
- **Muse, Kimi and Grok** use a client with its own tools disabled. The client can return a structured request for OPPi tools. OPPi checks the full reply, validates names and arguments, applies permissions and supplies real results on the next step. Kimi uses [ACP](https://www.kimi.com/code/docs/en/kimi-code-cli/reference/kimi-acp.html). Muse and Grok use their clients' headless modes.
- **[Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) and Vibe** also use ACP. OPPi disables client tools and stops on a client permission request or tool event. Vibe can still display built-in tool names to the model. OPPi checks for an API key in Vibe’s keyring before a subscription turn and stops if it cannot exclude key billing. This check can block an account with both credentials. Leave existing keys in place and use `/login key mistral` only if you intend to use the API. Copilot turn receipts include AI credits when its local session record supplies them.
- **GitLab Duo** uses the GitLab CLI for [browser sign-in](https://docs.gitlab.com/cli/auth/login/) and a short-lived gateway grant. OPPi sends the model request directly to GitLab's AI Gateway. `/model` lists bundled Duo models. The account and namespace determine actual access. `glab` receives no conversation text or tool results. The CLI's GitLab.com login is shared. Use `/login account gitlab-duo` for the separate registered browser flow. Switching it can change which account other `glab` commands use. OPPi requires `use_keyring` to be true and will stop if it cannot verify that setting. Verify the OS keyring works before signing in. GitLab CLI may fall back to a plain text config file if the keyring is unavailable. Check `glab auth status --hostname gitlab.com` if a request fails. The separate [Duo agent](https://docs.gitlab.com/user/gitlab_duo_cli/use/) is not started.

**Billing and privacy.** The selected client owns renewal. An expired login, missing client or rejected billing source stops the request. OPPi never retries against an API key. Check your plan's paid overage settings. A client can report a charge after it happens. Receipts show the usage the client reports, which can omit background activity such as Grok and Vibe session titles. Replaying a conversation, reviewing tools and sending follow-ups can use more allowance. [What the clients store](privacy.md) depends on the client and your account settings.

For **Google** sign-in from another device, use `/login subscription google login --no-browser`. Open the URL from [Antigravity CLI](https://antigravity.google/docs/install/?tab=cli) and return the code only to that client. Choose your personal Google plan. Antigravity can share its active login across apps through the OS keyring. OPPi checks [plan quota](https://antigravity.google/docs/cli/commands/usage/) at sign-in and before sending. If the client reports an API key, cloud billing or no usable quota details, the request stops. Quota data alone does not establish who pays. Confirm the selected account in Antigravity.

## Claude

For a **Claude.ai plan**, choose `/login subscription claude`. OPPi checks `claude auth status` for a Claude.ai login. Select **Sign in or switch** if necessary. After sign-in, choose a model with `/model`. No `ant` installation or Anthropic API key is needed for this route.

**Check the Claude file on Windows.** Open **/login claude → Check Claude file** or run `/login claude check`. This local check does not run Claude or sign you in. OPPi checks the file again before each launch, including workers and explicit handoff. To leave your normal shell command unchanged, set `OPPI_CLAUDE_CODE_CLI` to the absolute path of a verified `claude.exe` outside your project.

- **[Any Buddy](https://github.com/cpaczek/any-buddy/blob/main/HOW_IT_WORKS.md)** can change the pet setting inside Claude Code. When OPPi can verify that the saved pet setting is the only change from a signed Anthropic backup or cached release, it accepts that file automatically. Windows still reports `HashMismatch`. If the matching original or pet settings are missing, review the file manually.
- **Other signature mismatches** open a warning with the file path and SHA-256. Cancel is selected first. A modified client can access your account and project. Choose **Trust this Claude file** only if you know what changed. If unsure, cancel and [check the official release](https://code.claude.com/docs/en/setup#binary-integrity-and-code-signing).
- **Approval** covers one path and digest in your private OPPi account store, across Claude profiles. Replacing or moving the file requires a new check. Use `/login claude forget` to remove the approval without signing out. Headless workers can use an existing approval and cannot grant one. An unexpected publisher or a failed explicit pin stops the connection.

On any platform, set `OPPI_CLAUDE_CODE_SHA256` only if you want to pin an exact release. Use the SHA-256 from the independently verified manifest. The pin must match after every upgrade. Windows accepts unsigned clients only with an exact pin.

**Keep work and personal plans separate.** In `/login claude`, choose **Add Claude.ai profile** and enter a public name like `work`. You can also use `/login subscription claude --name work`. Complete the first sign-in with Claude Code, then pick the profile in `/login` whenever you need it. Check `@work` in the status bar or `/usage`. Use `/setup` to save a startup choice. The default login stays separate.

In this local example, `@work` is active. OPPi approves the file read under the read-only policy and counts both requests in one Claude.ai plan receipt. The account, file and model response are simulated.

![Claude.ai profile in OPPi with an approved file read, token receipt and active profile in the status bar](images/oppi-claude-plan.png)

| Action | Command |
| --- | --- |
| Check the work profile without a model prompt | `/login subscription claude status --name work` |
| Sign in again or change the Claude.ai account in that profile | `/login subscription claude login --name work` |
| Use [organization SSO](https://code.claude.com/docs/en/cli-reference) with a separate work profile | `/login subscription claude login --sso --name work` |
| Disconnect the active work profile for this session | `/logout subscription claude --name work` |
| Review signing the active work profile out of Claude Code | `/logout subscription claude --name work --sign-out` |

Use `/model refresh` to read the installed client’s current models and [reasoning levels](https://code.claude.com/docs/en/model-config#adjust-effort-level). Pick a model, then open `/effort`. For example, on supported models, `/effort xhigh` requests a level below `max`. A saved model name or effort does not guarantee plan access.

OPPi uses [Claude Code's separate configuration directories](https://code.claude.com/docs/en/authentication#log-in-with-multiple-accounts). For `work` it sets `CLAUDE_CONFIG_DIR` to `~/.oppi/claude-plan-work` only for that client process. Claude Code stores and renews its own login. The picker lists directories, including any unfinished sign-ins. OPPi checks the selected login before use. Labels allow 1–24 lowercase ASCII letters, digits, hyphens or underscores. Avoid a leading hyphen and the reserved name `default`. Other subscription clients use their own account selectors.

**Disconnect or sign out.** Ordinary `/logout` leaves the client signed in. Open `/login claude`, choose **Sign out @work** and review the effect. **Cancel** is selected first. Confirm only if other sessions that share this login should also sign out.

From the command line, add `--sign-out` to the Claude subscription logout command to review the selected profile. Omit `--name` only for the default login. Confirm by appending `--yes` to disconnect and ask [Claude Code to sign out](https://code.claude.com/docs/en/cli-reference). OPPi checks the result and leaves other profiles alone. If confirmation fails, check the same profile with `/login subscription claude status --name work` before connecting again.

The Rust bridge adapts [Pi Claude Code's tool inventory and replay design](https://github.com/earendil-works/pi-claude-code/blob/53f46bb5f05ac97c01f077b5bc7b6bb765ce415f/ARCHITECTURE.md). It starts an unmodified [Claude Code](https://code.claude.com/docs/en/headless) process per model step. Claude Code sees the tool descriptions through an MCP server that cannot execute calls. OPPi validates each complete request, applies permissions, executes approved tools and returns results through the CLI's message stream. Claude Code keeps its credentials. The bridge has no HTTP relay. If Claude Code reports extra usage, OPPi stops the turn. The provider may already have charged for that step.

Open `/usage` to ask the selected Claude Code profile for its [plan limits and usage credits](https://code.claude.com/docs/en/agent-sdk/typescript#sdkusagereport). This sends a control request without a model prompt. The footer shows separate five-hour and weekly balances when Claude Code reports them. The full view also shows reset times, model-specific limits and the usage-credit setting. USD credit amounts come from the provider. The session’s estimated API cost is never treated as a subscription charge. If the client returns no meters, check `/usage` in Claude Code.

For a **Claude API** account, open `/login claude` and choose a credential below. OPPi sends [Messages](https://platform.claude.com/docs/en/api/messages/create) directly. Both routes use OPPi's permission checks, project memory, tool results and usage receipts.

- **Key** · `/login key anthropic browser` opens [Claude Console](https://platform.claude.com/keys/api-keys). Use `/login api anthropic` instead if you already set `ANTHROPIC_API_KEY` in the launching environment.
- **[Organization-scoped key](https://platform.claude.com/docs/en/manage-claude/api-keys)** · Choose **Organization key** or run `/login key anthropic workspace`. Enter a `wrkspc_…` ID, then an organization-scoped developer key. The saved ID goes with that key for both model lists and messages. An environment key uses `ANTHROPIC_WORKSPACE_ID` instead. For a workspace-scoped key leave that variable unset. Check **Destination** in `/usage` before sending a prompt. [Admin API keys](https://platform.claude.com/docs/en/manage-claude/admin-api) are ineligible.
- **[Developer token](https://platform.claude.com/docs/en/manage-claude/authentication)** · `/login token anthropic` reads a short-lived Claude Console API access token from `ANTHROPIC_AUTH_TOKEN`. Renew it outside OPPi. The provider verifies its permissions. Do not supply Claude.ai or Claude Code credentials.
- **[Developer profile](https://platform.claude.com/docs/en/cli-sdks-libraries/cli/authentication)** · Choose a listed profile or use `/login account anthropic work`. OPPi reads the selected developer configuration and short-lived credential from the SDK directory (`%APPDATA%\Anthropic` on Windows, or `ANTHROPIC_CONFIG_DIR`). File-backed user OAuth and federated profiles are supported. OPPi checks the linked folder, organization, workspace, client and permissions again at renewal. After an intentional change, open `/login manage`, choose **Relink Claude**, and review the new billing target. The dialog defaults to Cancel. A changed SDK identity or workspace invalidates a pending approval. For noninteractive use, `/login account anthropic work --force` explicitly accepts the current SDK binding. OPPi does not import Claude Code credentials.
- **[Workload identity](https://platform.claude.com/docs/en/manage-claude/wif-reference)** · `/login cloud anthropic` uses `ANTHROPIC_ORGANIZATION_ID`, `ANTHROPIC_FEDERATION_RULE_ID` and exactly one of `ANTHROPIC_IDENTITY_TOKEN_FILE` or `ANTHROPIC_IDENTITY_TOKEN`. Prefer a rotating projected file and the least-privilege `workspace:inference` scope. The broader `workspace:developer` scope also works. Set the workspace or service account ID if required by the federation rule.

**New developer profile.** Download a trusted [Anthropic CLI](https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart) separately. On Windows, compare the SHA-256 of the archive with the [official release hashes](https://github.com/anthropics/anthropic-cli/releases/expanded_assets/v2.24.0) for that version. Set `OPPI_ANTHROPIC_CLI` to the absolute path of `ant.exe`. Run `/login account anthropic work --browser` with a fresh name. OPPi checks both the SDK and its own profiles before starting the helper. It refuses to overwrite an existing profile, including one you previously disconnected. The helper activates the new profile under `oppi` inside the SDK directory so your regular SDK default stays unchanged. To select an existing SDK profile, omit the flag.

**[Sign in by code](https://platform.claude.com/docs/en/cli-sdks-libraries/cli/authentication)** · If your browser runs on another device, choose **Sign in by code** in `/login claude` or run `/login account anthropic work --no-browser` with the same helper and an unused name. Press **Tab** to show or hide the link, or **Ctrl+Y** to copy it. Open the link yourself, approve the Console workspace and paste the returned code into OPPi’s masked field. Keep the link and code private. Esc cancels. This mode requires the interactive terminal.

Keep the helper available for renewal, or renew the profile with its owner. Only authentication commands go to the helper. OPPi serializes renewal across workers that share a profile. OPPi sends model requests directly. We tested the official Windows x64 CLI v2.24.0 with a simulated authorization code and refresh on loopback. OPPi rejected the test server address and read the CLI profile before and after renewal with only that address removed. A separate stand-in tested how OPPi launches the helper. No live Console account was used.

**Claude.ai limits.** [Anthropic's rules](https://code.claude.com/docs/en/legal-and-compliance) distinguish signing in to their unmodified client from a third-party app collecting or forwarding plan credentials. Each person must run their own client and sign in themselves. Provider eligibility, limits and commercial terms apply. OPPi has no direct Claude.ai OAuth registration and does not share, export or refresh its tokens. [Sign in with Claude](https://platform.claude.com/docs/en/manage-claude/oauth-apps/sign-in-with-claude-setup) alone does not grant model access. Eligible users can [claim API credits](https://support.claude.com/en/articles/17154008-monthly-api-credits-for-max-ultra-and-team-plans) for a separate Console workspace. To leave OPPi and run Claude Code with its own tools explicitly, use `/login subscription claude open`.

### Claude through a cloud provider

Choose **Cloud deployments** in `/login claude`, then select a deployment with `/model`. Cloud accounts bill the selected project, resource or region. OPPi does not forward a Claude Console or Claude.ai credential to a cloud provider.

- **[Microsoft Foundry](https://platform.claude.com/docs/en/build-with-claude/claude-in-microsoft-foundry)** · Use `/login key anthropic-foundry` to save a resource and key together. Environment and Entra options use `ANTHROPIC_FOUNDRY_RESOURCE` or `ANTHROPIC_FOUNDRY_BASE_URL` such as `https://my-resource.services.ai.azure.com/anthropic/`. To use an Entra app choose `/login cloud anthropic-foundry` with the Azure credentials below. For custom deployment names set `ANTHROPIC_FOUNDRY_DEPLOYMENT_NAME_MAP` to comma-separated pairs such as `claude-haiku-5-5=my-haiku`. Set the map before saving a key. Foundry pricing depends on the deployment. Mythos requires Entra and special access.
- **[Claude on Google Cloud, Anthropic managed](https://platform.claude.com/docs/en/build-with-claude/claude-models-on-google-cloud/anthropic-managed)** · Use `anthropic-google` for an enabled `claude.googleapis.com` project. Set `ANTHROPIC_GOOGLE_CLOUD_PROJECT` and `ANTHROPIC_GOOGLE_CLOUD_WORKSPACE_ID`, then choose `/login account anthropic-google` for Google browser approval or `/login cloud anthropic-google` for ADC. A named profile (`/login cloud anthropic-google studio`) stores the project, workspace and ADC path together. If another tool manages a short-lived Google access token with Cloud Platform scope, set `ANTHROPIC_GOOGLE_CLOUD_ACCESS_TOKEN` and select `/login token anthropic-google`. API keys are unsupported.
- **[Claude Platform on AWS](https://platform.claude.com/docs/en/build-with-claude/claude-platform-on-aws)** · Select `anthropic-aws` for an Anthropic-managed workspace billed through AWS Marketplace. `/login cloud anthropic-aws` signs with AWS IAM using `AWS_REGION` and `ANTHROPIC_AWS_WORKSPACE_ID`. For a named AWS SDK profile use `/login cloud anthropic-aws studio` and enter its region and workspace. Alternatively use `/login key anthropic-aws` or `ANTHROPIC_AWS_API_KEY` from the AWS Console. Standard Claude Console and Bedrock keys cannot authorize this connection.
- **[Google Vertex](https://platform.claude.com/docs/en/build-with-claude/claude-models-on-google-cloud/google-managed)** · Use `/login account google-vertex` or `/login cloud google-vertex` and enable the desired partner model in the project. Set `GOOGLE_CLOUD_LOCATION` to a supported region. The picker uses the service model ID, for example `claude-opus-5-6` or `claude-haiku-4-5@20251001`. Express keys only show the Gemini catalog. Partner access also includes [Mistral](https://docs.cloud.google.com/gemini/platform/models/partner-models/mistral) and compatible hosted chat models.
- **Amazon Bedrock** · Choose a Claude model or inference profile on `amazon-bedrock`. For the [Messages endpoint on Bedrock Mantle](https://platform.claude.com/docs/en/build-with-claude/claude-in-amazon-bedrock), select `bedrock-mantle` and use `/model refresh` to check regional availability.

## GitHub Copilot

Open `/login copilot` for personal and enterprise options. Use `/model` to choose an enabled model and `/usage` to check the selected connection. The standalone client manages its login. OPPi stores direct profiles separately.

![Copilot picker in a local test project with browser, device code, enterprise and token options](images/oppi-copilot.png)

| Goal | Command |
| --- | --- |
| Connect the official Copilot CLI | `/login subscription copilot-cli` |
| Switch the CLI account in a browser | `/login subscription copilot-cli login --browser` |
| Sign the CLI in to GitHub Enterprise Cloud | `/login subscription copilot-cli login --enterprise studio.ghe.com` |
| Save a separate enterprise account directly in OPPi | `/login account github-copilot work --enterprise studio.ghe.com` |
| Select the profile again | `/login account github-copilot work` |
| Renew that profile | `/login account github-copilot work --force` |
| Remove that profile from OPPi | `/logout account github-copilot work` |

**Using Copilot CLI** requires the standalone client. Its [sign-in options](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) use a device code by default in OPPi. Add `--browser` for web approval, including on an enterprise host. Switching changes the active login for this client profile. Cancel if the client suggests plain text credential storage. No separate OPPi client ID is needed. A worker can select the active CLI login with `--provider copilot-cli`.

**Using direct profiles** requires an app registration for OPPi on the chosen host with device authorization enabled. Set `OPPI_GITHUB_CLIENT_ID` to its client ID before login. For a personal account use `/login account github-copilot`. Enter the device code only on GitHub. For a work account replace `studio.ghe.com` above with the [Enterprise Cloud host](https://docs.github.com/en/enterprise-cloud@latest/copilot/reference/copilot-allowlist-reference#copilot-on-ghecom) your administrator gives you. New enterprise profiles accept a single tenant under `ghe.com`. Each profile keeps its host during [renewal](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/refreshing-user-access-tokens). Use a different name for a second host. Select the work profile in a worker with `--provider github-copilot --auth account:work`.

**Existing sign-ins** in `auth.json` remain available through `/login github-copilot` or `/login subscription copilot`. The shortcut `/login subscription copilot --enterprise studio.ghe.com` selects or creates the direct profile `work` in OPPi's own store. It leaves the old file in place. If two host fields in an old login disagree, OPPi stops the request. Choose a direct profile explicitly. GitHub controls billing and access. Enterprise accounts skip personal balance lookups. OPPi shows turn credits when supplied.

## Remember, renew or disconnect

**When a login changes during a turn**, start a new turn with the intended profile. OPPi checks the original login again before retrying a rejected request or sending a tool result. Routine token refresh keeps the same saved login. Signing in again under the same name creates a new login. For Claude Code and Grok, OPPi can detect only changes that the installed client reports.

New paused turns include an opaque, per-turn check when OPPi has a login to verify. Its key stays in the private account store. After a restart, keep that store available to resume the turn. Older saved turns lack this check.

| Action | Command |
| --- | --- |
| Add a profile | `/login account openai personal` |
| Reuse it | `/login account openai personal` |
| Request fresh authorization | `/login account openai personal --force` |
| Save or replace the default key | `/login key openrouter` |
| Select the default key | `/login saved openrouter` |
| Save a second key with its own destination | `/login key anthropic workspace --name studio` |
| Select a named key | `/login saved anthropic studio` |
| Read an environment key | `/login api openrouter` |
| Link or select a cloud profile | `/login cloud google-vertex work` |
| Unlink one cloud profile | `/logout cloud google-vertex work` |
| Disconnect this session and block prompts until you reconnect | `/logout provider` |
| Disconnect a subscription client | `/logout subscription claude` or its matching plan name |
| Remove one profile | `/logout account openai personal` |
| Remove the default key | `/logout key openrouter` |
| Remove only a named key | `/logout key anthropic studio` |

**Manage connections** in `/login` lets you renew or remove a saved choice. Reconnecting the same profile keeps your explicit model, effort and speed choices. A different profile loads its own model selection. The default account profile is `main`. Enterprise Copilot defaults to `work` when you supply `--enterprise`. Give different accounts different names using letters, digits, underscores or hyphens, up to 24 characters.

**Separate work and personal keys.** In `/login key`, highlight a provider and press **Tab** to name a key. Press **Enter** without naming it to use the default slot. In `/login claude`, **Tab** works on any key entry row. Enter a public label, such as `studio`, then the secret in the private field. Use the same label to replace just that key. Removing a key or receiving a rejection never rotates to another key automatically. OpenRouter browser logins issue keys under account profiles, separately from these key slots.

New Windows account records use Windows DPAPI for the current user in `oppi-accounts.dat` under the OPPi agent folder. Unix uses an owner-only file. Keep the directory private. Existing `auth.json` entries for Codex and Copilot are supported separately. The app does not import arbitrary accounts or change providers in response to a missing token. Refreshable grants renew under a shared lock. After a terminal denial, use **Reconnect** or sign in again. For OpenAI, Kilo, GitLab Duo and Otari, removal can attempt remote revocation. Check the provider's connected-apps page for revocation. Removing a local entry does not delete API keys or SDK profiles at their source. After removing a startup connection, use `/setup` to choose another.

## Account requirements

Use `/login account <id> [profile]`. For providers with both methods, add `--device` for device authorization. Follow the authorization page shown by OPPi and keep the code private. CLI registrations must belong to your OPPi deployment. A public client ID alone cannot guarantee provider approval.

| ID | Requirement |
| --- | --- |
| `openai` | [Sign in with ChatGPT](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) automatically registers OPPi when you first connect. You don’t need a client ID or secret. Grant permission to use your plan for inference. Signing in for identity alone leaves prompts disabled. Check [usage](https://chatgpt.com/settings/usage). |
| `openai-codex` | Use `/login subscription codex` for an existing login. New legacy browser and device authorizations require `OPPI_CODEX_CLIENT_ID`. For browser login, register `http://localhost:1455/auth/callback` and `http://localhost:1457/auth/callback`. OPPi tries 1457 only when 1455 is busy. For a new ChatGPT connection, start with `openai` above. |
| `github-copilot` | [GitHub device login or fine-grained token](https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/authenticate). [Personal and enterprise profiles](#github-copilot) need `OPPI_GITHUB_CLIENT_ID` with device flow enabled for direct login. Grant **Copilot Requests** for a fine-grained token. `/login token github-copilot` uses `COPILOT_GITHUB_TOKEN`. [GitHub App installation tokens](https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/server-to-server-tokens) can bill an organization. |
| `openrouter` | [Browser or one-time code](https://openrouter.ai/docs/guides/overview/auth/oauth). If your browser runs elsewhere, choose **OpenRouter by code** or run `/login account openrouter travel --no-browser`. Copy the link with Ctrl+Y or show it with Tab. Review the workspace, spend limit and expiry in OpenRouter. Paste the code into OPPi’s masked field within ten minutes. To renew an existing profile, add `--force`. Revoke old keys in OpenRouter. |
| `radius` | Browser or device grant through Radius. OPPi supplies its own product name. |
| `google`, `google-vertex` | A [Google Desktop app](https://ai.google.dev/gemini-api/docs/oauth) with `OPPI_GOOGLE_CLIENT_ID`, `OPPI_GOOGLE_CLIENT_SECRET` and `GOOGLE_CLOUD_PROJECT`. Vertex also uses `GOOGLE_CLOUD_LOCATION` (default `global`). Existing `GCLOUD_PROJECT` or `GCP_PROJECT` and `GOOGLE_VERTEX_LOCATION` or `VERTEX_LOCATION` are accepted when the corresponding primary setting is absent. [Google AI Ultra](https://ai.dev/connect) is limited to eligible apps. |
| `kimi-coding`, `kimi-code-global` | `OPPI_KIMI_CLIENT_ID` approved for the corresponding region. For ordinary third-party access see [Kimi Code membership keys](https://www.kimi.com/en/help/kimi-code/membership-guide). |
| `xai` | `OPPI_XAI_CLIENT_ID` approved for device authorization. For externally maintained credentials use `/login token xai` with `XAI_OAUTH_TOKEN`. Grok Build models require an account token. |
| `anthropic-google` | Google Desktop OAuth or ADC for an [Anthropic-managed workspace](https://platform.claude.com/docs/en/build-with-claude/claude-models-on-google-cloud/anthropic-managed). Browser sign-in uses `OPPI_GOOGLE_CLIENT_ID` and `OPPI_GOOGLE_CLIENT_SECRET`. Set `ANTHROPIC_GOOGLE_CLOUD_PROJECT` and `ANTHROPIC_GOOGLE_CLOUD_WORKSPACE_ID` for this workspace. |
| `azure` | [Entra device authorization](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-device-code) with `OPPI_AZURE_CLIENT_ID`, the Azure OpenAI resource and optionally `AZURE_TENANT_ID`. |
| `anthropic-foundry` | Set the Foundry resource and `OPPI_AZURE_CLIENT_ID` for device login. Entra grants are separate from Azure OpenAI and require access to the selected [Foundry resource](https://platform.claude.com/docs/en/build-with-claude/claude-in-microsoft-foundry). |
| `gitlab-duo` | `/login subscription gitlab` uses a GitLab CLI login. For a direct browser connection set `OPPI_GITLAB_CLIENT_ID` for a GitLab.com public app with redirect `http://127.0.0.1:53684/callback` and Duo access. A personal access token with API scope can also be saved. |
| `stencil` | `OPPI_STENCIL_CLIENT_ID` for the public app with redirect `http://127.0.0.1:54547/callback`. |
| `snowflake` | Set `SNOWFLAKE_ACCOUNT` to the organization-account identifier. Your administrator must permit the local application OAuth integration. |
| `kilo` | [Kilo browser registration](https://kilo.ai/docs/gateway/oauth) is dynamic. `/login account kilo` requests inference only. Use `/login account kilo [name] --usage` to approve profile access for balance checks as well. This starts fresh consent. Add `--device` only with a separately registered `OPPI_KILO_CLIENT_ID`. [Kilo keys](https://kilo.ai/docs/gateway/authentication) work independently. |
| `otari` | Choose `OTARI_REGION` (`us` or `eu`). The [gateway](https://github.com/mozilla-ai/otari/blob/main/docs/oauth-apps.md) must allow open apps or accept your registered `OPPI_OTARI_CLIENT_ID`. Approve a workspace key with `inference:run`. Reconnect when the key expires. |

For managed Qwen Portal credentials select `/login token qwen-portal` and provide `QWEN_OAUTH_TOKEN`. Renew managed tokens outside OPPi. The separate Token Plan providers use plan keys. [Meta restricts Muse Code subscriptions to its CLI](https://dev.meta.ai/help/subscriptions/what-is-a-muse-code-subscription). Asking for Muse Code never selects a Model API key.

### Keys, clouds and local servers

The [complete table](provider-parity.md) lists environment names and account limits. `/login key` asks for any required destination before the secret. When connecting by environment, supply the destination alongside the key.

For **StepFun**, choose the region that issued the key and the billing method you intend to use. The [Step Plan](https://platform.stepfun.ai/docs/en/step-plan/overview) endpoint spends plan credits. A normal API request uses pay-as-you-go billing even if you have a subscription.

| Key issuer | Pay as you go | Step Plan |
| --- | --- | --- |
| [Global](https://platform.stepfun.ai/interface-key) | `/login key stepfun` | `/login key stepfun-plan` |
| [China](https://platform.stepfun.com/interface-key) | `/login key stepfun-cn` | `/login key stepfun-plan-cn` |

Each connection has its own saved keys and environment variable. If sign-in fails, OPPi stops on that connection. Use `/model refresh` to see models available to that key. Plan receipts report tokens without estimating a cash charge.

A named cloud connection saves a reference and billing settings. It rereads the file or SDK profile on use, so credentials can rotate. Keep the referenced files private and outside the project. Changing the identity inside a file or AWS profile also changes which identity OPPi uses. Removing a link leaves the original files alone. To change the reference, use a new name or unlink the old one first.

- **AWS** · For the [default credential chain](https://docs.aws.amazon.com/sdk-for-rust/latest/dg/credproviders.html), set `AWS_REGION` or `AWS_DEFAULT_REGION` and choose `/login cloud amazon-bedrock` or `/login cloud bedrock-mantle`. For one [named SDK profile](https://docs.aws.amazon.com/sdkref/latest/guide/file-format.html), use `/login cloud amazon-bedrock studio` and enter its region. This selects `studio` even when other IAM keys are present. AWS validates access on the first request. The SDK supports existing IAM Identity Center sessions and roles. Credential process execution is disabled. Choose a separate key connection for a Bedrock bearer token.
- **Google** · `/login cloud google` or `/login cloud google-vertex` uses `GOOGLE_CLOUD_PROJECT` and a trusted ADC file. Point `GOOGLE_APPLICATION_CREDENTIALS` to service-account or authorized-user credentials, or [workload identity](https://google.aip.dev/auth/4117) backed by an OIDC JWT in a text or JSON file. OPPi supports one explicitly [delegated service account](https://cloud.google.com/docs/authentication/use-service-account-impersonation), including a profile created by `gcloud auth application-default login --impersonate-service-account`. A named connection pins that target. Changing or removing the target requires a new link. Remote sources, executable sources and delegation chains are unsupported. The Gemini key option uses the Gemini API. Vertex express keys use the Vertex endpoint.
- **Azure** · Set `AZURE_OPENAI_RESOURCE_NAME` or `AZURE_OPENAI_BASE_URL` and optionally `AZURE_OPENAI_DEPLOYMENT_NAME_MAP` with comma-separated `model=deployment` pairs. `/login cloud azure` uses `AZURE_TENANT_ID`, `AZURE_CLIENT_ID` and either `AZURE_CLIENT_SECRET` or `AZURE_FEDERATED_TOKEN_FILE` for a [federated credential](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-client-creds-grant-flow). Use absolute paths to trusted projected token files outside the project. OPPi rereads these files on renewal.
- **Cloudflare** · Set `CLOUDFLARE_ACCOUNT_ID`. Gateway also needs `CLOUDFLARE_GATEWAY_ID`. **CoreWeave** requires `COREWEAVE_PROJECT` in `team/project` form. **Alibaba** plan keys use `ALIBABA_PLAN_REGION` (`intl` or `cn`).
- **[Modal](https://modal.com/docs/guide/endpoint-integrations)** · Use a proxy token in `wk-….ws-…` format. Set `MODAL_BASE_URL` to `us-west` (default), `eu-west` or your dedicated HTTPS Modal endpoint. Private entry saves the destination with the key.
- **[Xiaomi MiMo](https://mimo.mi.com/platform/docs/en-US/tokenplan/quick-access)** · For a Token Plan key, select `xiaomi-token-plan-ams`, `xiaomi-token-plan-sgp` or `xiaomi-token-plan-cn`. The `xiaomi` connection uses pay-as-you-go billing. OPPi stops if it recognizes a key for the other billing method.
- **OpenCode** · Zen and Go both accept `OPENCODE_API_KEY`. Their endpoints are distinct. Review [Go overages](https://opencode.ai/docs/console/go/) before enabling **Use balance**. Rust omits [app-only free routes](https://opencode.ai/docs/console/api) and batch-only models.
- **Perplexity** · Use `/login key perplexity` for the [Agent API](https://docs.perplexity.ai/docs/agent-api/openai-compatibility). [API credits](https://docs.perplexity.ai/docs/getting-started/projects) are separate from a Pro or Max plan. The [Computer CLI](https://www.perplexity.ai/help-center/en/articles/2026121102-use-computer-from-your-terminal-with-the-perplexity-cli) can act through [connected services even in the cloud](https://github.com/perplexityai/perplexity/blob/main/docs/harness/cloud-vs-device.md). Its [non-interactive controls](https://github.com/perplexityai/perplexity/blob/main/docs/automation/headless-exec.md) cover actions that request confirmation. OPPi does not offer a Computer login because it could not enforce OPPi permissions on every action.
- **[Fireworks Nexus Auto](https://docs.fireworks.ai/nexus/auto)** · Open [Nexus settings](https://nexus.fireworks.ai/settings/api-keys) to create a dedicated `fw_` key. In OPPi choose `/login key fireworks-nexus`. [Manual setup](https://docs.fireworks.ai/nexus/manual-setup) works without installing the Nexus CLI. Keep this key separate from Fire Pass and your Fireworks Platform login. Auto lets the provider pick a model. Open models can incur serverless charges. Check your organization's shared Provider Keys before choosing Auto. OPPi sends only the selected Fireworks key. Choose an open model to pin it. Use `firepass` and its dedicated key for [covered routes](https://docs.fireworks.ai/firepass).
- **[ClinePass](https://docs.cline.bot/getting-started/clinepass)** · Existing customers can choose a subscription model with its short ID, such as `kimi-k3`. OPPi sends `cline-pass/kimi-k3` on the API. Cline says the service will end on January 15, 2027.
- **[Command Code](https://commandcode.ai/docs/provider)** · Each conversation has a stable session ID, including across tool calls and resume. OPPi sends the same header on Messages, Responses and Chat Completions. Use `COMMAND_CODE_API_KEY`, `COMMANDCODE_API_KEY` or `CMD_API_KEY`.
- **Local server** · `/login local` lists compatible loopback servers. Set the displayed base URL variable to a loopback address and port, optionally ending in `/v1`. OPPi does not start the server. Select a key explicitly if the server needs one. Check whether it forwards requests to a billed service.
- **Optional tools** · `/login key exa` or `/login api exa` activates search independently of the model. The same applies to the [other search and decision tools](provider-parity.md#optional-tools). Only one connection per tool role is active. Selection persists across workers. `/logout tool exa` disables the tool and keeps the key.

## Workers

Workers use the chosen client without opening a browser. Connect in the terminal first. The [subscription selectors](#subscription-clients) are equivalent to the provider ID plus `--auth bridge`. For example, `--provider claude-subscription` selects `anthropic` with that source. API key and endpoint overrides are invalid in bridge mode. Follow the provider's automation rules. A headless worker can also serve a person using an interactive interface.

After setup, the Rust app and headless workers can reuse the saved connection and its model. A one-shot `--model` takes precedence over `OPPI_RUNTIME_WORKER_MODEL`, then the saved model. These examples send real prompts. They assume that you have connected the named account or key.

```powershell
.\oppi.exe --provider claude-subscription --model sonnet --json "Explain the tests"
.\oppi.exe --provider anthropic --auth bridge:work --model sonnet --json "Explain the tests"
.\oppi.exe --provider google --auth bridge --json "Summarize this project"
.\oppi.exe --provider github-copilot --auth account:work --json "Explain the tests"
.\oppi.exe --provider anthropic --auth account:work --json "Explain the tests"
.\oppi.exe --provider openai --auth account:personal "Review this folder"
.\oppi.exe --provider anthropic --auth saved-key:studio "Explain the tests"
.\oppi.exe --provider amazon-bedrock --auth cloud:studio "Summarize this project"
.\oppi.exe --provider opencode-go --auth saved-key "Summarize this project"
.\oppi.exe --provider ollama --auth local --model my-local-model "Explain main"
```

The npm launcher accepts the same selectors with `oppi runtime-worker "Explain the tests" --provider anthropic --auth account:work --no-memory`. Keep the launcher and server versions together. Choose `env`, `saved-key[:name]`, `account[:name]`, `token`, `bridge`, `cloud[:name]` or `local` with `--provider`. For environment configuration use `OPPI_RUNTIME_WORKER_PROVIDER` and `OPPI_RUNTIME_WORKER_AUTH`. Use `--provider openai --auth env` for the OpenAI Responses API. The older bare `--provider openai` preserves the OpenAI-compatible Chat Completions alias. Custom endpoints use `openai-compatible` and your own environment variable. Saved credentials cannot be sent to a custom endpoint.

## Usage and limits

Opening `/usage` requests an account snapshot where supported. Availability depends on the key and region. Existing Codex accounts also refresh usage automatically unless `PI_OFFLINE=1` is set. For Claude and OpenAI APIs the last response can include request or token rate limits.

| Connection | What OPPi can show |
| --- | --- |
| [GitHub Copilot](https://docs.github.com/en/rest/billing/usage#get-billing-ai-credit-usage-report-for-a-user) | For a fine-grained personal token or GitHub App user token with **Plan** read access, GitHub user AI credits used this year before and after discounts. This is account-wide usage. Per-turn credits come from inference responses. Organization tokens and legacy logins skip this personal report. OPPi does not request extra scopes. |
| [Kilo Gateway](https://kilo.ai/docs/gateway/oauth) | With `--usage`, `/usage` shows personal or organization credits. Kilo also returns profile information, which OPPi discards. Requests for the balance and for inference use separate access tokens. After an interrupted rotation, sign in again to avoid reusing a retired token. |
| [Fireworks Nexus](https://docs.fireworks.ai/api-reference/query-usage-savings) | Your own month-to-date estimate in USD at public list prices, where the plan allows it. OPPi requests `SELF` scope, including for administrators. Discounts, taxes and negotiated rates can change the invoice. |
| [OpenCode Go](https://opencode.ai/docs/console/go/) | Five-hour, weekly and monthly limits. |
| [Otari](https://github.com/mozilla-ai/otari/blob/main/docs/api-reference.md#budget-and-usage) | With `usage:read`, the shared USD budget remaining for this key in its selected region. Provider-specific or token limits can run out sooner. **No shared USD cap** still allows narrower limits. |
| [OpenRouter](https://openrouter.ai/docs/api_reference/limits) | Spend and limits for the selected key, which can differ from the account balance. |
| [Hyper](https://hyper-docs.charm.land/docs/api/credits/), [Neuralwatt](https://docs.neuralwatt.com/api-reference/account/get-balance-usage-limits-and-subscription-state), [LiteLLM](https://docs.litellm.ai/docs/proxy/budgets) | Team Hypercredits, remaining energy and balance, or key spend and budget. LiteLLM only queries the configured loopback server and requires a key. |
| [MiniMax](https://platform.minimax.io/docs/m-plan/usage-rules), Kimi Code, Z.AI, [Synthetic](https://dev.synthetic.new/docs/synthetic/quotas), [Umans](https://app.umans.ai/offers/code/docs), [Venice](https://docs.venice.ai/api-reference/endpoint/api_keys/rate_limits), [CoralBricks](https://www.coralbricks.ai/docs/sdks) | Quota windows, credit balances or remaining requests. |
| [Stencil, Command Code and ClinePass](https://github.com/can1357/oh-my-pi/tree/fb040cabc48d687cbc0e7d5a3e3e7e9528f30a5a/packages/ai/src/usage) | Window or credit reports using the same account routes as Oh My Pi. These can change without notice. Command Code looks up the key’s organization. OPPi identifies itself as OPPi. [ClinePass is winding down](https://docs.cline.bot/getting-started/clinepass) and client-restricted routes can refuse requests. |

The turn receipt shows the connection’s plan or a cost when available. Antigravity and Kiro can pause for several OPPi tools during one task. Each reports usage at the end, so the receipt counts one task even if the client queried the model several times. Missing totals stay unavailable. For [xAI API billing](https://docs.x.ai/developers/cost-tracking), OPPi converts the exact charge in the response to USD. A Grok account connection shows its plan. Token counts and remaining allowance describe different things. List-price estimates can omit discounts, plan credits, tools or overages. Check the provider’s bill for final charges. The [comparison](provider-parity.md#aliases-and-remaining-differences) lists restricted and separate-client routes. Testing uses isolated accounts, fixture grants, loopback HTTP streams and tool results. It establishes local behavior only.

A bar in the footer indicates a measured percentage. Without a known limit, OPPi displays the token count by itself. Selecting a different connection clears the previous account’s limits and keeps the session totals.

## Shell tools on Windows

Shell tools drop recognized provider keys, tokens and cloud credentials from their inherited environment. A tool that previously used OPPi’s login needs independent authentication. [Privacy](privacy.md) describes the limits.

The restricted Windows launcher uses a private desktop and only the command’s standard streams. If PATH exceeds the [Windows command interpreter limit](https://learn.microsoft.com/en-us/troubleshoot/windows-client/shell-experience/command-line-string-limitation), OPPi passes the longest prefix of complete entries that fits. Tools later on PATH may require an absolute path. On Windows 11 build 26300, tests could run a local program and replay the tool result, but attempts to write to `NUL` failed. Git, PowerShell and `rustc` also failed in that restricted process. The default network-disabled policy requires a dedicated Windows sandbox account and Windows Filtering Platform rules. If these are missing, the launcher refuses the command. Neither failure changes the model’s credentials.
