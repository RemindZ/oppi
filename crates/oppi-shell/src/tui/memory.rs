use super::*;

pub(super) fn memory_settings_panel_items_for_settings(
    s: &MemorySettings,
) -> Vec<SettingsPanelItem> {
    if !workspace::hindsight::selected() {
        return legacy_home(s);
    }
    let connected = workspace::hindsight::connected(s);
    vec![
        switch(
            "Project memory",
            s.enabled,
            if connected && s.enabled {
                "Turn off recall and saving. Your saved notes stay in Hindsight."
            } else if connected {
                "Resume your saved recall and capture preferences for this profile."
            } else if s.enabled {
                "Choose Guided setup below to start saving and recalling project notes."
            } else {
                "Guided setup can connect Hindsight and turn memory on for you."
            },
            "",
        ),
        settings_command_item(
            "Guided setup",
            if connected { "Review" } else { "Start here" },
            "Install or connect Hindsight, pick a model and choose automatic or manual saving.",
            !connected,
            "/memory setup",
        ),
        settings_panel_link_item(
            "Service & updates",
            if connected { "Connected" } else { "Set up" },
            "Connect or check the service. Start, update or restore a local installation.",
            SettingsSubpanel::MemoryStorage,
            false,
        ),
        settings_panel_link_item(
            "Memory model",
            "Review",
            "Pick a Hindsight model and choose how this project saves notes.",
            SettingsSubpanel::MemoryModels,
            false,
        ),
        settings_panel_link_item(
            "Recall & saving",
            if s.hindsight_capture {
                "Turn notes"
            } else if connected {
                "Manual saves"
            } else {
                "Not connected"
            },
            "Choose what goes into a prompt and whether completed turns are saved.",
            SettingsSubpanel::MemoryRecall,
            false,
        ),
        settings_panel_link_item(
            "Notes & map",
            if connected { "Hoppi" } else { "Explore" },
            "Find, pin or edit project notes. Explore their connections on the Hoppi map.",
            SettingsSubpanel::MemoryLibrary,
            false,
        ),
    ]
}

pub(super) fn group(panel: SettingsSubpanel, s: &MemorySettings) -> Vec<SettingsPanelItem> {
    use SettingsSubpanel::*;
    if !workspace::hindsight::selected() {
        return legacy_group(panel, s);
    }
    match panel {
        MemoryStorage => {
            let linked = workspace::hindsight::connected(s);
            let mut rows = vec![
                settings_update_item(
                    if linked {
                        "Disconnect Hindsight"
                    } else {
                        "Connect Hindsight"
                    },
                    if linked { "Connected" } else { "Connect" },
                    if linked {
                        "Stop automatic queries and saving. Existing notes and the service stay in place."
                    } else if workspace::hindsight::managed_endpoint() {
                        "Check 127.0.0.1:8888 and enable recall for new prompts. Automatic saving stays off."
                    } else {
                        "Send new recall queries to OPPI_HINDSIGHT_URL. Matching notes may reach your model. Manual saves only."
                    },
                    false,
                    if linked {
                        "/memory disconnect"
                    } else {
                        "/memory connect"
                    },
                ),
                settings_command_item(
                    "Check service",
                    "Test",
                    "Check reachability and bank size without storing content.",
                    false,
                    "/memory check",
                ),
            ];
            if workspace::hindsight::managed_endpoint() {
                let version = workspace::hindsight_service::bundled_version();
                rows.push(settings_confirm_item(
                    "Start locally",
                    &format!("Docker may download Hindsight {version}. Uses port 8888 and a persistent local volume. Existing installations keep their version."),
                    "/memory start --yes",
                ));
                rows.push(settings_confirm_item(
                    "Update Hindsight",
                    &format!("Update to {version} on a copy of the database. Pause memory in other sessions. Keep room for both versions. Preview with /memory update."),
                    "/memory update --yes",
                ));
                rows.push(settings_confirm_item(
                    "Restore previous",
                    "Restore the version and notes from before the last update. Newer notes stay on a separate volume. Preview with /memory rollback.",
                    "/memory rollback --yes",
                ));
            }
            rows.push(settings_command_item(
                "Memory jobs",
                "View",
                "Inspect recent read and write operations.",
                false,
                "/memory jobs all",
            ));
            rows
        }
        MemoryModels => vec![
            settings_command_item(
                "Recommended model",
                "Review",
                "Compare small models for your provider and see how to sign in separately.",
                false,
                "/memory model",
            ),
            settings_edit_item(
                "Set up provider",
                "Choose",
                "Preview the sign-in or key needed by the shared Docker service. Use a provider and optional model ID only.",
                "/memory model ",
            ),
            settings_command_item(
                "Project extraction",
                "Check",
                "Check how Hindsight currently saves notes in this project.",
                false,
                "/memory extraction",
            ),
            settings_confirm_item(
                "Extract facts",
                "Set up a Hindsight model first. New and edited notes, including enabled turn capture, can use allowance or incur API charges. Observations will be off.",
                "/memory extraction facts --yes",
            ),
            settings_confirm_item(
                "Keep text only",
                "Save new and edited notes as chunks with embeddings. Turn off automatic observations. Existing facts remain.",
                "/memory extraction chunks --yes",
            ),
        ],
        MemoryRecall => vec![
            switch(
                "Pinned notes",
                s.startup_recall,
                "Keep up to four pinned notes in context across tasks.",
                "startup-recall",
            ),
            switch(
                "Related notes",
                s.task_start_recall,
                "Send the current query to Hindsight and include relevant matches in the prompt.",
                "task-start-recall",
            ),
            switch(
                "Save turn notes",
                s.hindsight_capture,
                "Save excerpts of future completed turns. Fact extraction may use model allowance.",
                "capture",
            ),
        ],
        MemoryLibrary => vec![
            settings_command_item(
                "Saved notes",
                "Browse",
                "Search notes, read their contents and manage individual records.",
                false,
                "/memory list",
            ),
            settings_edit_item(
                "Remember a note",
                "Write",
                "Add text after the command. Start with optional tags like #release.",
                "/memory remember ",
            ),
            settings_edit_item(
                "Recall by meaning",
                "Search",
                "Describe what you need. Hindsight returns related notes.",
                "/memory recall ",
            ),
            settings_command_item(
                "Memory map",
                "Terminal",
                "Explore links and the last recall in the terminal.",
                false,
                "/memory map",
            ),
            settings_command_item(
                "Dashboard",
                "Browser",
                "Open the interactive Hoppi map on localhost. This view closes with OPPi.",
                false,
                "/memory dashboard",
            ),
        ],
        _ => legacy_group(panel, s),
    }
}

pub(super) fn legacy_home(s: &MemorySettings) -> Vec<SettingsPanelItem> {
    let count = [
        s.startup_recall,
        s.task_start_recall,
        s.turn_summaries,
        s.idle_consolidation,
    ]
    .into_iter()
    .filter(|on| *on)
    .count();
    let installed = memory_backend_available();
    vec![
        switch(
            "Project memory",
            s.enabled,
            if installed {
                "Use this project's saved context across sessions. Turning this off keeps saved memories."
            } else {
                "Hoppi is missing. Your preference is saved. Install it under Storage & tools to use memory."
            },
            "",
        ),
        settings_panel_link_item(
            "Recall & summaries",
            format!("{count} of 4 on"),
            "Choose when OPPi reads and writes project context.",
            SettingsSubpanel::MemoryRecall,
            false,
        ),
        settings_panel_link_item(
            "Models",
            format!("{} · {}", s.agent_model, s.deep_model),
            "Choose models for summaries and consolidation. Auto follows the backend.",
            SettingsSubpanel::MemoryModels,
            false,
        ),
        settings_panel_link_item(
            "Sync",
            on_off(s.sync_enabled),
            "Optional Git sync. Configure a remote, schedule and encryption.",
            SettingsSubpanel::MemorySync,
            false,
        ),
        settings_panel_link_item(
            "Storage & tools",
            if installed {
                "Available"
            } else {
                "Install Hoppi"
            },
            "Check the backend, open the dashboard or manage local data.",
            SettingsSubpanel::MemoryStorage,
            false,
        ),
    ]
}

fn switch(label: &str, on: bool, detail: &str, key: &str) -> SettingsPanelItem {
    let verb = memory_setting_toggle_arg(on);
    let command = if key.is_empty() {
        format!("/memory {verb}")
    } else {
        format!("/memory {key} {verb}")
    };
    settings_update_item(label, on_off(on), detail, false, command)
}

fn cycle(
    label: &str,
    current: &str,
    detail: &str,
    key: &str,
    choices: &[&str],
) -> SettingsPanelItem {
    let next = next_choice(current, choices);
    settings_update_item(
        label,
        current,
        format!("{detail} Next choice is {next}."),
        false,
        format!("/memory {key} {next}"),
    )
}

fn field(label: &str, value: Option<&str>, detail: &str, key: &str) -> SettingsPanelItem {
    let hidden = key == "sync remote" && value.is_some_and(sync_remote_contains_credentials);
    let initial = if hidden {
        ""
    } else {
        value.unwrap_or_default()
    };
    let value = if hidden {
        sync_remote_display(value)
    } else {
        value
    };
    SettingsPanelItem {
        label: label.to_string(),
        value: value.unwrap_or("Not set").to_string(),
        detail: detail.to_string(),
        current: false,
        action: SettingsPanelAction::EditValue {
            prefix: format!("/memory {key} "),
            initial: initial.to_string(),
        },
    }
}

pub(super) fn legacy_group(panel: SettingsSubpanel, s: &MemorySettings) -> Vec<SettingsPanelItem> {
    use SettingsSubpanel::*;
    match panel {
        MemoryRecall => vec![
            switch(
                "At startup",
                s.startup_recall,
                "Load a short project recap when a session begins.",
                "startup-recall",
            ),
            switch(
                "At task start",
                s.task_start_recall,
                "Look up memories relevant to each new task.",
                "task-start-recall",
            ),
            switch(
                "Save summaries",
                s.turn_summaries,
                "Save a brief summary after a completed turn.",
                "turn-summaries",
            ),
            switch(
                "Consolidate when idle",
                s.idle_consolidation,
                "Combine recent memories during idle time.",
                "idle-dream",
            ),
        ],
        MemoryModels => vec![
            cycle(
                "Summaries",
                &s.agent_model,
                "Model used to summarize completed turns.",
                "agent-model",
                &VALID_MEMORY_AGENT_MODELS,
            ),
            cycle(
                "Consolidation",
                &s.deep_model,
                "Model used for deeper memory cleanup.",
                "deep-model",
                &VALID_DEEP_MEMORY_MODELS,
            ),
        ],
        MemorySync => vec![
            switch(
                "Git sync",
                s.sync_enabled,
                "Share memory via Git. Set up a private remote before enabling.",
                "sync",
            ),
            field(
                "Local folder",
                s.sync_repo_path.as_deref(),
                "Local sync repository. Clear to use the default.",
                "sync repo",
            ),
            field(
                "Remote URL",
                s.sync_repo_url.as_deref(),
                "Git URL without credentials. Clear to unset.",
                "sync remote",
            ),
            settings_panel_link_item(
                "Schedule",
                &s.sync_background,
                "Control startup, exit and background sync.",
                MemorySchedule,
                false,
            ),
            settings_panel_link_item(
                "Privacy & conflicts",
                &s.sync_encryption,
                "Configure encryption and how conflicts are handled.",
                MemoryPrivacy,
                false,
            ),
            settings_panel_link_item(
                "Manual sync",
                "Review",
                "Review a pull, push, or both before running.",
                MemoryManual,
                false,
            ),
        ],
        MemorySchedule => vec![
            switch(
                "Pull on startup",
                s.sync_pull_on_startup,
                "Fetch shared memories when OPPi starts with sync on.",
                "sync pull-startup",
            ),
            switch(
                "Push on exit",
                s.sync_push_on_exit,
                "Send changes to the remote on exit with sync on.",
                "sync push-exit",
            ),
            cycle(
                "Background sync",
                &s.sync_background,
                "How often to sync while working.",
                "sync background",
                &VALID_SYNC_BACKGROUND,
            ),
        ],
        MemoryPrivacy => vec![
            cycle(
                "Encryption",
                if s.sync_encryption == "none" {
                    "none"
                } else {
                    &s.sync_passphrase_source
                },
                "Use a passphrase from an environment variable or file.",
                "sync encryption",
                &["none", "env", "file"],
            ),
            field(
                "Variable name",
                Some(&s.sync_passphrase_env),
                "Enter the environment variable name only. Enables encryption.",
                "sync passphrase-env",
            ),
            field(
                "Key file path",
                s.sync_passphrase_file.as_deref(),
                "Path to a passphrase file. Setting a path enables encryption.",
                "sync passphrase-file",
            ),
            cycle(
                "On conflict",
                &s.sync_conflict_mode,
                "Keep both, keep local, or replace local memories.",
                "sync conflict",
                &VALID_SYNC_CONFLICT_MODES,
            ),
        ],
        MemoryManual => vec![
            settings_confirm_item(
                "Pull & push",
                "Pull remote memories and send local changes.",
                "/memory sync now",
            ),
            settings_confirm_item(
                "Pull",
                "Fetch memories from the shared repository.",
                "/memory sync pull",
            ),
            settings_confirm_item(
                "Push",
                "Send local memories to the shared repository.",
                "/memory sync push",
            ),
        ],
        MemoryStorage => vec![
            settings_command_item(
                "Status",
                "View",
                "Show the runtime, settings and memory count.",
                false,
                "/memory status",
            ),
            settings_command_item(
                "Saved memories",
                "View",
                "List memories saved for this project.",
                false,
                "/memory list",
            ),
            settings_command_item(
                "Dashboard",
                "Open",
                "Start the local memory dashboard.",
                false,
                "/memory dashboard",
            ),
            settings_confirm_item(
                if memory_backend_available() {
                    "Update Hoppi"
                } else {
                    "Install Hoppi"
                },
                "Install the optional Hoppi backend with npm in the OPPi profile.",
                "/memory install-hoppi --yes",
            ),
            settings_update_item(
                "Offer at startup",
                on_off(s.hoppi_install_offer != "dismissed"),
                "Show a reminder if Hoppi is missing.",
                false,
                format!(
                    "/memory install-offer {}",
                    hoppi_install_offer_toggle_arg(&s.hoppi_install_offer)
                ),
            ),
            settings_panel_link_item(
                "Maintenance",
                "Advanced",
                "Preview maintenance, manage jobs or record a handoff.",
                MemoryMaintenance,
                false,
            ),
        ],
        MemoryMaintenance => vec![
            settings_command_item(
                "Jobs",
                "View",
                "Show active memory jobs.",
                false,
                "/memory jobs",
            ),
            settings_command_item(
                "Preview changes",
                "Dry run",
                "See what maintenance would change.",
                false,
                "/memory maintenance dry-run",
            ),
            settings_confirm_item(
                "Apply changes",
                "Run maintenance on stored project memories.",
                "/memory maintenance apply",
            ),
            settings_confirm_item(
                "Record handoff",
                "Save context and todos for the next turn.",
                "/idle-compact compact",
            ),
        ],
        _ => unreachable!("not a memory group"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_remote_keeps_credentials_out_of_the_ui_and_diagnostics() {
        for remote in [
            "https://alice:private-token@host/repo",
            "https://host/project?token=private-token",
        ] {
            let settings = MemorySettings {
                sync_repo_url: Some(remote.into()),
                ..Default::default()
            };
            let items = group(SettingsSubpanel::MemorySync, &settings);
            assert!(!format!("{items:?}").contains("private-token"));
            assert!(!format_memory_settings_status(&settings).contains("private-token"));
            assert!(
                !memory_settings_json(&settings)
                    .to_string()
                    .contains("private-token")
            );
            assert!(memory_settings_command_route(&format!("sync remote {remote}")).is_err());
        }
        for remote in [
            "git@example.com:org/repo.git",
            "ssh://git@example.com/org/repo.git",
            "https://host/repo.git",
        ] {
            assert!(memory_settings_command_route(&format!("sync remote {remote}")).is_ok());
        }
    }
}
