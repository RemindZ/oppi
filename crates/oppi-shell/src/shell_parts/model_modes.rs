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
        "mock" | "local-test" => "Local",
        "meridian" => "Meridian",
        other => other,
    }
}

pub(super) fn pretty_model(id: &str) -> String {
    if id == MOCK_MODEL_ID {
        return "Test".into();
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

pub(super) fn pretty_model_name(provider: &str, id: &str) -> String {
    format!("{} - {}", pretty_provider(provider), pretty_model(id))
}

pub(super) fn pretty_effort_name(provider: &ProviderConfig) -> String {
    pretty_model_name(
        display_provider_id(provider),
        current_provider_model(provider).unwrap_or_default(),
    )
}

pub(super) fn display_effort(config: &OpenAiCompatibleConfig) -> String {
    let level = config
        .reasoning_effort
        .as_deref()
        .and_then(normalize_thinking_level)
        .unwrap_or(ThinkingLevel::Off);
    if level == ThinkingLevel::XHigh && config.model.to_ascii_lowercase().contains("claude") {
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
            let name = match config.flavor {
                DirectProviderFlavor::OpenAiCodex => "openai-codex",
                DirectProviderFlavor::GitHubCopilot => "github-copilot",
                DirectProviderFlavor::OpenAiCompatible => {
                    config.provider_id.as_deref().unwrap_or("openai-compatible")
                }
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
                id: self.session_model(provider).unwrap_or(MOCK_MODEL_ID).into(),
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
        assert_eq!(pretty_model("claude-opus-4-7"), "Opus 4.7");
        assert_eq!(pretty_model("my-local/model_4"), "my-local/model_4");
    }
}
