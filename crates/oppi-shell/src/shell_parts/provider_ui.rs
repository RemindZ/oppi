use super::*;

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

fn claude_auth_status_summary() -> String {
    match Command::new("claude").args(["auth", "status"]).output() {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                let logged_in = value
                    .get("loggedIn")
                    .and_then(Value::as_bool)
                    .map(|value| if value { "yes" } else { "no" })
                    .unwrap_or("unknown");
                let subscription = value
                    .get("subscriptionType")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                format!("loggedIn={logged_in}; subscription={subscription}")
            } else if text.is_empty() {
                "status command succeeded".to_string()
            } else {
                compact_process_output(text.as_bytes())
            }
        }
        Ok(output) => {
            let tail = compact_process_output(&[output.stdout, output.stderr].concat());
            format!(
                "unavailable: claude auth status exited {}{}{}",
                output.status,
                if tail.is_empty() { "" } else { ": " },
                tail
            )
        }
        Err(error) => {
            format!("unavailable: {error}; run `claude login` after installing Claude Code")
        }
    }
}

pub(super) fn meridian_status_panel() -> String {
    let reachable = meridian_reachable();
    format!(
        "Meridian Claude bridge\nbaseUrl: {}\nloopbackOnly: {}\nreachable: {}\nclaudeCodeAuth: {}\nmanagedBin: {} ({})\nlocalBin: {} ({})\nmanagedModule: {} ({})\npolicy: no hidden npx/proxy/credential-helper spawning; install requires explicit approval through /login subscription claude install --yes or the picker; Claude tokens remain owned by Claude Code/Meridian\nnext: `/login subscription claude login` if needed, choose a model with `/model`, then `/login subscription claude start` or `/login subscription claude use`.",
        redacted_base_url_label(&meridian_base_url()),
        meridian_base_url_is_loopback(),
        if reachable { "yes" } else { "no" },
        claude_auth_status_summary(),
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
        .split('/')
        .next()
        .unwrap_or(rest)
        .rsplit('@')
        .next()
        .unwrap_or(rest);
    format!("{scheme}{host}")
}

pub(super) fn provider_status_panel(
    provider: &ProviderConfig,
    models: &[ModelRef],
    session: &ShellSession,
) -> String {
    match provider {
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
            let base_default = match config.flavor {
                DirectProviderFlavor::OpenAiCompatible => {
                    "OPPI_OPENAI_BASE_URL or https://api.openai.com/v1"
                }
                DirectProviderFlavor::OpenAiCodex => {
                    "OPPI_OPENAI_CODEX_BASE_URL or https://chatgpt.com/backend-api"
                }
                DirectProviderFlavor::GitHubCopilot => "GitHub Copilot token proxy endpoint",
            };
            let login_hint = match config.flavor {
                DirectProviderFlavor::OpenAiCompatible => {
                    "/login api openai env <ENV>, /login subscription codex, /login subscription copilot, or /login subscription claude"
                }
                DirectProviderFlavor::OpenAiCodex => {
                    "/login subscription codex [--force] refreshes browser OAuth; model stays in /model"
                }
                DirectProviderFlavor::GitHubCopilot => {
                    "/login subscription copilot [--force] [--enterprise <domain>] uses Pi's GitHub device-code flow; model stays in /model"
                }
            };
            format!(
                "provider: {provider_label}\nmodel: {}\nselectedModel: {}\nbaseUrl: {}\nauth: {} ({})\nstream: {}{}{}{}\nregisteredModels: {}\nliveCalls: none for status/validate; /provider smoke is the explicit live call\ndiagnostics: secrets redacted; only env-reference names, auth-store labels, and endpoint hosts are shown\nlogin: {login_hint}\n{}",
                config.model,
                session
                    .selected_model
                    .as_deref()
                    .unwrap_or(config.model.as_str()),
                config
                    .base_url
                    .as_deref()
                    .map(redacted_base_url_label)
                    .unwrap_or_else(|| base_default.to_string()),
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
        ProviderConfig::Mock => {
            "provider validation: mock provider ready; no credentials, network, or live calls used"
                .to_string()
        }
        ProviderConfig::OpenAiCompatible(config) => {
            let auth_env = provider_api_key_env(config);
            let auth_status = provider_auth_status_label(config);
            let provider_label = provider_name(provider);
            let base_default = match config.flavor {
                DirectProviderFlavor::OpenAiCompatible => {
                    "OPPI_OPENAI_BASE_URL or https://api.openai.com/v1"
                }
                DirectProviderFlavor::OpenAiCodex => {
                    "OPPI_OPENAI_CODEX_BASE_URL or https://chatgpt.com/backend-api"
                }
                DirectProviderFlavor::GitHubCopilot => "GitHub Copilot token proxy endpoint",
            };
            let auth_guidance = match config.flavor {
                DirectProviderFlavor::OpenAiCompatible => {
                    "API/env auth: use `/login api openai env <ENV>`, or use subscription routes for Codex/Copilot/Claude"
                }
                DirectProviderFlavor::OpenAiCodex => {
                    "Codex auth: use `/login subscription codex [--force]`; tokens stay in the protected auth store"
                }
                DirectProviderFlavor::GitHubCopilot => {
                    "Copilot auth: use `/login subscription copilot [--force] [--enterprise <domain>]`; tokens stay in the protected auth store"
                }
            };
            format!(
                "provider validation: {}\nprovider: {provider_label}\nmodel: {}\nbaseUrl: {}\nauth: {} ({})\nliveCalls: none during validation\n{auth_guidance}\nanthropic: use `/login subscription claude` for explicit managed Meridian setup; install asks approval and no hidden proxy spawning\nsmoke: run /provider smoke to make an explicit redacted live provider call",
                if provider_local_validation_ready(provider) {
                    "ready"
                } else {
                    "blocked"
                },
                config.model,
                config
                    .base_url
                    .as_deref()
                    .map(redacted_base_url_label)
                    .unwrap_or_else(|| base_default.to_string()),
                auth_env,
                auth_status
            )
        }
    }
}

pub(super) fn provider_local_validation_ready(provider: &ProviderConfig) -> bool {
    match provider {
        ProviderConfig::Mock => true,
        ProviderConfig::OpenAiCompatible(config) => {
            !config.model.trim().is_empty() && provider_auth_present(config)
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
        ProviderConfig::Mock => ProviderConfig::Mock,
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
        ProviderConfig::Mock => None,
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
    let level = if is_anthropic_like_model(&role_provider, model) {
        ThinkingLevel::High
    } else if role == "subagent" && !promote_complex_subagent {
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
        ProviderConfig::Mock => None,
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
    "provider policy: native shell owns mock, OpenAI-compatible direct API, ChatGPT/Codex OAuth, and GitHub Copilot device-code OAuth today, with /login as the primary setup UX. /login is a picker for Subscription vs API; model choice belongs to /model or future /settings. Status/validate are local and redacted; /provider smoke is the only provider command that makes a live model call. Codex and Copilot OAuth open the browser after explicit selection and store tokens only in the protected auth store. Anthropic/Claude subscription support uses an explicit user-selected managed Meridian bridge over the Claude Code SDK. OPPi must not spawn Meridian, npx, subscription proxies, external brokers, or credential helper processes implicitly; /login subscription claude install requires explicit user approval and /login subscription claude login is the explicit Claude Code auth step."
}

pub(super) fn anthropic_provider_evaluation() -> &'static str {
    "anthropic evaluation: native /login exposes the subscription-auth path through an explicit managed Meridian bridge over the Claude Code SDK. Meridian runs on loopback with visible install/login/start/stop/use lifecycle, forces client-owned passthrough tools for OPPi, avoids implicit npx or hidden proxy spawning, and asks before managed install. Claude OAuth tokens stay in Claude Code/Meridian; OPPi does not extract or store them. Model selection stays in /model or future /settings."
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
    format!(
        "usage/status:\nprovider: {}\nmodel: {}{speed}\nthread: {}\npermission: {} ({})\nsession tokens: total={} input={} output={} providerCalls={}\ncontext: {}\n{}\nfooter: {}\nmemory: {}\ngoal: {}\ntodos: {}/{} active\nqueued follow-ups: {}\nqueued steering: {}\nsuggestion: {}",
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
        usage.panel_limits_line(),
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
    if env::var("OPPI_NATIVE_LAUNCHER").as_deref() == Ok("1") {
        return format!("oppi-native resume {thread_id}");
    }
    if cfg!(windows)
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
    let kind = match config.flavor {
        DirectProviderFlavor::OpenAiCompatible => "openai-compatible",
        DirectProviderFlavor::OpenAiCodex => "openai-codex",
        DirectProviderFlavor::GitHubCopilot => "github-copilot",
    };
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

fn parse_provider_flavor(value: &str) -> Result<DirectProviderFlavor, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "openai-compatible" | "openai" | "api" | "api-key" => {
            Ok(DirectProviderFlavor::OpenAiCompatible)
        }
        "openai-codex" | "codex" | "chatgpt" | "subscription" => {
            Ok(DirectProviderFlavor::OpenAiCodex)
        }
        "github-copilot" | "copilot" | "github" => Ok(DirectProviderFlavor::GitHubCopilot),
        _ => Err(format!("unsupported provider: {value}")),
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
            arg if arg == "--sessions" => list_sessions = true,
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
            provider_flavor = configured_env("OPPI_RUNTIME_WORKER_PROVIDER")
                .as_deref()
                .map(parse_provider_flavor)
                .transpose()?;
        }
        if matches!(
            provider_flavor,
            None | Some(DirectProviderFlavor::OpenAiCompatible)
        ) {
            base_url = base_url.or_else(|| configured_env("OPPI_RUNTIME_WORKER_BASE_URL"));
            api_key_env = api_key_env.or_else(|| configured_env("OPPI_RUNTIME_WORKER_API_KEY_ENV"));
        } else if api_key_env.is_some() {
            return Err("--api-key-env requires an OpenAI-compatible provider".to_string());
        }
        if api_key_env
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
        let model = model.or_else(|| match flavor {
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
            let model = match (model, flavor) {
                (Some(value), _) if !value.trim().is_empty() => value,
                (None, DirectProviderFlavor::OpenAiCodex) => OPENAI_CODEX_DEFAULT_MODEL.to_string(),
                (None, DirectProviderFlavor::GitHubCopilot) => GITHUB_COPILOT_DEFAULT_MODEL.to_string(),
                (None, DirectProviderFlavor::OpenAiCompatible) if !direct => OPENAI_DIRECT_DEFAULT_MODEL.to_string(),
                _ => return Err("Pass --model or set OPPI_RUNTIME_WORKER_MODEL for the OpenAI-compatible endpoint.".into()),
            };
            OpenAiCompatibleConfig {
                flavor,
                model,
                base_url,
                api_key_env,
                provider_id: None,
                system_prompt: None,
                temperature: None,
                reasoning_effort: None,
                modes: ModelModes::default(),
                max_output_tokens: None,
                stream,
            }
        };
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
  oppi --start-hindsight       Preview Docker setup. Add --yes to start.
  oppi mem model [provider] [id]  Preview Hindsight's own model. Add --yes to apply.
  oppi --update-hindsight [1.3.x]  Preview an upgrade on a copy. Add --yes to apply.
  oppi --rollback-hindsight    Preview the previous version and notes. Add --yes to restore.

Use /login to connect, /model to choose a model, /permissions to review
access, /help for commands and /exit to save and leave.

Options
  --provider <name>   openai-codex, github-copilot or openai-compatible
  --model <id>        Model identifier
  --base-url <url>    OpenAI-compatible API endpoint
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
