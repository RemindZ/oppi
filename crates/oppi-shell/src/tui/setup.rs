use super::*;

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
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Choice {
    SignIn,
    Copilot,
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

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Setup {
    step: Step,
    selected: usize,
    first: bool,
    connected: bool,
    installed: bool,
    pub(super) signing_in: bool,
    draft: SetupChoices,
}

impl Setup {
    pub(super) fn new(session: &ShellSession, provider: &ProviderConfig, first: bool) -> Self {
        let installed = if workspace::hindsight::selected() {
            workspace::hindsight::connected(&session.memory_settings)
        } else {
            memory_backend_available()
        };
        let connected = provider_setup_advice(provider).is_none();
        Self {
            step: Step::Account,
            selected: usize::from(
                provider_name(provider) == GITHUB_COPILOT_PROVIDER_ID && !connected,
            ),
            first,
            installed,
            signing_in: false,
            connected,
            draft: SetupChoices {
                permission: (!session.permission_mode_source.starts_with("env:"))
                    .then_some(session.permission_mode),
                memory: session.memory_settings.enabled && (!first || installed),
                theme: session.theme.clone(),
                model: None,
                effort: None,
                fast: None,
            },
        }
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
        let mut steps = vec![Step::Account];
        if self.connected {
            if !session.account_models.is_empty() && subscription_config(preview).is_some() {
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
            Step::Account if self.connected => vec![
                row(
                    Choice::Continue,
                    "Continue with this profile",
                    pretty_provider(display_provider_id(preview)),
                    "Review your preferences. Changes are saved on the final screen.",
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
                    "Sign in with ChatGPT. Review preferences before saving.",
                ),
                row(
                    Choice::Copilot,
                    "GitHub Copilot",
                    "Device code",
                    "Enter the code on GitHub in your browser. You can change models later with /model.",
                ),
                row(
                    Choice::Continue,
                    "Choose settings first",
                    "Sign in later",
                    "Continue offline. Run /login later for ChatGPT, Copilot or an API key.",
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
                    "Follow the first model your account offers, including future updates.",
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
                        "Open connection setup after saving. No automatic import or background model calls."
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
                let mut rows = vec![row(
                    Choice::Save,
                    "Save and finish",
                    "Enter",
                    if self.connected {
                        "Apply these settings. Choose a row below to revisit it."
                    } else {
                        "Apply these settings and run /login when ready to connect."
                    },
                )];
                for step in self.steps(session, preview) {
                    let value = match step {
                        Step::Account => {
                            if self.connected {
                                pretty_provider(display_provider_id(preview)).into()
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
                        Step::Review => continue,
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
                    load_account_model_setting(&session.role_profile_path, provider_name(provider))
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
                } else if provider_name(provider) == GITHUB_COPILOT_PROVIDER_ID {
                    Choice::Copilot
                } else {
                    Choice::SignIn
                }
            }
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

    fn finish(
        &self,
        session: &mut ShellSession,
        provider: &mut ProviderConfig,
    ) -> Result<(), String> {
        let preview = self.preview_provider(session, provider);
        save_setup_settings(
            &session.role_profile_path,
            &self.draft,
            provider_name(provider),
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
            if guide.connected {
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
                if guide.step != Step::Account =>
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
                    open_settings_subpanel(
                        session,
                        provider,
                        self,
                        SettingsSubpanel::MemoryStorage,
                    );
                }
                session.sync_ui_docks();
                return Ok(true);
            }
            Choice::GoTo(step) => {
                guide.go_to(step, session, provider);
                return Ok(true);
            }
            Choice::SignIn | Choice::Copilot => {
                if choice == Choice::Copilot {
                    session.configure_github_copilot_login(provider, &[], false)?;
                } else {
                    session.configure_codex_login(provider, &[], false)?;
                }
                guide.signing_in = true;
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
        save_setup_settings(&path, &choice, OPENAI_CODEX_PROVIDER_ID).unwrap();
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
        save_setup_settings(&path, &copilot, GITHUB_COPILOT_PROVIDER_ID).unwrap();
        assert_eq!(
            load_account_model_setting(&path, OPENAI_CODEX_PROVIDER_ID).as_deref(),
            Some("gpt-6.3-astra")
        );
        assert_eq!(
            load_account_model_setting(&path, GITHUB_COPILOT_PROVIDER_ID).as_deref(),
            Some("gpt-5.3-codex")
        );
        fs::write(&path, r#"{"oppi":"invalid"}"#).unwrap();
        assert!(save_setup_settings(&path, &choice, OPENAI_CODEX_PROVIDER_ID).is_err());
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
