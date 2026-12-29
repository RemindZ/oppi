use super::*;

/// Catalog metadata is account-specific. Never enable a paid tier or long turn simply
/// because it exists in the list or happens to sort last.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ModelModes {
    pub(super) catalog: BTreeMap<String, ModelCapabilities>,
    pub(super) fast: Option<bool>,
    pub(super) automatic_effort: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ModelCapabilities {
    pub(super) levels: Vec<ThinkingLevel>,
    pub(super) recommended: Option<ThinkingLevel>,
    pub(super) priority: Option<bool>,
    pub(super) persistent_seconds: Option<u64>,
}

impl ModelCapabilities {
    pub(super) fn from_catalog(entry: &Value) -> Self {
        let mut levels = entry["supported_reasoning_levels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["effort"].as_str().or_else(|| row.as_str()))
            .filter_map(normalize_thinking_level)
            .collect::<Vec<_>>();
        let mut recommended = entry["default_reasoning_level"]
            .as_str()
            .and_then(normalize_thinking_level)
            .filter(|level| *level != ThinkingLevel::Persistent);
        let budget = entry
            .pointer("/model_messages/persistent_turn_budget/budget_seconds")
            .or_else(|| entry.pointer("/persistent_turn_budget/budget_seconds"))
            .and_then(Value::as_u64)
            .filter(|n| *n > 0)
            .map(|n| n.min(86_400));
        let can_persist = entry["supports_persistent_mode"]
            .as_bool()
            .unwrap_or_else(|| {
                budget.is_some()
                    || entry["slug"] == "gpt-6.3-astra"
                    || levels.contains(&ThinkingLevel::Persistent)
            });
        if !levels.is_empty() {
            if can_persist {
                levels.push(ThinkingLevel::Persistent);
            } else {
                levels.retain(|level| *level != ThinkingLevel::Persistent);
            }
            levels.sort();
            levels.dedup();
            if recommended.is_some_and(|level| !levels.contains(&level)) {
                recommended = None;
            }
        }
        let tiers = entry["service_tiers"].as_array();
        let speeds = entry["additional_speed_tiers"].as_array();
        let priority = (tiers.is_some() || speeds.is_some()).then(|| {
            tiers
                .into_iter()
                .flatten()
                .any(|tier| tier["id"] == "priority" || tier == "priority")
                || speeds
                    .into_iter()
                    .flatten()
                    .any(|speed| speed == "fast" || speed == "priority")
        });
        Self {
            levels,
            recommended,
            priority,
            persistent_seconds: can_persist.then_some(budget.unwrap_or(86_400)),
        }
    }
}

pub(super) fn codex_capability<'a>(
    provider: &'a ProviderConfig,
    id: &str,
) -> Option<&'a ModelCapabilities> {
    codex_usage_provider_config(provider)?.modes.catalog.get(id)
}

impl OpenAiCompatibleConfig {
    pub(super) fn supports_fast(&self) -> bool {
        self.flavor == DirectProviderFlavor::OpenAiCodex
            && self
                .modes
                .catalog
                .get(&self.model)
                .and_then(|cap| cap.priority)
                .unwrap_or(matches!(
                    self.model.as_str(),
                    "gpt-6.3-astra" | "gpt-6.2-sol"
                ))
    }

    pub(super) fn fast_active(&self) -> bool {
        self.supports_fast() && self.modes.fast == Some(true)
    }

    pub(super) fn persistent(&self) -> bool {
        self.flavor == DirectProviderFlavor::OpenAiCodex
            && self.reasoning_effort.as_deref() == Some("persistent")
    }
}

pub(super) fn fast_status(provider: &ProviderConfig) -> (bool, bool) {
    match provider {
        ProviderConfig::OpenAiCompatible(config) => (config.supports_fast(), config.fast_active()),
        _ => (false, false),
    }
}

pub(super) fn speed_label(provider: &ProviderConfig) -> &'static str {
    if fast_status(provider).1 {
        "Fast"
    } else {
        "Standard"
    }
}

pub(super) fn handle_fast_command(
    session: &mut ShellSession,
    provider: &mut ProviderConfig,
    args: &str,
    json: bool,
) -> Result<(), String> {
    session.require_catalog_ready()?;
    let (supported, _) = fast_status(provider);
    match args {
        "" | "status" => (),
        "on" | "off" => {
            let on = args == "on";
            if on && !supported {
                return session.print_text(
                    "Fast mode is unavailable here. Choose a supported ChatGPT model with /model.",
                    json,
                );
            }
            save_fast_setting(&session.role_profile_path, on)?;
            if let ProviderConfig::OpenAiCompatible(config) = provider {
                config.modes.fast = Some(on);
            }
        }
        _ => return session.print_text("Usage: /fast [status|on|off]", json),
    }
    let (_, active) = fast_status(provider);
    let speed = speed_label(provider);
    let model = current_provider_model(provider).unwrap_or_default();
    let rates = FastRates::current(session, provider);
    if json {
        return session.print_value(
            "fast",
            json!({
                "supported": supported, "enabled": active, "speed": speed,
                "provider":display_provider_id(provider), "model": model,
                "usage": rates.map(FastRates::json),
            }),
            true,
        );
    }
    if !supported {
        return session.print_text(
            "Standard speed. Fast mode is unavailable here. OPPi supports it on eligible ChatGPT models.",
            false,
        );
    }
    let next = if active {
        "/fast off restores Standard."
    } else {
        "/fast on requests priority."
    };
    let mut lines = vec![format!("{} · {speed}", pretty_effort_name(provider))];
    if let Some(rates) = rates {
        lines.push(rates.summary());
        if matches!(args, "" | "status") {
            lines.push(rates.example());
        }
    } else {
        lines.push("Fast is available. The rate for this model is unverified.".into());
    }
    lines.push(next.into());
    if rates.is_none() || matches!(args, "" | "status") {
        lines.push(format!("OpenAI rates  {}", fast_usage::pricing_url()));
    }
    session.print_text(&lines.join("\n"), false)
}

pub(super) fn pretty_provider(name: &str) -> &str {
    match name {
        "openai-codex" | "openai" => "OpenAI",
        "openai-compatible" => "API",
        "github-copilot" => "GitHub Copilot",
        "gitlab-duo" => "GitLab Duo",
        "google" => "Google",
        "mock" | "local-test" => "Local",
        "meridian" => "Meridian",
        other => PiProvider::find(other).map_or(other, |p| p.spec().name.as_str()),
    }
}

pub(super) fn pretty_model(id: &str) -> String {
    if id == MOCK_MODEL_ID {
        return "Test".into();
    }
    let id = match id.split_once('/') {
        Some(("openai" | "anthropic" | "google", model)) => model,
        _ => id,
    };
    let id = match oppi_core::accounts::gitlab_model_id(id) {
        "gpt-5.1-2025-11-13" => "gpt-5.1",
        "gpt-5.2-2025-12-11" => "gpt-5.2",
        "gpt-5-mini-2025-08-07" => return "GPT 5 Mini".into(),
        id if id.starts_with("claude-") => id
            .rsplit_once('-')
            .filter(|(_, stamp)| stamp.len() == 8 && stamp.bytes().all(|b| b.is_ascii_digit()))
            .map_or(id, |(model, _)| model),
        id => id,
    };
    match id {
        "auto" => return "Auto".into(),
        "sonnet" => return "Sonnet".into(),
        "opus" => return "Opus".into(),
        "haiku" => return "Haiku".into(),
        "fable" => return "Fable".into(),
        "mistral-large-4-0" => return "Mistral Large 4.0".into(),
        "muse-spark-1.3" => return "Spark 1.3".into(),
        "muse-wonder-1.0" => return "Wonder 1.0".into(),
        "muse-ember-1.1" => return "Ember 1.1".into(),
        "kimi-for-coding" => return "Coding".into(),
        "k3" => return "K3".into(),
        "k3.1-pro" => return "K3.1 Pro".into(),
        "k3.2-flash" => return "K3.2 Flash".into(),
        id if id.starts_with("grok-") && id[5..].starts_with(|c: char| c.is_ascii_digit()) => {
            return format!("Grok {}", id[5..].replace('-', " "));
        }
        "gemini-helium" => return "Gemini Helium".into(),
        id if id.starts_with("gemini-") && id.len() > 13 && id.ends_with("-flash") => {
            return format!("Gemini {} Flash", &id[7..id.len() - 6]);
        }
        "gemini-4-argon" => return "Gemini Argon".into(),
        "gemini-4-neon" => return "Gemini Neon".into(),
        "gemini-4-hydrogen" => return "Gemini Hydrogen".into(),
        "gemini-4-carbon" => return "Gemini Carbon".into(),
        "gemini-3.5-flash-lite" => return "Gemini 3.5 Flash-Lite".into(),
        _ => {}
    }
    if let Some(model) = id.strip_prefix("gpt-") {
        if let Some((version, name)) = model.split_once('-')
            && version.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        {
            let name = match name {
                "astra" => "Astra",
                "sol" => "Sol",
                "luna" => "Luna",
                "terra" => "Terra",
                "codex" => "Codex",
                "codex-spark" => "Codex Spark",
                _ => return format!("GPT {}", model.replace('-', " ")),
            };
            return format!("{name} {version}");
        }
        return format!("GPT {model}");
    }
    if let Some(model) = id.strip_prefix("claude-") {
        for (prefix, name) in [
            ("opus-", "Opus"),
            ("sonnet-", "Sonnet"),
            ("haiku-", "Haiku"),
        ] {
            if let Some(version) = model.strip_prefix(prefix) {
                return format!("{name} {}", version.replace('-', "."));
            }
        }
    }
    id.to_string()
}

pub(super) fn bridge_name(client: BridgeClient) -> &'static str {
    match client {
        BridgeClient::Claude => "Claude.ai",
        BridgeClient::Google => "Antigravity",
        BridgeClient::Muse => "Muse Code",
        BridgeClient::Kimi => "Kimi Global",
        BridgeClient::KimiChina => "Kimi China",
        BridgeClient::Grok => "Grok Build",
        BridgeClient::Copilot => "Copilot CLI",
        BridgeClient::Vibe => "Vibe",
        BridgeClient::Kiro => "Kiro",
        BridgeClient::GitLab => "GitLab Duo",
    }
}

pub(super) fn pretty_model_name(provider: &str, id: &str) -> String {
    if provider == "disconnected" {
        return "/login to choose a provider".into();
    }
    let id = if provider == "Antigravity" {
        id.rsplit_once('-')
            .filter(|(_, level)| matches!(*level, "low" | "medium" | "high" | "xhigh"))
            .map_or(id, |(model, _)| model)
    } else {
        id
    };
    format!("{} - {}", pretty_provider(provider), pretty_model(id))
}

pub(super) fn pretty_effort_name(provider: &ProviderConfig) -> String {
    pretty_model_name(
        display_provider_id(provider),
        current_provider_model(provider).unwrap_or_default(),
    )
}

pub(super) fn display_effort(config: &OpenAiCompatibleConfig) -> String {
    if config
        .bridge()
        .is_some_and(|c| c != BridgeClient::GitLab && c.efforts(&config.model).is_empty())
    {
        return "Client default".into();
    }
    let level = config
        .reasoning_effort
        .as_deref()
        .and_then(normalize_thinking_level)
        .unwrap_or(ThinkingLevel::Off);
    if level == ThinkingLevel::XHigh
        && config.bridge().is_none()
        && !matches!(config.flavor, DirectProviderFlavor::Catalog(_))
        && config.model.to_ascii_lowercase().contains("claude")
    {
        "Max".to_string()
    } else {
        level.label().to_string()
    }
}

#[derive(Debug, Clone)]
pub(super) struct ActiveModel {
    pub(super) provider: String,
    pub(super) id: String,
    pub(super) effort: Option<String>,
    pub(super) fast: bool,
}

impl ActiveModel {
    pub(super) fn status_label(&self) -> String {
        let model = pretty_model_name(&self.provider, &self.id);
        match &self.effort {
            Some(effort) => format!(
                "{model} · {effort} · {}",
                if self.fast { "Fast" } else { "Standard" }
            ),
            None => model,
        }
    }
}

impl ShellSession {
    pub(super) fn model_for_display(&self, provider: &ProviderConfig) -> ActiveModel {
        if let Some(model) = &self.restored_turn_model {
            return model.clone();
        }
        if self.loading_catalog() && self.active_turn_model_provider.is_none() {
            return ActiveModel {
                provider: display_provider_id(provider).to_string(),
                id: "Loading models…".into(),
                effort: None,
                fast: false,
            };
        }
        let current = self.active_turn_model_provider.as_ref().or(match provider {
            ProviderConfig::OpenAiCompatible(config) => Some(config),
            _ => None,
        });
        if let Some(config) = current {
            let name = match (config.bridge(), config.flavor) {
                (Some(client), _) => bridge_name(client),
                (_, DirectProviderFlavor::OpenAiCompatible) => {
                    config.provider_id.as_deref().unwrap_or("openai-compatible")
                }
                (_, flavor) => flavor.id(),
            };
            ActiveModel {
                provider: name.to_string(),
                id: config.model.clone(),
                effort: Some(display_effort(config)),
                fast: config.fast_active(),
            }
        } else {
            ActiveModel {
                provider: display_provider_id(provider).into(),
                id: self.session_model(provider).unwrap_or_default().into(),
                effort: None,
                fast: false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnected_footer_never_suggests_a_test_model_is_running() {
        assert_eq!(
            pretty_model_name("disconnected", ""),
            "/login to choose a provider"
        );
        assert_eq!(
            pretty_model_name("local-test", MOCK_MODEL_ID),
            "Local - Test"
        );
    }

    #[test]
    fn retained_status_label_includes_the_active_modes() {
        let active = ActiveModel {
            provider: "openai-codex".into(),
            id: "gpt-6.3-astra".into(),
            effort: Some("Persistent".into()),
            fast: true,
        };
        assert_eq!(
            active.status_label(),
            "OpenAI - Astra 6.3 · Persistent · Fast"
        );
    }

    #[test]
    fn named_models_have_short_readable_labels_without_changing_provider_ids() {
        assert_eq!(
            pretty_model_name("openai-codex", "gpt-6.3-astra"),
            "OpenAI - Astra 6.3"
        );
        assert_eq!(pretty_model("gpt-6.2-sol"), "Sol 6.2");
        assert_eq!(pretty_model("gpt-6-luna"), "Luna 6");
        assert_eq!(
            pretty_model_name("gitlab-duo", "duo-chat-gpt-5-2"),
            "GitLab Duo - GPT 5.2"
        );
        assert_eq!(pretty_model("duo-chat-gpt-5-2-codex"), "Codex 5.2");
        assert_eq!(pretty_model("duo-chat-sonnet-4-5"), "Sonnet 4.5");
        assert_eq!(pretty_model("claude-opus-4-5-20251101"), "Opus 4.5");
        let args = parse_args(vec![
            "--provider=glab".into(),
            "--model=duo-chat-gpt-5-2".into(),
            "--effort=high".into(),
        ])
        .unwrap();
        let ProviderConfig::OpenAiCompatible(c) = args.provider else {
            panic!()
        };
        assert_eq!(display_effort(&c), "High");
        assert_eq!(c.model, "duo-chat-gpt-5-2");
        assert_eq!(
            pretty_model_name(bridge_name(BridgeClient::Vibe), "mistral-large-4-0"),
            "Vibe - Mistral Large 4.0"
        );
        assert_eq!(
            pretty_model_name(bridge_name(BridgeClient::Claude), "sonnet"),
            "Claude.ai - Sonnet"
        );
        assert_eq!(
            pretty_model_name(bridge_name(BridgeClient::Google), "gemini-4-neon-high"),
            "Antigravity - Gemini Neon"
        );
        assert_eq!(pretty_model("claude-opus-4-7"), "Opus 4.7");
        assert_eq!(pretty_model("anthropic/claude-haiku-4.5"), "Haiku 4.5");
        assert_eq!(pretty_model("openai/gpt-6-luna"), "Luna 6");
        assert_eq!(pretty_model("my-local/model_4"), "my-local/model_4");
    }
}
