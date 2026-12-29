//! Local commands for inspecting and reusing a session. Kept out of the model's
//! tool registry: opening a report never starts a model turn.
use super::*;

pub(crate) mod changes;
pub(crate) mod clipboard;
mod conversation;
pub(crate) mod hindsight;
pub(crate) mod hindsight_service;
mod planning;
mod presets;
pub(crate) mod projects;
pub(crate) mod suggestions;
pub(crate) use projects::Projects;
mod rewind;
pub(crate) use planning::{Start, plan_hint};
pub(crate) use rewind::{rewind, rewind_text};
mod skill_doctor;
pub(crate) use skill_doctor::skill_doctor;
mod reports;

pub(crate) use conversation::*;
pub(crate) use presets::{FillResult, Presets, PromptFields, SLOTS, number as preset_number};
pub(crate) use reports::*;

/// Shell-managed programs must never be selected from a project checkout.
pub(super) fn external_program(name: &str, cwd: &Path) -> Option<PathBuf> {
    let root = cwd.canonicalize().ok()?;
    let name = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(&name))
        .filter(|p| p.is_file())
        .filter_map(|p| p.canonicalize().ok())
        .find(|p| !p.starts_with(&root))
}

pub(crate) fn split(line: &str) -> (&str, &str) {
    let raw = line.trim();
    raw.split_once(char::is_whitespace)
        .map(|(head, tail)| (head, tail.trim_start()))
        .unwrap_or((raw, ""))
}

/// Quoting is optional because the rest of the line is already one path.
/// Do not interpret shell escapes or expand variables in user input.
pub(crate) fn path_argument(value: &str) -> &str {
    for ch in ['"', '\''] {
        if let Some(text) = value.strip_prefix(ch).and_then(|v| v.strip_suffix(ch)) {
            return text;
        }
    }
    value
}

/// Saved content is untrusted terminal data. Retain layout but never replay
/// escape sequences, C1 controls or bidi overrides as terminal instructions.
pub(crate) fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        let control = match ch {
            '\x1b' => chars.next(),
            '\u{9b}' => Some('['),
            '\u{9d}' => Some(']'),
            '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => Some('P'),
            '\n' | '\t' => {
                out.push(ch);
                continue;
            }
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => continue,
            ch if ch.is_control() => continue,
            _ => {
                out.push(ch);
                continue;
            }
        };
        match control {
            Some('[') => {
                while chars.next_if(|c| (' '..='?').contains(c)).is_some() {}
                chars.next_if(|c| ('@'..='~').contains(c));
            }
            Some(']' | 'P' | 'X' | '^' | '_') => {
                // OSC (including hyperlinks), DCS and graphics payloads.
                while let Some(c) = chars.next() {
                    if c == '\u{9c}'
                        || (c == '\x07' && control == Some(']'))
                        || (c == '\x1b' && chars.next_if_eq(&'\\').is_some())
                    {
                        break;
                    }
                }
            }
            Some(' '..='/') => {
                while chars.next_if(|c| (' '..='/').contains(c)).is_some() {}
                chars.next_if(|c| ('0'..='~').contains(c));
            }
            _ => {}
        }
    }
    out
}
/// Use the same order for keyboard traversal and the visible results.
pub(crate) fn search_rank(label: &str, query: &str) -> u8 {
    let keywords = command_search_terms(label);
    let label = label
        .rsplit(" › ")
        .next()
        .unwrap_or(label)
        .trim_start_matches('/')
        .to_ascii_lowercase();
    let q = query.trim_start_matches('/');
    if label == q {
        0
    } else if label.starts_with(q) {
        1
    } else if q.split_whitespace().all(|term| label.contains(term)) {
        2
    } else if keywords.split_whitespace().any(|term| term == q) {
        // A named search hint beats a coincidental mention in another
        // command's arguments (for example file rollback vs memory rollback).
        3
    } else {
        4
    }
}

pub(crate) fn excerpt(text: &str, budget: usize) -> String {
    let line = clean_text(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = line.chars();
    let mut short = chars.by_ref().take(budget).collect::<String>();
    if chars.next().is_some() {
        short.pop();
        short.push('…');
    }
    short
}

fn show(session: &mut ShellSession, label: &str, r: Report, as_json: bool) -> Result<(), String> {
    if as_json {
        session.print_value(label, r.data, true)
    } else {
        session.print_text(&r.text(), false)
    }
}

fn copy_or_print(
    session: &mut ShellSession,
    target: &CopyTarget,
    as_json: bool,
) -> Result<(), String> {
    if as_json {
        return session.print_value("copy", target.json(), true);
    }
    clipboard::copy(&target.text)?;
    session.print_text(&format!("Copied {}.", target.label), false)
}

pub(crate) fn handle(
    session: &mut ShellSession,
    provider: &ProviderConfig,
    line: &str,
    as_json: bool,
) -> Result<bool, String> {
    let (cmd, args) = split(line);
    match cmd {
        "/memory" | "/mem" => return hindsight::command(session, provider, args, as_json),
        "/skill-doctor" => {
            let report = skill_doctor(session, args)?;
            show(session, "skillDoctor", report, as_json)?;
        }
        "/plan" => planning::command(session, provider, args, as_json)?,
        "/rewind" => rewind::command(session, args, as_json)?,
        "/diff" => changes::command(session, args, as_json)?,
        "/status" | "/context" | "/recap" | "/tasks" => {
            if !args.is_empty() {
                return Err(format!("Use {cmd} without arguments."));
            }
            let report = match cmd {
                "/status" => {
                    let title = session_title(session)?;
                    status(session, provider, &title)
                }
                "/context" => context(session, provider),
                "/tasks" => tasks(session)?,
                _ => {
                    let chat = messages(session)?;
                    recap(session, &chat)
                }
            };
            show(session, &cmd[1..], report, as_json)?;
        }
        "/cd" => projects::command(session, provider, args, as_json)?,
        "/pwd" | "/cwd" => {
            if !args.is_empty() {
                return Err("Use /pwd without arguments.".into());
            }
            if as_json {
                session.print_value("pwd", json!(session.cwd), true)?;
            } else {
                session.print_text(&clean_text(&session.cwd), false)?;
            }
        }
        "/rename" | "/name" => {
            if args.is_empty() {
                let (title, suggestion) = rename_fields(session)?;
                if as_json {
                    session.print_value(
                        "rename",
                        json!({"title":title,"suggestion":suggestion}),
                        true,
                    )?;
                } else {
                    let hint = if suggestion != title && !suggestion.is_empty() {
                        format!(" Try /rename {suggestion}")
                    } else {
                        " Use /rename <title> to change it.".into()
                    };
                    session.print_text(&format!("{}{hint}", excerpt(&title, 160)), false)?;
                }
            } else {
                let title = rename(session, args)?;
                if as_json {
                    session.print_value(
                        "renamed",
                        json!({"threadId":session.thread_id,"title":title}),
                        true,
                    )?;
                } else {
                    session.print_text(&format!("Renamed to {title}."), false)?;
                }
            }
        }
        "/presets" => presets::command(session, args, as_json)?,
        "/find" => {
            if args.is_empty() {
                return Err("Use /find <text> to search this conversation.".into());
            }
            let matched: Vec<_> = messages(session)?
                .into_iter()
                .rev()
                .filter(|m| m.matches(args))
                .collect();
            if as_json {
                session.print_value(
                    "find",
                    json!({"matches":matched.iter().map(Message::json).collect::<Vec<_>>()}),
                    true,
                )?;
            } else if matched.is_empty() {
                session.print_text("No matching messages.", false)?;
            } else {
                let lines = matched
                    .iter()
                    .map(|m| format!("{} · {}  {}", m.turn, m.role, excerpt(&m.text, 190)))
                    .collect::<Vec<_>>()
                    .join("\n");
                session.print_text(&lines, false)?;
            }
        }
        "/copy" => {
            let target = if args == "status" {
                let title = session_title(session)?;
                CopyTarget {
                    label: "Session status".into(),
                    kind: "status",
                    ordinal: 1,
                    text: status(session, provider, &title).text(),
                }
            } else {
                copy_target(&messages(session)?, args)?
            };
            copy_or_print(session, &target, as_json)?;
        }
        "/export" => {
            let chat = messages(session)?;
            let title = session_title(session)?;
            let body = markdown(&title, &chat)?;
            match args {
                "" if as_json => session.print_value(
                    "export",
                    json!({"markdown":body,"messages":chat.len()}),
                    true,
                )?,
                "" => session.print_text(&body, false)?,
                "clipboard" => copy_or_print(
                    session,
                    &CopyTarget {
                        label: "Conversation".into(),
                        kind: "markdown",
                        ordinal: 1,
                        text: body,
                    },
                    as_json,
                )?,
                path => {
                    let file = export(Path::new(&session.cwd), path, &body)?;
                    if as_json {
                        session.print_value(
                            "export",
                            json!({"file":file,"messages":chat.len()}),
                            true,
                        )?;
                    } else {
                        session.print_text(
                            &format!("Exported {} messages to {}.", chat.len(), file.display()),
                            false,
                        )?;
                    }
                }
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}
