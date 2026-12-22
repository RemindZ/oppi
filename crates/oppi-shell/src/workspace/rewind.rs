use super::*;

pub(crate) fn rewind(
    session: &mut ShellSession,
    turn: Option<&str>,
    redo: bool,
    confirm: Option<&str>,
) -> Result<Value, String> {
    if session.is_turn_running()
        || session.has_pending_pause()
        || session.plan.active()
        || !session.follow_up_queue.is_empty()
        || !session.steering_queue.is_empty()
    {
        return Err("Finish the current work before opening rewind.".into());
    }
    let params = json!({
        "threadId":session.thread_id,"turnId":turn,"redo":redo,"confirm":confirm,
        "sandboxPolicy":sandbox_policy_json_with_settings(session.permission_mode,&session.cwd,&session.permission_sandbox_settings)
    });
    session.rpc.request("checkpoint/rewind", params)
}

pub(crate) fn rewind_text(data: &Value) -> String {
    let redo = data["redo"] == true;
    let mut lines = Vec::new();
    if let Some(files) = data["files"].as_array() {
        lines.push(
            if data["applied"] == true {
                if redo {
                    "File changes reapplied."
                } else {
                    "Files rewound. Use /rewind redo to preview reapplying them."
                }
            } else if redo {
                "Reapply these changes"
            } else {
                "Restore files to before the selected turn"
            }
            .to_owned(),
        );
        for f in files {
            let size = |name: &str| {
                f[name]
                    .as_u64()
                    .map_or_else(|| "absent".to_owned(), |bytes| format!("{bytes} B"))
            };
            lines.push(format!(
                "  {:<9} {}  ·  {} → {}",
                f["action"].as_str().unwrap_or("check"),
                clean_text(f["path"].as_str().unwrap_or("")),
                size("beforeBytes"),
                size("afterBytes")
            ));
        }
        let conflicts = data["conflicts"].as_array().cloned().unwrap_or_default();
        if !conflicts.is_empty() {
            lines.push("Stopped. No files changed.".into());
            lines.extend(conflicts.iter().filter_map(Value::as_str).map(clean_text));
        } else if data["applied"] != true {
            let cmd = if redo {
                "redo".into()
            } else {
                format!("restore {}", data["turns"][0].as_str().unwrap_or("turn-id"))
            };
            lines.push(format!("Confirm with /rewind {cmd} --yes"));
        }
    } else {
        lines.push("File checkpoints · newest first".into());
        if let Some(records) = data["checkpoints"].as_array() {
            if records.is_empty() {
                lines.push("No file edits to rewind in this conversation.".into());
            }
            for record in records {
                lines.push(format!(
                    "  {}  {}",
                    record["turnId"].as_str().unwrap_or(""),
                    record["paths"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(clean_text)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        if data["canRedo"] == true {
            lines.push("Use /rewind redo to preview the last rewind.".into());
        }
        lines.push("Use /rewind <turn-id> to preview that turn and later changes.".into());
    }
    lines.push(
        "Only OPPi file edits are covered. Chat, Git staging and shell commands stay as they are."
            .into(),
    );
    lines.join("\n")
}

pub(super) fn command(session: &mut ShellSession, args: &str, as_json: bool) -> Result<(), String> {
    let parts = args.split_whitespace().collect::<Vec<_>>();
    let (turn, redo, apply) = match parts.as_slice() {
        [] | ["list"] => (None, false, false),
        ["redo"] => (None, true, false),
        ["redo", "--yes"] => (None, true, true),
        ["restore", id, "--yes"] if id.starts_with("turn-") => (Some(*id), false, true),
        [id] | ["restore" | "preview", id] if id.starts_with("turn-") => (Some(*id), false, false),
        _ => return Err("Use /rewind, /rewind <turn-id> or /rewind redo for a preview.".into()),
    };
    let mut data = rewind(session, turn, redo, None)?;
    if apply && data["conflicts"].as_array().is_some_and(Vec::is_empty) {
        data = rewind(
            session,
            turn,
            redo,
            Some(
                data["token"]
                    .as_str()
                    .ok_or("Missing checkpoint confirmation.")?,
            ),
        )?;
    }
    if as_json {
        session.print_value("rewind", data, true)
    } else {
        session.print_text(&rewind_text(&data), false)
    }
}
