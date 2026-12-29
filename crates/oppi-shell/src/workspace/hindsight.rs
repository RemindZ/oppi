//! Hindsight owns memory. Hoppi visualizes the same project bank. Reading a
//! command or opening a menu never consents to automatic sharing.
use super::hindsight_service as service;
use super::*;

pub(crate) fn selected() -> bool {
    matches!(
        env::var("OPPI_MEMORY_BACKEND")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "" | "auto" | "hindsight"
    )
}

pub(crate) fn endpoint() -> String {
    env::var("OPPI_HINDSIGHT_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:8888".into())
        .trim()
        .trim_end_matches('/')
        .to_owned()
}

pub(crate) fn managed_endpoint() -> bool {
    matches!(
        endpoint().as_str(),
        "http://127.0.0.1:8888" | "http://localhost:8888"
    )
}

fn fingerprint() -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, endpoint().as_bytes());
    digest.as_ref()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn connected(settings: &MemorySettings) -> bool {
    settings.hindsight_connection.as_deref() == Some(fingerprint().as_str())
}

pub(crate) fn active(settings: &MemorySettings) -> bool {
    settings.enabled
        && if selected() {
            connected(settings)
        } else {
            memory_backend_available()
        }
}

fn idle(session: &ShellSession) -> Result<(), String> {
    if session
        .hindsight_job
        .as_ref()
        .is_some_and(|job| job.changing)
    {
        return Err(
            "Hindsight maintenance is in progress. Resume memory commands when it finishes.".into(),
        );
    }
    Ok(())
}

pub(crate) fn ready(session: &ShellSession) -> Result<(), String> {
    idle(session)?;
    if !session.memory_settings.enabled {
        return Err("Memory is off. Use /memory on to access saved notes.".into());
    }
    if selected() && !connected(&session.memory_settings) {
        return Err("Use /memory setup to connect Hindsight.".into());
    }
    Ok(())
}

fn status(session: &mut ShellSession, include_version: bool) -> Result<Value, String> {
    let value = session.request_memory_backend_normalized(
        "memory/backend/status",
        json!({"threadId":session.thread_id,"includeVersion":include_version}),
    )?;
    if let Ok(status) = serde_json::from_value::<MemoryStatus>(value.clone()) {
        session.memory_status = Some(status);
        session.sync_ui_docks();
    }
    Ok(value)
}

fn settings(session: &mut ShellSession, setup: bool, as_json: bool) -> Result<(), String> {
    let linked = connected(&session.memory_settings);
    let response = if setup || active(&session.memory_settings) {
        Some(status(session, true))
    } else {
        None
    };
    let (state, value) = match response {
        Some(Ok(info)) => ("Available", info),
        Some(Err(message)) => ("Unavailable", json!({"error":clean_text(&message)})),
        None if !session.memory_settings.enabled => ("Off", json!({})),
        None => ("Not connected", json!({})),
    };
    let s = &session.memory_settings;
    let saving = if s.hindsight_capture {
        "Turn notes"
    } else {
        "Manual only"
    };
    let bank = value["projectId"]
        .as_str()
        .unwrap_or("Created on first save");
    let count = value["memoryCount"].as_u64().unwrap_or_default();
    let pinned = value["pinnedCount"].as_u64().unwrap_or_default();
    let endpoint = if managed_endpoint() {
        "127.0.0.1:8888"
    } else {
        "OPPI_HINDSIGHT_URL"
    };
    let tips = if state == "Available" && !linked {
        "Use /memory setup for guided saving or /memory connect for manual notes only."
    } else if state == "Unavailable" && managed_endpoint() {
        "Run /memory start to review local Docker setup. For an existing service set OPPI_HINDSIGHT_URL before launch."
    } else if state == "Unavailable" {
        "Check OPPI_HINDSIGHT_URL and OPPI_HINDSIGHT_API_KEY. Retry with /memory check."
    } else if !linked {
        "Use /memory setup to connect or /memory check to test the service."
    } else if !s.enabled {
        "Run /memory on to use this connection again."
    } else {
        "/memory remember <note>   /memory recall <query>   /memory map   /memory dashboard"
    };
    let version = value["backendVersion"].as_str();
    let update = version
        .filter(|s| managed_endpoint() && service::newer_release_available(s))
        .map(|_| {
            format!(
                "OPPi offers Hindsight {}. Preview /memory update for a managed Docker install.",
                service::bundled_version()
            )
        });
    if as_json {
        return session.print_value(
            if setup { "memorySetup" } else { "memory" },
            json!({
                "backend":"hindsight","visualizer":"Hoppi","connected":linked,"service":state,
                "runtime":value,"settings":memory_settings_json(s),"next":tips,"update":update
            }),
            true,
        );
    }
    let version = version.map(|v| format!(" {v}")).unwrap_or_default();
    let mut text = format!(
        "Hoppi  /  Hindsight{version}  ·  {state}\n  Service        {endpoint}\n  Project bank   {bank}\n  Saved          {count} notes  ·  {pinned} pinned\n  Capture        {saving}\n  Recall         Pinned {}  ·  Related {}",
        enabled_label(s.startup_recall),
        enabled_label(s.task_start_recall)
    );
    if let Some(error) = value["error"].as_str() {
        text.push_str(&format!("\n\n{error}"));
    }
    text.push_str(&format!("\n\n{tips}"));
    if let Some(update) = update {
        text.push_str(&format!("\n{update}"));
    }
    if setup {
        text.push_str("\n/memory model recommends a small model. /memory extraction controls how this project stores new notes.");
        text.push_str("\nA connection lets OPPi query this endpoint with new prompts. Matching notes can reach your model. Capture is optional. Existing histories stay where they are.");
    }
    session.print_text(&text, false)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Extraction {
    Keep,
    Text,
    Service,
    Model(service::model::Model),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Setup {
    pub install: bool,
    pub extraction: Extraction,
    pub automatic: bool,
}

impl Setup {
    pub(crate) fn new(settings: &MemorySettings) -> Self {
        let linked = connected(settings);
        let install = managed_endpoint() && !linked;
        Self {
            install,
            extraction: if install {
                Extraction::Text
            } else {
                Extraction::Keep
            },
            automatic: !linked || settings.hindsight_capture,
        }
    }

    pub(crate) fn apply(
        &self,
        session: &mut ShellSession,
        provider: &ProviderConfig,
    ) -> Result<(), String> {
        idle(session)?;
        let pending = PendingSetup {
            thread: session.thread_id.clone(),
            previous: session.memory_settings.clone(),
            endpoint: fingerprint(),
            choice: self.clone(),
        };
        if self.install {
            if let Extraction::Model(model) = &self.extraction {
                service::model::check(model)?;
                let args = format!("{} {} --yes", model.provider, model.id);
                service::command(session, provider, "model", &args, false)?;
            } else {
                service::command(session, provider, "start", "--yes", false)?;
            }
            if let Some(job) = &mut session.hindsight_job {
                job.setup = Some(Box::new(pending));
                return Ok(());
            }
        }
        let message = pending.finish(session)?;
        session.print_text(&message, false)
    }
}

// A download may span /new, /memory off or edits from another session.
pub(super) struct PendingSetup {
    thread: String,
    previous: MemorySettings,
    endpoint: String,
    choice: Setup,
}

impl PendingSetup {
    pub(super) fn finish(self, session: &mut ShellSession) -> Result<String, String> {
        if self.thread != session.thread_id
            || self.endpoint != fingerprint()
            || self.previous != session.memory_settings
            || self.previous != load_memory_settings(&session.role_profile_path)
        {
            return Err(
                "The session or memory preferences changed. Run /memory setup again.".into(),
            );
        }
        let info = status(session, false)?;
        let mode = match self.choice.extraction {
            Extraction::Keep => None,
            Extraction::Text => Some("chunks"),
            Extraction::Service | Extraction::Model(_) => Some("facts"),
        };
        if let Some(mode) = mode {
            extraction(session, Some(mode), true)?;
        }
        let mut next = self.previous;
        next.enabled = true;
        next.hindsight_connection = Some(self.endpoint);
        next.hindsight_capture = self.choice.automatic;
        save_memory_settings(&session.role_profile_path, &next)?;
        let was_enabled = session.memory_settings.enabled;
        session.memory_settings = next;
        if !was_enabled {
            session.sync_memory_enabled(true)?;
        }
        session.sync_ui_docks();
        let saving = if self.choice.automatic {
            "Saving new completed turns automatically. Use /memory capture off to pause."
        } else {
            "Saving only notes you add with /memory remember."
        };
        Ok(format!(
            "Hindsight connected · {} project notes. {saving}",
            info["memoryCount"]
        ))
    }
}

fn extraction(
    session: &mut ShellSession,
    mode: Option<&str>,
    confirmed: bool,
) -> Result<Value, String> {
    if confirmed && (session.plan.active() || session.permission_mode == PermissionMode::ReadOnly) {
        return Err(
            "Extraction changes are unavailable in read-only mode or while planning.".into(),
        );
    }
    if confirmed && mode == Some("facts") {
        service::require_fact_model()?;
    }
    session.rpc.request(
        "memory/backend/extraction",
        json!({"threadId":session.thread_id,"mode":mode,"confirmed":confirmed}),
    )
}

fn change(session: &mut ShellSession, setting: &str, as_json: bool) -> Result<(), String> {
    let mut next = session.memory_settings.clone();
    let message = match setting {
        "connect" => {
            let value = status(session, false)?;
            next.enabled = true;
            if !connected(&next) {
                next.hindsight_capture = false;
            }
            next.hindsight_connection = Some(fingerprint());
            let saving = if next.hindsight_capture {
                "Automatic saving is on."
            } else {
                "Use /memory capture on for automatic saving."
            };
            format!(
                "Connected to Hindsight  ·  {} project notes. {saving}",
                value["memoryCount"]
            )
        }
        "disconnect" => {
            next.hindsight_connection = None;
            next.hindsight_capture = false;
            "Disconnected. Saved notes stay in Hindsight.".into()
        }
        "on" | "off" => {
            if setting == "on" {
                ready(session)?;
            }
            next.hindsight_capture = setting == "on";
            if next.hindsight_capture {
                "New completed turns will save brief notes. Hindsight may bill for fact extraction. Check /memory extraction."
                    .into()
            } else {
                "Only explicit /memory remember notes will be saved.".into()
            }
        }
        _ => return Err("Use /memory capture on or /memory capture off.".into()),
    };
    save_memory_settings(&session.role_profile_path, &next)?;
    session.memory_settings = next;
    if setting == "disconnect" {
        session.memory_status = None;
    }
    session.sync_ui_docks();
    if as_json {
        session.print_value("memory",json!({"message":message,"backend":"hindsight","connected":connected(&session.memory_settings),"settings":memory_settings_json(&session.memory_settings)}),true)
    } else {
        session.print_text(&message, false)
    }
}

pub(crate) fn read_map(session: &mut ShellSession) -> Result<Value, String> {
    ready(session)?;
    session
        .rpc
        .request("memory/backend/map", json!({"threadId":session.thread_id}))
}

fn map_command(session: &mut ShellSession, as_json: bool) -> Result<(), String> {
    let value = read_map(session)?;
    if as_json {
        return session.print_value("memoryMap", value, true);
    }
    let mut lines = vec![format!(
        "Hoppi  ·  {} notes  ·  {} connections",
        value["status"]["memoryCount"],
        value["edges"].as_array().map(Vec::len).unwrap_or_default()
    )];
    for note in value["nodes"].as_array().into_iter().flatten().take(24) {
        let degree = value["edges"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["source"] == note["id"] || e["target"] == note["id"])
            .count();
        let badge = if note["pinned"] == true {
            "◆"
        } else if note["rank"].is_number() {
            "◉"
        } else {
            "○"
        };
        lines.push(format!(
            "  {badge} {degree:>2}  {}",
            excerpt(note["content"].as_str().unwrap_or_default(), 85)
        ));
    }
    lines.push("◆ pinned   ◉ last recall   /memory dashboard opens the interactive map".into());
    session.print_text(&lines.join("\n"), false)
}

pub(crate) fn write_note(session: &mut ShellSession, text: &str) -> Result<Value, String> {
    ready(session)?;
    let mut rest = text.trim();
    let mut tags = Vec::new();
    while let Some(tag) = rest.strip_prefix('#') {
        let (tag, next) = split(tag);
        if tag.is_empty() {
            break;
        }
        tags.push(tag);
        rest = next;
    }
    if rest.is_empty() || rest.chars().count() > 16000 {
        return Err("Use /memory remember [#tag] <note> with up to 16,000 characters.".into());
    }
    session.request_memory_backend_normalized("memory/backend/remember",json!({
        "threadId":session.thread_id,"content":rest,"tags":tags,"source":"Manual note","layer":"semantic","sourceSessionId":session.thread_id
    }))
}

pub(crate) fn update(session: &mut ShellSession, id: &str, patch: Value) -> Result<Value, String> {
    ready(session)?;
    let params = memory_backend_update_params_from_settings(
        &session.memory_settings,
        &session.thread_id,
        id,
        patch,
    )?;
    session.request_memory_backend_normalized("memory/backend/update", params)
}

fn outcome(
    session: &mut ShellSession,
    key: &str,
    result: Value,
    message: String,
    as_json: bool,
) -> Result<(), String> {
    if as_json {
        session.print_value(key, result, true)
    } else {
        session.print_text(&clean_text(&message), false)
    }
}

pub(crate) fn command(
    session: &mut ShellSession,
    provider: &ProviderConfig,
    line: &str,
    as_json: bool,
) -> Result<bool, String> {
    let (verb, rest) = split(line);
    if selected() {
        // Preserve the note editing alias /memory update oppi-<id> ...
        if matches!(verb, "start" | "model" | "rollback")
            || verb == "update" && !rest.starts_with("oppi-")
        {
            service::command(session, provider, verb, rest, as_json)?;
            return Ok(true);
        }
        if !matches!(verb, "off" | "disconnect") {
            idle(session)?;
        }
        match (verb, rest) {
            ("" | "status", "") => {
                settings(session, false, as_json)?;
                return Ok(true);
            }
            ("setup" | "check", "") => {
                settings(session, true, as_json)?;
                return Ok(true);
            }
            ("connect" | "disconnect", "") => {
                change(session, verb, as_json)?;
                return Ok(true);
            }
            ("capture" | "turn-summaries", setting) => {
                change(session, setting, as_json)?;
                return Ok(true);
            }
            ("extraction", value) => {
                let args: Vec<_> = value.split_whitespace().collect();
                let (mode, confirmed) = match args.as_slice() {
                    [] => (None, false),
                    [m @ ("chunks" | "facts")] => (Some(*m), false),
                    [m @ ("chunks" | "facts"), "--yes"] => (Some(*m), true),
                    _ => {
                        return Err(
                            "Use /memory extraction facts or chunks. Add --yes to apply.".into(),
                        );
                    }
                };
                ready(session)?;
                let result = extraction(session, mode, confirmed)?;
                if as_json {
                    session.print_value("memoryExtraction", result, true)?;
                } else {
                    session.print_text(
                        result["message"]
                            .as_str()
                            .ok_or("Missing Hindsight extraction result.")?,
                        false,
                    )?;
                }
                return Ok(true);
            }
            ("map", "") => {
                map_command(session, as_json)?;
                return Ok(true);
            }
            (
                "install-hoppi" | "install-offer" | "sync" | "deep-model" | "agent-model"
                | "idle-dream" | "maintenance" | "maintain",
                _,
            ) => {
                return Err("Hindsight manages storage and indexing. Use /memory setup. Legacy Node options require OPPI_MEMORY_BACKEND=node.".into());
            }
            ("list" | "memories" | "dashboard" | "pin" | "unpin" | "forget" | "delete", _) => {
                ready(session)?
            }
            _ => {}
        }
    }
    match (verb, rest) {
        ("remember" | "add", content) => {
            let result = write_note(session, content)?;
            let id = result["record"]["id"].as_str().unwrap_or_default();
            let message = format!("Saved project note  ·  {id}");
            outcome(session, "memoryRemember", result, message, as_json)?;
        }
        ("recall" | "search", q) if !q.is_empty() => {
            ready(session)?;
            let result=session.request_memory_backend_normalized("memory/backend/recall",json!({
                "threadId":session.thread_id,"prompt":q,"includeStartup":false,"includeTask":true
            }))?;
            let text = result["contextMarkdown"]
                .as_str()
                .or_else(|| result["omittedReason"].as_str())
                .unwrap_or("No matching notes.")
                .to_owned();
            outcome(session, "memoryRecall", result, text, as_json)?;
        }
        ("edit" | "update", args) => {
            let (id, rest) = split(args);
            let Some(patch) = rest.strip_suffix(" --yes") else {
                session.print_text(
                    &format!(
                        "Review the edit, then run /memory edit {id} content <new text> --yes."
                    ),
                    as_json,
                )?;
                return Ok(true);
            };
            let params = if let Some(content) = patch.strip_prefix("content ") {
                if content.trim().is_empty() {
                    return Err("Enter the revised text.".into());
                }
                json!({"content":content})
            } else {
                parse_memory_update_patch_args(&patch.split_whitespace().collect::<Vec<_>>())?
            };
            let result = update(session, id, params)?;
            outcome(
                session,
                "memoryEdit",
                result,
                format!("Updated {id}."),
                as_json,
            )?;
        }
        ("supersede", args) => {
            ready(session)?;
            let fields = args.split_whitespace().collect::<Vec<_>>();
            let [old, new, "--yes"] = fields.as_slice() else {
                session.print_text(
                    "Confirm with /memory supersede <old ID> <replacement ID> --yes.",
                    as_json,
                )?;
                return Ok(true);
            };
            let params = memory_backend_supersede_params_from_settings(
                &session.memory_settings,
                &session.thread_id,
                old,
                new,
            )?;
            let result =
                session.request_memory_backend_normalized("memory/backend/supersede", params)?;
            outcome(
                session,
                "memorySupersede",
                result,
                format!("Replaced {old} with {new}."),
                as_json,
            )?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub(crate) fn capture(
    session: &mut ShellSession,
    events: &[Event],
    turn_id: &str,
) -> Result<(), String> {
    // Use this completed turn only. Never replay previous sessions into a new bank.
    let mut prompt = None;
    let mut response = None;
    for event in events
        .iter()
        .filter(|e| e.turn_id.as_deref() == Some(turn_id))
    {
        if let EventKind::ItemCompleted { item } = &event.kind {
            match &item.kind {
                ItemKind::UserMessage { text, .. } => prompt = Some(text.trim()),
                ItemKind::AssistantMessage { text } if !text.trim().is_empty() => {
                    response = Some(text.trim())
                }
                _ => {}
            }
        }
        if oppi_protocol::ThreadPlan::decision(event) == Some("draft") {
            return Ok(());
        }
    }
    let (Some(task), Some(reply)) = (prompt, response) else {
        return Ok(());
    };
    if task.starts_with(['<', '/', '!']) || task.len() < 10 || reply.len() < 15 {
        return Ok(());
    }
    let note = format!("{}\n\n{}", excerpt(task, 440), excerpt(reply, 1240));
    session.request_memory_backend_normalized("memory/backend/remember",json!({
        "threadId":session.thread_id,"content":note,"tags":["turn"],"layer":"episodic","source":"Completed turn",
        "automatic":true,
        "sourceSessionId":format!("{}:{turn_id}",session.thread_id)
    }))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_connection_suggests_automatic_saves_without_changing_a_connected_preference() {
        let mut settings = MemorySettings::default();
        assert!(Setup::new(&settings).automatic);
        assert!(!active(&settings) && !settings.hindsight_capture);
        settings.hindsight_connection = Some(fingerprint());
        assert!(!Setup::new(&settings).automatic);
        assert_eq!(Setup::new(&settings).extraction, Extraction::Keep);
        settings.hindsight_capture = true;
        assert!(Setup::new(&settings).automatic);
    }
}
