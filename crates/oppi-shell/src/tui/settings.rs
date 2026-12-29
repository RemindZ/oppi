use super::*;

impl NativeTuiState {
    /// Keep the exact parent (including its search and cursor) only when drilling in.
    /// A slash command opened from the prompt has no parent.
    pub(super) fn open_child(&mut self, overlay: TuiOverlay) {
        if let Some(parent) = self.overlay.replace(overlay) {
            self.parents.push(parent);
        } else {
            self.parents.clear();
        }
    }

    pub(super) fn back(&mut self, session: &ShellSession, provider: &ProviderConfig) {
        self.overlay = self.parents.pop();
        self.refresh_panel(session, provider);
    }

    pub(super) fn refresh_panel(&mut self, session: &ShellSession, provider: &ProviderConfig) {
        if let Some(TuiOverlay::SettingsPanel {
            panel,
            items,
            selected,
            query,
        }) = &mut self.overlay
        {
            *items = settings_panel_items(session, provider, *panel);
            connections::filter(*panel, query, items);
            *selected = (*selected).min(items.len().saturating_sub(1));
        }
    }

    pub(super) fn close_overlays(&mut self) {
        self.overlay = None;
        self.parents.clear();
    }
}

pub(super) fn next_choice<T: PartialEq + Copy>(current: T, values: &[T]) -> T {
    let index = values
        .iter()
        .position(|v| *v == current)
        .map_or(0, |i| i + 1);
    values[index % values.len()]
}

pub(super) fn cycle_item(
    label: &str,
    value: impl Into<String>,
    detail: &str,
    prefix: &str,
    next: impl std::fmt::Display,
) -> SettingsPanelItem {
    settings_update_item(
        label,
        value,
        format!("{detail} Next choice is {next}."),
        false,
        format!("{prefix} {next}"),
    )
}

pub(super) fn on_off(enabled: bool) -> &'static str {
    if enabled { "On" } else { "Off" }
}

/// Reuse the comparison in the first-run guide and in the live speed picker.
pub(super) fn speed_choices(
    session: &ShellSession,
    provider: &ProviderConfig,
) -> Vec<(bool, SettingsPanelItem)> {
    let (supported, active) = fast_status(provider);
    if !supported {
        return vec![(
            false,
            settings_update_item(
                "Standard",
                "Only option",
                "Fast is unavailable here.\nChoose an eligible ChatGPT model with /model.",
                true,
                "/fast off",
            ),
        )];
    }
    let model = workspace::clean_text(&pretty_model(
        current_provider_model(provider).unwrap_or_default(),
    ));
    let (standard, fast, detail) = match FastRates::current(session, provider) {
        Some(rate) => (
            "1× plan · 1× credits",
            rate.badge(),
            format!("ChatGPT · {model} · Same work\n{}", rate.comparison()),
        ),
        None => (
            "Base rate",
            "Rate unverified".into(),
            format!(
                "ChatGPT · {model}\nFast is available, but its rate is unverified.\nSee /fast status for OpenAI pricing."
            ),
        ),
    };
    vec![
        (
            false,
            settings_update_item("Standard", standard, &detail, !active, "/fast off"),
        ),
        (
            true,
            settings_update_item("Fast", fast, detail, active, "/fast on"),
        ),
    ]
}

pub(super) fn settings_update_item(
    label: impl Into<String>,
    value: impl Into<String>,
    detail: impl Into<String>,
    current: bool,
    command: impl Into<String>,
) -> SettingsPanelItem {
    SettingsPanelItem {
        label: label.into(),
        value: value.into(),
        detail: detail.into(),
        current,
        action: SettingsPanelAction::Update(command.into()),
    }
}

pub(super) fn settings_confirm_item(label: &str, detail: &str, command: &str) -> SettingsPanelItem {
    SettingsPanelItem {
        label: label.to_string(),
        value: "Review".into(),
        detail: detail.to_string(),
        current: false,
        action: SettingsPanelAction::Confirm(command.to_string()),
    }
}

pub(super) fn settings_input_preview(editor: &LineEditor) -> String {
    let (left, right) = editor.buffer_preview().split_at(editor.cursor());
    format!("{left}▏{right}")
}

pub(super) fn run_panel_command(
    session: &mut ShellSession,
    provider: &mut ProviderConfig,
    state: &mut NativeTuiState,
    command: &str,
) -> Result<(), String> {
    if panels::open(session, provider, state, command)? {
        return Ok(());
    }
    let before = session.connection_revision;
    session.handle_command(command, provider, false)?;
    if session.claude_review.is_some() {
        return Ok(());
    }
    if command.starts_with("/login ")
        && (session.signing_in() || before != session.connection_revision)
        && let Some(index) = state
            .parents
            .iter()
            .rposition(|item| matches!(item, TuiOverlay::Setup(_)))
    {
        state.parents.truncate(index + 1);
        state.overlay = state.parents.pop();
        if let Some(TuiOverlay::Setup(guide)) = &mut state.overlay {
            guide.wait_for_connection(before);
        }
    } else {
        state.close_overlays();
    }
    Ok(())
}

pub(super) fn activate_settings_panel_item(
    session: &mut ShellSession,
    provider: &mut ProviderConfig,
    state: &mut NativeTuiState,
    item: SettingsPanelItem,
) -> Result<(), String> {
    match item.action {
        SettingsPanelAction::Update(command) => {
            session.apply_inline_setting(&command, provider)?;
            if command.starts_with("/footer help ") {
                state.footer_hotkeys_visible = session.footer_settings.show_help_bar;
            }
            state.refresh_panel(session, provider);
        }
        SettingsPanelAction::Command(command) => {
            run_panel_command(session, provider, state, &command)?
        }
        SettingsPanelAction::Confirm(command) => {
            state.open_child(TuiOverlay::ConfirmSetting {
                label: item.label,
                detail: item.detail,
                action: ConfirmedSetting::Command(command),
                selected: 0,
            });
        }
        SettingsPanelAction::RelinkClaude(name) => {
            let review = oppi_core::accounts::ClaudeRelink::review(&name)?;
            state.open_child(TuiOverlay::ConfirmSetting {
                label: item.label,
                detail: review.detail(),
                action: ConfirmedSetting::RelinkClaude(review),
                selected: 0,
            });
        }
        SettingsPanelAction::EditValue { prefix, initial } => {
            let mut editor = LineEditor::default();
            editor.replace_buffer(initial);
            state.open_child(TuiOverlay::SettingInput {
                label: item.label,
                detail: item.detail,
                prefix,
                editor,
            });
        }
        SettingsPanelAction::EditCommand(command) => {
            if !state.editor.buffer_preview().is_empty() {
                return Err(
                    "Your draft is still in the prompt. Clear it to insert a command.".into(),
                );
            }
            state.close_overlays();
            state.editor.replace_buffer(command);
        }
        SettingsPanelAction::OpenPanel(panel) => {
            open_settings_subpanel(session, provider, state, panel);
        }
        SettingsPanelAction::OpenSandboxDirectoryPicker { kind, edit } => {
            open_sandbox_directory_overlay(session, state, kind, edit)?;
        }
        SettingsPanelAction::OpenSandboxRootRemovePicker(kind) => {
            open_sandbox_root_remove_overlay(session, state, kind);
        }
        SettingsPanelAction::Model(action) => {
            let model = ModelPickerItem {
                label: item.label,
                detail: item.detail,
                current: item.current,
                action,
            };
            activate_model_picker_item(session, provider, &model)?;
            state.refresh_panel(session, provider);
        }
    }
    session.sync_ui_docks();
    Ok(())
}
