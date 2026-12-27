use super::*;
use workspace::hindsight::{self, Extraction};
use workspace::hindsight_service::model;

/// Only a new, interactive subscription profile should see setup by default.
pub(crate) fn first_run_setup(
    command: &ShellCommand,
    terminal: bool,
    connected: bool,
    path: &Path,
) -> bool {
    terminal
        && !connected
        && command.initial_prompt.is_none()
        && command.resume_thread.is_none()
        && !command.model_explicit
        && !command.reasoning_effort_explicit
        && subscription_config(&command.provider).is_some()
        && read_json_or_empty(path)
            .is_ok_and(|data| data.as_object().is_some_and(|settings| settings.is_empty()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Account,
    Model,
    Effort,
    Speed,
    Permissions,
    Memory,
    Theme,
    Review,
    Service,
    Extraction,
    Saving,
    MemoryReview,
}

impl Step {
    fn title(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Model => "Default model",
            Self::Effort => "Reasoning",
            Self::Speed => "Speed",
            Self::Permissions => "Permissions",
            Self::Memory => "Project memory",
            Self::Theme => "Appearance",
            Self::Review => "Review",
            Self::Service => "Hindsight",
            Self::Extraction => "Memory model",
            Self::Saving => "Saving memories",
            Self::MemoryReview => "Review memory",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Choice {
    SignIn,
    Connect(SettingsSubpanel),
    Continue,
    Model(String),
    Effort(ThinkingLevel),
    Speed(bool),
    Permission(PermissionMode),
    Memory(bool),
    Theme(String),
    Save,
    GoTo(Step),
    Cancel,
    Install(bool),
    Extraction(Extraction),
    Automatic(bool),
    ApplyMemory,
}

struct Row(Choice, TuiOverlayViewItem);

fn row(
    choice: Choice,
    label: impl Into<String>,
    value: impl Into<String>,
    detail: impl Into<String>,
) -> Row {
    Row(
        choice,
        TuiOverlayViewItem {
            label: label.into(),
            value: value.into(),
            detail: detail.into(),
        },
    )
}

fn memory_rows(
    step: Step,
    setup: &hindsight::Setup,
    session: &ShellSession,
    provider: &ProviderConfig,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let local = hindsight::managed_endpoint();
    let url = hindsight::endpoint();
    let target = if local {
        "127.0.0.1:8888".to_owned()
    } else if url.starts_with("https://") || url.starts_with("http://") {
        workspace::clean_text(&redacted_base_url_label(&url))
    } else {
        "OPPI_HINDSIGHT_URL".to_owned()
    };
    match step {
        Step::Service => {
            if local {
                rows.push(row(
                    Choice::Install(true),
                    "Install or start locally",
                    "Docker",
                    "Requires Docker. The first download is several GB. Notes stay on a persistent local volume. Review before installing.",
                ));
            }
            rows.push(row(
                Choice::Install(false),
                "Use a running service",
                target,
                if local { "Use the current service. To pick a new local model, choose Install or start locally." } else { "Check this service when you confirm. Its operator controls storage and any connected models." },
            ));
            rows.push(row(
                Choice::Cancel,
                "Set up later",
                "Exit",
                "Keep current preferences. Return with /memory setup.",
            ));
        }
        Step::Extraction => {
            rows.push(row(
                Choice::Extraction(Extraction::Text),
                "Searchable text",
                "Embeddings",
                "Save searchable notes without an extraction model. No model login needed. OPPi’s local install embeds text on this device.",
            ));
            if setup.install {
                let mut options = model::suggestions(
                    provider_name(provider),
                    session.account_models.iter().map(|m| m.id.as_str()),
                );
                options.sort_by_key(|(_, suggested)| !suggested);
                for (m, suggested) in options {
                    let name = match m.provider {
                        "chatgpt" => "ChatGPT",
                        "openai" => "OpenAI API",
                        "gemini" => "Gemini API",
                        "anthropic" => "Anthropic API",
                        "github-copilot" => "GitHub Copilot",
                        _ => "Ollama",
                    };
                    let label = if suggested {
                        format!("{name} · suggested")
                    } else {
                        name.into()
                    };
                    let detail = model::requirement(m.provider);
                    let value = m.id.clone();
                    rows.push(row(
                        Choice::Extraction(Extraction::Model(m)),
                        label,
                        value,
                        detail,
                    ));
                }
            } else {
                rows.push(row(
                    Choice::Extraction(Extraction::Service),
                    "Use service model",
                    "Extract facts",
                    "Requires a model already configured on Hindsight. Notes can reach its provider and use credits.",
                ));
                rows.push(row(
                    Choice::Extraction(Extraction::Keep),
                    "Keep project settings",
                    "As configured",
                    "Keep this project’s existing processing. The service may send notes to a model and use credits.",
                ));
            }
        }
        Step::Saving => {
            rows.push(row(
                Choice::Automatic(true),
                "Automatic",
                "Recommended",
                "Save short excerpts of new tasks and final replies to each project’s bank. Skip past chats and tool logs. Applies to this profile.",
            ));
            rows.push(row(
                Choice::Automatic(false),
                "Manual",
                "/memory remember",
                "Only save notes you request. This does not turn off recall. You can switch later with /memory capture on.",
            ));
        }
        Step::MemoryReview => {
            let service = if setup.install {
                "Local Docker"
            } else {
                target.as_str()
            };
            let model = match &setup.extraction {
                Extraction::Keep => "As configured".into(),
                Extraction::Text => "Text + embeddings".into(),
                Extraction::Service => "Service model".into(),
                Extraction::Model(m) => format!("{} · {}", m.provider, m.id),
            };
            let saving = if setup.automatic {
                "Automatic"
            } else {
                "Manual"
            };
            let effect = match &setup.extraction {
                Extraction::Text => "This project will use text only. Observations off.",
                Extraction::Model(_) => {
                    "Shared Docker model. Sends notes for facts and may cost extra. Pause other sessions."
                }
                _ => "The server may send notes to a model and spend credits.",
            };
            rows.push(row(
                Choice::ApplyMemory,
                if setup.install { "Install & connect" } else { "Connect & save" },
                saving,
                format!("{effect} Recall can send prompts to {target} and return notes to your coding model."),
            ));
            rows.push(row(
                Choice::GoTo(Step::Service),
                "Service",
                service,
                "Change where notes are stored.",
            ));
            rows.push(row(
                Choice::GoTo(Step::Extraction),
                "Memory model",
                model,
                "Change how this project processes new notes. Old notes stay as they are.",
            ));
            rows.push(row(
                Choice::GoTo(Step::Saving),
                "Saving",
                saving,
                "Change what this profile remembers.",
            ));
            rows.push(row(
                Choice::Cancel,
                "Discard changes",
                "Exit",
                "Leave memory settings and the service unchanged.",
            ));
        }
        _ => unreachable!(),
    }
    rows
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Setup {
    step: Step,
    selected: usize,
    first: bool,
    connected: bool,
    installed: bool,
    pub(super) signing_in: bool,
    connecting_since: u64,
    draft: SetupChoices,
    memory: hindsight::Setup,
}

impl Setup {
    pub(super) fn new(session: &ShellSession, provider: &ProviderConfig, first: bool) -> Self {
        let installed = if workspace::hindsight::selected() {
            workspace::hindsight::connected(&session.memory_settings)
        } else {
            memory_backend_available()
        };
        let connected = provider_setup_advice(provider).is_none();
        let mut guide = Self {
            step: Step::Account,
            selected: 0,
            first,
            installed,
            signing_in: false,
            connecting_since: session.connection_revision,
            connected,
            memory: hindsight::Setup::new(&session.memory_settings),
            draft: SetupChoices {
                permission: (!session.permission_mode_source.starts_with("env:"))
                    .then_some(session.permission_mode),
                memory: session.memory_settings.enabled
                    && (!first || installed || hindsight::selected()),
                theme: session.theme.clone(),
                model: None,
                effort: None,
                fast: None,
            },
        };
        guide.go_to(Step::Account, session, provider);
        guide
    }
    pub(super) fn wait_for_connection(&mut self, revision: u64) {
        self.connecting_since = revision;
        self.signing_in = true;
    }

    pub(super) fn memory(session: &ShellSession, provider: &ProviderConfig) -> Self {
        let mut guide = Self::new(session, provider, false);
        guide.go_to(Step::Service, session, provider);
        guide
    }

    fn preview_provider(
        &self,
        session: &ShellSession,
        provider: &ProviderConfig,
    ) -> ProviderConfig {
        let mut next = provider.clone();
        if let Some(model) = self.draft.model.as_deref()
            && let ProviderConfig::OpenAiCompatible(config) = &mut next
            && let Some(id) = if model.is_empty() {
                session.account_models.first().map(|m| m.id.as_str())
            } else {
                Some(model)
            }
            && id != config.model
        {
            config.model = id.into();
            let level = recommended_effort_level_for_provider(&next);
            set_provider_effort_level(&mut next, level);
        }
        next
    }

    fn steps(&self, session: &ShellSession, preview: &ProviderConfig) -> Vec<Step> {
        let memory = [
            Step::Service,
            Step::Extraction,
            Step::Saving,
            Step::MemoryReview,
        ];
        if memory.contains(&self.step) {
            return memory.to_vec();
        }
        let mut steps = vec![Step::Account];
        if self.connected {
            if !session.account_models.is_empty()
                && (subscription_config(preview).is_some()
                    || provider_name(preview) == "google"
                    || preview.catalog_provider().is_some())
            {
                steps.push(Step::Model);
            }
            if allowed_effort_levels_for_provider(preview).len() > 1 {
                steps.push(Step::Effort);
            }
            if fast_status(preview).0 {
                steps.push(Step::Speed);
            }
        }
        steps.extend([Step::Permissions, Step::Memory, Step::Theme, Step::Review]);
        steps
    }

    fn theme_choices(&self) -> Vec<String> {
        let mut themes = vec!["oppi".to_string(), "light".into(), "plain".into()];
        if !themes.contains(&self.draft.theme) {
            themes.insert(0, self.draft.theme.clone());
        }
        themes
    }

    pub(super) fn preview_theme(&self) -> Option<String> {
        if self.step == Step::Theme {
            return self.theme_choices().get(self.selected).cloned();
        }
        (self.step == Step::Review).then(|| self.draft.theme.clone())
    }

    fn rows(&self, session: &ShellSession, preview: &ProviderConfig) -> Vec<Row> {
        match self.step {
            Step::Service | Step::Extraction | Step::Saving | Step::MemoryReview => {
                memory_rows(self.step, &self.memory, session, preview)
            }
            Step::Account if self.connected => vec![
                row(
                    Choice::Continue,
                    "Continue with this profile",
                    preview.connection_label(),
                    "Review your preferences. Changes are saved on the final screen.",
                ),
                row(
                    Choice::Connect(SettingsSubpanel::Login),
                    "Change connection",
                    "Accounts & keys",
                    "Choose another account, use a saved profile or add a new API key.",
                ),
                row(
                    Choice::Cancel,
                    "Exit setup",
                    "Esc",
                    "Keep your current preferences. Run /login to change accounts.",
                ),
            ],
            Step::Account => vec![
                row(
                    Choice::SignIn,
                    "ChatGPT",
                    "Open browser",
                    "Use your ChatGPT plan in OPPi. Choose Accounts & keys for an existing Codex login.",
                ),
                row(
                    Choice::Connect(SettingsSubpanel::LoginClaude),
                    "Claude in OPPi",
                    "Plan or API",
                    "Use your Claude.ai plan via Claude Code. Choose Console or a cloud account for API billing.",
                ),
                row(
                    Choice::Connect(SettingsSubpanel::LoginCopilot),
                    "GitHub Copilot",
                    "Plan or token",
                    "Use GitHub Copilot CLI, a fine-grained token, a registered OAuth app or an existing login.",
                ),
                row(
                    Choice::Connect(SettingsSubpanel::LoginGemini),
                    "Google Gemini",
                    "Plan or API",
                    "Use Antigravity with your Google AI plan or choose separate API billing with a key or Google Cloud.",
                ),
                row(
                    Choice::Connect(SettingsSubpanel::LoginOpenCode),
                    "OpenCode",
                    "Go or Zen",
                    "Choose your Go plan or Zen credits with an OpenCode Console key.",
                ),
                row(
                    Choice::Connect(SettingsSubpanel::Login),
                    "Accounts & keys",
                    "All providers",
                    "Search connections or manage your saved profiles. Includes Kimi, Meta, xAI, OpenRouter and local servers.",
                ),
                row(
                    Choice::Continue,
                    "Choose settings first",
                    "Sign in later",
                    "Review settings offline. For additional providers use /login api, then /setup to save your choice.",
                ),
                row(
                    Choice::Cancel,
                    "Skip setup",
                    "Esc",
                    "Return to the prompt. Run /setup at any time.",
                ),
            ],
            Step::Model => {
                let mut rows = vec![row(
                    Choice::Model(String::new()),
                    "Account default",
                    pretty_model(&session.account_models[0].id),
                    if preview.catalog_provider().is_some() {
                        "Use OPPi’s recommended starting model. Availability depends on your key."
                    } else {
                        "Follow the first model your account offers, including future updates."
                    },
                )];
                for model in &session.account_models {
                    rows.push(row(Choice::Model(model.id.clone()), pretty_model(&model.id), "Use by default",
                        format!("{} · Use this model when available. Change it with /model for a single session.", model.id)));
                }
                rows
            }
            Step::Effort => {
                let recommended = recommended_effort_level_for_provider(preview);
                allowed_effort_levels_for_provider(preview)
                    .into_iter()
                    .map(|level| {
                        row(
                            Choice::Effort(level),
                            effort_level_label_for_provider(preview, level),
                            if level == recommended {
                                "Recommended"
                            } else if level == ThinkingLevel::Persistent {
                                "Long turns"
                            } else {
                                ""
                            },
                            level.description(),
                        )
                    })
                    .collect()
            }
            Step::Speed => speed_choices(session, preview)
                .into_iter()
                .map(|(fast, item)| row(Choice::Speed(fast), item.label, item.value, item.detail))
                .collect(),
            Step::Permissions if self.draft.permission.is_none() => vec![row(
                Choice::Continue,
                "Set by environment",
                session.permission_mode.as_str(),
                "OPPI_RUNTIME_WORKER_PERMISSION_MODE controls your permissions.",
            )],
            Step::Permissions => {
                let mut options = vec![
                    row(
                        Choice::Permission(PermissionMode::AutoReview),
                        "Auto-review",
                        "Recommended",
                        "A separate reviewer checks sensitive actions. Review can use model quota.",
                    ),
                    row(
                        Choice::Permission(PermissionMode::Default),
                        "Ask me",
                        "Default",
                        "Review requests yourself before OPPi performs actions that need approval.",
                    ),
                    row(
                        Choice::Permission(PermissionMode::ReadOnly),
                        "Read-only",
                        "Inspect",
                        "Explore the project without allowing file edits.",
                    ),
                ];
                if session.permission_mode == PermissionMode::FullAccess {
                    options.push(row(
                        Choice::Permission(PermissionMode::FullAccess),
                        "Keep full access",
                        "Existing",
                        "Allows actions without confirmation. Only use in a trusted environment.",
                    ));
                }
                options
            }
            Step::Memory => vec![
                row(
                    Choice::Memory(false),
                    "Keep memory off",
                    "Off",
                    "Leave previous memories in storage and stop automatic recall and summaries.",
                ),
                row(
                    Choice::Memory(true),
                    if workspace::hindsight::selected() {
                        "Use Hindsight"
                    } else {
                        "Remember this project"
                    },
                    if self.installed { "On" } else { "Set up" },
                    if self.installed {
                        "Use project notes across sessions. Review recall and saving in /memory."
                    } else if workspace::hindsight::selected() {
                        "After saving, choose a local install or an existing service, a memory model, and how to save. You can skip setup."
                    } else {
                        "Enable memory and manage your chosen storage in /memory."
                    },
                ),
            ],
            Step::Theme => self
                .theme_choices()
                .into_iter()
                .map(|name| {
                    let (label, value) = match name.as_str() {
                        "oppi" => ("Dark", "OPPi"),
                        "light" => ("Light", "Light background"),
                        "plain" => ("Plain", "Terminal colors"),
                        other => (other, "Current"),
                    };
                    row(
                        Choice::Theme(name.clone()),
                        label,
                        value,
                        "Use ↑ and ↓ to preview. Enter selects this theme.",
                    )
                })
                .collect(),
            Step::Review => {
                let startup = self.startup(preview);
                let mut rows = vec![row(
                    Choice::Save,
                    "Save and finish",
                    "Enter",
                    match startup {
                        _ if preview.bridge().is_some() => format!(
                            "Start OPPi with {}. The official client manages sign-in and renewal.",
                            preview.connection_label()
                        ),
                        ("google", Some(key)) => format!(
                            "Start OPPi with Gemini API using {key}. API calls can incur charges. Only the variable name is saved."
                        ),
                        (account, _) if !account.is_empty() => format!(
                            "Start OPPi with {}. Choose a row below to review it.",
                            pretty_provider(account)
                        ),
                        _ if self.connected => {
                            "Apply these settings. Choose a row below to revisit it.".into()
                        }
                        _ => "Apply these settings and run /login when ready to connect.".into(),
                    },
                )];
                for step in self.steps(session, preview) {
                    let value = match step {
                        Step::Account => {
                            if self.connected {
                                preview.connection_label()
                            } else {
                                "Sign in later".into()
                            }
                        }
                        Step::Model => {
                            pretty_model(current_provider_model(preview).unwrap_or_default())
                        }
                        Step::Effort => self
                            .draft
                            .effort
                            .unwrap_or_else(|| current_effort_level_for_provider(preview))
                            .label()
                            .into(),
                        Step::Speed => {
                            if self.draft.fast.unwrap_or(false) {
                                format!(
                                    "Fast · {}",
                                    FastRates::current(session, preview)
                                        .map(FastRates::badge)
                                        .unwrap_or_else(|| "Rate unverified".into())
                                )
                            } else {
                                "Standard".into()
                            }
                        }
                        Step::Permissions => self
                            .draft
                            .permission
                            .unwrap_or(session.permission_mode)
                            .as_str()
                            .into(),
                        Step::Memory => if !self.installed && self.draft.memory {
                            "On · Set up connection"
                        } else {
                            on_off(self.draft.memory)
                        }
                        .into(),
                        Step::Theme => self.draft.theme.clone(),
                        Step::Review
                        | Step::Service
                        | Step::Extraction
                        | Step::Saving
                        | Step::MemoryReview => continue,
                    };
                    rows.push(row(
                        Choice::GoTo(step),
                        step.title(),
                        value,
                        "Enter to review this choice.",
                    ));
                }
                rows.push(row(
                    Choice::Cancel,
                    "Discard preferences",
                    "Exit",
                    "Keep any completed account sign-in. Discard other choices.",
                ));
                rows
            }
        }
    }

    pub(super) fn view(&self, session: &ShellSession, provider: &ProviderConfig) -> TuiOverlayView {
        let preview = self.preview_provider(session, provider);
        let steps = self.steps(session, &preview);
        let number = steps
            .iter()
            .position(|s| *s == self.step)
            .unwrap_or_default()
            + 1;
        let mut items = self
            .rows(session, &preview)
            .into_iter()
            .map(|row| row.1)
            .collect::<Vec<_>>();
        if self.step == Step::Account && session.loading_catalog() {
            items[0].value = "Loading models…".into();
        }
        TuiOverlayView {
            title: format!("setup {number}/{} · {}", steps.len(), self.step.title()),
            query: String::new(),
            selected: self.selected,
            items,
        }
    }

    fn go_to(&mut self, step: Step, session: &ShellSession, provider: &ProviderConfig) {
        self.step = step;
        let preview = self.preview_provider(session, provider);
        let target = match step {
            Step::Model => Choice::Model(self.draft.model.clone().unwrap_or_else(|| {
                if session.model_explicit {
                    current_provider_model(provider).unwrap_or_default().into()
                } else {
                    load_account_model_setting(
                        &session.role_profile_path,
                        provider_name(provider),
                        provider.auth_source(),
                    )
                    .unwrap_or_default()
                }
            })),
            Step::Effort => Choice::Effort(
                self.draft
                    .effort
                    .unwrap_or_else(|| current_effort_level_for_provider(&preview)),
            ),
            Step::Speed => {
                Choice::Speed(self.draft.fast.unwrap_or_else(|| fast_status(&preview).1))
            }
            Step::Permissions => self
                .draft
                .permission
                .map_or(Choice::Continue, Choice::Permission),
            Step::Memory => Choice::Memory(self.draft.memory),
            Step::Theme => Choice::Theme(self.draft.theme.clone()),
            Step::Account => {
                if self.connected {
                    Choice::Continue
                } else {
                    match provider_name(provider) {
                        GITHUB_COPILOT_PROVIDER_ID => {
                            Choice::Connect(SettingsSubpanel::LoginCopilot)
                        }
                        "anthropic" => Choice::Connect(SettingsSubpanel::LoginClaude),
                        "google" => Choice::Connect(SettingsSubpanel::LoginGemini),
                        "opencode" | "opencode-go" => {
                            Choice::Connect(SettingsSubpanel::LoginOpenCode)
                        }
                        "openai" | OPENAI_CODEX_PROVIDER_ID => Choice::SignIn,
                        _ => Choice::Connect(SettingsSubpanel::Login),
                    }
                }
            }
            Step::Service => Choice::Install(self.memory.install),
            Step::Extraction => Choice::Extraction(self.memory.extraction.clone()),
            Step::Saving => Choice::Automatic(self.memory.automatic),
            Step::MemoryReview => Choice::ApplyMemory,
            Step::Review => Choice::Save,
        };
        self.selected = self
            .rows(session, &preview)
            .iter()
            .position(|row| row.0 == target)
            .unwrap_or(0);
    }

    fn advance(&mut self, session: &ShellSession, provider: &ProviderConfig, forward: bool) {
        let steps = self.steps(session, &self.preview_provider(session, provider));
        let current = steps
            .iter()
            .position(|s| *s == self.step)
            .unwrap_or_default();
        let next = if forward {
            current + 1
        } else {
            current.saturating_sub(1)
        };
        if let Some(step) = steps.get(next) {
            self.go_to(*step, session, provider);
        }
    }

    fn startup<'a>(&self, provider: &'a ProviderConfig) -> (&'static str, Option<&'a str>) {
        if self.connected
            && let ProviderConfig::OpenAiCompatible(config) = provider
        {
            match config.flavor {
                DirectProviderFlavor::Catalog(p) => {
                    return (
                        p.id(),
                        config
                            .auth_source
                            .is_environment()
                            .then(|| provider_api_key_env(config)),
                    );
                }
                DirectProviderFlavor::Google => {
                    return (
                        "google",
                        config
                            .auth_source
                            .is_environment()
                            .then(|| provider_api_key_env(config)),
                    );
                }
                DirectProviderFlavor::GitHubCopilot => return (GITHUB_COPILOT_PROVIDER_ID, None),
                DirectProviderFlavor::OpenAiCodex => return (OPENAI_CODEX_PROVIDER_ID, None),
                DirectProviderFlavor::Kiro => return ("kiro", None),
                _ => {}
            }
        }
        ("", None)
    }

    fn finish(
        &self,
        session: &mut ShellSession,
        provider: &mut ProviderConfig,
    ) -> Result<(), String> {
        let preview = self.preview_provider(session, provider);
        let (account, key_env) = self.startup(provider);
        let source = if account.is_empty() {
            &AuthSource::Environment
        } else {
            provider.auth_source()
        };
        save_setup_settings(
            &session.role_profile_path,
            &self.draft,
            account,
            key_env,
            source,
        )?;
        if let Some(mode) = self.draft.permission {
            session.permission_mode = mode;
            session.permission_mode_source = "settings".into();
        }
        if self.draft.theme != session.theme {
            session.apply_theme_selection(&self.draft.theme)?;
        }
        if self.draft.memory != session.memory_settings.enabled {
            session.sync_memory_enabled(self.draft.memory)?;
        }
        if self.draft.model.is_some()
            && let Some(id) = current_provider_model(&preview)
            && Some(id) != current_provider_model(provider)
        {
            session.select_session_model(provider, id, false)?;
        }
        if let Some(level) = self.draft.effort {
            set_provider_effort_level(provider, level);
            if let ProviderConfig::OpenAiCompatible(config) = provider {
                config.modes.automatic_effort = false;
            }
            session.effort_explicit = true;
        }
        if let Some(fast) = self.draft.fast
            && let ProviderConfig::OpenAiCompatible(config) = provider
        {
            config.modes.fast = Some(fast);
        }
        session.print_text(
            if self.connected {
                "Setup saved. Type a task or use /help to explore."
            } else {
                "Setup saved. Run /login to connect your account."
            },
            false,
        )
    }
}

impl NativeTuiState {
    pub(super) fn setup_waiting(&self) -> bool {
        matches!(&self.overlay,Some(TuiOverlay::Setup(guide)) if guide.signing_in)
    }

    pub(crate) fn poll_setup(&mut self, session: &ShellSession, provider: &ProviderConfig) {
        if let Some(TuiOverlay::Setup(guide)) = &mut self.overlay
            && guide.signing_in
            && !session.signing_in()
            && !session.loading_catalog()
        {
            guide.signing_in = false;
            guide.connected = provider_setup_advice(provider).is_none();
            if guide.connected && session.connection_revision != guide.connecting_since {
                guide.draft.model = None;
                guide.draft.effort = None;
                guide.draft.fast = None;
                guide.advance(session, provider, true);
            } else {
                self.overlay_error =
                    Some("Sign-in did not finish. Retry or choose settings first.".into());
            }
        }
    }

    pub(super) fn setup_input(
        &mut self,
        session: &mut ShellSession,
        provider: &mut ProviderConfig,
        input: EditorInput,
    ) -> Result<bool, String> {
        let Some(TuiOverlay::Setup(guide)) = &mut self.overlay else {
            return Ok(true);
        };
        if guide.signing_in {
            return Ok(true);
        }
        let rows = guide.rows(session, &guide.preview_provider(session, provider));
        let end = rows.len().saturating_sub(1);
        let choice = match input {
            EditorInput::Up | EditorInput::BackTab => {
                guide.selected = guide.selected.saturating_sub(1);
                return Ok(true);
            }
            EditorInput::Down | EditorInput::Tab => {
                guide.selected = (guide.selected + 1).min(end);
                return Ok(true);
            }
            EditorInput::Home | EditorInput::PageUp => {
                guide.selected = 0;
                return Ok(true);
            }
            EditorInput::End | EditorInput::PageDown => {
                guide.selected = end;
                return Ok(true);
            }
            EditorInput::Escape | EditorInput::Backspace | EditorInput::Left
                if !matches!(guide.step, Step::Account | Step::Service) =>
            {
                guide.advance(session, provider, false);
                return Ok(true);
            }
            EditorInput::CtrlD => return Ok(false),
            EditorInput::Escape | EditorInput::CtrlC => Choice::Cancel,
            _ if input == EditorInput::Enter
                || matches!(&input,EditorInput::Text(text) if text==" ") =>
            {
                let Some(row) = rows.into_iter().nth(guide.selected) else {
                    return Ok(true);
                };
                row.0
            }
            _ => return Ok(true),
        };
        match choice {
            Choice::Cancel => {
                if guide.first {
                    dismiss_setup(&session.role_profile_path)?;
                    session.print_text("Run /setup at any time, or /login to connect.", false)?;
                }
                self.back(session, provider);
                return Ok(true);
            }
            Choice::Save => {
                let configure =
                    guide.draft.memory && !guide.installed && workspace::hindsight::selected();
                guide.finish(session, provider)?;
                self.close_overlays();
                if configure {
                    self.open_child(TuiOverlay::Setup(Setup::memory(session, provider)));
                }
                session.sync_ui_docks();
                return Ok(true);
            }
            Choice::Install(install) => {
                if install != guide.memory.install {
                    guide.memory.install = install;
                    guide.memory.extraction = if install {
                        Extraction::Text
                    } else {
                        Extraction::Keep
                    };
                }
            }
            Choice::Extraction(extraction) => {
                if let Extraction::Model(m) = &extraction {
                    model::check(m)?;
                }
                guide.memory.extraction = extraction;
            }
            Choice::Automatic(enabled) => guide.memory.automatic = enabled,
            Choice::ApplyMemory => {
                guide.memory.apply(session, provider)?;
                self.close_overlays();
                return Ok(true);
            }
            Choice::GoTo(step) => {
                guide.go_to(step, session, provider);
                return Ok(true);
            }
            Choice::Connect(panel) => {
                open_settings_subpanel(session, provider, self, panel);
                return Ok(true);
            }
            Choice::SignIn => {
                let revision = session.connection_revision;
                session.login_account(provider, "openai", &[], false)?;
                guide.wait_for_connection(revision);
                return Ok(true);
            }
            Choice::Continue => {
                if session.loading_catalog() {
                    return Err("Still loading account models. Try again in a moment.".into());
                }
            }
            Choice::Model(id) => {
                if guide.draft.model.as_ref() != Some(&id) {
                    guide.draft.model = Some(id);
                    guide.draft.effort = None;
                    guide.draft.fast = None;
                }
            }
            Choice::Effort(level) => guide.draft.effort = Some(level),
            Choice::Speed(on) => guide.draft.fast = Some(on),
            Choice::Permission(mode) => guide.draft.permission = Some(mode),
            Choice::Memory(enabled) => guide.draft.memory = enabled,
            Choice::Theme(theme) => guide.draft.theme = theme,
        }
        guide.advance(session, provider, true);
        Ok(true)
    }
}

pub(super) fn render_guide(
    guide: &Setup,
    session: &ShellSession,
    provider: &ProviderConfig,
    width: usize,
    height: usize,
) -> Vec<String> {
    if guide.signing_in {
        return vec![];
    }
    let view = guide.view(session, provider);
    let room = height.saturating_sub(7).max(1);
    let mut lines = vec![tui_pad_line(&view.title, width)];
    let start = view
        .selected
        .saturating_sub(room / 2)
        .min(view.items.len().saturating_sub(room));
    for (index, row) in view.items.iter().enumerate().skip(start).take(room) {
        let prefix = if view.selected == index { "›" } else { " " };
        lines.push(tui_pad_line(
            &format!("{prefix} {}  {}", row.label, row.value),
            width,
        ));
    }
    if let Some(row) = view.items.get(view.selected) {
        lines.push(tui_pad_line(&row.detail.replace('\n', " · "), width));
    }
    lines.push(tui_pad_line("↑↓ choose · Enter select · Esc back", width));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_setup_skips_existing_accounts_profiles_and_scripted_work() {
        let path = env::temp_dir().join(format!("oppi-fresh-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut command = parse_args(Vec::new()).unwrap();
        assert!(first_run_setup(&command, true, false, &path));
        let copilot = parse_args(vec!["--provider".into(), "github-copilot".into()]).unwrap();
        assert!(first_run_setup(&copilot, true, false, &path));
        assert!(!first_run_setup(&command, false, false, &path));
        assert!(!first_run_setup(&command, true, true, &path));
        command.initial_prompt = Some("hello".into());
        assert!(!first_run_setup(&command, true, false, &path));
        command.initial_prompt = None;
        command.resume_thread = Some("thread-1".into());
        assert!(!first_run_setup(&command, true, false, &path));
        command.resume_thread = None;
        assert!(!first_run_setup(
            &parse_args(vec!["--mock".into()]).unwrap(),
            true,
            false,
            &path
        ));
        fs::write(&path, "{}").unwrap();
        assert!(first_run_setup(&command, true, false, &path));
        fs::write(&path, r#"{"oppi":{"theme":"oppi"}}"#).unwrap();
        assert!(!first_run_setup(&command, true, false, &path));
        fs::write(&path, "broken").unwrap();
        assert!(!first_run_setup(&command, true, false, &path));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn setup_save_preserves_preferences_and_only_changes_reviewed_fields() {
        let path = env::temp_dir().join(format!("oppi-setup-{}.json", std::process::id()));
        fs::write(&path, r#"{"theme":"external","oppi":{"memory":{"sync":{"enabled":false},"agentModel":"existing"},"unknown":7}}"#).unwrap();
        let choice = SetupChoices {
            permission: Some(PermissionMode::ReadOnly),
            memory: true,
            theme: "oppi-cyan-light".into(),
            model: Some("gpt-6.3-astra".into()),
            effort: Some(ThinkingLevel::Persistent),
            fast: Some(false),
        };
        save_setup_settings(
            &path,
            &choice,
            OPENAI_CODEX_PROVIDER_ID,
            None,
            &AuthSource::Environment,
        )
        .unwrap();
        let data = read_json_or_empty(&path).unwrap();
        assert_eq!(data["theme"], "external");
        assert_eq!(data["oppi"]["unknown"], 7);
        assert_eq!(data["oppi"]["memory"]["sync"]["enabled"], false);
        assert_eq!(data["oppi"]["memory"]["agentModel"], "existing");
        assert_eq!(data["oppi"]["memory"]["enabled"], true);
        assert_eq!(data["oppi"]["permissionMode"], "read-only");
        assert_eq!(data["oppi"]["defaultCodexModel"], "gpt-6.3-astra");
        assert_eq!(data["oppi"]["fastMode"], false);
        assert_eq!(load_native_theme(&path), "oppi-cyan-light");
        assert_eq!(
            load_reasoning_effort_setting(&path),
            Some(ThinkingLevel::Persistent)
        );
        assert_eq!(data["defaultThinkingLevel"], "high");
        let mut copilot = choice.clone();
        copilot.model = Some("gpt-5.3-codex".into());
        save_setup_settings(
            &path,
            &copilot,
            GITHUB_COPILOT_PROVIDER_ID,
            None,
            &AuthSource::Environment,
        )
        .unwrap();
        assert_eq!(
            load_account_model_setting(&path, OPENAI_CODEX_PROVIDER_ID, &AuthSource::Environment)
                .as_deref(),
            Some("gpt-6.3-astra")
        );
        assert_eq!(
            load_account_model_setting(&path, GITHUB_COPILOT_PROVIDER_ID, &AuthSource::Environment)
                .as_deref(),
            Some("gpt-5.3-codex")
        );
        assert_eq!(
            read_json_or_empty(&path).unwrap()["oppi"]["startupProvider"]["id"],
            GITHUB_COPILOT_PROVIDER_ID
        );
        assert!(
            save_setup_settings(
                &path,
                &choice,
                "google",
                Some("RAW_KEY"),
                &AuthSource::Environment
            )
            .is_err()
        );
        save_setup_settings(
            &path,
            &choice,
            "meta",
            Some("MODEL_API_KEY"),
            &AuthSource::Environment,
        )
        .unwrap();
        assert_eq!(
            read_json_or_empty(&path).unwrap()["oppi"]["startupProvider"]["apiKeyEnv"],
            "MODEL_API_KEY"
        );
        assert!(
            save_setup_settings(
                &path,
                &choice,
                "meta",
                Some("UNRELATED_KEY"),
                &AuthSource::Environment
            )
            .is_err()
        );
        let mut gemini = choice.clone();
        gemini.model = Some("gemini-4-neon".into());
        save_setup_settings(
            &path,
            &gemini,
            "google",
            Some("GEMINI_API_KEY"),
            &AuthSource::Environment,
        )
        .unwrap();
        let data = read_json_or_empty(&path).unwrap();
        assert_eq!(
            data["oppi"]["startupProvider"],
            json!({"id":"google","apiKeyEnv":"GEMINI_API_KEY"})
        );
        save_setup_settings(
            &path,
            &choice,
            "openai",
            None,
            &AuthSource::Account("work".into()),
        )
        .unwrap();
        assert_eq!(
            read_json_or_empty(&path).unwrap()["oppi"]["startupProvider"],
            json!({"id":"openai","authSource":{"account":"work"}})
        );
        assert_eq!(
            load_account_model_setting(&path, "openai", &AuthSource::Account("work".into())),
            choice.model
        );
        assert!(
            load_account_model_setting(&path, "openai", &AuthSource::Account("home".into()))
                .is_none()
        );
        assert!(load_account_model_setting(&path, "openai", &AuthSource::Environment).is_none());
        save_setup_settings(&path, &gemini, "google", None, &AuthSource::SavedKey).unwrap();
        assert_eq!(
            read_json_or_empty(&path).unwrap()["oppi"]["startupProvider"],
            json!({"id":"google","authSource":"saved-key"})
        );
        let named = AuthSource::KeyProfile("studio".into());
        save_setup_settings(&path, &gemini, "google", None, &named).unwrap();
        assert_eq!(
            read_json_or_empty(&path).unwrap()["oppi"]["startupProvider"],
            json!({"id":"google","authSource":{"key-profile":"studio"}})
        );
        assert_eq!(
            load_account_model_setting(&path, "google", &named).as_deref(),
            Some("gemini-4-neon")
        );
        assert_eq!(data["oppi"]["defaultGeminiModel"], "gemini-4-neon");
        fs::write(&path, r#"{"oppi":"invalid"}"#).unwrap();
        assert!(
            save_setup_settings(
                &path,
                &choice,
                OPENAI_CODEX_PROVIDER_ID,
                None,
                &AuthSource::Environment
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"oppi":"invalid"}"#);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn malformed_preference_sections_survive_memory_and_model_commands() {
        let path =
            env::temp_dir().join(format!("oppi-malformed-prefs-{}.json", std::process::id()));
        for original in [r#"["other"]"#, r#"{"oppi":"external"}"#] {
            fs::write(&path, original).unwrap();
            assert!(save_fast_setting(&path, true).is_err());
            assert!(save_reasoning_effort_setting(&path, ThinkingLevel::Medium).is_err());
            assert!(save_memory_settings(&path, &MemorySettings::default()).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
        for original in [
            r#"{"oppi":{"memory":["other"]}}"#,
            r#"{"oppi":{"memory":{"sync":"external"}}}"#,
        ] {
            fs::write(&path, original).unwrap();
            assert!(save_memory_settings(&path, &MemorySettings::default()).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn guided_setup_is_reachable_from_help_and_the_palette() {
        assert!(
            help::items()
                .iter()
                .any(|row| matches!(row.action, SettingsRootAction::GuideCommand("/setup")))
        );
        let palette = slash_palette_for_buffer("/setup", 0).unwrap();
        assert!(palette.items.iter().any(|row| row.label == "/setup"));
    }
}
