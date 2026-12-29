use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Field {
    pub section: &'static str,
    pub name: String,
    pub value: String,
    pub hint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct Report {
    pub rows: Vec<Field>,
    pub data: Value,
}

impl Report {
    pub(super) fn add(
        &mut self,
        section: &'static str,
        name: impl Into<String>,
        value: impl ToString,
        hint: impl Into<String>,
    ) {
        self.rows.push(Field {
            section,
            name: name.into(),
            value: clean_text(&value.to_string()),
            hint: hint.into(),
        });
    }
    pub fn text(&self) -> String {
        let mut lines = Vec::new();
        let mut previous = "";
        for row in &self.rows {
            if previous != row.section {
                if !lines.is_empty() {
                    lines.push(String::new());
                }
                lines.push(row.section.into());
                previous = row.section;
            }
            lines.push(format!("  {:<17}  {}", row.name, row.value));
        }
        lines.join("\n")
    }
}

pub(crate) fn session_title(session: &mut ShellSession) -> Result<String, String> {
    let reply = session.rpc.request("thread/list", json!({}))?;
    let list: RuntimeListResult<Thread> =
        serde_json::from_value(reply).map_err(|e| format!("Read sessions: {e}"))?;
    Ok(list
        .items
        .into_iter()
        .find(|t| t.id == session.thread_id)
        .and_then(|t| t.title)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| session.thread_id.clone()))
}

pub(crate) fn rename_fields(session: &mut ShellSession) -> Result<(String, String), String> {
    let title = session_title(session)?;
    let suggestion = if title == session.thread_id || title == DEFAULT_SESSION_TITLE {
        title_suggestion(&messages(session)?)
    } else {
        title.clone()
    };
    Ok((title, suggestion))
}

pub(crate) fn rename(session: &mut ShellSession, title: &str) -> Result<String, String> {
    let title = title.trim();
    if title.is_empty() || title.chars().any(char::is_control) || title.chars().count() > 160 {
        return Err("Use a single line of up to 160 characters for the session name.".into());
    }
    session.rpc.request(
        "thread/rename",
        json!({"threadId":session.thread_id,"title":title}),
    )?;
    session.thread_title = Some(title.into());
    Ok(title.into())
}

fn count(n: Option<u64>) -> String {
    n.map(|x| x.to_string())
        .unwrap_or_else(|| "Not reported".into())
}

pub(crate) fn context(session: &ShellSession, provider: &ProviderConfig) -> Report {
    let usage = &session.usage_state;
    let input = usage
        .latest_context_tokens
        .and_then(|n| u64::try_from(n).ok());
    let window = usage
        .latest_context_window
        .or_else(|| session.current_model_context_window(provider))
        .filter(|n| *n > 0);
    let share = input.zip(window).map(|(i, w)| 100.0 * i as f64 / w as f64);
    let settings = &session.compact_settings;
    let mut r = Report {
        data: json!({"inputTokens":input,"windowTokens":window,"inputPercent":share,
            "idleEnabled":settings.idle_enabled,"idleMinutes":settings.idle_minutes,
            "idleThresholdPercent":settings.idle_threshold_percent,"smartThresholdPercent":settings.smart_threshold_percent
        }),
        ..Report::default()
    };
    r.add(
        "Context",
        "Last input",
        count(input),
        "Input tokens in the most recent reported request. The next request can differ.",
    );
    r.add(
        "Context",
        "Model window",
        count(window),
        "Token capacity reported by the provider or model catalog.",
    );
    r.add(
        "Context",
        "Input share",
        share
            .map(|n| format!("{n:.1}%"))
            .unwrap_or_else(|| "Unknown".into()),
        "Last input divided by the model window. Includes instructions and tool context.",
    );
    r.add(
        "Context",
        "Smart threshold",
        format!("{}%", settings.smart_threshold_percent),
        "Use /settings compaction to adjust the reminder.",
    );
    r.add(
        "Context",
        "Idle reminder",
        if settings.idle_enabled {
            format!(
                "{} min · {}%",
                settings.idle_minutes, settings.idle_threshold_percent
            )
        } else {
            "Off".into()
        },
        "Use /idle-compact status to review compaction settings.",
    );
    r
}

pub(crate) fn status(session: &ShellSession, provider: &ProviderConfig, title: &str) -> Report {
    let model = session.model_for_display(provider);
    let usage = &session.usage_state;
    let tokens = &usage.session;
    let context = context(session, provider);
    let sandbox = &session.permission_sandbox_settings;
    let mut r = Report {
        data: json!({
            "threadId":session.thread_id, "title":title, "cwd":session.cwd,
            "state":session.shell_ui_loop_mode(),"provider":model.provider,"model":model.id,
            "effort":model.effort,"fastMode":model.fast,"permissionMode":session.permission_mode.as_str(),
            "memoryEnabled":session.memory_settings.enabled,"memoryActive":hindsight::active(&session.memory_settings),
            "memoryStatus":session.memory_footer_label(),"planStage":session.plan.stage,
            "tokens":{"input":tokens.input_tokens,"output":tokens.output_tokens,"total":tokens.total_tokens,"calls":tokens.provider_calls},
            "context":context.data,
        }),
        ..Report::default()
    };
    r.add(
        "Session",
        "Name",
        title,
        "Use /rename to change this title.",
    );
    r.add(
        "Session",
        "Session ID",
        &session.thread_id,
        "Use /resume with the session ID.",
    );
    r.add(
        "Session",
        "Project",
        &session.cwd,
        "Current working directory for this session.",
    );
    r.add(
        "Session",
        "Model",
        model.status_label(),
        format!("{} / {}", model.provider, model.id),
    );
    r.add(
        "Session",
        "Activity",
        session.shell_ui_loop_mode(),
        "Use /tasks for goals, tasks and background activity.",
    );
    if session.plan.active() {
        r.add(
            "Session",
            "Plan",
            plan_hint(&session.plan.stage),
            "Open /plan to read, revise, implement or discard the proposal.",
        );
    }
    let memory = if hindsight::selected() {
        match session.memory_footer_label().as_str() {
            "Setup" => "Hindsight · Set up".into(),
            "Off" => "Off".into(),
            state => format!("Hindsight · {state}"),
        }
    } else if !session.memory_settings.enabled {
        "Off".into()
    } else if memory_backend_available() {
        "On".into()
    } else {
        "Needs a backend".into()
    };
    r.add(
        "Session",
        "Project memory",
        memory,
        "Use /memory to review recall, saving and connected notes.",
    );
    r.data["authSource"] = json!(provider.auth_source());
    r.add(
        "Usage",
        "Connection",
        provider.connection_label(),
        format!(
            "{} · {}. Change with /login. Use /setup to remember this choice.",
            display_provider_id(provider),
            provider.auth_source().display_label()
        ),
    );
    r.add(
        "Usage",
        "Model",
        model.status_label(),
        format!("{} / {}", model.provider, model.id),
    );
    for (name, value) in &usage.account_details {
        r.add("Usage", name, value, value);
    }
    r.add(
        "Usage",
        "Session tokens",
        tokens.total_tokens,
        "Total reported tokens across requests. This is separate from the model window.",
    );
    r.add(
        "Usage",
        "Input tokens",
        tokens.input_tokens,
        "Cumulative provider input, including reused history.",
    );
    r.add(
        "Usage",
        "Output tokens",
        tokens.output_tokens,
        "Cumulative provider output.",
    );
    r.add(
        "Usage",
        "Metered calls",
        tokens.provider_calls,
        "Only requests with reported token counts are included.",
    );
    let mut limits = Vec::new();
    if let Some(live) = &usage.live_limits {
        for w in [live.five_hour.as_ref(), live.weekly.as_ref()]
            .into_iter()
            .flatten()
        {
            let remaining = w.remaining_percent();
            limits
                .push(json!({"label":w.label,"remainingPercent":remaining,"resetsAt":w.resets_at}));
            let mut label = remaining
                .map(|p| format!("{p:.0}% left"))
                .unwrap_or_else(|| "Unknown".into());
            if let Some(at) = w.resets_at {
                let reset = format_reset_epoch(at);
                if reset == "now" {
                    label.push_str(" · reset due");
                } else {
                    label.push_str(&format!(" · resets in {reset}"));
                }
            }
            r.add(
                "Usage",
                format!("{} limit", w.label),
                label,
                w.panel_label(),
            );
        }
    }
    if let Some(live) = &usage.live_limits {
        for (name, value) in &live.details {
            r.add(
                "Usage",
                name,
                value,
                format!("{name} · {value} · reported by {}", live.source),
            );
            limits.push(json!({"label":name,"value":value}));
        }
    }
    if let Some(api) = &usage.api_limits {
        let (label, hint) = if provider.bridge().is_some() {
            (
                "Plan limits",
                "Allowance reported by the subscription client at the last response.",
            )
        } else {
            (
                "API limits",
                "Remaining rate limits at the last response. These are separate from billing credits.",
            )
        };
        r.add("Usage", label, api, hint);
    }
    if let Some(error) = &usage.live_error {
        r.add(
            "Usage",
            "Usage unavailable",
            error,
            "Check the selected connection and try /usage again.",
        );
    } else if limits.is_empty() && session.usage_pending() {
        r.add(
            "Usage",
            "Allowance",
            "Checking…",
            "Reading provider limits for the selected connection.",
        );
    }
    r.data["limits"] = json!(limits);
    for ((id, source, model), receipt) in &usage.by_model {
        let auth = AuthSource::parse(source).ok();
        let source = usage_source_label(source);
        let detail = receipt.line();
        r.add(
            "Usage",
            match (BridgeClient::for_id(id), auth) {
                (Some(client), Some(AuthSource::Bridge)) => {
                    pretty_model_name(bridge_name(client), model)
                }
                (Some(client), Some(AuthSource::BridgeProfile(name))) => format!(
                    "{} · @{name}",
                    pretty_model_name(bridge_name(client), model)
                ),
                _ => format!("{} · {source}", pretty_model_name(id, model)),
            },
            receipt.summary(),
            format!("{id} · {source} · {model}\n{detail}"),
        );
    }
    r.rows.extend(context.rows);
    r.add(
        "Access",
        "Permissions",
        session.permission_mode.as_str(),
        format!(
            "Selected via {}. Use /permissions to change.",
            session.permission_mode_source
        ),
    );
    r.add(
        "Access",
        "Review timeout",
        format!("{} s", session.permission_review_settings.timeout_ms / 1000),
        "Applies to automatic approval reviews.",
    );
    r.add("Access","Internet policy",format_sandbox_flag_label(sandbox.allow_internet),"Configured sandbox policy. Enforcement depends on the host. See /permissions sandbox validate.");
    r.add(
        "Access",
        "SSH policy",
        format_sandbox_flag_label(sandbox.allow_ssh),
        "Configured sandbox policy. Enforcement depends on the host.",
    );
    r.add(
        "Access",
        "Project roots",
        if sandbox.project_roots.is_empty() {
            "Current project".into()
        } else {
            sandbox.project_roots.join(", ")
        },
        "Use /permissions sandbox for the full policy.",
    );
    r
}

pub(crate) fn recap(session: &ShellSession, chat: &[Message]) -> Report {
    let request = chat.iter().rev().find(|m| m.role == "user");
    let response = request.and_then(|q| {
        chat.iter()
            .rev()
            .find(|m| m.turn == q.turn && m.role == "assistant")
    });
    let todos = active_todos(&session.todo_state);
    let mut r = Report {
        data: json!({
            "threadId":session.thread_id, "request":request.map(|q|excerpt(&q.text,480)),
            "response":response.map(|a|excerpt(&a.text,900)),
            "openTodos":todos,"goal":session.current_goal,"state":session.shell_ui_loop_mode(),
        }),
        ..Report::default()
    };
    if let Some(goal) = &session.current_goal {
        r.add(
            "Recap",
            "Goal",
            &goal.objective,
            session.goal_status_label(),
        );
    }
    r.add(
        "Recap",
        "Last request",
        request
            .map(|q| q.text.as_str())
            .unwrap_or("No messages yet"),
        "Most recent saved prompt in this conversation.",
    );
    r.add(
        "Recap",
        "OPPi replied",
        response
            .map(|a| a.text.as_str())
            .unwrap_or("No reply saved for this request"),
        "Last saved reply for the same turn.",
    );
    for (i, todo) in todos.iter().enumerate() {
        r.add(
            "Recap",
            format!("Open task {}", i + 1),
            todo,
            "From /todos.",
        );
    }
    r.add(
        "Recap",
        "Session",
        session.shell_ui_loop_mode(),
        format!("{} saved messages. Use /find to search them.", chat.len()),
    );
    r
}

/// Background shell tasks are project-scoped. Agent events and queue entries are
/// conversation-scoped. Never include a shell command line or provider trace here.
pub(crate) fn tasks(session: &mut ShellSession) -> Result<Report, String> {
    let mut agents = BTreeMap::new();
    for event in session.thread_events()? {
        match event.kind {
            EventKind::AgentStarted { run } => {
                agents.insert(run.id, (run.agent_name, run.task, "running"));
            }
            EventKind::AgentBlocked { ref run_id, .. }
            | EventKind::AgentCompleted { ref run_id, .. } => {
                if let Some(item) = agents.get_mut(run_id) {
                    item.2 = if matches!(event.kind, EventKind::AgentCompleted { .. }) {
                        "completed"
                    } else {
                        "blocked"
                    };
                }
            }
            _ => {}
        }
    }
    let raw = session.rpc.request("background/list", json!({}))?;
    let list: oppi_protocol::BackgroundListResult =
        serde_json::from_value(raw).map_err(|e| format!("Read background jobs: {e}"))?;
    let mut r = Report::default();
    let mut jobs = Vec::new();
    let mut runs = Vec::new();
    if let Some(goal) = &session.current_goal {
        r.add("Work", "Goal", &goal.objective, session.goal_status_label());
    }
    if session.pending_approval.is_some() {
        r.add(
            "Work",
            "Approval",
            "Waiting",
            "Review the request in the conversation before deciding.",
        );
    }
    if session.pending_question.is_some() {
        r.add(
            "Work",
            "Question",
            "Waiting",
            "Return to the conversation to answer.",
        );
    }
    for (i, todo) in session.todo_state.todos.iter().enumerate() {
        r.add(
            "Work",
            format!("{} · {}", i + 1, todo.status.as_str()),
            &todo.content,
            "From /todos.",
        );
    }
    for (label, queue) in [
        ("Follow-up", &session.follow_up_queue),
        ("Steering", &session.steering_queue),
    ] {
        for value in queue {
            r.add("Work", label, value, "Queued for the current conversation.");
        }
    }
    if r.rows.is_empty() {
        r.add(
            "Work",
            "No tasks yet",
            session.shell_ui_loop_mode(),
            "Use /goal or /todos to track work.",
        );
    }
    for (id, (name, task, state)) in agents {
        runs.push(json!({"id":id,"name":name,"task":task,"status":state}));
        r.add(
            "Agents",
            format!("{name} · {state}"),
            task,
            format!("Run {id}"),
        );
    }
    for job in list.items {
        if !same_project_cwd(&job.cwd, &session.cwd) {
            continue;
        }
        let status = json!(job.status);
        jobs.push(json!({"id":job.id,"status":status,"exitCode":job.exit_code}));
        r.add(
            "Background",
            &job.id,
            status.as_str().unwrap_or("unknown"),
            format!("Project job. Use /background read {} for output.", job.id),
        );
    }
    r.data = json!({"threadId":session.thread_id,"goal":session.current_goal,"todos":session.todo_state.todos,
        "agents":runs,"background":jobs,"queued":session.follow_up_queue.len(),"steering":session.steering_queue.len()});
    Ok(r)
}
