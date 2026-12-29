# Provider and account comparison

Source snapshot · 28 December 2026 · [Pi 1.12.0](https://github.com/earendil-works/pi/tree/d5c6ac060b2949b62a0ff274da7e27fb10ed0cbb/packages/ai/src) · [Oh My Pi after 19.8.15](https://github.com/can1357/oh-my-pi/tree/022f05f52cfd3a3806e356b32be47909061ff249/packages/catalog/src/compat/rules/auth)

The table covers 43 Pi built-ins and 122 Oh My Pi authentication entries. Rust OPPi has 121 model connections including 16 selectable loopback servers. Tool-only services are listed separately. [Setup and billing](providers.md) explains what is needed for each sign-in.

- **Bridge** runs the installed official client behind OPPi. The client owns its sign-in and renewal. OPPi handles project tools and approvals. Counts cover the bundled catalog. Client-specific choices can differ. For GitLab Duo the CLI handles sign-in and OPPi sends the model request. [Connect a subscription](providers.md#subscription-clients).
- **Key** means the provider’s credential, including plan keys and tokens. Use `/login key <id>` to store it privately, add `--name studio` to save a separate key or use `/login api <id>` to read the listed environment variable. Linked IDs open provider dashboards.
- **¹** requires your own registered client and provider approval where applicable. **Managed token** (use `/login token <id>`) reads a dedicated environment variable and leaves rotation to its owner. No other application's client identity is bundled.
- **Models** counts bundled choices or fallbacks. **List** discovers models on connection. **↻** marks the 98 providers with `/model refresh`. An entry in a list does not guarantee access or a price.
- **—** means absent from that upstream registry. **Compatibility** means an engine rule without a dedicated Oh My Pi login. Upstream entries describe source behavior, including restricted methods. Rust coverage is based on local protocol fixtures. No live entitlement was checked.

## Native model connections

| Rust ID | Pi | Oh My Pi | Rust OPPi | Models | Environment |
| --- | --- | --- | --- | ---: | --- |
| [`abliteration`](https://abliteration.ai/console) | — | Key | Key | 3 ↻ | `ABLITERATION_API_KEY`<br>`ABLIT_KEY` |
| [`aiand`](https://console.aiand.com/api-keys) | — | Key | Key | 14 ↻ | `AIAND_API_KEY` |
| [`aimlapi`](https://aimlapi.com/app/keys) | — | Key | Key | 349 ↻ | `AIMLAPI_API_KEY` |
| `alibaba-coding-plan` | — | Key | Plan key + region | 12 ↻ | `ALIBABA_CODING_PLAN_API_KEY` |
| `alibaba-token-plan` | — | Key | Plan key + region | 8 ↻ | `ALIBABA_TOKEN_PLAN_API_KEY`<br>`BAILIAN_TOKEN_PLAN_API_KEY` |
| [`amazon-bedrock`](https://console.aws.amazon.com/bedrock/) | Key / AWS | Key / AWS | AWS chain, named profile or bearer key | 209 | `AWS_BEARER_TOKEN_BEDROCK` |
| [`ant-ling`](https://chat.ant-ling.com/platform/api) | Key | — | Key | 5 | `ANT_LING_API_KEY` |
| [`anthropic`](https://platform.claude.com/keys/api-keys) | Key / Claude OAuth / [bridge](https://github.com/earendil-works/pi-claude-code) | Key / Claude OAuth | [Claude Code bridge with named plans and SSO](providers.md#claude) · Console profile (browser or code via ant), managed API token, WIF or developer key | 21 ↻ | `ANTHROPIC_API_KEY`<br>`ANTHROPIC_AUTH_TOKEN` (managed)<br>`ANTHROPIC_WORKSPACE_ID` (organization keys) |
| `anthropic-aws` | — | — | [Claude Platform on AWS](https://platform.claude.com/docs/en/build-with-claude/claude-platform-on-aws) key or AWS IAM · workspace and region | 16 ↻ | `ANTHROPIC_AWS_API_KEY` |
| [`anthropic-foundry`](https://ai.azure.com/) | — | Foundry via `anthropic` | [Foundry](https://platform.claude.com/docs/en/build-with-claude/claude-in-microsoft-foundry) key or Entra device¹ / app. Mythos requires Entra | 19 | `ANTHROPIC_FOUNDRY_API_KEY` |
| `anthropic-google` | — | — | [Google Cloud](https://platform.claude.com/docs/en/build-with-claude/claude-models-on-google-cloud/anthropic-managed) browser¹, ADC or managed token. No API keys | 19 ↻ | `ANTHROPIC_GOOGLE_CLOUD_ACCESS_TOKEN` |
| [`arkanecloud`](https://console.arkanecloud.com/management) | — | Key | Key | List ↻ | `ARKANECLOUD_API_KEY` |
| [`azure`](https://portal.azure.com/) | Key | Key | Key, Entra device¹ or service principal | 40 ↻ | `AZURE_OPENAI_API_KEY` |
| [`baseten`](https://app.baseten.co/settings/api_keys) | Key | Key | Key | 16 ↻ | `BASETEN_API_KEY` |
| [`bedrock-mantle`](https://console.aws.amazon.com/bedrock/) | — | Key / AWS | AWS chain, named profile or bearer key · [Claude Messages](https://platform.claude.com/docs/en/build-with-claude/claude-in-amazon-bedrock) and Responses | 16 ↻ | `AWS_BEARER_TOKEN_BEDROCK` |
| `bifrost` | — | Key | Loopback or key | List ↻ | `BIFROST_API_KEY` |
| [`cerebras`](https://cloud.cerebras.ai/platform/) | Key | Key | Key | 3 ↻ | `CEREBRAS_API_KEY` |
| [`charm-hyper`](https://hyper.charm.land/) | — | Key | Key | List ↻ | `CHARM_HYPER_API_KEY`<br>`HYPER_API_KEY` |
| [`chutes`](https://chutes.ai/app/settings/api-keys) | — | Key | Key | 19 ↻ | `CHUTES_API_KEY` |
| [`cline-pass`](https://app.cline.bot/dashboard/account) | — | Key | [Pass API](https://docs.cline.bot/getting-started/clinepass) through 15 Jan 2027. No client-only free models | 16 ↻ | `CLINE_API_KEY` |
| [`cloudflare-ai-gateway`](https://dash.cloudflare.com/profile/api-tokens) | Key | Key | Key + account and gateway | 52 | `CLOUDFLARE_API_KEY`<br>`CLOUDFLARE_AI_GATEWAY_API_KEY` |
| [`cloudflare-workers-ai`](https://dash.cloudflare.com/profile/api-tokens) | Key | Key | Key + account ID | 14 | `CLOUDFLARE_API_KEY`<br>`CLOUDFLARE_API_TOKEN`<br>`CLOUDFLARE_AUTH_TOKEN` |
| [`commandcode`](https://commandcode.ai/studio) | — | Key | Key | 119 ↻ | `COMMAND_CODE_API_KEY`<br>`COMMANDCODE_API_KEY`<br>`CMD_API_KEY` |
| [`coralbricks`](https://www.coralbricks.ai/api-keys) | — | Key | Key | 2 ↻ | `CORAL_API_KEY`<br>`CORALBRICKS_API_KEY` |
| [`coralbricks-subscription`](https://www.coralbricks.ai/api-keys) | — | Key | Subscription key | 3 ↻ | `CORAL_SUBSCRIPTION_KEY`<br>`CORALBRICKS_SUBSCRIPTION_KEY` |
| [`coreweave`](https://wandb.ai/settings) | — | Key | Key + team/project | 47 ↻ | `COREWEAVE_API_KEY`<br>`WANDB_API_KEY` |
| [`deepinfra`](https://deepinfra.com/dash/api_keys) | — | Key | Key | 94 ↻ | `DEEPINFRA_API_KEY` |
| [`deepseek`](https://platform.deepseek.com/api_keys) | Key | Key | Key | 2 ↻ | `DEEPSEEK_API_KEY` |
| `dynamo` | — | Compatibility | Loopback or key | List ↻ | `DYNAMO_API_KEY` |
| [`firepass`](https://app.fireworks.ai/api-keys) | — | Key | [Existing passes](https://docs.fireworks.ai/firepass) · limited availability | 3 | `FIREPASS_API_KEY` |
| [`fireworks`](https://app.fireworks.ai/api-keys) | Key | Key | Key | 75 ↻ | `FIREWORKS_API_KEY` |
| [`fireworks-nexus`](https://nexus.fireworks.ai/settings/api-keys) | — | Nexus CLI OAuth / key | [Nexus key](https://docs.fireworks.ai/nexus/manual-setup) · Auto or open model, serverless charges can apply. No CLI sign-in | List ↻ | `FIREWORKS_NEXUS_API_KEY` |
| [`github-copilot`](https://github.com/settings/personal-access-tokens) | Token / device | GitHub login | [Copilot CLI bridge](providers.md#github-copilot) · browser or device, [personal and enterprise profiles](providers.md#github-copilot)¹, saved fine-grained PAT or managed token | 32 ↻ | `COPILOT_GITHUB_TOKEN` (managed) |
| [`gitlab-duo`](https://gitlab.com/-/user_settings/personal_access_tokens) | — | PKCE / token | [GitLab CLI](providers.md#subscription-clients), browser¹ or PAT, then gateway exchange | 16 | `GITLAB_TOKEN` |
| [`gmi-cloud`](https://console.gmicloud.ai) | — | Key | Key | 1 ↻ | `GMI_API_KEY` |
| [`google`](https://aistudio.google.com/apikey) | Key | Key | [Antigravity bridge with browser or manual login](providers.md#subscription-clients) · separate Gemini API via browser¹, ADC profiles or key | 23 ↻ | `GEMINI_API_KEY`<br>`GOOGLE_API_KEY` |
| [`google-vertex`](https://console.cloud.google.com/apis/credentials) | Key / ADC | Key / ADC | Browser¹ or ADC profiles including partner models. Express key for Gemini | 44 | `GOOGLE_CLOUD_API_KEY` |
| [`groq`](https://console.groq.com/keys) | Key | Key | Key | 4 ↻ | `GROQ_API_KEY` |
| [`helmcode`](https://cloud.helmcode.com) | — | Key | Key | 4 ↻ | `HELMCODE_API_KEY` |
| [`huggingface`](https://huggingface.co/settings/tokens) | Key | Key | Key | 95 ↻ | `HF_TOKEN`<br>`HUGGINGFACE_HUB_TOKEN` |
| [`inception`](https://platform.inceptionlabs.ai/dashboard/api-keys) | — | Key | Key | 3 ↻ | `INCEPTION_API_KEY` |
| [`kilo`](https://app.kilo.ai/profile) | — | Kilo login | Key, browser with dynamic registration or device¹. Optional balance with `--usage` | 833 ↻ | `KILO_API_KEY` |
| [`kimi-code-global`](https://www.kimi.com/code/console) | — | Device / key | [Kimi Code bridge](providers.md#subscription-clients), device¹ or membership key · global | 7 ↻ | `KIMI_CODE_GLOBAL_API_KEY` |
| [`kimi-coding`](https://www.kimi.com/code/console) | Key / device | Device / key `kimi-code` | [Kimi Code bridge](providers.md#subscription-clients), device¹ or membership key · China | 7 ↻ | `KIMI_API_KEY` |
| `kiro` | — | Kiro login / CLI key | [Kiro CLI bridge](providers.md#subscription-clients) · browser login or explicit [headless key](https://kiro.dev/docs/cli/authentication/) | List ↻ | `KIRO_API_KEY` |
| `koboldcpp` | — | Compatibility | Loopback or key | List ↻ | `KOBOLDCPP_API_KEY` |
| `litellm` | — | Key | Loopback or key | List ↻ | `LITELLM_API_KEY` |
| `llama.cpp` | — | Key | Loopback or key | List ↻ | `LLAMA_CPP_API_KEY` |
| `lm-studio` | — | Key | Loopback or key | List ↻ | `LM_STUDIO_API_KEY` |
| `lmdeploy` | — | Compatibility | Loopback or key | List ↻ | `LMDEPLOY_API_KEY` |
| `localai` | — | Compatibility | Loopback or key | List ↻ | `LOCALAI_API_KEY` |
| [`meta`](https://dev.meta.ai/) | Key / Muse device | Key | [Muse Code bridge](providers.md#subscription-clients) · separate Model API key | 6 ↻ | `META_API_KEY`<br>`MODEL_API_KEY` |
| [`minimax`](https://platform.minimax.io/) | Key | Key | Key | 7 | `MINIMAX_API_KEY` |
| [`minimax-cn`](https://platform.minimaxi.com/) | Key | Key | Key | 7 | `MINIMAX_CN_API_KEY` |
| [`minimax-code`](https://platform.minimax.io/subscribe/token-plan) | — | Key | [M Plan or Token Plan](https://platform.minimax.io/docs/m-plan/usage-rules) | 13 | `MINIMAX_CODE_API_KEY` |
| [`minimax-code-cn`](https://platform.minimaxi.com/subscribe/token-plan) | — | Key | Plan key · China | 13 | `MINIMAX_CODE_CN_API_KEY` |
| [`mistral`](https://console.mistral.ai/api-keys) | Key | Key / Vibe | [Vibe bridge](providers.md#subscription-clients) · separate [API allowance](https://docs.mistral.ai/vibe/code/cli/api-keys-profiles) | 24 ↻ | `MISTRAL_API_KEY` |
| `mistral.rs` | — | Compatibility | Loopback or key | List ↻ | `MISTRAL_RS_API_KEY` |
| `mlx-lm` | — | Compatibility | Loopback or key | List ↻ | `MLX_LM_API_KEY` |
| [`modal`](https://modal.com/settings/proxy-auth-tokens) | — | Key | Proxy token · US West, EU West or dedicated endpoint | List ↻ | `MODAL_PROXY_TOKEN` |
| [`modular`](https://console.modular.com/api_keys) | — | Key | Key | 7 ↻ | `MODULAR_API_KEY` |
| [`moonshotai`](https://platform.moonshot.ai/console/api-keys) | Key | Key `moonshot` | Key | 6 ↻ | `MOONSHOT_API_KEY` |
| [`moonshotai-cn`](https://platform.moonshot.cn/) | Key | — | Key | 6 ↻ | `MOONSHOT_API_KEY` |
| [`nanogpt`](https://nano-gpt.com/api) | — | Key | Key | 1360 ↻ | `NANO_GPT_API_KEY` |
| [`neuralwatt`](https://portal.neuralwatt.com/dashboard/keys) | — | Key | Key | List ↻ | `NEURALWATT_API_KEY`<br>`NW_API_KEY` |
| [`novita`](https://novita.ai/settings/key-management) | — | Key | Key | 41 ↻ | `NOVITA_API_KEY` |
| [`nvidia`](https://org.ngc.nvidia.com/setup/personal-keys) | Key | Key | Key | 13 ↻ | `NVIDIA_API_KEY` |
| `ollama` | — | Key | Loopback or key | List ↻ | `OLLAMA_API_KEY` |
| [`ollama-cloud`](https://ollama.com/settings/keys) | — | Key | Key | 28 ↻ | `OLLAMA_CLOUD_API_KEY` |
| [`openai`](https://platform.openai.com/api-keys) | Key / ChatGPT | Key | Sign in with ChatGPT or explicit API key | 39 ↻ | `OPENAI_API_KEY` |
| `openai-codex` | Browser / device | Browser / device | Existing login or registered browser/device¹ | 11 ↻ | — |
| [`opencode`](https://opencode.ai/console) | Key | Key `opencode-zen` | Zen key and balance | 86 ↻ | `OPENCODE_API_KEY` |
| [`opencode-go`](https://opencode.ai/console) | Key | Key | Go plan key | 32 ↻ | `OPENCODE_API_KEY` |
| [`openrouter`](https://openrouter.ai/settings/keys) | Key / browser | Key / browser | Browser or one-time code issues a key, or use your own | 343 ↻ | `OPENROUTER_API_KEY` |
| [`otari`](https://app.otari.ai/keys) | — | Key / browser | Key or browser where open apps or registration permit it. Regional budget with `usage:read` | List ↻ | `OTARI_API_KEY` |
| [`perplexity`](https://console.perplexity.ai) | — | Key / account | [Agent API](https://docs.perplexity.ai/docs/agent-api/openai-compatibility) key · [Pro and Max exclude API credits](https://docs.perplexity.ai/docs/getting-started/projects) | 47 | `PERPLEXITY_API_KEY` |
| [`qianfan`](https://console.bce.baidu.com/qianfan/ais/console/apiKey) | — | Key | Key | 1 ↻ | `QIANFAN_API_KEY` |
| `qwen-portal` | — | Key / token | Key or managed token | 2 ↻ | `QWEN_PORTAL_API_KEY`<br>`QWEN_OAUTH_TOKEN` (managed) |
| [`qwen-token-plan`](https://home.qwencloud.com/analytics/token-plan/team-config) | Key | — | Key | 21 | `QWEN_TOKEN_PLAN_TEAM_API_KEY` |
| [`qwen-token-plan-cn`](https://platform.qianwenai.com/home/analytics/token-plan/team-config) | Key | — | Key | 21 | `QWEN_TOKEN_PLAN_TEAM_CN_API_KEY` |
| [`qwen-token-plan-individual`](https://home.qwencloud.com/api-keys) | Key | — | Key | 13 | `QWEN_TOKEN_PLAN_INDIVIDUAL_API_KEY` |
| [`qwen-token-plan-individual-cn`](https://platform.qianwenai.com/home/api-keys) | Key | — | Key | 13 | `QWEN_TOKEN_PLAN_INDIVIDUAL_CN_API_KEY` |
| `radius` | Key / browser / device | — | Browser, device or key | 43 ↻ | `RADIUS_API_KEY` |
| [`refuseless`](https://refuseless.com) | — | Key | Key | 9 ↻ | `REFUSELESS_API_KEY` |
| [`sakana`](https://console.sakana.ai/api-keys) | — | Key | Key | 3 ↻ | `SAKANA_API_KEY`<br>`FUGU_API_KEY` |
| [`sambanova`](https://cloud.sambanova.ai/apis) | — | Key | Key | 1 ↻ | `SAMBANOVA_API_KEY` |
| [`sarvam`](https://dashboard.sarvam.ai/key-management) | — | Key | Key | 8 ↻ | `SARVAM_API_KEY` |
| [`scaleway`](https://console.scaleway.com/iam/api-keys) | — | Key | Key | 12 ↻ | `SCW_SECRET_KEY`<br>`SCW_API_KEY` |
| `sglang` | — | Compatibility | Loopback or key | List ↻ | `SGLANG_API_KEY` |
| [`siliconflow`](https://cloud.siliconflow.com/account/ak) | — | Key | Key | List ↻ | `SILICONFLOW_API_KEY` |
| [`siliconflow-cn`](https://cloud.siliconflow.cn/account/ak) | — | Key | Key | List ↻ | `SILICONFLOW_CN_API_KEY` |
| [`singularityapi-dev`](https://app.singularityapi.dev) | — | Key | Key | List ↻ | `SINGULARITYAPI_DEV_API_KEY` |
| [`singularityapi-tech`](https://app.singularityapi.tech/compute/billing) | — | Key | Key | List ↻ | `SINGULARITYAPI_TECH_API_KEY` |
| `snowflake` | — | Snowflake login | Local application OAuth or programmatic token | 15 | `SNOWFLAKE_PAT` |
| `stencil` | — | Key / browser | Browser¹ or key | 17 ↻ | `STENCIL_API_KEY` |
| [`stepfun`](https://platform.stepfun.ai/interface-key) | — | Key | Pay-as-you-go key · global | 6 ↻ | `STEPFUN_API_KEY` |
| [`stepfun-cn`](https://platform.stepfun.com/interface-key) | — | Key | Pay-as-you-go key · China | 6 ↻ | `STEPFUN_CN_API_KEY` |
| [`stepfun-plan`](https://platform.stepfun.ai/interface-key) | — | Key | [Step Plan](https://platform.stepfun.ai/docs/en/step-plan/overview) key · global | 5 ↻ | `STEPFUN_PLAN_API_KEY` |
| [`stepfun-plan-cn`](https://platform.stepfun.com/interface-key) | — | Key | Step Plan key · China | 5 ↻ | `STEPFUN_PLAN_CN_API_KEY` |
| [`subq`](https://console.subq.ai/api-keys) | — | Key | Key | 2 ↻ | `SUBQ_API_KEY` |
| [`synthetic`](https://dev.synthetic.new/docs/api/overview) | — | Key | Key | 14 ↻ | `SYNTHETIC_API_KEY` |
| `tabbyapi` | — | Compatibility | Loopback or key | List ↻ | `TABBYAPI_API_KEY` |
| `tensorrt-llm` | — | Compatibility | Loopback or key | List ↻ | `TENSORRT_LLM_API_KEY` |
| [`together`](https://api.together.xyz/settings/api-keys) | Key | Key | Key | 22 ↻ | `TOGETHER_API_KEY` |
| [`umans`](https://app.umans.ai/billing) | — | Key | Coding plan key | 7 | `UMANS_AI_CODING_PLAN_API_KEY` |
| [`venice`](https://venice.ai/settings/api) | — | Key | Key | 218 ↻ | `VENICE_API_KEY` |
| [`vercel-ai-gateway`](https://vercel.com/ai-gateway) | Key | Key | Key | 270 ↻ | `AI_GATEWAY_API_KEY` |
| [`verda`](https://console.verda.com/) | — | Key | Key | 2 ↻ | `VERDA_INFERENCE_API_KEY` |
| `vllm` | — | Key | Loopback or key | List ↻ | `VLLM_API_KEY` |
| [`wafer-serverless`](https://app.wafer.ai/usage) | — | Key | Key | 30 ↻ | `WAFER_SERVERLESS_API_KEY` |
| [`xai`](https://console.x.ai/team/default/api-keys) | Key / device | Key | [Grok bridge](providers.md#subscription-clients), device¹, managed token or API key. Grok Build requires an account | 10 ↻ | `XAI_API_KEY`<br>`XAI_OAUTH_TOKEN` (managed) |
| [`xiaomi`](https://platform.xiaomimimo.com/#/console/api-keys) | Key | Key | Pay-as-you-go key | 3 | `XIAOMI_API_KEY` |
| [`xiaomi-token-plan-ams`](https://platform.xiaomimimo.com/console/plan-manage) | Key | Key | Regional Token Plan key | 3 | `XIAOMI_TOKEN_PLAN_AMS_API_KEY` |
| [`xiaomi-token-plan-cn`](https://platform.xiaomimimo.com/console/plan-manage) | Key | Key | Regional Token Plan key | 3 | `XIAOMI_TOKEN_PLAN_CN_API_KEY` |
| [`xiaomi-token-plan-sgp`](https://platform.xiaomimimo.com/console/plan-manage) | Key | Key | Regional Token Plan key | 3 | `XIAOMI_TOKEN_PLAN_SGP_API_KEY` |
| `xinference` | — | Compatibility | Loopback or key | List ↻ | `XINFERENCE_API_KEY` |
| [`yolo-auto`](https://yolo-auto.com/app) | — | Key | Key | 4 ↻ | `YOLO_AUTO_API_KEY` |
| [`zai`](https://z.ai/manage-apikey/apikey-list) | Key | Key | Coding endpoint with a plan key | 3 ↻ | `ZAI_API_KEY` |
| [`zai-coding-cn`](https://bigmodel.cn/coding-plan/personal/overview) | Key | — | Key | 3 ↻ | `ZAI_CODING_CN_API_KEY` |
| [`zenmux`](https://zenmux.ai/settings/keys) | — | Key | Key | 355 ↻ | `ZENMUX_API_KEY` |
| [`zhipu-coding-plan`](https://bigmodel.cn/coding-plan/personal/overview) | — | Key | Key | 17 ↻ | `ZHIPU_API_KEY` |

## Optional tools

Enable a service explicitly. Its requests can have separate costs. These connections leave the coding model unchanged.

| Service | Pi | Oh My Pi | OPPi tool | Environment key |
| --- | --- | --- | --- | --- |
| [`exa`](https://dashboard.exa.ai/api-keys) | — | Key | Search | `EXA_API_KEY` |
| [`kagi`](https://kagi.com/settings/api) | — | Key | Search | `KAGI_API_KEY` |
| [`parallel`](https://platform.parallel.ai/settings?tab=api-keys) | — | Key | Search | `PARALLEL_API_KEY` |
| [`tavily`](https://app.tavily.com/home) | — | Key | Search | `TAVILY_API_KEY` |
| [`liquid`](https://console.liquid.ai/) | — | Key | Decision | `LIQUID_API_KEY` |
| [`nace`](https://console.nace.ai/dashboard/api-keys) | — | Key | Decision | `NACE_API_KEY` |
| [`typesafe`](https://console.typesafe.ai/) | Key | Key | Decision | `TYPESAFE_API_KEY` |

## Aliases and remaining differences

| Upstream ID | Pi | Oh My Pi | Rust OPPi |
| --- | --- | --- | --- |
| `anthropic-long-lived` | — | Long-lived OAuth | Use the [Claude Code bridge](providers.md#claude). OPPi never imports Claude.ai tokens. |
| `antigravity-cli` | — | CLI via ACP | `/login subscription google` uses [headless Antigravity](https://antigravity.google/docs/faq/) with OPPi tools over MCP. |
| `apple` | — | On device | Apple Foundation Models requires supported Apple hardware. |
| `cursor` | — | Cursor account | Use `/login subscription grok` for eligible [Grok Build](https://docs.grok.com/x-subscription/sign-in-domains) accounts. Legacy Cursor sessions are separate. |
| `devin` | — | Browser | [Devin CLI permissions](https://docs.devin.ai/cli/reference/permissions) allow automatic tool execution. No verified OPPi-only tool mode. |
| `devin-cli` | — | CLI | [Devin hooks](https://docs.devin.ai/cli/extensibility/hooks/overview) can fail open on errors or timeouts. |
| `devin-windsurf` | — | Windsurf | [Windsurf sign-in](https://docs.devin.ai/cli/enterprise/devin-auth) belongs to its client. No supported model-only connection verified. |
| `gitlab-duo-agent` | — | OAuth | Use `/login subscription gitlab` for Duo models with OPPi tools. [Headless Duo CLI](https://docs.gitlab.com/editor_extensions/security_considerations/) can auto-approve tools. |
| `google-ai-ultra` | Opt-in login | Plan login | [Direct login requires an eligible app](https://aistudio.google.com/docs/google-ai-plan-in-other-apps). Use the Antigravity bridge with its own allowances. |
| `local` | — | Local classifiers | No remote login. See loopback models above. The local classifier is separate. |
| `muse-code` | — | Device | `/login subscription meta` uses the official [Muse Code client](https://dev.meta.ai/docs/muse-code/subscriptions). |
| `openai-codex-device` | — | Device | Use `/login subscription codex --device` with your own registration. |
| `web` | — | Search engines | No general web login. See the explicit search connections above. |
| `xai-oauth` | — | Device | Use `/login account xai` with your own registration or `/login subscription grok` through the official CLI. |
| `zai-coding-plan` | — | OAuth | Upstream identifies as ZCode. Use `zai` with a [coding key](https://docs.z.ai/api-reference/introduction). |

Generated by `packages/pi-package/scripts/sync-pi-providers.mjs`. Run with `--check` and optionally `--omp <checkout>` to check the pinned upstream login IDs too.
