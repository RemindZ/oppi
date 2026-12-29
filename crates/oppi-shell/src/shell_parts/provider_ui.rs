use super::*;

pub(super) fn key_billing(id: &str) -> &'static str {
    use oppi_core::accounts;
    match id {
        _ if accounts::services::find(id).is_some() => {
            "Enable this optional tool for OPPi and workers. Separate API billing. Your chat model stays selected."
        }
        "meta" => "Pay-as-you-go Model API. For a Muse Code plan, use /login subscription meta.",
        "mistral" => {
            "Use the API allowance. Check your Mistral organization’s pay-as-you-go settings."
        }
        "kimi-coding" | "kimi-code-global" => {
            "Use a Kimi Code membership key. Choose China or global according to your plan."
        }
        "anthropic-aws" => {
            "Claude Platform on AWS key only. AWS Marketplace bills the selected workspace."
        }
        "anthropic" => {
            "Anthropic API billing. Linked credits can apply. Check your API spend limit."
        }
        "gitlab-duo" => {
            "Use a GitLab access token with API scope and Duo enabled in your organization."
        }
        "github-copilot" => {
            "Fine-grained GitHub token with Copilot Requests permission. Uses your Copilot plan."
        }
        "google" => "Gemini API billing is separate from Google AI plans.",
        "cline-pass" => "Existing accounts only. Cline says ClinePass ends on 15 January 2027.",
        "fireworks-nexus" => {
            "Use your Nexus fw_ key. Auto selects a model. Serverless charges or shared provider billing can apply."
        }
        "firepass" => "Use a Fire Pass key beginning with fpk_ for covered coding routes only.",
        "kilo" => "Uses the Kilo balance of the person or organization tied to the key.",
        "qwen-token-plan-individual" => "Use your individual Qwen Token Plan key from Qwen Cloud.",
        "qwen-token-plan-individual-cn" => {
            "Use an individual Token Plan key from Qianwen in mainland China."
        }
        "qwen-token-plan" => {
            "Use a team Token Plan key from Qwen Cloud. This spends the team allowance."
        }
        "qwen-token-plan-cn" => "Use a team Token Plan key from Qianwen in mainland China.",
        "opencode" => "Uses the OpenCode Zen balance.",
        "opencode-go" => "Uses OpenCode Go. Check plan overages in Console.",
        "openrouter" => "Uses OpenRouter credits. Set a limit on the key.",
        "radius" => "Uses the Radius gateway.",
        "stepfun" => "Global API billing. Choose stepfun-plan to use Step Plan credits.",
        "stepfun-cn" => "China API billing. Choose stepfun-plan-cn to use Step Plan credits.",
        "stepfun-plan" => "Uses global Step Plan credits with your platform.stepfun.ai key.",
        "stepfun-plan-cn" => "Uses China Step Plan credits with your platform.stepfun.com key.",
        "perplexity" => {
            "Uses the Perplexity Agent API balance. A Pro or Max website login is separate."
        }
        _ if PiProvider::find(id).is_some_and(|p| p.is_loopback()) => {
            "Sends a key to a loopback server. Check your server and upstream billing."
        }
        _ if AuthSource::SavedKey.plan(id).is_some() => {
            "Uses a plan key. Check the provider’s allowance and overage settings."
        }
        _ => "Check the provider’s billing settings and spend limits before use.",
    }
}

fn meridian_host_port() -> Option<(String, u16)> {
    base_url_host_port(&meridian_base_url())
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}

fn meridian_base_url_is_loopback() -> bool {
    meridian_host_port()
        .map(|(host, _)| is_loopback_host(&host))
        .unwrap_or(false)
}

fn tcp_reachable(host: &str, port: u16, timeout: Duration) -> bool {
    let Ok(addrs) = (host, port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

pub(super) fn meridian_reachable() -> bool {
    meridian_host_port()
        .map(|(host, port)| tcp_reachable(&host, port, Duration::from_millis(300)))
        .unwrap_or(false)
}

pub(super) fn wait_for_meridian(timeout: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if meridian_reachable() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    false
}

pub(super) fn meridian_start_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(command) = env::var_os("OPPI_MERIDIAN_COMMAND")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    {
        candidates.push(command);
    }
    let managed = managed_meridian_bin_path();
    if managed.exists() {
        candidates.push(managed);
    }
    let local = local_meridian_bin_path();
    if local.exists() {
        candidates.push(local);
    }
    candidates.push(PathBuf::from("meridian"));
    candidates
}

pub(super) fn spawn_meridian_command(command: &Path) -> Result<Child, String> {
    let (host, port) = meridian_host_port().unwrap_or_else(|| ("127.0.0.1".to_string(), 3456));
    let mut cmd = Command::new(command);
    cmd.env(
        "MERIDIAN_DEFAULT_AGENT",
        env::var("MERIDIAN_DEFAULT_AGENT").unwrap_or_else(|_| "pi".to_string()),
    )
    .env(
        "MERIDIAN_PASSTHROUGH",
        env::var("MERIDIAN_PASSTHROUGH").unwrap_or_else(|_| "1".to_string()),
    )
    .env("MERIDIAN_HOST", host)
    .env("MERIDIAN_PORT", port.to_string())
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    cmd.spawn().map_err(|error| format!("spawn: {error}"))
}

pub(super) fn meridian_status_panel() -> String {
    let reachable = meridian_reachable();
    format!(
        "Meridian Claude bridge\nbaseUrl: {}\nloopbackOnly: {}\nreachable: {}\nclaudeCodeAuth: /login subscription claude status\nmanagedBin: {} ({})\nlocalBin: {} ({})\nmanagedModule: {} ({})\npolicy: no hidden npx/proxy/credential-helper spawning. Install only after approval with /meridian install. Claude Code or Meridian handles account access.\nnext: If needed, use /meridian login, choose a model with /model and run /meridian start or /meridian use.",
        redacted_base_url_label(&meridian_base_url()),
        meridian_base_url_is_loopback(),
        if reachable { "yes" } else { "no" },
        format_path_for_display(&managed_meridian_bin_path()),
        if managed_meridian_bin_path().exists() {
            "installed"
        } else {
            "missing"
        },
        format_path_for_display(&local_meridian_bin_path()),
        if local_meridian_bin_path().exists() {
            "available"
        } else {
            "missing"
        },
        format_path_for_display(&managed_meridian_module_path()),
        if managed_meridian_module_path().exists() {
            "present"
        } else {
            "missing"
        },
    )
}

pub(super) fn meridian_provider_config(model: Option<&str>) -> OpenAiCompatibleConfig {
    with_default_reasoning_effort(OpenAiCompatibleConfig {
        flavor: DirectProviderFlavor::OpenAiCompatible,
        provider_id: None,
        model: model
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(MERIDIAN_DEFAULT_MODEL)
            .to_string(),
        base_url: Some(meridian_base_url()),
        api_key_env: Some(MERIDIAN_API_KEY_ENV.to_string()),
        auth_source: Default::default(),
        system_prompt: None,
        temperature: None,
        reasoning_effort: None,
        modes: ModelModes::default(),
        max_output_tokens: None,
        stream: true,
    })
}

pub(super) fn provider_uses_meridian_placeholder(config: &OpenAiCompatibleConfig) -> bool {
    config.api_key_env.as_deref() == Some(MERIDIAN_API_KEY_ENV)
        && config
            .base_url
            .as_deref()
            .and_then(base_url_host_port)
            .is_some_and(|(host, _)| is_loopback_host(&host))
}

pub(super) fn redacted_base_url_label(raw: &str) -> String {
    let value = raw.trim();
    if value.is_empty() {
        return "default OpenAI-compatible endpoint".to_string();
    }
    let (scheme, rest) = value
        .split_once("://")
        .map(|(scheme, rest)| (format!("{scheme}://"), rest))
        .unwrap_or_else(|| (String::new(), value));
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(rest)
        .rsplit('@')
        .next()
        .unwrap_or(rest);
    format!("{scheme}{host}")
}

fn destination_label(config: &OpenAiCompatibleConfig) -> String {
    if let Some(url) = &config.base_url {
        return redacted_base_url_label(url);
    }
    match oppi_core::accounts::check_destination(config.flavor, &config.auth_source, &config.model)
    {
        Ok(Some(label)) => label,
        Err(advice) => format!("Unavailable · {advice}"),
        Ok(None) => match config.flavor {
            DirectProviderFlavor::OpenAiCompatible => {
                "OPPI_OPENAI_BASE_URL or https://api.openai.com/v1"
            }
            DirectProviderFlavor::OpenAiCodex => {
                "OPPI_OPENAI_CODEX_BASE_URL or https://chatgpt.com/backend-api"
            }
            DirectProviderFlavor::GitHubCopilot => "GitHub Copilot",
            DirectProviderFlavor::Google => GEMINI_BASE_URL,
            DirectProviderFlavor::Kiro => "Kiro CLI",
            DirectProviderFlavor::Catalog(_) => "Catalog endpoint",
        }
        .into(),
    }
}

pub(super) fn provider_status_panel(
    provider: &ProviderConfig,
    models: &[ModelRef],
    session: &ShellSession,
) -> String {
    match provider {
        ProviderConfig::Disconnected => DISCONNECTED.into(),
        ProviderConfig::Mock => format!(
            "provider: {MOCK_PROVIDER_DISPLAY_LABEL}\nauth: not required\nliveCalls: none\nselectedModel: {}\nregisteredModels: {}\n{}",
            session
                .selected_model
                .as_deref()
                .map(display_model_id)
                .unwrap_or(MOCK_MODEL_DISPLAY_LABEL),
            models.len(),
            format_role_profiles(
                &session.role_models,
                session
                    .selected_model
                    .as_deref()
                    .or(current_provider_model(provider)),
            )
        ),
        ProviderConfig::OpenAiCompatible(config) => {
            let auth_env = provider_api_key_env(config);
            let auth_status = provider_auth_status_label(config);
            let provider_label = provider_name(provider);
            let login_hint = match config.flavor {
                DirectProviderFlavor::Kiro => "Use /login subscription kiro to connect Kiro CLI.",
                _ if !config.auth_source.is_environment() => {
                    "Use /login to switch profiles and /login manage to renew or remove a saved connection."
                }
                DirectProviderFlavor::OpenAiCompatible => {
                    "/login api openai env <ENV>, /login subscription codex, /login subscription copilot, or /login subscription claude"
                }
                DirectProviderFlavor::OpenAiCodex => {
                    "Use /login account openai for ChatGPT or /login subscription codex for an existing Codex connection."
                }
                DirectProviderFlavor::GitHubCopilot => {
                    "Use /login subscription copilot-cli with the official client. Direct login supports a fine-grained GitHub token or OPPI_GITHUB_CLIENT_ID."
                }
                DirectProviderFlavor::Google => {
                    "/login api gemini uses GEMINI_API_KEY or GOOGLE_API_KEY"
                }
                DirectProviderFlavor::Catalog(_) => {
                    "Set the listed variable before launching OPPi. Choose models with /model."
                }
            };
            format!(
                "provider: {provider_label}\nmodel: {}\nselectedModel: {}\nbaseUrl: {}\nauth: {} ({})\nstream: {}{}{}{}\nregisteredModels: {}\nliveCalls: none for status/validate; /provider smoke is the explicit live call\ndiagnostics: secrets redacted; only env-reference names, auth-store labels, and endpoint hosts are shown\nlogin: {login_hint}\n{}",
                config.model,
                session
                    .selected_model
                    .as_deref()
                    .unwrap_or(config.model.as_str()),
                destination_label(config),
                auth_env,
                auth_status,
                config.stream,
                config
                    .reasoning_effort
                    .as_ref()
                    .map(|value| format!("\nreasoningEffort: {value}"))
                    .unwrap_or_default(),
                config
                    .max_output_tokens
                    .map(|value| format!("\nmaxOutputTokens: {value}"))
                    .unwrap_or_default(),
                config
                    .temperature
                    .map(|value| format!("\ntemperature: {value}"))
                    .unwrap_or_default(),
                models.len(),
                format_role_profiles(
                    &session.role_models,
                    session
                        .selected_model
                        .as_deref()
                        .or(current_provider_model(provider)),
                )
            )
        }
    }
}

pub(super) fn provider_validation_panel(provider: &ProviderConfig) -> String {
    match provider {
        ProviderConfig::Disconnected => DISCONNECTED.into(),
        ProviderConfig::Mock => {
            "provider validation: mock provider ready; no credentials, network, or live calls used"
                .to_string()
        }
        ProviderConfig::OpenAiCompatible(config) => {
            let auth_env = provider_api_key_env(config);
            let auth_status = provider_auth_status_label(config);
            let provider_label = provider_name(provider);
            let auth_guidance = match config.flavor {
                DirectProviderFlavor::Kiro => {
                    "Kiro CLI owns the sign-in. Check credits and overages in Kiro."
                }
                _ if !config.auth_source.is_environment() => {
                    "Only the selected credential source is used. Use /login to change it."
                }
                DirectProviderFlavor::OpenAiCompatible => {
                    "API/env auth: use `/login api openai env <ENV>`, or use subscription routes for Codex/Copilot/Claude"
                }
                DirectProviderFlavor::OpenAiCodex => {
                    "Codex auth: use `/login subscription codex [--force]`; tokens stay in the protected auth store"
                }
                DirectProviderFlavor::GitHubCopilot => {
                    "Use /login copilot for plans and keys or /login account github-copilot work --enterprise company.ghe.com for a separate enterprise login."
                }
                DirectProviderFlavor::Google => {
                    "Gemini uses the Google AI Studio API. Keys stay in your environment. Use /login api gemini."
                }
                DirectProviderFlavor::Catalog(_) => {
                    "The API destination and credential variable are fixed for this provider."
                }
            };
            format!(
                "provider validation: {}\nprovider: {provider_label}\nmodel: {}\nbaseUrl: {}\nauth: {} ({})\nliveCalls: none during validation\n{auth_guidance}\nsmoke: run /provider smoke to make an explicit redacted live provider call",
                if provider_local_validation_ready(provider) {
                    "ready"
                } else {
                    "blocked"
                },
                config.model,
                destination_label(config),
                auth_env,
                auth_status
            )
        }
    }
}

pub(super) fn provider_local_validation_ready(provider: &ProviderConfig) -> bool {
    match provider {
        ProviderConfig::Disconnected => false,
        ProviderConfig::Mock => true,
        ProviderConfig::OpenAiCompatible(config) => {
            !config.model.trim().is_empty() && provider_setup_advice(provider).is_none()
        }
    }
}

pub(super) fn provider_for_role_config(
    provider: &ProviderConfig,
    role_models: &BTreeMap<String, String>,
    role: Option<&str>,
) -> ProviderConfig {
    provider_for_role_config_with_complexity(provider, role_models, role, false)
}

pub(super) fn provider_for_role_config_with_complexity(
    provider: &ProviderConfig,
    role_models: &BTreeMap<String, String>,
    role: Option<&str>,
    promote_complex_subagent: bool,
) -> ProviderConfig {
    let Some(role) = role.and_then(normalize_role) else {
        return provider.clone();
    };
    let explicit_model = role_models.get(role).cloned();
    let model = explicit_model.clone().or_else(|| {
        default_model_for_role(provider, role, promote_complex_subagent).map(str::to_string)
    });
    let Some(model) = model else {
        return provider.clone();
    };
    match provider {
        ProviderConfig::Mock | ProviderConfig::Disconnected => provider.clone(),
        ProviderConfig::OpenAiCompatible(config) => {
            let mut config = config.clone();
            config.model = model.clone();
            if explicit_model.is_none() {
                config.reasoning_effort =
                    default_effort_for_role_model(provider, role, &model, promote_complex_subagent);
            }
            if role == "subagent" {
                config.modes.fast = Some(false);
            }
            if config.model != current_provider_model(provider).unwrap_or_default()
                || role == "subagent"
            {
                let mut selected = ProviderConfig::OpenAiCompatible(config);
                if role == "subagent"
                    && current_effort_level_for_provider(&selected) == ThinkingLevel::Persistent
                {
                    set_provider_effort_level(&mut selected, ThinkingLevel::High);
                }
                reconcile_model_modes(&mut selected);
                return selected;
            }
            ProviderConfig::OpenAiCompatible(config)
        }
    }
}

pub(super) fn default_model_for_role(
    provider: &ProviderConfig,
    role: &str,
    promote_complex_subagent: bool,
) -> Option<&'static str> {
    let role = normalize_role(role)?;
    if role != "subagent" {
        return None;
    }
    let strong_role = promote_complex_subagent;
    match provider {
        ProviderConfig::Mock | ProviderConfig::Disconnected => None,
        ProviderConfig::OpenAiCompatible(config)
            if provider_uses_meridian_placeholder(config)
                || (config.flavor == DirectProviderFlavor::OpenAiCompatible
                    && is_anthropic_like_model(provider, &config.model)) =>
        {
            Some(if strong_role {
                CLAUDE_MAIN_DEFAULT_MODEL
            } else {
                CLAUDE_CODING_SUBAGENT_DEFAULT_MODEL
            })
        }
        ProviderConfig::OpenAiCompatible(config)
            if config.flavor == DirectProviderFlavor::OpenAiCompatible
                && (config.base_url.is_none() || config.model.starts_with("gpt-")) =>
        {
            Some(if strong_role {
                GPT_MAIN_DEFAULT_MODEL
            } else {
                GPT_CODING_SUBAGENT_DEFAULT_MODEL
            })
        }
        ProviderConfig::OpenAiCompatible(_) => None,
    }
}

fn default_effort_for_role_model(
    provider: &ProviderConfig,
    role: &str,
    model: &str,
    promote_complex_subagent: bool,
) -> Option<String> {
    let role = normalize_role(role)?;
    let role_provider = provider_with_model(provider, model)?;
    let level = if is_anthropic_like_model(&role_provider, model)
        || (role == "subagent" && !promote_complex_subagent)
    {
        ThinkingLevel::High
    } else if model == GPT_MAIN_DEFAULT_MODEL {
        ThinkingLevel::XHigh
    } else {
        recommended_effort_level_for_provider(&role_provider)
    };
    if level == ThinkingLevel::Off
        || !allowed_effort_levels_for_model(&role_provider, model).contains(&level)
    {
        None
    } else {
        Some(level.as_str().to_string())
    }
}

fn provider_with_model(provider: &ProviderConfig, model: &str) -> Option<ProviderConfig> {
    match provider {
        ProviderConfig::Mock | ProviderConfig::Disconnected => None,
        ProviderConfig::OpenAiCompatible(config) => {
            let mut config = config.clone();
            config.model = model.to_string();
            Some(ProviderConfig::OpenAiCompatible(config))
        }
    }
}

pub(super) fn complex_subagent_task(task: &str) -> bool {
    let lower = task.to_ascii_lowercase();
    let word_count = lower.split_whitespace().count();
    word_count >= 48
        || lower.len() >= 280
        || [
            "multi-file",
            "multiple files",
            "whole codebase",
            "architecture",
            "refactor",
            "migration",
            "complex",
            "lengthy",
            "deep",
            "audit",
            "plan",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
}

pub(super) fn provider_policy_text() -> &'static str {
    "provider policy: /login selects accounts and API keys. Use /model for OPPi models. Codex and Copilot keep sign-in tokens in protected storage. Claude Code, Antigravity, Muse Code, Kimi Code and Grok can work inside OPPi. The official clients keep their credentials. OPPi controls project tools and permissions. OPPi must not spawn Meridian or install packages implicitly. /provider validate is local and /provider smoke makes a live model call."
}

pub(super) fn anthropic_provider_evaluation() -> &'static str {
    "Claude.ai · /login subscription claude keeps you in OPPi and uses Claude Code for model requests. /login subscription claude status checks the sign-in method. Anthropic API · /login api anthropic uses ANTHROPIC_API_KEY with OPPi tools. The optional managed Meridian bridge is separate. Use /meridian status."
}

pub(super) fn normalize_role(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "planner" | "plan" | "planning" => Some("planner"),
        "thinking" | "thinker" | "think" => Some("thinking"),
        "reviewer" | "review" | "audit" => Some("reviewer"),
        "orchestrator" | "orchestration" | "orchestrate" => Some("orchestrator"),
        "executor" | "execute" | "coding" | "coder" => Some("executor"),
        "subagent" | "subagents" | "agent" | "agents" => Some("subagent"),
        _ => None,
    }
}

pub(super) fn role_usage() -> &'static str {
    "usage: /model role <planner|thinking|reviewer|orchestrator|executor|subagent> <model-id|inherit>"
}

pub(super) fn role_for_command(command: &str) -> &'static str {
    match command {
        "/review" | "/audit" => "reviewer",
        "/init" => "planner",
        "/independent" => "orchestrator",
        "/bug-report" | "/feature-request" => "planner",
        _ => "executor",
    }
}

pub(super) fn format_suggestion_summary(suggestion: &SuggestedNextMessage) -> String {
    format!(
        "suggest-next: {}\nconfidence: {}%\nuse: Tab in suggestion dock, or /suggest-next clear",
        suggestion.message,
        (suggestion.confidence * 100.0).round() as u32
    )
}

pub(super) fn format_suggestion_debug(suggestion: &SuggestedNextMessage) -> String {
    let reason = suggestion
        .reason
        .as_deref()
        .filter(|reason| !reason.trim().is_empty())
        .unwrap_or("not provided");
    format!(
        "suggest-next debug:\nmessage: {}\nconfidence: {:.2}\nreason: {}",
        suggestion.message, suggestion.confidence, reason
    )
}

pub(super) fn usage_source_label(source: &str) -> String {
    AuthSource::parse(source)
        .map(|s| s.display_label())
        .unwrap_or_else(|_| source.to_string())
}

pub(super) fn account_details(provider: &ProviderConfig) -> Vec<(String, String)> {
    let id = provider_name(provider);
    let source = provider.auth_source();
    let mut fields = Vec::new();
    if let Some(target) = oppi_core::accounts::billing_target(id, source) {
        fields.push(("Destination".into(), target));
    }
    let billing = match (id, source) {
        ("mock", _) => "Local simulation",
        ("openai-codex", _) | ("openai", AuthSource::Account(_)) => {
            "ChatGPT plan · https://chatgpt.com/settings/usage"
        }
        ("openrouter", _) => "OpenRouter credits",
        ("opencode-go", _) => "OpenCode Go · check overages in Console",
        ("opencode", _) => "OpenCode Zen balance",
        ("radius", _) => "Radius gateway",
        ("github-copilot", AuthSource::Bridge) => "Copilot plan · check paid usage on GitHub",
        ("gitlab-duo", AuthSource::Bridge) => "GitLab.com · Duo credits via glab",
        ("github-copilot" | "gitlab-duo" | "otari", _) => "",
        ("anthropic", AuthSource::Bridge | AuthSource::BridgeProfile(_)) => {
            "Claude.ai · check extra usage in Claude Code"
        }
        ("google", AuthSource::Bridge) => "Antigravity · AI credit overages off",
        ("kiro", AuthSource::Bridge) => "Kiro CLI · check credits and overages in Kiro",
        ("anthropic", _) => "Claude Console · check credits and spend limits",
        (id, _) if PiProvider::find(id).is_some_and(|p| p.is_loopback()) => {
            "Check the local server’s upstream charges"
        }
        _ => source
            .plan(id)
            .unwrap_or("API billing · check your provider’s spend limit"),
    };
    if !billing.is_empty() {
        fields.push(("Billing".into(), billing.into()));
    }
    for (s, src) in oppi_core::accounts::services::active() {
        fields.push((
            s.role().into(),
            format!("{} · {} · separate API billing", s.id, src.display_label()),
        ));
    }
    fields
}

pub(super) fn format_usage_panel(session: &ShellSession, provider: &ProviderConfig) -> String {
    let model = session
        .session_model(provider)
        .map(display_model_id)
        .unwrap_or("none");
    let todos_total = session.todo_state.todos.len();
    let todos_active = session
        .todo_state
        .todos
        .iter()
        .filter(|todo| !matches!(todo.status.as_str(), "completed" | "cancelled"))
        .count();
    let suggestion = session
        .suggestion
        .as_ref()
        .map(|suggestion| format!("{}%", (suggestion.confidence * 100.0).round() as u32))
        .unwrap_or_else(|| "none".to_string());
    let usage = &session.usage_state;
    let context = usage.context_footer_label();
    let memory = session
        .memory_status
        .as_ref()
        .map(|status| {
            format!(
                "{} backend={} scope={} memories={}",
                if status.enabled {
                    "enabled"
                } else {
                    "disabled"
                },
                status.backend,
                status.scope,
                status.memory_count
            )
        })
        .unwrap_or_else(|| "unknown".to_string());
    let footer = usage
        .weekly_footer_label()
        .map(|weekly| {
            format!(
                "{} · {} · {}",
                usage.session_footer_label(),
                weekly,
                context
            )
        })
        .unwrap_or_else(|| format!("{} · {}", usage.session_footer_label(), context));
    let speed = if fast_status(provider).0 {
        let comparison = FastRates::current(session, provider)
            .map(FastRates::summary)
            .unwrap_or_else(|| "Fast rate unverified. Check /fast status.".into());
        format!("\nSpeed  {} · {comparison}", speed_label(provider))
    } else {
        String::new()
    };
    let mut connection = format!("\nConnection  {}", provider.connection_label());
    for (name, value) in account_details(provider) {
        connection.push_str(&format!("\n{name}  {value}"));
    }
    for ((id, source, model), receipt) in &usage.by_model {
        let source = usage_source_label(source);
        connection.push_str(&format!("\n{id} · {source} · {model}  {}", receipt.line()));
    }
    format!(
        "usage/status:\nprovider: {}{connection}\nmodel: {}{speed}\nthread: {}\npermission: {} ({})\nsession tokens: total={} input={} output={} providerCalls={}\ncontext: {}\n{}\nfooter: {}\nmemory: {}\ngoal: {}\ntodos: {}/{} active\nqueued follow-ups: {}\nqueued steering: {}\nsuggestion: {}",
        display_provider_id(provider),
        model,
        session.thread_id,
        session.permission_mode.as_str(),
        session.permission_mode_source,
        usage.session.total_tokens,
        usage.session.input_tokens,
        usage.session.output_tokens,
        usage.session.provider_calls,
        context,
        if codex_usage_provider_config(provider).is_some()
            || usage.live_limits.is_some()
            || usage.live_error.is_some()
        {
            usage.panel_limits_line()
        } else if let Some(api) = &usage.api_limits {
            api.clone()
        } else if provider_name(provider) == "anthropic" && provider.bridge().is_none() {
            "Claude API · check credits and spend limits in Console".into()
        } else {
            "Account balance and limits are managed by the provider.".into()
        },
        footer,
        memory,
        session.goal_status_label(),
        todos_active,
        todos_total,
        session.follow_up_queue.len(),
        session.steering_queue.len(),
        suggestion,
    )
}

pub(super) fn format_role_profiles(
    role_models: &BTreeMap<String, String>,
    session_model: Option<&str>,
) -> String {
    let inherited = session_model.unwrap_or("session model");
    let mut lines = vec!["roleModels:".to_string()];
    for role in ROLE_NAMES {
        let model = role_models
            .get(role)
            .map(String::as_str)
            .unwrap_or(inherited);
        let model = display_model_id(model);
        let suffix = if role_models.contains_key(role) {
            ""
        } else {
            " (inherit)"
        };
        lines.push(format!("  {role}: {model}{suffix}"));
    }
    lines.join("\n")
}

pub(super) fn parse_models_command_args(args: &str) -> (bool, String) {
    let mut show_all = false;
    let mut filter = Vec::<&str>::new();
    for part in args.split_whitespace() {
        match part {
            "--all" | "-a" => show_all = true,
            _ => filter.push(part),
        }
    }
    (show_all, filter.join(" "))
}

pub(super) fn filter_models(models: &[ModelRef], filter: &str) -> Vec<ModelRef> {
    let needle = filter.trim().to_ascii_lowercase();
    models
        .iter()
        .filter(|model| {
            needle.is_empty()
                || model.id.to_ascii_lowercase().contains(&needle)
                || model.provider.to_ascii_lowercase().contains(&needle)
                || model.display_name.to_ascii_lowercase().contains(&needle)
                || model
                    .role
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains(&needle)
        })
        .cloned()
        .collect()
}

#[cfg(test)]
pub(super) fn format_model_list(
    models: &[ModelRef],
    selected: Option<&str>,
    filter: &str,
    role_models: &BTreeMap<String, String>,
) -> String {
    format_model_list_with_diagnostics(models, selected, filter, role_models, &[])
}

pub(super) fn format_model_list_with_diagnostics(
    models: &[ModelRef],
    selected: Option<&str>,
    filter: &str,
    role_models: &BTreeMap<String, String>,
    diagnostics: &[String],
) -> String {
    let filtered = filter_models(models, filter);
    let mut lines = vec![format!(
        "models: {}{}",
        filtered.len(),
        if filter.trim().is_empty() {
            String::new()
        } else {
            format!(" filtered by {:?}", filter.trim())
        }
    )];
    if filtered.is_empty() {
        lines.push("  none".to_string());
    } else {
        for model in filtered {
            let marker = if selected == Some(model.id.as_str()) {
                "*"
            } else {
                " "
            };
            let role = model
                .role
                .map(|role| format!(" role={role}"))
                .unwrap_or_default();
            let display = if model.display_name != model.id {
                format!(" ({})", model.display_name)
            } else {
                String::new()
            };
            lines.push(format!(
                "{marker} {}{} [{}]{}",
                model.id, display, model.provider, role
            ));
        }
    }
    lines.push(format_role_profiles(role_models, selected));
    if !diagnostics.is_empty() {
        lines.push("diagnostics:".to_string());
        for diagnostic in diagnostics {
            lines.push(format!("  - {diagnostic}"));
        }
    }
    lines.join("\n")
}

fn format_scoped_models(session: &ShellSession, provider: &ProviderConfig) -> String {
    let catalog = native_model_ids_for_provider(provider);
    let resolved = scoped_model_ids_for_provider(session, provider);
    let mut lines = vec!["scoped models:".to_string()];
    if session.scoped_model_ids.is_empty() {
        lines.push("  all current provider models (no scope configured)".to_string());
    } else {
        lines.push(format!(
            "  patterns: {}",
            session.scoped_model_ids.join(", ")
        ));
        if resolved.is_empty() {
            lines.push("  resolved: none for current provider".to_string());
        } else {
            lines.push(format!("  resolved: {}", resolved.join(", ")));
        }
    }
    lines.push(format!("  current provider: {}", provider_name(provider)));
    lines.push(format!("  available: {}", catalog.join(", ")));
    lines.push("usage: /scoped-models enable <model|provider/model|glob>, /scoped-models disable <pattern>, /scoped-models clear".to_string());
    lines.join("\n")
}

pub(super) fn format_scoped_models_from_registry(
    provider: &ProviderConfig,
    registry: &ModelRegistryListResult,
) -> String {
    let resolved = scoped_model_refs_from_registry(provider, registry)
        .into_iter()
        .map(|model| model.id.clone())
        .collect::<Vec<_>>();
    let mut lines = vec!["scoped models:".to_string()];
    if registry.scope.is_empty() {
        lines.push("  all current provider models (no scope configured)".to_string());
    } else {
        lines.push(format!("  patterns: {}", registry.scope.join(", ")));
        if resolved.is_empty() {
            lines.push("  resolved: none for current provider".to_string());
        } else {
            lines.push(format!("  resolved: {}", resolved.join(", ")));
        }
    }
    lines.push(format!("  current provider: {}", registry.provider));
    lines.push(format!(
        "  registry: {}",
        registry
            .items
            .iter()
            .map(format_model_ref_for_scoped_registry)
            .collect::<Vec<_>>()
            .join(", ")
    ));
    if !registry.diagnostics.is_empty() {
        lines.push("diagnostics:".to_string());
        for diagnostic in &registry.diagnostics {
            lines.push(format!("  - {}", diagnostic.message));
        }
    }
    lines.push("usage: /scoped-models enable <model|provider/model|glob>, /scoped-models disable <pattern>, /scoped-models clear".to_string());
    lines.join("\n").replace(
        &format!("current provider: {}", registry.provider),
        &format!("current provider: {}", provider_name(provider)),
    )
}

fn scoped_model_refs_from_registry<'a>(
    provider: &ProviderConfig,
    registry: &'a ModelRegistryListResult,
) -> Vec<&'a ModelRef> {
    if registry.scope.is_empty() {
        return Vec::new();
    }
    let mut seen = BTreeSet::<String>::new();
    let mut out = Vec::new();
    for pattern in &registry.scope {
        for model in &registry.items {
            if model_matches_scope_pattern(provider, &model.id, pattern)
                && seen.insert(model.id.clone())
            {
                out.push(model);
            }
        }
    }
    out
}

fn format_model_ref_for_scoped_registry(model: &ModelRef) -> String {
    if model.display_name != model.id {
        format!("{} ({})", model.id, model.display_name)
    } else {
        model.id.clone()
    }
}

#[cfg(test)]
pub(super) fn format_thread_tree(threads: &[Thread], active_thread_id: &str) -> String {
    format_thread_tree_with_folded(threads, active_thread_id, &BTreeSet::new())
}

pub(super) fn format_thread_tree_with_filter(
    threads: &[Thread],
    active_thread_id: &str,
    folded_threads: &BTreeSet<String>,
    filter_mode: TreeFilterMode,
) -> String {
    let filtered = threads
        .iter()
        .filter(|thread| tree_thread_visible(thread, active_thread_id, filter_mode))
        .cloned()
        .collect::<Vec<_>>();
    let tree = format_thread_tree_with_folded(&filtered, active_thread_id, folded_threads);
    tree.replacen(
        "threads:",
        &format!("threads:\nfilter: {}", filter_mode.as_str()),
        1,
    )
}

pub(super) fn tree_thread_visible(
    thread: &Thread,
    active_thread_id: &str,
    filter_mode: TreeFilterMode,
) -> bool {
    if thread.id == active_thread_id {
        return true;
    }
    match filter_mode {
        TreeFilterMode::All => true,
        TreeFilterMode::LabeledOnly => thread
            .title
            .as_deref()
            .is_some_and(|title| !title.trim().is_empty()),
        TreeFilterMode::Default | TreeFilterMode::NoTools | TreeFilterMode::UserOnly => {
            thread.status != ThreadStatus::Archived
        }
    }
}

pub(super) fn format_thread_tree_with_folded(
    threads: &[Thread],
    active_thread_id: &str,
    folded_threads: &BTreeSet<String>,
) -> String {
    let mut children: BTreeMap<Option<String>, Vec<&Thread>> = BTreeMap::new();
    for thread in threads {
        children
            .entry(thread.forked_from.clone())
            .or_default()
            .push(thread);
    }
    for group in children.values_mut() {
        group.sort_by(|left, right| left.id.cmp(&right.id));
    }
    let mut lines = vec!["threads:".to_string()];
    let mut visited = BTreeMap::<String, bool>::new();
    fn mark_descendants(
        thread: &Thread,
        children: &BTreeMap<Option<String>, Vec<&Thread>>,
        visited: &mut BTreeMap<String, bool>,
    ) {
        if let Some(kids) = children.get(&Some(thread.id.clone())) {
            for child in kids {
                visited.insert(child.id.clone(), true);
                mark_descendants(child, children, visited);
            }
        }
    }
    fn render(
        thread: &Thread,
        children: &BTreeMap<Option<String>, Vec<&Thread>>,
        active_thread_id: &str,
        depth: usize,
        lines: &mut Vec<String>,
        visited: &mut BTreeMap<String, bool>,
        folded_threads: &BTreeSet<String>,
    ) {
        if visited.insert(thread.id.clone(), true).is_some() {
            return;
        }
        let marker = if thread.id == active_thread_id {
            "*"
        } else {
            " "
        };
        let title = thread.title.as_deref().unwrap_or("untitled");
        let fork = thread
            .forked_from
            .as_deref()
            .map(|parent| format!(" forkedFrom={parent}"))
            .unwrap_or_default();
        let archived = if thread.status == ThreadStatus::Archived {
            " [archived]"
        } else {
            ""
        };
        let child_count = children
            .get(&Some(thread.id.clone()))
            .map(Vec::len)
            .unwrap_or(0);
        let fold = if child_count > 0 && folded_threads.contains(&thread.id) {
            format!(" [+{child_count}]")
        } else if child_count > 0 {
            " [-]".to_string()
        } else {
            String::new()
        };
        lines.push(format!(
            "{}{} {}{} — {}{}{}",
            "  ".repeat(depth),
            marker,
            thread.id,
            fold,
            title,
            archived,
            fork
        ));
        if folded_threads.contains(&thread.id) {
            mark_descendants(thread, children, visited);
        } else if let Some(kids) = children.get(&Some(thread.id.clone())) {
            for child in kids {
                render(
                    child,
                    children,
                    active_thread_id,
                    depth + 1,
                    lines,
                    visited,
                    folded_threads,
                );
            }
        }
    }
    if let Some(roots) = children.get(&None) {
        for root in roots {
            render(
                root,
                &children,
                active_thread_id,
                0,
                &mut lines,
                &mut visited,
                folded_threads,
            );
        }
    }
    for thread in threads {
        if !visited.contains_key(&thread.id) {
            render(
                thread,
                &children,
                active_thread_id,
                0,
                &mut lines,
                &mut visited,
                folded_threads,
            );
        }
    }
    if threads.is_empty() {
        lines.push("  none".to_string());
    }
    lines.join("\n")
}

pub(super) fn exit_resume_command(thread_id: &str) -> String {
    if cfg!(windows)
        && env::var("OPPI_NATIVE_LAUNCHER").as_deref() != Ok("1")
        && let Ok(exe) = env::current_exe()
        && exe
            .file_stem()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("oppi"))
    {
        let path = exe.display().to_string().replace('\'', "''");
        return format!("& '{path}' --resume '{}'", thread_id.replace('\'', "''"));
    }
    format!("oppi resume {thread_id}")
}

pub(super) fn same_project_cwd(left: &str, right: &str) -> bool {
    let normalize = |value: &str| value.trim().replace('\\', "/");
    let left = normalize(left);
    let right = normalize(right);
    if cfg!(windows) {
        left.eq_ignore_ascii_case(&right)
    } else {
        left == right
    }
}

pub(super) fn format_resume_session_list(
    threads: &[Thread],
    active_thread_id: &str,
    cwd: &str,
    folded_threads: &BTreeSet<String>,
) -> String {
    let project_threads: Vec<Thread> = threads
        .iter()
        .filter(|thread| same_project_cwd(&thread.project.cwd, cwd))
        .cloned()
        .collect();
    let tree = format_thread_tree_with_folded(&project_threads, active_thread_id, folded_threads)
        .replacen("threads:", "recent sessions in this project:", 1);
    let current_thread = if active_thread_id.is_empty() {
        "current thread: none".to_string()
    } else {
        format!("current thread: {active_thread_id}")
    };
    let command = exit_resume_command("<thread-id>");
    format!("{current_thread}\n{tree}\nnote: use /resume <thread-id> or {command}")
}

pub(super) fn normalize_theme_name(raw: &str) -> Option<String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "oppi-cyan-dark" => Some("oppi-cyan".to_string()),
        "oppi" | "oppi-cyan" | "oppi-cyan-light" | "dark" | "light" | "plain" => {
            Some(raw.trim().to_ascii_lowercase())
        }
        _ => None,
    }
}

pub(super) fn load_theme_file() -> Result<Option<String>, String> {
    let path = env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".oppi")
        .join("theme.txt");
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    let theme = raw.lines().next().unwrap_or_default().trim();
    if theme.is_empty() {
        return Ok(None);
    }
    Ok(Some(theme.to_string()))
}

pub(super) fn loaded_shell_theme_from_load_result(
    value: &Value,
    requested_name: &str,
) -> Result<LoadedShellTheme, String> {
    let theme = value.get("theme").cloned().unwrap_or_else(|| json!({}));
    let name = theme
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(requested_name.trim())
        .to_string();
    let source = theme
        .get("source")
        .and_then(Value::as_str)
        .filter(|source| !source.trim().is_empty())
        .unwrap_or("custom")
        .to_string();
    let colors = value
        .get("colors")
        .cloned()
        .ok_or_else(|| "theme/load returned no colors".to_string())?;
    let export = value
        .get("export")
        .filter(|export| !export.is_null())
        .cloned();
    let line_tokens = line_theme_tokens_from_pi_theme_values(&colors)?;
    Ok(LoadedShellTheme {
        name,
        source,
        colors,
        export,
        line_tokens,
    })
}

pub(super) fn normalize_prompt_variant(raw: &str) -> Option<String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => Some("off".to_string()),
        "a" | "promptname_a" | "prompt-name-a" => Some("a".to_string()),
        "b" | "promptname_b" | "prompt-name-b" => Some("b".to_string()),
        "caveman" => Some("caveman".to_string()),
        _ => None,
    }
}

pub(super) fn prompt_variant_append(variant: &str) -> Option<String> {
    match variant {
        "a" => Some("Prompt variant A: be concise, autonomy-forward, and explicit about OPPi safety surfaces.".to_string()),
        "b" => Some("Prompt variant B: use a more deliberate planning cadence and preserve visible task state.".to_string()),
        "caveman" => Some("Caveman variant: short words, direct actions, no fluff; still follow OPPi safety rules.".to_string()),
        _ => None,
    }
}

pub(super) fn project_instructions(cwd: &str) -> Result<Option<String>, String> {
    const LIMIT: usize = 32_000;
    let path = Path::new(cwd).join("AGENTS.md");
    match fs::symlink_metadata(&path) {
        Ok(meta) if !meta.file_type().is_file() => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("inspect AGENTS.md: {error}")),
        _ => {}
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .and_then(|file| file.take(LIMIT as u64 + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("read AGENTS.md: {error}"))?;
    let truncated = bytes.len() > LIMIT;
    bytes.truncate(LIMIT);
    let mut content = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        content.push_str("\n[AGENTS.md truncated. Read the rest with read_file if needed.]");
    }
    Ok(Some(content))
}

pub(super) fn command_profile(profile: Option<&str>, variant: &str) -> Option<String> {
    let (base, a, b) = match profile? {
        "review" => (
            include_str!("../../../../systemprompts/review/codex-review-system-append.md"),
            include_str!(
                "../../../../systemprompts/experiments/promptname_a/review-system-append.md"
            ),
            include_str!(
                "../../../../systemprompts/experiments/promptname_b/review-system-append.md"
            ),
        ),
        "audit" => (
            include_str!("../../../../systemprompts/audit/codebase-audit-system-append.md"),
            include_str!(
                "../../../../systemprompts/experiments/promptname_a/review-audit-system-append.md"
            ),
            include_str!(
                "../../../../systemprompts/experiments/promptname_b/review-audit-system-append.md"
            ),
        ),
        _ => return None,
    };
    Some(match variant {
        "a" => format!("{base}\n\n{a}"),
        "b" | "caveman" => format!("{base}\n\n{b}"),
        _ => base.to_string(),
    })
}

pub(super) fn command_prepare_params_json(
    thread_id: &str,
    command: &str,
    args: &str,
    role: &str,
    role_model: Option<String>,
    role_effort: Option<String>,
    prompt_variant_append: Option<String>,
) -> Value {
    json!({
        "threadId": thread_id,
        "command": command.trim_start_matches('/'),
        "args": args,
        "context": {
            "role": role,
            "roleModel": role_model,
            "roleEffort": role_effort,
        },
        "promptVariantAppend": prompt_variant_append,
    })
}

pub(super) fn is_command_prepare_unknown_error(error: &str) -> bool {
    error.contains("command_prepare_unknown") || error.contains("prompt_template_not_found")
}

pub(super) fn theme_load_params_json(thread_id: &str, name: &str) -> Value {
    json!({
        "threadId": thread_id,
        "name": name.trim(),
    })
}

pub(super) fn debug_bundle_params(thread_id: &str) -> Value {
    json!({
        "threadId": thread_id,
    })
}

fn prompt_variant_feature_routing_append(variant: &str) -> Option<&'static str> {
    match variant {
        "a" => Some(OPPI_FEATURE_ROUTING_VARIANT_A_APPEND),
        "b" | "caveman" => Some(OPPI_FEATURE_ROUTING_VARIANT_B_APPEND),
        _ => None,
    }
}

pub(super) fn apply_feature_routing_to_provider(provider: &mut Value, variant: &str) {
    append_system_prompt_to_provider_once(
        provider,
        "OPPi feature routing",
        OPPI_FEATURE_ROUTING_SYSTEM_APPEND,
    );
    if let Some(append) = prompt_variant_feature_routing_append(variant) {
        append_system_prompt_to_provider_once(provider, "OPPi feature routing variant", append);
    }
}

pub(super) fn apply_prompt_variant_to_provider(provider: &mut Value, variant: &str) {
    let Some(append) = prompt_variant_append(variant) else {
        return;
    };
    append_system_prompt_to_provider(provider, "OPPi prompt variant", append.as_str());
}

pub(super) fn append_hoppi_memory_context_to_provider(provider: &mut Value, context: &str) {
    append_system_prompt_to_provider_once(provider, HOPPI_MEMORY_SYSTEM_HEADING, context);
}

fn append_system_prompt_to_provider_once(provider: &mut Value, heading: &str, append: &str) {
    let existing = provider
        .get("systemPrompt")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if existing.contains(&format!("{heading}:")) {
        return;
    }
    append_system_prompt_to_provider(provider, heading, append);
}

pub(super) fn append_system_prompt_to_provider(provider: &mut Value, heading: &str, append: &str) {
    let append = append.trim();
    if append.is_empty() {
        return;
    }
    let block = format!("{heading}:\n{append}");
    let system = provider
        .get("systemPrompt")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!("{value}\n\n{block}"))
        .unwrap_or(block);
    provider["systemPrompt"] = json!(system);
}

pub(super) fn openai_provider_json(config: &OpenAiCompatibleConfig) -> Value {
    let kind = config.flavor.id();
    let mut value = json!({
        "kind": kind,
        "model": config.model,
        "stream": config.stream,
    });
    if let Some(base_url) = &config.base_url {
        value["baseUrl"] = json!(base_url);
    }
    if let Some(api_key_env) = &config.api_key_env {
        value["apiKeyEnv"] = json!(api_key_env);
    }
    if !config.auth_source.is_environment() {
        value["authSource"] = json!(config.auth_source);
    }
    let system_prompt = config
        .system_prompt
        .as_deref()
        .filter(|prompt| !prompt.trim().is_empty())
        .unwrap_or(DEFAULT_NATIVE_OPPI_SYSTEM_PROMPT);
    value["systemPrompt"] = json!(system_prompt);
    if let Some(temperature) = config.temperature {
        value["temperature"] = json!(temperature);
    }
    if let Some(reasoning_effort) = &config.reasoning_effort {
        value["reasoningEffort"] = json!(reasoning_effort);
    }
    if config.fast_active() {
        value["fastMode"] = json!(true);
    }
    if config.persistent() {
        let seconds = config
            .modes
            .catalog
            .get(&config.model)
            .and_then(|cap| cap.persistent_seconds)
            .unwrap_or(86_400);
        value["persistentDeadlineMs"] = json!(
            current_time_ms()
                .unwrap_or_default()
                .saturating_add(seconds * 1000)
        );
    }
    if let Some(max_output_tokens) = config.max_output_tokens {
        value["maxOutputTokens"] = json!(max_output_tokens);
    }
    value
}

pub(super) fn parse_provider_flavor(value: &str) -> Result<DirectProviderFlavor, String> {
    let value = BridgeClient::alias(value).map_or(value, |client| client.id());
    match value.trim().to_ascii_lowercase().as_str() {
        "openai-compatible" | "openai" | "api" | "api-key" => {
            Ok(DirectProviderFlavor::OpenAiCompatible)
        }
        "openai-codex" | "codex" | "chatgpt" | "subscription" => {
            Ok(DirectProviderFlavor::OpenAiCodex)
        }
        "github-copilot" | "copilot" | "github" => Ok(DirectProviderFlavor::GitHubCopilot),
        "google" | "gemini" | "gemini-api" => Ok(DirectProviderFlavor::Google),
        "kiro" => Ok(DirectProviderFlavor::Kiro),
        id => catalog_login(id)
            .map(DirectProviderFlavor::Catalog)
            .ok_or_else(|| "Unsupported provider. See /login api.".to_owned()),
    }
}

pub(super) fn configured_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(super) fn parse_args(args: Vec<String>) -> Result<ShellCommand, String> {
    let mut prompt_parts = Vec::new();
    let mut server = None;
    let mut resume_thread = None;
    let mut list_sessions = false;
    let mut json = false;
    let mut mock = false;
    let mut provider_requested = false;
    let mut provider_flavor = None;
    let mut interactive = false;
    let mut raw = default_retained_tui_enabled();
    let mut ratatui = default_ratatui_enabled();
    let mut model: Option<String> = None;
    let mut base_url = None;
    let mut api_key_env = None;
    let mut auth_choice = None;
    let mut explicit_openai = false;
    let mut account_alias = false;
    let mut bridge_alias = false;
    let mut system_prompt = None;
    let mut temperature = None;
    let mut reasoning_effort = None;
    let mut fast = None;
    let mut reasoning_effort_explicit = false;
    let mut max_output_tokens = None;
    let mut stream = true;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--" => {
                prompt_parts.extend_from_slice(&args[index + 1..]);
                break;
            }
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--version" | "-V" => {
                println!("OPPi {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--json" => json = true,
            "--mock" => mock = true,
            "--interactive" | "-i" => interactive = true,
            "--raw" => {
                raw = true;
                interactive = true;
            }
            "--ratatui" => {
                ratatui = true;
                raw = true;
                interactive = true;
            }
            "--no-ratatui" => ratatui = false,
            "--line" | "--no-raw" | "--no-tui" => raw = false,
            "--no-stream" => {
                provider_requested = true;
                stream = false;
            }
            flag if flag == "--provider" || flag.starts_with("--provider=") => {
                let value = if let Some(value) = flag.strip_prefix("--provider=") {
                    value.to_string()
                } else {
                    index += 1;
                    required_option_value(&args, index, "--provider")?
                };
                if value == "mock" {
                    mock = true;
                } else {
                    provider_requested = true;
                    explicit_openai = value.eq_ignore_ascii_case("openai");
                    account_alias = value.eq_ignore_ascii_case("xai-oauth");
                    bridge_alias = BridgeClient::alias(&value).is_some();
                    provider_flavor = Some(parse_provider_flavor(&value)?);
                }
            }
            "--server" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "--server requires a path".to_string())?;
                server = Some(PathBuf::from(value));
            }
            "--resume" => {
                index += 1;
                resume_thread = Some(required_option_value(&args, index, "--resume")?);
            }
            "--list-sessions" => list_sessions = true,
            "--model" => {
                index += 1;
                model = Some(required_option_value(&args, index, "--model")?);
                provider_requested = true;
            }
            "--base-url" => {
                index += 1;
                base_url = Some(required_option_value(&args, index, "--base-url")?);
                provider_requested = true;
            }
            flag if flag == "--auth" || flag.starts_with("--auth=") => {
                let value = if let Some(value) = flag.strip_prefix("--auth=") {
                    value.to_string()
                } else {
                    index += 1;
                    required_option_value(&args, index, "--auth")?
                };
                if auth_choice.replace(AuthSource::parse(&value)?).is_some() {
                    return Err("Specify --auth once.".into());
                }
            }
            "--api-key-env" => {
                index += 1;
                api_key_env = Some(required_option_value(&args, index, "--api-key-env")?);
                provider_requested = true;
            }
            "--system" => {
                index += 1;
                system_prompt = Some(required_option_value(&args, index, "--system")?);
                provider_requested = true;
            }
            "--temperature" => {
                index += 1;
                let raw = required_option_value(&args, index, "--temperature")?;
                temperature = Some(
                    raw.parse::<f32>()
                        .map_err(|error| format!("invalid --temperature: {error}"))?,
                );
                provider_requested = true;
            }
            "--fast" | "--no-fast" => {
                fast = Some(args[index] == "--fast");
                provider_requested = true;
            }
            "--effort" | "--reasoning-effort" => {
                index += 1;
                reasoning_effort = Some(required_option_value(
                    &args,
                    index,
                    args[index - 1].as_str(),
                )?);
                reasoning_effort_explicit = true;
                provider_requested = true;
            }
            "--max-output-tokens" => {
                index += 1;
                let raw = required_option_value(&args, index, "--max-output-tokens")?;
                max_output_tokens = Some(
                    raw.parse::<u32>()
                        .map_err(|error| format!("invalid --max-output-tokens: {error}"))?,
                );
                provider_requested = true;
            }
            arg if arg.starts_with("--server=") => {
                server = Some(PathBuf::from(arg.trim_start_matches("--server=")));
            }
            arg if arg.starts_with("--resume=") => {
                resume_thread = Some(arg.trim_start_matches("--resume=").to_string());
            }
            "--sessions" => list_sessions = true,
            arg if arg.starts_with("--model=") => {
                model = Some(arg.trim_start_matches("--model=").to_string());
                provider_requested = true;
            }
            arg if arg.starts_with("--base-url=") => {
                base_url = Some(arg.trim_start_matches("--base-url=").to_string());
                provider_requested = true;
            }
            arg if arg.starts_with("--api-key-env=") => {
                api_key_env = Some(arg.trim_start_matches("--api-key-env=").to_string());
                provider_requested = true;
            }
            arg if arg.starts_with("--system=") => {
                system_prompt = Some(arg.trim_start_matches("--system=").to_string());
                provider_requested = true;
            }
            arg if arg.starts_with("--effort=") => {
                reasoning_effort = Some(arg.trim_start_matches("--effort=").to_string());
                reasoning_effort_explicit = true;
                provider_requested = true;
            }
            arg if arg.starts_with("--reasoning-effort=") => {
                reasoning_effort = Some(arg.trim_start_matches("--reasoning-effort=").to_string());
                reasoning_effort_explicit = true;
                provider_requested = true;
            }
            arg if arg.starts_with("--max-output-tokens=") => {
                let raw = arg.trim_start_matches("--max-output-tokens=");
                max_output_tokens = Some(
                    raw.parse::<u32>()
                        .map_err(|error| format!("invalid --max-output-tokens: {error}"))?,
                );
                provider_requested = true;
            }
            arg if arg.starts_with("--temperature=") => {
                let raw = arg.trim_start_matches("--temperature=");
                temperature = Some(
                    raw.parse::<f32>()
                        .map_err(|error| format!("invalid --temperature: {error}"))?,
                );
                provider_requested = true;
            }
            arg if arg.starts_with('-') => return Err(format!("unknown option: {arg}")),
            value => prompt_parts.push(value.to_string()),
        }
        index += 1;
    }

    if mock && provider_requested && !list_sessions {
        return Err("choose either --mock or an OpenAI-compatible provider, not both".to_string());
    }

    let mut model_explicit = false;
    let provider = if list_sessions || mock {
        ProviderConfig::Mock
    } else {
        // An endpoint or key supplied on the command line selects API auth unless a provider was explicit.
        if provider_flavor.is_none() && base_url.is_none() && api_key_env.is_none() {
            if let Some(name) = configured_env("OPPI_RUNTIME_WORKER_PROVIDER") {
                explicit_openai = name.eq_ignore_ascii_case("openai");
                account_alias = name.eq_ignore_ascii_case("xai-oauth");
                bridge_alias = BridgeClient::alias(&name).is_some();
                provider_flavor = Some(parse_provider_flavor(&name)?);
            }
            if auth_choice.is_none() {
                auth_choice = configured_env("OPPI_RUNTIME_WORKER_AUTH")
                    .as_deref()
                    .map(AuthSource::parse)
                    .transpose()?;
            }
        }
        let kiro_key = provider_flavor == Some(DirectProviderFlavor::Kiro)
            && auth_choice == Some(AuthSource::Token);
        if bridge_alias && !kiro_key && !auth_choice.get_or_insert(AuthSource::Bridge).is_bridge() {
            return Err("A subscription alias requires --auth bridge. Choose the API provider explicitly for API billing.".into());
        }
        if account_alias {
            let source = auth_choice.get_or_insert_with(|| AuthSource::Account("main".into()));
            if !matches!(source, AuthSource::Account(_) | AuthSource::Token) {
                return Err(
                    "xai-oauth uses an account or token. To use an API key, choose --provider xai."
                        .into(),
                );
            }
        }
        if explicit_openai && auth_choice.is_some() {
            provider_flavor = PiProvider::find("openai").map(DirectProviderFlavor::Catalog);
        }
        if auth_choice.is_some() && provider_flavor.is_none() {
            return Err("Choose --provider together with --auth.".into());
        }
        if auth_choice.as_ref().is_some_and(|s| !s.is_environment())
            && (api_key_env.is_some() || base_url.is_some())
        {
            return Err(
                "Saved credentials cannot be combined with --base-url or --api-key-env.".into(),
            );
        }
        if matches!(
            provider_flavor,
            None | Some(DirectProviderFlavor::OpenAiCompatible)
        ) {
            base_url = base_url.or_else(|| configured_env("OPPI_RUNTIME_WORKER_BASE_URL"));
            api_key_env = api_key_env.or_else(|| configured_env("OPPI_RUNTIME_WORKER_API_KEY_ENV"));
            // Explicit launcher or worker settings always outrank a saved setup choice.
            if provider_flavor.is_none() && base_url.is_none() && api_key_env.is_none() {
                let invalid = "Invalid saved connection. Start with --provider and repeat /setup.";
                let settings=read_json_or_empty(&role_profile_settings_path()).map_err(|_|"Unable to read settings. Check settings.json or choose --provider explicitly.")?;
                if !settings.is_object()
                    || settings.get("oppi").is_some_and(|oppi| !oppi.is_object())
                {
                    return Err(invalid.into());
                }
                let saved = &settings["oppi"]["startupProvider"];
                if settings["oppi"].get("startupProvider").is_some()
                    && (!saved["id"].is_string()
                        || saved.get("apiKeyEnv").is_some_and(|k| {
                            !k.is_string()
                                || !saved["authSource"].is_null()
                                || matches!(
                                    saved["id"].as_str(),
                                    Some(GITHUB_COPILOT_PROVIDER_ID | OPENAI_CODEX_PROVIDER_ID)
                                )
                        }))
                {
                    return Err(invalid.into());
                }
                if let Some(value) = saved.get("authSource") {
                    auth_choice = Some(serde_json::from_value(value.clone()).map_err(|_| invalid)?);
                }
                match saved["id"].as_str() {
                    Some("kiro") if auth_choice == Some(AuthSource::Bridge) => {
                        provider_flavor = Some(DirectProviderFlavor::Kiro)
                    }
                    Some("google") if auth_choice.as_ref().is_some_and(|s| !s.is_environment()) => {
                        provider_flavor = Some(DirectProviderFlavor::Google);
                    }
                    Some("google") => {
                        provider_flavor = Some(DirectProviderFlavor::Google);
                        api_key_env = Some(saved["apiKeyEnv"].as_str()
                            .filter(|name| GEMINI_KEY_NAMES.contains(name))
                            .ok_or("Invalid Gemini key setting. Use --provider gemini and repeat /setup.")?.into());
                    }
                    Some(OPENAI_CODEX_PROVIDER_ID) => {
                        provider_flavor = Some(DirectProviderFlavor::OpenAiCodex)
                    }
                    Some(GITHUB_COPILOT_PROVIDER_ID) => {
                        provider_flavor = Some(DirectProviderFlavor::GitHubCopilot)
                    }
                    Some(id) => {
                        provider_flavor = PiProvider::find(id).map(DirectProviderFlavor::Catalog);
                        api_key_env = saved["apiKeyEnv"].as_str().map(str::to_owned);
                        if provider_flavor.is_none() {
                            return Err("Saved provider unavailable. Use --provider to choose a provider and repeat /setup.".into());
                        }
                    }
                    None => {}
                }
            }
        }
        if provider_flavor == Some(DirectProviderFlavor::Google) {
            if base_url.is_some() {
                return Err("Gemini uses Google's fixed API endpoint. Remove --base-url.".into());
            }
            if api_key_env
                .as_deref()
                .is_some_and(|name| !GEMINI_KEY_NAMES.contains(&name))
            {
                return Err(
                    "Gemini accepts only GEMINI_API_KEY or GOOGLE_API_KEY references.".into(),
                );
            }
        } else if let Some(DirectProviderFlavor::Catalog(p)) = provider_flavor {
            if base_url.is_some()
                || api_key_env.as_deref().is_some_and(|key| {
                    !p.accepts_key(key) || auth_choice.as_ref().is_some_and(|s| !s.is_environment())
                })
            {
                return Err(format!(
                    "{} uses a fixed endpoint and {}. Remove custom credential or URL flags.",
                    p.spec().name,
                    p.spec().env
                ));
            }
        } else if api_key_env.is_some()
            && provider_flavor.is_some_and(|p| p != DirectProviderFlavor::OpenAiCompatible)
        {
            return Err("--api-key-env requires an OpenAI-compatible provider".to_string());
        }
        if matches!(
            provider_flavor,
            None | Some(DirectProviderFlavor::OpenAiCompatible)
        ) && api_key_env
            .as_deref()
            .is_some_and(|name| !is_safe_api_key_env_name(name))
        {
            return Err(
                "Use an allowed API key environment name, such as OPPI_OPENAI_API_KEY.".to_string(),
            );
        }
        if model.as_deref().is_some_and(|id| id.trim().is_empty()) {
            return Err("Pass a nonempty model ID with --model.".into());
        }
        let direct = base_url.is_some() || api_key_env.is_some();
        let authenticated = if provider_flavor.is_none() && !direct {
            default_authenticated_provider_config()
        } else {
            None
        };
        let flavor = provider_flavor.or(match &authenticated {
            Some(ProviderConfig::OpenAiCompatible(config)) => Some(config.flavor),
            _ => None,
        });
        if !interactive && !prompt_parts.is_empty() && model.is_none() {
            model = configured_env("OPPI_RUNTIME_WORKER_MODEL");
        }
        let bridge = if kiro_key || auth_choice.as_ref().is_some_and(AuthSource::is_bridge) {
            Some(
                flavor
                    .and_then(|f| BridgeClient::for_id(f.id()))
                    .ok_or("Unsupported subscription bridge.")?,
            )
        } else {
            None
        };
        let model = model.or_else(|| match flavor {
            _ if bridge.is_some() => None,
            Some(DirectProviderFlavor::Catalog(_)) => None,
            Some(DirectProviderFlavor::Google) => configured_env("OPPI_GEMINI_MODEL"),
            Some(DirectProviderFlavor::GitHubCopilot) => {
                configured_env("OPPI_RUNTIME_WORKER_MODEL")
                    .or_else(|| configured_env("OPPI_GITHUB_COPILOT_MODEL"))
            }
            Some(DirectProviderFlavor::OpenAiCodex) => {
                default_model_from_env().or_else(|| configured_env("OPPI_OPENAI_CODEX_MODEL"))
            }
            _ => default_model_from_env(),
        });
        model_explicit = model.is_some();
        let mut config = if let Some(ProviderConfig::OpenAiCompatible(mut config)) = authenticated {
            if let Some(model) = model {
                config.model = model;
                config.reasoning_effort = None;
            }
            config
        } else {
            let flavor = provider_flavor.unwrap_or(if direct || model.is_some() {
                DirectProviderFlavor::OpenAiCompatible
            } else {
                DirectProviderFlavor::OpenAiCodex
            });
            let model = model.or_else(|| bridge.map(|client| client.defaults()[0].to_owned()));
            let model = match (model, flavor) {
                (Some(value), _) if !value.trim().is_empty() => value,
                (None, DirectProviderFlavor::OpenAiCodex) => OPENAI_CODEX_DEFAULT_MODEL.to_string(),
                (None, DirectProviderFlavor::GitHubCopilot) => GITHUB_COPILOT_DEFAULT_MODEL.to_string(),
                (None, DirectProviderFlavor::Catalog(p)) => p.spec().initial.clone(),
                (None, DirectProviderFlavor::Google) => GEMINI_MODEL_CATALOG[0].to_owned(),
                (None, DirectProviderFlavor::OpenAiCompatible) if !direct => OPENAI_DIRECT_DEFAULT_MODEL.to_string(),
                _ => return Err("Pass --model or set OPPI_RUNTIME_WORKER_MODEL for the OpenAI-compatible endpoint.".into()),
            };
            OpenAiCompatibleConfig {
                flavor,
                model,
                base_url,
                api_key_env,
                auth_source: auth_choice.unwrap_or_default(),
                provider_id: None,
                system_prompt: None,
                temperature: None,
                reasoning_effort: None,
                modes: ModelModes::default(),
                max_output_tokens: None,
                stream,
            }
        };
        oppi_core::accounts::validate_source(config.flavor, &config.auth_source)?;
        if let Some(client) = bridge.filter(|c| *c != BridgeClient::GitLab) {
            client.validate_model(&config.model)?;
            if fast == Some(true)
                || temperature.is_some()
                || (client != BridgeClient::Claude && max_output_tokens.is_some())
            {
                return Err("This subscription client does not support these speed, temperature or output overrides.".into());
            }
        } else if let DirectProviderFlavor::Catalog(p) = config.flavor
            && p.model(&config.model)
                .is_none_or(|m| !m.available_to(&config.auth_source))
        {
            return Err(format!(
                "Unknown model for {}. Start without --model and use /model to see available choices.",
                p.spec().name
            ));
        }
        config.system_prompt = system_prompt.or(config.system_prompt);
        config.modes.fast = fast;
        if let Some(effort) = reasoning_effort {
            if effort.eq_ignore_ascii_case("auto") {
                config.reasoning_effort = None;
                config.modes.automatic_effort = true;
                reasoning_effort_explicit = false;
            } else {
                let level = normalize_thinking_level(&effort)
                    .ok_or("Unknown effort. Choose off, minimal, low, medium, high, xhigh, max, persistent or auto.")?;
                if let Some(client) = bridge.filter(|c| *c != BridgeClient::GitLab)
                    && !client.efforts(&config.model).contains(&level.as_str())
                {
                    return Err(
                        "This model does not support that effort. Use --effort auto or /model."
                            .into(),
                    );
                }
                config.reasoning_effort = Some(level.as_str().to_string());
            }
        }
        config.temperature = temperature;
        config.max_output_tokens = max_output_tokens;
        config.stream = stream;
        ProviderConfig::OpenAiCompatible(with_default_reasoning_effort(config))
    };

    let prompt = prompt_parts.join(" ").trim().to_string();
    let initial_prompt = if prompt.is_empty() {
        None
    } else {
        Some(prompt)
    };
    if list_sessions {
        interactive = false;
    } else {
        interactive |= initial_prompt.is_none();
    }
    if interactive
        && matches!(&provider, ProviderConfig::OpenAiCompatible(c) if c.flavor == DirectProviderFlavor::Kiro && c.auth_source == AuthSource::Token)
    {
        return Err("KIRO_API_KEY is for non-interactive jobs. Pass a prompt or use /login subscription kiro.".into());
    }
    Ok(ShellCommand {
        initial_prompt,
        server,
        resume_thread,
        list_sessions,
        json,
        interactive,
        raw,
        ratatui,
        model_explicit,
        reasoning_effort_explicit,
        provider,
    })
}

fn required_option_value(args: &[String], index: usize, option: &str) -> Result<String, String> {
    args.get(index)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{option} requires a value"))
}

fn default_retained_tui_enabled() -> bool {
    if let Ok(value) = env::var("OPPI_SHELL_RAW").or_else(|_| env::var("OPPI_SHELL_TUI")) {
        return matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }
    if env::var("OPPI_SHELL_LINE").ok().is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    }) {
        return false;
    }
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn default_ratatui_enabled() -> bool {
    if let Ok(value) = env::var("OPPI_SHELL_RATATUI") {
        return !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        );
    }
    true
}

pub(super) fn default_model_from_env() -> Option<String> {
    [
        "OPPI_RUNTIME_WORKER_MODEL",
        "OPPI_OPENAI_MODEL",
        "OPENAI_MODEL",
    ]
    .iter()
    .find_map(|name| configured_env(name))
}

fn print_help() {
    println!(
        r#"OPPi {}  |  Terminal coding assistant

  oppi                         Start an interactive session in this project
  oppi "Explain this project"  Run one prompt and exit
  oppi -i "Review my changes"  Start with a prompt and keep working
  oppi --list-sessions         Show saved sessions
  oppi --resume <thread-id>    Continue a session from the same directory
  oppi --mock "hello"          Test locally without a model account
  oppi --provider claude-subscription [--model sonnet] [prompt]
                               Use Claude.ai through Claude Code with OPPi tools.
  oppi --provider anthropic    Use OPPi tools with ANTHROPIC_API_KEY
  oppi --provider opencode     OpenCode Zen using OPENCODE_API_KEY
  oppi --provider opencode-go  OpenCode Go plan using OPENCODE_API_KEY
  oppi --provider gemini-subscription [--model <id>] [prompt]
                               Use Gemini through Antigravity with OPPi tools.
  oppi --provider muse-code [--model <id>] [prompt]
                               Use a Muse Code plan with Contributor mode off.
  oppi --provider kimi-subscription | kimi-cn-subscription
                               Use Kimi Code Global or China with OPPi tools.
  oppi --provider grok-subscription [--model <id>] [prompt]
                               Grok Build may use additional requests for titles.
  oppi --provider copilot-cli  GitHub Copilot CLI login with OPPi tools.
  oppi --provider mistral-vibe Mistral Vibe browser login with OPPi tools.
  oppi --provider kiro          Kiro CLI account with OPPi project tools.
  oppi --provider glab          GitLab Duo through your GitLab CLI account
  oppi --provider kiro --auth token "Check tests"  Use KIRO_API_KEY in an isolated non-interactive job.
  oppi --provider claude-external | gemini-external
                               Open the separate agent with its own permissions.
  oppi --start-hindsight       Preview Docker setup. Add --yes to start.
  oppi mem model [provider] [id]  Preview Hindsight's own model. Add --yes to apply.
  oppi --update-hindsight [1.3.x]  Preview an upgrade on a copy. Add --yes to apply.
  oppi --rollback-hindsight    Preview the previous version and notes. Add --yes to restore.

Use /login to connect, /model to choose a model, /permissions to review
access, /help for commands and /exit to save and leave.

Options
  --provider <name>   openai-codex, github-copilot, gemini (API), openai-compatible,
                      anthropic, opencode, opencode-go and more in /login api
  --model <id>        Model identifier
  --base-url <url>    OpenAI-compatible API endpoint
  --auth <source>      env, saved-key[:name], account[:name], bridge[:name], token, cloud[:name] or local
  --api-key-env <var> Environment variable holding an API key
  --effort <level>    Reasoning level, including max and persistent where available
  --fast | --no-fast  Request or disable priority speed. /fast status compares usage rates.
  --system <text>     Custom system instructions
  --line              Plain text interface
  --json              Stream JSON events
  --no-stream         Request a complete provider response
  --no-ratatui        Use the fallback terminal interface
  --server <path>     Use a specific oppi-server executable
  -V, --version       Show the installed version"#,
        env!("CARGO_PKG_VERSION")
    );
}
