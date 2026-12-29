use super::*;

pub(super) fn open(state: &mut NativeTuiState, search: &str) {
    let query = search.trim().to_string();
    let selected = first_visible_settings_index(&items(), &query).unwrap_or_default();
    state.open_child(TuiOverlay::Help { selected, query });
}

pub(super) fn items() -> Vec<SettingsRootItem> {
    let mut rows = Vec::new();
    for (group, commands) in help_groups() {
        for spec in commands {
            let action = match spec.command {
                "/settings" | "/permissions" | "/model" | "/effort" | "/theme" | "/login"
                | "/memory" | "/sessions" | "/tree" | "/setup" | "/fast" | "/status" | "/diff"
                | "/copy" | "/find" | "/recap" | "/tasks" | "/presets" | "/rename" | "/export"
                | "/context" | "/footer" | "/plan" | "/rewind" | "/skill-doctor" | "/cd" => {
                    SettingsRootAction::GuideCommand(spec.command)
                }
                "/help" => SettingsRootAction::Shortcut,
                other => SettingsRootAction::InsertCommand(if spec.usage == other {
                    other.to_string()
                } else {
                    format!("{other} ")
                }),
            };
            rows.push(SettingsRootItem {
                section: group,
                label: spec.command,
                value: spec.description.to_string(),
                detail: spec.usage,
                action,
            });
        }
        if group == "Start" {
            rows.extend(
                HELP_KEYS
                    .iter()
                    .map(|&(key, label, detail)| SettingsRootItem {
                        section: "Keys",
                        label: key,
                        value: label.into(),
                        detail,
                        action: SettingsRootAction::Shortcut,
                    }),
            );
        }
    }
    rows
}

/// One concrete use is easier to skim than a full command grammar. Keep the
/// complete grammar in the search index and in line-mode help.
fn example(label: &str) -> Option<(&'static str, &'static str)> {
    Some(match label {
        "/setup" => (
            "Account → access → memory → theme",
            "Choose a profile, then review the changes before saving.",
        ),
        "/settings" => (
            "/settings memory",
            "Type part of a name to filter across sections. Esc clears the search.",
        ),
        "/help" => (
            "/help shortcuts",
            "F1 opens this guide. Alt+K toggles the shortcut strip below the prompt.",
        ),
        "/attach" => (
            "/attach screenshot.png",
            "Attach up to four images. Alt+V pastes a screenshot on Windows. Backspace in an empty prompt removes the last one.",
        ),
        "/images" => (
            "/settings images",
            "Previews appear in the prompt and chat history by default. Hide them or block sending separately.",
        ),
        "/permissions" => (
            "/permissions read-only",
            "Use read-only to explore a project. Default asks before ordinary writes.",
        ),
        "/login" => (
            "/login account",
            "Pick a profile, use /login key for private entry or /login manage to renew and remove saved connections.",
        ),
        "/model" => (
            "Ctrl+L",
            "Choose a model. Shift+Tab or /model refresh checks this connection without switching models.",
        ),
        "/effort" => (
            "/effort persistent",
            "Shift+Tab cycles supported levels. Auto restores the model default.",
        ),
        "/fast" => (
            "/fast status",
            "Check how much plan allowance or credit the selected model uses. Speed stays the same.",
        ),
        "/theme" => (
            "/theme preview",
            "Browse the available colours before saving.",
        ),
        "/startup" => (
            "/startup replay",
            "Preview the three-second logo. Start typing to skip it. Use /startup animation off to disable it.",
        ),
        "/plan" => (
            "/plan Add a CSV export",
            "Review a read-only proposal. Type changes to revise it. Approval restores your usual permissions.",
        ),
        "/rewind" => (
            "/rewind redo",
            "Preview a file checkpoint. Later edits block restoration. Shell commands and Git staging stay untouched.",
        ),
        "/cd" => (
            "/cd -",
            "Return to your previous project and session. Finish active work first.",
        ),
        "/diff" => (
            "/diff staged",
            "Enter opens a patch. Use [ and ] to jump between hunks, Tab to change files.",
        ),
        "/presets" => (
            "/presets suggest",
            "Look for recurring prompts in this project. Save a template or preview a new skill.",
        ),
        "/skill-doctor" => (
            "/skill-doctor",
            "See skill usage, estimated context costs and setup problems. Open a skill and press U to use it.",
        ),
        "/tasks" => (
            "/tasks",
            "Check a pending decision, goal, to-do or running command without interrupting the turn.",
        ),
        "/recap" => (
            "/recap",
            "Read the last exchange locally. No model request.",
        ),
        "/find" => (
            "/find invoice",
            "Tab moves to the next match. Press E on a user message to reuse it.",
        ),
        "/copy" => (
            "/copy code 1",
            "Copy a code block or a reply without terminal decoration.",
        ),
        "/rename" => (
            "/rename Invoice formatting",
            "Give the session a name you can find later with /resume.",
        ),
        "/export" => (
            "/export notes.md",
            "Save this conversation as Markdown. Existing files are kept. Check for private details before sharing.",
        ),
        "/memory" if workspace::hindsight::selected() => (
            "/memory map",
            "Run /memory setup for installation, model choice and automatic saving. Test with /memory check. In the map use ←→ to orbit or Tab for the list. Open /memory dashboard for the browser map.",
        ),
        "/footer" => (
            "/footer status",
            "Choose what appears in the status bar. Alt+K toggles the shortcut strip.",
        ),
        "/context" => (
            "/context",
            "See what the model last reported and how much room is left.",
        ),
        "/status" => (
            "/status",
            "Check the active model, permissions and workspace. Use ← and → to switch views.",
        ),
        "/steer" => (
            "/steer Keep the API unchanged",
            "Redirect a running turn. Enter alone queues a follow-up.",
        ),
        "/review" => (
            "/review Check error handling",
            "Ask for findings focused on one risk. Use /diff to inspect changes locally.",
        ),
        "/fork" => (
            "/fork Alternative approach",
            "Continue a copy of the conversation. Both sessions use the same files.",
        ),
        "/resume" => ("/resume", "Reopen a saved session from this project."),
        "/exit" => (
            "/exit",
            "Close OPPi and keep the printed command to resume later.",
        ),
        _ => return None,
    })
}

pub(super) fn detail(item: &SettingsRootItem) -> String {
    if item.section == "Keys" {
        return item.detail.into();
    }
    let alias = find_slash_command_spec(item.label)
        .filter(|spec| !spec.aliases.is_empty())
        .map(|spec| format!("\nAliases {}", spec.aliases.join(", ")))
        .unwrap_or_default();
    let action = match item.action {
        SettingsRootAction::GuideCommand(_) => "Enter opens this panel",
        SettingsRootAction::Shortcut => "F1 toggles this guide",
        _ => "Enter fills the prompt for review",
    };
    let usage = if let Some((example, tip)) = example(item.label) {
        let grammar = if item.detail == item.label {
            String::new()
        } else {
            format!("\nUsage {}", item.detail)
        };
        format!("{example}\n{tip}{grammar}")
    } else {
        item.detail.into()
    };
    format!("{} · {action}\n{usage}{alias}", item.value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_hints_find_existing_commands_without_registering_shortcuts() {
        let guide = items();
        for (hint, command) in [
            ("auth", "/login"),
            ("checkpoint", "/rewind"),
            ("hippo", "/memory"),
            ("recurring", "/presets"),
            ("rollback", "/rewind"),
            ("intro", "/startup"),
            ("orbit", "/memory"),
        ] {
            let selected = first_visible_settings_index(&guide, hint)
                .unwrap_or_else(|| panic!("no command for {hint}"));
            assert_eq!(guide[selected].label, command);
            let search = format!("/{hint}");
            assert!(find_slash_command_spec(&search).is_none());
            assert!(
                slash_palette_for_buffer(&search, 0)
                    .unwrap()
                    .items
                    .iter()
                    .any(|i| i.insert.trim() == command)
            );
        }
        let rollback = slash_palette_for_buffer("/rollback", 0).unwrap();
        assert_eq!(rollback.items[0].insert.trim(), "/rewind");
        for q in ["memory rollback", "Hindsight update", "3d map"] {
            let index = first_visible_settings_index(&guide, q).unwrap();
            assert_eq!(guide[index].label, "/memory", "{q}");
        }
    }

    #[test]
    fn bare_picker_enter_never_selects_an_argument_just_because_of_a_space() {
        for name in ["/copy", "/diff", "/presets", "/footer"] {
            let buffer = format!("{name} ");
            assert_eq!(
                slash_palette_accept(&buffer, 0, false, true),
                None,
                "{buffer}"
            );
            assert!(matches!(
                slash_palette_accept(&buffer, 0, false, false),
                Some(SlashPaletteAccept::Insert(_))
            ));
        }
        for (partial, full) in [
            ("/copy co", "/copy code"),
            ("/diff st", "/diff staged"),
            ("/presets se", "/presets set "),
        ] {
            assert_eq!(
                slash_palette_accept(partial, 0, false, false),
                Some(SlashPaletteAccept::Insert(full.into()))
            );
        }
    }

    #[test]
    fn local_commands_open_from_help_and_have_exact_palette_entries() {
        let rows = items();
        for name in [
            "/status",
            "/context",
            "/recap",
            "/tasks",
            "/diff",
            "/copy",
            "/find",
            "/presets",
            "/plan",
            "/rewind",
            "/skill-doctor",
            "/cd",
            "/rename",
            "/export",
            "/footer",
        ] {
            let item = rows
                .iter()
                .find(|row| row.label == name)
                .unwrap_or_else(|| panic!("missing {name}"));
            assert!(matches!(item.action, SettingsRootAction::GuideCommand(key) if key == name));
            let palette = slash_palette_for_buffer(name, 0).unwrap();
            assert_eq!(palette.items[0].insert, name);
        }
        for (alias, cmd) in [
            ("/config", "/settings"),
            ("/branch", "/fork"),
            ("/ps", "/background"),
            ("/name", "/rename"),
            ("/statusline", "/footer"),
        ] {
            assert_eq!(find_slash_command_spec(alias).unwrap().command, cmd);
        }
    }
    #[test]
    fn short_prose_cannot_turn_into_approval_and_partial_capture_cannot_opt_in() {
        for text in ["/plan a", "/plan app", "/plan c"] {
            assert!(slash_palette_accept(text, 0, false, true).is_none());
        }
        assert!(matches!(
            slash_palette_accept("/memory cap", 0, false, true),
            Some(SlashPaletteAccept::Insert(_))
        ));
    }

    #[test]
    fn hindsight_and_planning_actions_are_discoverable_without_legacy_noise() {
        for value in [
            "/memory setup",
            "/memory connect",
            "/memory remember ",
            "/memory recall ",
            "/memory map",
            "/memory dashboard",
            "/memory capture on",
            "/presets suggest",
            "/rewind redo",
            "/plan approve",
            "/plan cancel",
            "/cd -",
        ] {
            let command = value.split_once(' ').unwrap().0;
            let items = slash_arg_suggestions(command, "");
            assert!(items.iter().any(|i| i.insert == value), "{value}");
        }
        let items = slash_arg_suggestions("/memory", "");
        assert!(
            !items
                .iter()
                .any(|i| i.insert.contains("install-hoppi") || i.insert.contains("memory sync"))
        );
        let guide = format_settings_command_panel("memory").unwrap();
        assert!(
            guide.contains("Hindsight")
                && guide.contains("/memory map")
                && !guide.contains("install-hoppi")
        );
    }

    #[test]
    fn guide_prefers_an_exact_command_and_finds_workflow_examples() {
        let rows = items();
        for (q, name) in [
            ("memory", "/memory"),
            ("model", "/model"),
            ("fast", "/fast"),
            ("skills", "/skills"),
            ("hunks", "/diff"),
            ("recurring", "/presets"),
            ("CSV export", "/plan"),
            ("hindsight", "/memory"),
        ] {
            let i = first_visible_settings_index(&rows, q)
                .unwrap_or_else(|| panic!("no results for {q}"));
            assert_eq!(rows[i].label, name, "{q}");
        }
        let diff = rows.iter().find(|r| r.label == "/diff").unwrap();
        assert!(detail(diff).contains("/diff staged"));
    }

    #[test]
    fn help_covers_the_palette_once_and_never_executes_a_command_with_side_effects() {
        let rows = items();
        for action in ["/skills", "/follow-up", "/steer", "/interrupt"] {
            assert!(rows.iter().any(|r| r.label == action), "missing {action}");
        }
        for spec in visible_slash_command_specs() {
            assert_eq!(
                rows.iter().filter(|row| row.label == spec.command).count(),
                1
            );
        }
        for command in [
            "/logout",
            "/interrupt",
            "/exit",
            "/init",
            "/review",
            "/new",
            "/bug-report",
        ] {
            let item = rows.iter().find(|row| row.label == command).unwrap();
            assert!(
                matches!(&item.action, SettingsRootAction::InsertCommand(cmd) if cmd.trim() == command)
            );
        }
        let row = first_visible_settings_index(&rows, "memory").unwrap();
        assert_eq!(rows[row].label, "/memory");
        assert!(matches!(
            rows[row].action,
            SettingsRootAction::GuideCommand("/memory")
        ));
        assert!(
            rows.iter()
                .any(|row| row.section == "Keys" && row.label == "Alt+K")
        );
    }
}
