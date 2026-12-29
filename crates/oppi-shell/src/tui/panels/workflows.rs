//! Keyboard actions shared by the retained and Ratatui clients. The selected
//! row carries an immutable target, never a command inferred from display text.
use super::*;
use oppi_protocol::{PlanStage, PresetSuggestions, SuggestedPreset};
use ws::{
    hindsight,
    suggestions::{self, SkillDraft},
};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Flow {
    Doctor,
    Suggestions(PresetSuggestions),
    Draft(SkillDraft),
    Slots(String, Presets),
    Folders,
    Plan,
    Rewind,
    Preview {
        turn: Option<String>,
        data: Value,
    },
    Notes {
        map: Option<Box<graph::Map>>,
        records: Vec<Value>,
        pinned_only: bool,
    },
    Form(Form),
    Decision(Decision),
}
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Form {
    Plan(bool),
    Project,
    Name(String),
    Instructions(String),
    Prompt(ws::PromptFields),
    Note(Value),
}
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Decision {
    Plan { turn: String, run: bool },
    Rewind { turn: Option<String>, token: String },
    Create(SkillDraft),
    Note { record: Value, op: NoteOp },
}
#[derive(Debug, Clone, PartialEq)]
pub(super) enum NoteOp {
    Pin(bool),
    Forget,
    Edit(String),
}

fn panel(kind: Flow, rows: Vec<Field>) -> Panel {
    Panel::new(Page::Flow(Box::new(kind)), rows)
}

impl Flow {
    pub(super) fn id(&self) -> &'static str {
        match self {
            Self::Doctor => "skill-doctor",
            Self::Suggestions(_) => "suggestions",
            Self::Draft(_) => "skill-preview",
            Self::Slots(..) => "suggestion-slot",
            Self::Folders => "cd",
            Self::Plan => "plan",
            Self::Rewind => "rewind",
            Self::Preview { .. } => "restore",
            Self::Decision(_) => "decision",
            Self::Notes { map: Some(_), .. } => "memory-map",
            Self::Notes { .. } => "notes",
            Self::Form(form) => match form {
                Form::Plan(_) => "plan-form",
                Form::Project => "cd-form",
                Form::Name(_) => "skill-name",
                Form::Prompt(_) => "preset-input",
                Form::Instructions(_) => "skill-instructions",
                Form::Note(_) => "note-edit",
            },
        }
    }
    pub(super) fn title(&self) -> String {
        match self {
            Self::Doctor => "Skill doctor".into(),
            Self::Suggestions(scan) => format!(
                "Suggestions · {} prompts in {} session{}",
                scan.scanned,
                scan.sessions,
                if scan.sessions == 1 { "" } else { "s" }
            ),
            Self::Draft(skill) => format!("Skill preview · {}", skill.name),
            Self::Slots(..) => "Save as a preset".into(),
            Self::Folders => "Switch project".into(),
            Self::Plan => "Read-only plan".into(),
            Self::Rewind => "File checkpoints · Newest first".into(),
            Self::Preview { turn, data } => {
                if data["conflicts"].as_array().is_some_and(|c| !c.is_empty()) {
                    "Rewind blocked · No files changed".into()
                } else if turn.is_some() {
                    "Rewind preview".into()
                } else {
                    "Redo preview".into()
                }
            }
            Self::Decision(decision) => decision.labels().0.into(),
            Self::Notes { map: Some(_), .. } => "Hoppi · Memory map".into(),
            Self::Notes { .. } => "Project notes · Hindsight".into(),
            Self::Form(form) => match form {
                Form::Plan(true) => "Request changes",
                Form::Plan(false) => "Plan a task",
                Form::Project => "Open project folder",
                Form::Name(_) => "Name the skill",
                Form::Prompt(fields) => return fields.title(),
                Form::Instructions(_) => "Edit skill instructions",
                Form::Note(_) => "Edit memory",
            }
            .into(),
        }
    }
    pub(super) fn empty(&self) -> &'static str {
        match self {
            Self::Doctor => "No matching skills.",
            Self::Suggestions(_) => {
                "No patterns yet. Try again after three similar requests in this project."
            }
            Self::Slots(..) => "All slots are full. Clear one in /presets first.",
            Self::Rewind => {
                "No file edits to rewind. Checkpoints cover native write and edit tools only."
            }
            Self::Notes { records, .. } if records.is_empty() => {
                "No notes here yet. Use /memory remember <note> to save a decision."
            }
            Self::Notes { .. } => "No notes match this filter.",
            _ => "No matches.",
        }
    }
}

impl Decision {
    fn labels(&self) -> (&'static str, &'static str) {
        match self {
            Self::Plan { run: true, .. } => ("Implement this plan?", "Approve and run"),
            Self::Plan { .. } => ("Discard this plan?", "Discard"),
            Self::Create(_) => ("Create this project skill?", "Create skill"),
            Self::Rewind { turn: Some(_), .. } => ("Restore the listed files?", "Rewind files"),
            Self::Rewind { .. } => ("Reapply file changes?", "Redo changes"),
            Self::Note { op, .. } => match op {
                NoteOp::Forget => ("Forget this note permanently?", "Forget note"),
                NoteOp::Pin(true) => ("Pin this note?", "Pin note"),
                NoteOp::Pin(false) => ("Unpin this note?", "Unpin note"),
                NoteOp::Edit(_) => ("Replace the saved note?", "Save note"),
            },
        }
    }
    fn confirm(self, text: &str) -> Panel {
        let label = self.labels().1;
        panel(
            Flow::Decision(self),
            vec![
                row("Confirm", "Cancel", "Go back without making changes.", text),
                row(
                    "Confirm",
                    label,
                    text,
                    "Press Enter to confirm this action.",
                ),
            ],
        )
    }
}

fn form(form: Form, text: &str, replace: bool) -> Panel {
    let mut p = panel(Flow::Form(form), vec![]);
    p.edit(text.to_owned(), replace);
    p
}

pub(super) fn use_template(state: &mut NativeTuiState, text: String) -> Result<(), String> {
    let Some(fields) = ws::PromptFields::parse(&text) else {
        return state.insert_draft(text);
    };
    if !state.editor.buffer_preview().is_empty() {
        return Err("Clear the current draft before filling a preset.".into());
    }
    push(state, form(Form::Prompt(fields), "", false));
    Ok(())
}

impl Panel {
    pub(crate) fn prompt_preview(&self) -> Option<(String, &'static str)> {
        let Page::Flow(flow) = &self.page else {
            return None;
        };
        let Flow::Form(Form::Prompt(fields)) = flow.as_ref() else {
            return None;
        };
        Some((fields.preview(), fields.current()))
    }
}

fn suggestions_panel(session: &mut ShellSession) -> Result<Panel, String> {
    let scan = suggestions::scan(session)?;
    let rows=scan.items.iter().map(|item|row("Patterns",format!("{} uses",item.uses),&item.template,
        format!("{} project session{}  ·  /skill:{}\nOnly shared instructions are suggested. Review them before saving.",item.sessions,if item.sessions==1{""}else{"s"},item.name))).collect();
    Ok(panel(Flow::Suggestions(scan), rows))
}

fn draft_panel(draft: SkillDraft) -> Panel {
    let path = draft.path.clone();
    let content = format!("{}\n\n{}", path, draft.content);
    let mut p = panel(Flow::Draft(draft), vec![row("Project skill", path, "", "")]);
    p.read(content);
    p
}

fn slots(session: &ShellSession, template: &str) -> Result<Panel, String> {
    let presets = Presets::load(&session.role_profile_path)?;
    let rows = (1..=ws::SLOTS)
        .filter(|n| presets.get(*n).is_none())
        .map(|n| {
            row(
                "Empty slots",
                format!("Slot {n}"),
                template,
                "Enter saves this template across projects. You can edit it in /presets.",
            )
        })
        .collect();
    Ok(panel(Flow::Slots(template.into(), presets), rows))
}

fn start_skill(session: &mut ShellSession, s: &SuggestedPreset) -> Result<Panel, String> {
    let name = suggestions::available_name(session, &s.name);
    suggestions::draft(session, &name, &s.template).map(draft_panel)
}

fn plan(session: &ShellSession) -> Panel {
    let p = &session.plan;
    if !p.active() {
        return form(Form::Plan(false), "", false);
    }
    let mut rows = vec![row(
        "Proposal",
        "Read plan",
        &p.request,
        format!("{}\n\n{}", ws::plan_hint(&p.stage), p.proposal),
    )];
    if p.stage != PlanStage::Drafting {
        rows.push(row(
            "Revision",
            "Revise",
            "Describe what should change.",
            "The next turn can only read project files.",
        ));
        if p.stage == PlanStage::Review {
            rows.push(row(
                "Approval",
                "Implement",
                "Start work under your current permissions.",
                &p.proposal,
            ));
        }
        rows.push(row(
            "Cancel",
            "Discard",
            "End planning without making changes.",
            "This leaves the conversation intact.",
        ));
    }
    panel(Flow::Plan, rows)
}

fn folders(session: &ShellSession) -> Panel {
    let here = Path::new(&session.cwd);
    let mut rows = vec![row(
        "Path",
        "Choose folder",
        &session.cwd,
        "Enter a path or use ~ for home. The current conversation stays in this project.",
    )];
    let mut seen = BTreeSet::new();
    for dir in session.projects.recent().take(6) {
        if seen.insert(dir.clone()) {
            rows.push(row(
                "Recent",
                "Recent",
                dir.display().to_string(),
                "Reopen this project's previous conversation.",
            ));
        }
    }
    if let Some(parent) = here.parent().filter(|p| seen.insert(p.to_path_buf())) {
        rows.push(row(
            "Parent",
            "Parent",
            parent.display().to_string(),
            "Move to the parent folder. Elevated permissions and extra folders reset.",
        ));
    }
    let mut directories = fs::read_dir(here)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|item| item.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
        .filter(|s| {
            !s.starts_with('.')
                && !s.chars().any(char::is_control)
                && !matches!(s.as_str(), "target" | "node_modules")
        })
        .take(512)
        .collect::<Vec<_>>();
    directories.sort_by_key(|s| s.to_lowercase());
    rows.extend(directories.into_iter().map(|dir| {
        row(
            "Folders",
            "Folder",
            dir,
            "Open this project with its own tools, permissions and history.",
        )
    }));
    panel(Flow::Folders, rows)
}

fn checkpoints(session: &mut ShellSession) -> Result<Panel, String> {
    let data = ws::rewind(session, None, false, None)?;
    let mut rows = vec![];
    if data["canRedo"] == true {
        rows.push(row(
            "Redo",
            "Redo",
            "Preview the most recent rewind.",
            "Later manual edits are preserved.",
        ));
    }
    for record in data["checkpoints"].as_array().into_iter().flatten() {
        let files = record["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        let count = files.len();
        rows.push(row("Undo",record["turnId"].as_str().unwrap_or_default(),files.join(", "),format!("{count} file{} in this turn. Preview this turn and all later file edits. Git staging, shell changes and chat are excluded.",if count==1{""}else{"s"})));
    }
    Ok(panel(Flow::Rewind, rows))
}

fn preview(session: &mut ShellSession, turn: Option<String>) -> Result<Panel, String> {
    let data = ws::rewind(session, turn.as_deref(), turn.is_none(), None)?;
    let rows = vec![row("Files", "Preview", ws::rewind_text(&data), "")];
    let mut text = ws::rewind_text(&data);
    if data["conflicts"].as_array().is_some_and(Vec::is_empty) {
        text = text
            .lines()
            .filter(|s| !s.starts_with("Confirm with /rewind "))
            .collect::<Vec<_>>()
            .join("\n");
    }
    let mut p = panel(Flow::Preview { turn, data }, rows);
    p.read(text);
    Ok(p)
}

fn notes(session: &mut ShellSession, map: bool, pinned_only: bool) -> Result<Panel, String> {
    hindsight::ready(session)?;
    let (records, edges) = if map {
        let mut data = hindsight::read_map(session)?;
        (data["nodes"].take(), data["edges"].take())
    } else {
        let mut data = session.request_memory_backend_normalized(
            "memory/backend/list",
            json!({
                "threadId":session.thread_id,"limit":100,"pinnedOnly":pinned_only
            }),
        )?;
        (data["items"].take(), Value::Null)
    };
    note_panel(records, edges, map, pinned_only)
}

pub(super) fn note_at(panel: &Panel, index: usize) -> Option<&Value> {
    let Page::Flow(flow) = &panel.page else {
        return None;
    };
    let Flow::Notes { records, .. } = flow.as_ref() else {
        return None;
    };
    records.get(index)
}
fn note_panel(
    mut records: Value,
    edges: Value,
    map: bool,
    pinned_only: bool,
) -> Result<Panel, String> {
    let mut records = records
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    records.sort_by_key(|r| (r["rank"].as_u64().unwrap_or(u64::MAX), r["pinned"] != true));
    let graph = map.then(|| Box::new(graph::Map::new(&records, &edges)));
    let mut rows = Vec::new();
    for (index, note) in records.iter().enumerate() {
        let id = record_id(note)?;
        let tags = note["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|s| format!("#{s}"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut details = format!(
            "{}  ·  {id}  {tags}",
            note["source"].as_str().unwrap_or("Project")
        );
        let badge = if note["pinned"] == true {
            "◆ Pin".into()
        } else if let Some(rank) = note["rank"].as_u64() {
            format!("◉ #{rank}")
        } else {
            note["layer"].as_str().unwrap_or("Note").into()
        };
        let mut name = badge;
        if let Some(graph) = &graph {
            let neighbors = graph
                .links
                .iter()
                .filter_map(|edge| Some((edge.other(index)?, &edge.label)))
                .collect::<Vec<_>>();
            for (other, link) in neighbors.iter().take(12) {
                details.push_str(&format!(
                    "\n  ├─ {link}  {}",
                    ws::excerpt(records[*other]["content"].as_str().unwrap_or_default(), 88)
                ));
            }
            name = format!("{name}  ⤷ {}", neighbors.len());
            if neighbors.is_empty() {
                details.push_str("\n  No links in this view.");
            }
        }
        rows.push(row(
            "Memory",
            name,
            ws::clean_text(note["content"].as_str().unwrap_or("")),
            ws::clean_text(&details),
        ));
    }
    Ok(panel(
        Flow::Notes {
            map: graph,
            records,
            pinned_only,
        },
        rows,
    ))
}

fn record_id(value: &Value) -> Result<&str, String> {
    value["recordId"]
        .as_str()
        .or_else(|| value["id"].as_str())
        .ok_or_else(|| "Missing memory ID.".into())
}

pub(super) fn open(
    session: &mut ShellSession,
    cmd: &str,
    args: &str,
) -> Result<Option<Panel>, String> {
    let new = match cmd {
        "/plan" if matches!(args, "" | "status" | "show") => plan(session),
        "/cd" if args.is_empty() => folders(session),
        "/presets" if args == "suggest" => suggestions_panel(session)?,
        "/skill-doctor" => {
            let report = ws::skill_doctor(session, "")?;
            let mut p = panel(Flow::Doctor, report.rows);
            p.query = args.trim_start_matches("/skill:").into();
            p.filter();
            p
        }
        "/rewind" if args.is_empty() || args == "list" => checkpoints(session)?,
        "/rewind" if args == "redo" => preview(session, None)?,
        "/rewind" if args.starts_with("turn-") && !args.contains(char::is_whitespace) => {
            preview(session, Some(args.into()))?
        }
        "/memory" | "/mem"
            if matches!(args, "list" | "list pinned" | "map") && hindsight::selected() =>
        {
            notes(session, args == "map", args == "list pinned")?
        }
        _ => return Ok(None),
    };
    Ok(Some(new))
}

fn push(state: &mut NativeTuiState, p: Panel) {
    state.open_child(TuiOverlay::Panel(Box::new(p)));
}

fn switch(
    session: &mut ShellSession,
    provider: &ProviderConfig,
    state: &mut NativeTuiState,
    path: &str,
) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("Choose a project folder.".into());
    }
    if !state.editor.buffer_preview().is_empty() {
        return Err("Keep or clear the current draft before switching projects.".into());
    }
    ws::projects::command(session, provider, path, false)?;
    *state = NativeTuiState::for_session(session, provider);
    Ok(())
}

fn source_document(session: &mut ShellSession, id: &str) -> Result<Value, String> {
    hindsight::ready(session)?;
    session.rpc.request(
        "memory/backend/document",
        json!({"threadId":session.thread_id,"id":id}),
    )
}

fn replace_note(
    session: &mut ShellSession,
    state: &mut NativeTuiState,
    record: Value,
    op: NoteOp,
) -> Result<(), String> {
    let id = record_id(&record)?;
    let current = source_document(session, id)?;
    if current["content"] != record["content"]
        || (current["pinned"] == true) != (record["pinned"] == true)
    {
        return Err("This note changed. Refresh the list before editing.".into());
    }
    let message = match op {
        NoteOp::Forget => {
            session.request_memory_backend_normalized(
                "memory/backend/forget",
                json!({"threadId":session.thread_id,"id":id}),
            )?;
            "Note forgotten."
        }
        NoteOp::Pin(pinned) => {
            session.request_memory_backend_normalized(
                "memory/backend/pin",
                json!({"threadId":session.thread_id,"id":id,"pinned":pinned}),
            )?;
            if pinned {
                "Pinned note."
            } else {
                "Unpinned note."
            }
        }
        NoteOp::Edit(text) => {
            hindsight::update(session, id, json!({"content":text}))?;
            "Note updated."
        }
    };
    // Return to the same filtered list, and never leave the old confirmation active.
    while let Some(previous) = state.parents.pop() {
        if let TuiOverlay::Panel(old) = previous
            && matches!(&old.page,Page::Flow(f) if matches!(f.as_ref(),Flow::Notes{..}))
        {
            let Page::Flow(flow) = &old.page else {
                unreachable!()
            };
            let Flow::Notes {
                map, pinned_only, ..
            } = flow.as_ref()
            else {
                unreachable!()
            };
            state.overlay = None;
            let mut new = notes(session, map.is_some(), *pinned_only)?;
            new.preserve_view(&old);
            new.notice = message.into();
            state.overlay = Some(TuiOverlay::Panel(Box::new(new)));
            return Ok(());
        }
    }
    state.close_overlays();
    session.print_text(message, false)
}

fn commit(
    session: &mut ShellSession,
    provider: &mut ProviderConfig,
    state: &mut NativeTuiState,
    decision: Decision,
) -> Result<(), String> {
    match decision {
        Decision::Plan { turn, run } => {
            if session.plan.turn_id != turn {
                return Err("The plan changed. Review it again.".into());
            }
            session.handle_command(
                if run { "/plan approve" } else { "/plan cancel" },
                provider,
                false,
            )?;
            state.close_overlays();
        }
        Decision::Rewind { turn, token } => {
            let data = ws::rewind(session, turn.as_deref(), turn.is_none(), Some(&token))?;
            state.close_overlays();
            session.print_text(&ws::rewind_text(&data), false)?;
        }
        Decision::Create(draft) => {
            suggestions::create(session, &draft, &draft.confirm)?;
            state.close_overlays();
            session.print_text(
                &format!(
                    "Saved {}. Use /skill:{} with a request.",
                    draft.path, draft.name
                ),
                false,
            )?;
        }
        Decision::Note { record, op } => replace_note(session, state, record, op)?,
    }
    Ok(())
}

pub(super) fn refresh(session: &mut ShellSession, p: &mut Panel) -> Result<(), String> {
    let Page::Flow(flow) = &p.page else {
        return Ok(());
    };
    let mut fresh = match flow.as_ref() {
        Flow::Doctor => panel(Flow::Doctor, ws::skill_doctor(session, "")?.rows),
        Flow::Notes {
            map, pinned_only, ..
        } => notes(session, map.is_some(), *pinned_only)?,
        Flow::Suggestions(_) => suggestions_panel(session)?,
        Flow::Rewind => checkpoints(session)?,
        Flow::Folders => folders(session),
        Flow::Plan => plan(session),
        _ => return Ok(()),
    };
    fresh.preserve_view(p);
    fresh.notice = "Updated".into();
    *p = fresh;
    Ok(())
}

fn submit(
    session: &mut ShellSession,
    provider: &ProviderConfig,
    state: &mut NativeTuiState,
    action: &Form,
    text: &str,
) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Enter a value first.".into());
    }
    match action {
        Form::Prompt(fields) => match fields.next(text)? {
            ws::FillResult::More(next) => push(state, form(Form::Prompt(next), "", false)),
            ws::FillResult::Ready(text) => state.insert_draft(text)?,
        },
        Form::Project => switch(session, provider, state, text)?,
        Form::Plan(revision) => {
            if session.plan.active() != *revision
                || !session.follow_up_queue.is_empty()
                || !session.steering_queue.is_empty()
            {
                return Err(
                    "The conversation changed. Reopen /plan after queued messages finish.".into(),
                );
            }
            session.start_intent(
                text,
                provider,
                false,
                Some("executor"),
                None,
                ws::Start::Draft,
                &[],
            )?;
            state.close_overlays();
        }
        Form::Name(template) | Form::Instructions(template) => {
            let (name, body) = if matches!(action, Form::Name(_)) {
                (text, template.as_str())
            } else {
                (template.as_str(), text)
            };
            let draft = suggestions::draft(session, name, body)?;
            state.back(session, provider);
            state.overlay = Some(TuiOverlay::Panel(Box::new(draft_panel(draft))));
        }
        Form::Note(record) => {
            if text.chars().count() > 16000 {
                return Err("Notes are limited to 16,000 characters.".into());
            }
            if text == record["content"] {
                state.back(session, provider);
                return Ok(());
            }
            let confirm = Decision::Note {
                record: record.clone(),
                op: NoteOp::Edit(text.into()),
            }
            .confirm(text);
            push(state, confirm);
        }
    }
    Ok(())
}

pub(super) fn intercept(
    session: &mut ShellSession,
    provider: &mut ProviderConfig,
    state: &mut NativeTuiState,
    input: &EditorInput,
) -> Result<bool, String> {
    use EditorInput::*;
    let Some(p) = state.panel() else {
        return Ok(false);
    };
    let key = |letter: &str| matches!(input,Text(t) if t.eq_ignore_ascii_case(letter));
    if matches!(p.page, Page::Presets(_))
        && matches!(p.mode, Mode::Browse)
        && (matches!(input, Tab | Right) || key("s"))
    {
        push(state, suggestions_panel(session)?);
        return Ok(true);
    }
    let Page::Flow(flow) = &p.page else {
        return Ok(false);
    };
    let flow = flow.as_ref();
    let item = p.visible.get(p.selected).copied();
    let back = matches!(input, Escape | CtrlC);
    match (flow, &p.mode) {
        (Flow::Form(_), _) | (Flow::Preview { .. } | Flow::Draft(_), Mode::Read(_)) if back => {
            state.back(session, provider)
        }
        (Flow::Form(action), Mode::Edit { editor, .. }) if *input == Enter => {
            let value = editor.buffer_preview().to_owned();
            let form = action.clone();
            submit(session, provider, state, &form, &value)?;
        }
        (Flow::Draft(draft), Mode::Read(_)) => {
            let next = if *input == Enter || key("s") {
                Decision::Create(draft.clone()).confirm(&draft.path)
            } else if key("e") {
                form(
                    Form::Instructions(draft.name.clone()),
                    &draft.template,
                    false,
                )
            } else if key("n") {
                form(Form::Name(draft.template.clone()), &draft.name, true)
            } else if key("p") {
                slots(session, &draft.template)?
            } else {
                return Ok(false);
            };
            push(state, next);
        }
        (Flow::Doctor, Mode::Read(_)) if key("u") => {
            let Some(r) = p.current().filter(|r| r.section == "SKILLS BY CONTEXT") else {
                return Ok(false);
            };
            state.insert_draft(format!("/skill:{} ", r.name))?;
        }
        (Flow::Notes { records, map, .. }, Mode::Read(_)) => {
            let Some(note) = item.and_then(|index| records.get(index)) else {
                return Ok(false);
            };
            if key("b") {
                session.handle_command("/memory dashboard", provider, false)?;
                return Ok(true);
            }
            if !(key("e") || key("p") || *input == Delete) {
                return Ok(false);
            }
            // Graph nodes are individual passages. Confirm an edit, pin or removal
            // against the complete original, even when the note spans many nodes.
            let note = if map.is_some() {
                source_document(session, record_id(note)?)?
            } else {
                note.clone()
            };
            let body = note["content"].as_str().unwrap_or_default();
            if key("e") {
                let edit = form(Form::Note(note.clone()), body, false);
                push(state, edit);
            } else {
                let op = if *input == Delete {
                    NoteOp::Forget
                } else {
                    NoteOp::Pin(note["pinned"] != true)
                };
                let confirm = Decision::Note {
                    record: note.clone(),
                    op,
                }
                .confirm(body);
                push(state, confirm);
            }
        }
        (Flow::Preview { turn, data }, Mode::Read(_)) if *input == Enter => {
            if !data["conflicts"].as_array().is_some_and(Vec::is_empty) {
                return Err("Files changed. Check the conflicts before trying again.".into());
            }
            let token = data["token"]
                .as_str()
                .ok_or("Missing checkpoint confirmation.")?
                .into();
            let count = data["files"].as_array().map(Vec::len).unwrap_or_default();
            let message = format!(
                "{count} file{}  ·  Git staging and chat stay as they are.",
                if count == 1 { "" } else { "s" }
            );
            let confirm = Decision::Rewind {
                turn: turn.clone(),
                token,
            }
            .confirm(&message);
            push(state, confirm);
        }
        (Flow::Decision(action), Mode::Browse) if *input == Enter => {
            if p.selected == 0 {
                state.back(session, provider);
            } else {
                commit(session, provider, state, action.clone())?;
            }
        }
        (Flow::Suggestions(scan), Mode::Browse) if *input == Enter || key("p") || key("e") => {
            let Some(s) = item.and_then(|index| scan.items.get(index)) else {
                return Ok(false);
            };
            if key("e") {
                use_template(state, s.template.clone())?;
            } else {
                let next = if key("p") {
                    slots(session, &s.template)?
                } else {
                    start_skill(session, s)?
                };
                push(state, next);
            }
        }
        (Flow::Slots(template, set), Mode::Browse) if *input == Enter => {
            let Some(slot) = (1..=ws::SLOTS)
                .filter(|n| set.get(*n).is_none())
                .nth(p.selected)
            else {
                return Ok(false);
            };
            set.save(&session.role_profile_path, slot, Some(template))?;
            state.close_overlays();
            session.print_text(
                &format!("Saved preset {slot}. Open /presets to use it."),
                false,
            )?;
        }
        (Flow::Plan, Mode::Browse) if *input == Enter => {
            let Some(row) = p.current() else {
                return Ok(false);
            };
            let next = match row.section {
                "Revision" => form(Form::Plan(true), "", false),
                "Approval" | "Cancel" => {
                    let run = row.section == "Approval";
                    Decision::Plan {
                        turn: session.plan.turn_id.clone(),
                        run,
                    }
                    .confirm(if run {
                        "Start work with current permissions and approval checks."
                    } else {
                        "Keep the conversation and discard the proposal."
                    })
                }
                _ => return Ok(false),
            };
            push(state, next);
        }
        (Flow::Rewind, Mode::Browse) if *input == Enter => {
            let Some(row) = p.current() else {
                return Ok(false);
            };
            let turn = (row.section == "Undo").then(|| row.name.clone());
            push(state, preview(session, turn)?);
        }
        (Flow::Folders, Mode::Browse) if *input == Enter => {
            let Some(row) = p.current() else {
                return Ok(false);
            };
            if row.section == "Path" {
                push(state, form(Form::Project, &session.cwd, true));
            } else {
                let path = row.value.clone();
                switch(session, provider, state, &path)?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmations_start_on_cancel_and_keep_exact_targets() {
        let decision = Decision::Rewind {
            turn: Some("turn-7".into()),
            token: "v91".into(),
        };
        let mut p = decision.clone().confirm("3 files");
        assert_eq!(p.title(), "Restore the listed files?");
        assert_eq!(p.current().unwrap().name, "Cancel");
        p.input(EditorInput::Down).unwrap();
        assert_eq!(p.current().unwrap().name, "Rewind files");
        assert_eq!(p.page, Page::Flow(Box::new(Flow::Decision(decision))));
    }

    #[test]
    fn notes_and_skills_search_tags_names_and_sources_without_losing_indices() {
        let mut p = panel(
            Flow::Doctor,
            vec![
                row("CHECK THESE", "Skipped", "Frontmatter missing", "a"),
                row("SKILLS BY CONTEXT", "lint", "3 loads", "project"),
            ],
        );
        assert_eq!(p.tabs(), ["All", "CHECK THESE", "SKILLS BY CONTEXT"]);
        p.paste("lint".into());
        assert_eq!(p.visible, [1]);
        p.input(EditorInput::Enter).unwrap();
        assert!(matches!(p.mode,Mode::Read(ref r) if r.text.contains("project")));
        let mut p = panel(
            Flow::Notes {
                map: Some(Box::new(graph::Map::new(&[], &Value::Null))),
                records: vec![],
                pinned_only: false,
            },
            vec![
                row("Memory", "Pin", "release", "blue"),
                row("Memory", "Note", "ready", "#green"),
            ],
        );
        p.paste("#GREEN".into());
        assert_eq!(p.visible, [1]);
    }

    #[test]
    fn memory_map_keeps_the_selected_note_across_filter_refresh_and_pin() {
        let records = json!([
            {"id":"a","recordId":"first","content":"Receipt preview","tags":["bill"]},
            {"id":"b","recordId":"second","content":"Receipt exports","tags":["bill"]},
            {"id":"c","recordId":"extra","content":"Delivery estimates"}
        ]);
        let mut p = note_panel(records.clone(), Value::Null, true, false).unwrap();
        p.graph().unwrap().available.set(true);
        p.paste("#bill".into());
        p.input(EditorInput::Down).unwrap();
        p.input(EditorInput::Right).unwrap();
        p.input(EditorInput::PageUp).unwrap();
        assert_eq!(p.current().unwrap().value, "Receipt exports");
        p.input(EditorInput::Backspace).unwrap();
        assert_eq!(p.current().unwrap().value, "Receipt exports");
        p.input(EditorInput::Escape).unwrap();
        assert_eq!(p.current().unwrap().value, "Receipt exports");
        p.paste("#bill".into());
        let mut next = records;
        next[1]["pinned"] = json!(true);
        next[1]["id"] = json!("new-pass");
        let mut fresh = note_panel(next, Value::Null, true, false).unwrap();
        fresh.preserve_view(&p);
        assert_eq!(fresh.selected, 0);
        assert_eq!(fresh.current().unwrap().value, "Receipt exports");
        assert_eq!(fresh.graph().unwrap().camera, p.graph().unwrap().camera);
        assert_eq!(fresh.graph().unwrap().camera.yaw, 15);
        assert_eq!(fresh.graph().unwrap().camera.pitch, 15);
        fresh.input(EditorInput::PageDown).unwrap();
        assert_eq!(fresh.selected, 1, "compact view pages through the list");
        assert_eq!(fresh.graph().unwrap().camera.pitch, 15);
        fresh.input(EditorInput::Home).unwrap();
        assert_eq!(fresh.query, "#bill");
        fresh.input(EditorInput::Enter).unwrap();
        assert!(matches!(fresh.mode, Mode::Read(_)));
    }

    #[test]
    fn project_and_skill_fields_are_single_line_but_notes_keep_line_breaks() {
        for action in [
            Form::Plan(false),
            Form::Project,
            Form::Instructions("review".into()),
            Form::Note(json!({})),
        ] {
            let multi = matches!(action, Form::Plan(_) | Form::Note(_));
            let mut p = form(action, "default", true);
            p.paste("one\r\ntwo".into());
            let Mode::Edit { editor, .. } = p.mode else {
                panic!()
            };
            assert_eq!(
                editor.buffer_preview(),
                if multi { "one\ntwo" } else { "one two" }
            );
        }
    }
}
