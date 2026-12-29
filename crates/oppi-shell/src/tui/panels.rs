//! Native workspace panels. Keep keyboard behavior identical across both renderers.
//! Only the outer controller performs clipboard, file and session writes.
use super::*;
use crate::workspace::{self as ws, Field, Presets, changes};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, OnceLock};
pub(crate) mod graph;
mod workflows;

#[derive(Debug, Clone, PartialEq)]
enum Page {
    Status(String),
    Tasks,
    Recap,
    Find,
    Copy(Vec<ws::Message>),
    Presets(Presets),
    Rename,
    Export(String),
    Diff(Option<changes::Changes>),
    Flow(Box<workflows::Flow>),
}

/// A large patch is wrapped only when opened or resized, never on a timer tick.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Reading {
    pub text: String,
    pub wrapped: RefCell<Option<(usize, Vec<String>)>>,
    pub patch: RefCell<Option<changes::PatchIndex>>,
    pub hunk: Cell<Option<usize>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Mode {
    Browse,
    Read(Reading),
    Edit { editor: LineEditor, replace: bool },
    Confirm { next: Option<String>, yes: bool },
}

#[derive(Debug, Clone, PartialEq)]
enum Action {
    Stay,
    Back,
    Insert(String),
    Copy(String, String),
    Rename(String),
    Export(String),
    Save(Option<String>),
}

#[derive(Debug, Clone, PartialEq)]
enum GitRead {
    List(changes::Changes),
    Patch(String),
}

type Pending = Arc<OnceLock<Result<GitRead, String>>>;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Panel {
    page: Page,
    pub mode: Mode,
    pub rows: Vec<Field>,
    pub visible: Vec<usize>,
    pub selected: usize,
    pub tab: usize,
    pub query: String,
    pub notice: String,
    pub scroll: Cell<usize>,
    pub page_size: Cell<usize>,
    pub seek: Cell<bool>,
    pending: Option<Pending>,
}

const STAGES: [&str; 4] = ["All", "staged", "unstaged", "untracked"];

fn row(
    section: &'static str,
    name: impl Into<String>,
    value: impl Into<String>,
    hint: impl Into<String>,
) -> Field {
    Field {
        section,
        name: ws::clean_text(&name.into()),
        value: value.into(),
        hint: hint.into(),
    }
}

impl Panel {
    fn new(page: Page, rows: Vec<Field>) -> Self {
        let mut panel = Self {
            page,
            mode: Mode::Browse,
            rows,
            visible: vec![],
            selected: 0,
            tab: 0,
            query: String::new(),
            notice: String::new(),
            scroll: Cell::new(0),
            page_size: Cell::new(6),
            seek: Cell::new(false),
            pending: None,
        };
        panel.filter();
        panel
    }

    pub(crate) fn graph(&self) -> Option<&graph::Map> {
        let Page::Flow(flow) = &self.page else {
            return None;
        };
        let workflows::Flow::Notes { map, .. } = flow.as_ref() else {
            return None;
        };
        map.as_deref()
    }
    fn graph_mut(&mut self) -> Option<&mut graph::Map> {
        let Page::Flow(flow) = &mut self.page else {
            return None;
        };
        let workflows::Flow::Notes { map, .. } = flow.as_mut() else {
            return None;
        };
        map.as_deref_mut()
    }
    fn preserve_view(&mut self, old: &Self) {
        self.tab = old.tab;
        self.query.clone_from(&old.query);
        self.selected = old.selected;
        self.filter();
        if let (Some(a), Some(b)) = (old.graph(), self.graph_mut()) {
            b.camera = a.camera;
        }
        // Pinning can reorder rows. Passage IDs may also change after an
        // edit, in which case stay on the original document if still shown.
        if let Some(selected) = old
            .visible
            .get(old.selected)
            .and_then(|i| workflows::note_at(old, *i))
        {
            let found = |field: &str| {
                self.visible.iter().position(|&i| {
                    workflows::note_at(self, i).is_some_and(|next| {
                        selected[field].is_string() && next[field] == selected[field]
                    })
                })
            };
            self.selected = found("id")
                .or_else(|| found("recordId"))
                .unwrap_or(self.selected);
        }
    }

    pub fn id(&self) -> &'static str {
        match self.page {
            Page::Status(_) => "status",
            Page::Tasks => "tasks",
            Page::Recap => "recap",
            Page::Find => "find",
            Page::Copy(_) => "copy",
            Page::Presets(_) => "presets",
            Page::Rename => "rename",
            Page::Export(_) => "export",
            Page::Diff(_) => "diff",
            Page::Flow(ref flow) => flow.id(),
        }
    }

    pub fn title(&self) -> String {
        if let Page::Flow(flow) = &self.page {
            return flow.title();
        }
        match &self.mode {
            Mode::Confirm { next, .. } => {
                return format!(
                    "{} preset {}?",
                    if next.is_some() { "Replace" } else { "Clear" },
                    self.selected + 1
                );
            }
            Mode::Edit { .. } => {
                return match self.page {
                    Page::Presets(_) => format!("Edit preset {}", self.selected + 1),
                    Page::Rename => "Rename session".into(),
                    _ => "Save as Markdown".into(),
                };
            }
            Mode::Read(_) => {
                return self.current().map_or_else(
                    || self.id().into(),
                    |r| {
                        if self.id() == "diff" {
                            format!("{} · {}", r.section, r.value)
                        } else {
                            r.name.clone()
                        }
                    },
                );
            }
            _ => {}
        }
        match &self.page {
            Page::Status(_) => "Session status".into(),
            Page::Tasks => "Tasks".into(),
            Page::Recap => "Last exchange".into(),
            Page::Find => "Find in conversation".into(),
            Page::Copy(_) => "Copy reply".into(),
            Page::Presets(_) => "Prompt presets".into(),
            Page::Rename => "Rename session".into(),
            Page::Export(_) => "Export conversation".into(),
            Page::Diff(Some(changes)) => format!("Changes · {}", changes.branch),
            Page::Diff(None) => "Changes".into(),
            Page::Flow(flow) => flow.title(),
        }
    }

    pub fn current(&self) -> Option<&Field> {
        self.visible.get(self.selected).map(|&i| &self.rows[i])
    }

    pub fn tabs(&self) -> Vec<&'static str> {
        match self.page {
            Page::Diff(_) => STAGES.to_vec(),
            Page::Flow(_) if self.id() == "skill-doctor" => {
                let mut tabs = vec!["All"];
                for field in &self.rows {
                    if !tabs.contains(&field.section) {
                        tabs.push(field.section);
                    }
                }
                tabs
            }
            Page::Status(_) | Page::Tasks => {
                let mut tabs = Vec::new();
                for f in &self.rows {
                    if !tabs.contains(&f.section) {
                        tabs.push(f.section);
                    }
                }
                tabs
            }
            _ => Vec::new(),
        }
    }

    pub fn reply_label(&self) -> Option<String> {
        if let Page::Copy(replies) = &self.page {
            let time = if self.tab == 0 {
                "Latest reply"
            } else {
                "Earlier reply"
            };
            return Some(format!(
                "{time}  {}/{}  ·  {}",
                self.tab + 1,
                replies.len(),
                replies[self.tab].turn
            ));
        }
        None
    }

    pub fn searchable(&self) -> bool {
        matches!(
            self.id(),
            "diff" | "find" | "memory-map" | "notes" | "skill-doctor" | "cd"
        )
    }

    // A note stays selected as long as it still matches the filter. Other
    // pickers deliberately highlight the first result for a new search.
    fn query_changed(&mut self) {
        let keep = self
            .visible
            .get(self.selected)
            .copied()
            .filter(|_| matches!(self.id(), "memory-map" | "notes"));
        self.filter();
        self.selected = keep
            .and_then(|id| self.visible.iter().position(|i| *i == id))
            .unwrap_or(0);
    }

    fn filter(&mut self) {
        let tabs = self.tabs();
        if let Page::Copy(replies) = &self.page {
            self.rows = ws::targets(&replies[self.tab].text)
                .into_iter()
                .map(|t| row("Reply", t.label, t.text, ""))
                .collect();
        } else {
            self.tab = self.tab.min(tabs.len().saturating_sub(1));
        }
        let section = tabs.get(self.tab).copied();
        let needle = self.query.to_lowercase();
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                section.is_none_or(|s| s == "All" || s == r.section)
                    && (needle.is_empty()
                        || r.value.to_lowercase().contains(&needle)
                        || (matches!(self.id(), "memory-map" | "notes" | "skill-doctor")
                            && (r.name.to_lowercase().contains(&needle)
                                || r.hint
                                    .lines()
                                    .next()
                                    .unwrap_or("")
                                    .to_lowercase()
                                    .contains(&needle))))
            })
            .map(|(i, _)| i)
            .collect();
        self.selected = self.selected.min(self.visible.len().saturating_sub(1));
    }

    fn change_tab(&mut self, delta: isize) {
        let count = match &self.page {
            Page::Copy(replies) => replies.len(),
            _ => self.tabs().len(),
        };
        if count > 1 {
            self.tab = (self.tab as isize + delta).rem_euclid(count as isize) as usize;
            self.selected = 0;
            self.filter();
        }
    }

    pub fn empty(&self) -> &str {
        match self.page {
            Page::Flow(ref flow) => flow.empty(),
            Page::Diff(None) if self.pending.is_some() => "Reading Git changes…",
            Page::Diff(None) => "Could not read Git changes. F5 retries.",
            Page::Diff(Some(_)) if self.rows.is_empty() => "Clean worktree. No changes to show.",
            Page::Diff(_) => "No files match this filter.",
            _ if self.rows.is_empty() => "No messages yet. Send a prompt to begin.",
            _ => "No matching messages.",
        }
    }

    pub(crate) fn find(messages: Vec<ws::Message>, query: &str) -> Self {
        let mut panel = Self::new(
            Page::Find,
            messages
                .into_iter()
                .rev()
                .map(|m| {
                    let who = if m.role == "user" { "You" } else { "OPPi" };
                    row(m.role, format!("{who} · {}", m.turn), m.text, "")
                })
                .collect(),
        );
        panel.query = ws::clean_text(query);
        panel.filter();
        panel
    }

    pub(crate) fn presets(presets: Presets) -> Self {
        let rows = (1..=ws::SLOTS)
            .map(|slot| {
                let text = presets.get(slot);
                row(
                    "Presets",
                    format!("Slot {slot}"),
                    text.unwrap_or("Empty"),
                    if text.is_some_and(|t| ws::PromptFields::parse(t).is_some()) {
                        "Enter fills the fields, then opens the prompt for review."
                    } else if text.is_some() {
                        "Enter inserts this into the prompt for review."
                    } else {
                        "Enter to write a prompt or slash command."
                    },
                )
            })
            .collect();
        Self::new(Page::Presets(presets), rows)
    }

    #[cfg(test)]
    pub(crate) fn setup_diff_fixture(&mut self) {
        *self = Self::new(
            Page::Diff(None),
            vec![
                row("staged", "modified", "src/checkout.rs", ""),
                row("unstaged", "deleted", "src/old.rs", ""),
                row("untracked", "new", "src/notes.md", ""),
            ],
        );
        self.selected = 1;
    }

    pub(crate) fn edit(&mut self, text: String, replace: bool) {
        let mut editor = LineEditor::default();
        editor.replace_buffer(text);
        self.mode = Mode::Edit { editor, replace };
    }

    pub fn can_reuse(&self) -> bool {
        matches!(self.page, Page::Find) && self.current().is_some_and(|row| row.section == "user")
    }

    pub(crate) fn read(&mut self, text: String) {
        self.scroll.set(0);
        self.seek
            .set(matches!(self.page, Page::Find) && !self.query.is_empty());
        self.mode = Mode::Read(Reading {
            text,
            wrapped: RefCell::default(),
            patch: RefCell::default(),
            hunk: Cell::new(None),
        });
    }

    // Only the requested file gets a patch. Git runs off the input thread. A late
    // result has no access to the terminal or the next panel after Esc.
    fn git(
        &mut self,
        work: impl FnOnce() -> Result<GitRead, String> + Send + 'static,
    ) -> Result<(), String> {
        let result = Pending::default();
        let sender = result.clone();
        std::thread::Builder::new()
            .name("oppi-diff".into())
            .spawn(move || {
                let _ = sender.set(work());
            })
            .map_err(|e| format!("Start Git reader: {e}"))?;
        self.pending = Some(result);
        Ok(())
    }

    fn list(&mut self, session: &ShellSession) -> Result<(), String> {
        let cwd = PathBuf::from(&session.cwd);
        let patterns = session
            .permission_sandbox_settings
            .protected_patterns
            .clone();
        self.git(move || changes::list(&cwd, &patterns).map(GitRead::List))?;
        self.page = Page::Diff(None);
        self.rows.clear();
        self.visible.clear();
        self.mode = Mode::Browse;
        Ok(())
    }

    fn poll(&mut self) -> Result<(), String> {
        if self.pending.as_ref().and_then(|job| job.get()).is_none() {
            return Ok(());
        }
        let result = Arc::unwrap_or_clone(self.pending.take().unwrap())
            .into_inner()
            .unwrap();
        match result? {
            GitRead::List(changes) => {
                self.rows = changes
                    .files
                    .iter()
                    .map(|file| {
                        let hint = if file.hidden {
                            "Protected path. Contents hidden."
                        } else {
                            "Enter to read the patch."
                        };
                        row(file.stage.label(), file.status, file.label(), hint)
                    })
                    .collect();
                self.page = Page::Diff(Some(changes));
                self.filter();
            }
            GitRead::Patch(text) => self.read(text),
        }
        Ok(())
    }

    pub(super) fn paste(&mut self, text: String) {
        let normalized = ws::clean_text(&text.replace("\r\n", "\n").replace('\r', "\n"));
        let text = if matches!(
            self.id(),
            "presets" | "preset-input" | "note-edit" | "plan-form"
        ) {
            normalized
        } else {
            normalized.replace(['\t', '\n'], " ")
        };
        if text.is_empty() {
            return;
        }
        if matches!(self.mode, Mode::Edit { .. }) {
            self.typing(EditorInput::Text(text));
        } else if self.searchable() && matches!(self.mode, Mode::Browse) {
            self.query.push_str(&text);
            self.query_changed();
        }
    }

    fn typing(&mut self, input: EditorInput) {
        if let Mode::Edit { editor, replace } = &mut self.mode {
            if *replace
                && matches!(
                    input,
                    EditorInput::Text(_) | EditorInput::Delete | EditorInput::Backspace
                )
            {
                editor.replace_buffer(String::new());
            }
            *replace = false;
            editor.handle(input);
        }
    }

    fn save_input(&mut self) -> Result<Action, String> {
        let Mode::Edit { editor, .. } = &self.mode else {
            return Ok(Action::Stay);
        };
        let text = editor.buffer_preview().to_owned();
        match &self.page {
            Page::Rename => Ok(Action::Rename(text)),
            Page::Export(_) => Ok(Action::Export(text.trim().to_owned())),
            Page::Presets(set) => {
                if text.trim().is_empty() {
                    return Err("Enter a prompt or slash command.".into());
                }
                let Some(old) = set.get(self.selected + 1) else {
                    return Ok(Action::Save(Some(text)));
                };
                self.mode = if old == text {
                    Mode::Browse
                } else {
                    Mode::Confirm {
                        next: Some(text),
                        yes: false,
                    }
                };
                Ok(Action::Stay)
            }
            _ => Ok(Action::Stay),
        }
    }

    fn activate(&mut self) -> Result<Action, String> {
        let Some(row) = self.current() else {
            return Ok(Action::Stay);
        };
        match &self.page {
            Page::Status(_) | Page::Copy(_) => {
                return Ok(Action::Copy(row.name.clone(), row.value.clone()));
            }
            Page::Recap | Page::Tasks | Page::Find => self.read(row.value.clone()),
            Page::Flow(_) => self.read(ws::clean_text(&format!("{}\n\n{}", row.value, row.hint))),
            Page::Presets(set) => {
                if let Some(text) = set.get(self.selected + 1) {
                    return Ok(Action::Insert(text.into()));
                }
                self.edit(String::new(), false);
            }
            Page::Export(body) => {
                if self.selected == 1 {
                    return Ok(Action::Copy("Markdown".into(), body.clone()));
                }
                self.edit(row.value.clone(), true);
            }
            Page::Diff(Some(changes)) => {
                let root = changes.root.clone();
                let file = changes.files[self.visible[self.selected]].clone();
                self.git(move || changes::patch(&root, &file).map(GitRead::Patch))?;
                self.read("Reading patch…".into());
            }
            _ => {}
        }
        Ok(Action::Stay)
    }

    fn input(&mut self, input: EditorInput) -> Result<Action, String> {
        if matches!(self.mode, Mode::Browse)
            && self
                .graph_mut()
                .is_some_and(|g| g.available.get() && g.camera.turn(&input))
        {
            return Ok(Action::Stay);
        }
        if let Mode::Read(reader) = &self.mode
            && let Some(patch) = reader.patch.borrow().as_ref()
            && !patch.hunks.is_empty()
        {
            match &input {
                EditorInput::Text(s) if s == "[" || s == "]" => {
                    let index = patch.jump(reader.hunk.get(), self.scroll.get(), s == "]");
                    reader.hunk.set(index);
                    if let Some(i) = index {
                        self.scroll.set(patch.hunks[i]);
                    }
                    return Ok(Action::Stay);
                }
                EditorInput::Up
                | EditorInput::Down
                | EditorInput::PageUp
                | EditorInput::PageDown
                | EditorInput::Home
                | EditorInput::End => reader.hunk.set(None),
                _ => {
                    if let Some(index) = self.visible.get(self.selected) {
                        self.rows[*index].hint = format!("Last opened  ·  {}", patch.summary());
                    }
                }
            }
        }
        if matches!(self.mode, Mode::Read(_)) && self.pending.is_none() {
            if self.can_reuse()
                && matches!(&input,EditorInput::Text(t) if t.eq_ignore_ascii_case("e"))
                && let Some(item) = self.current()
            {
                return Ok(Action::Insert(item.value.clone()));
            }
            if self.searchable() && self.visible.len() > 1 {
                let next = match input {
                    EditorInput::Tab | EditorInput::Right => {
                        Some((self.selected + 1) % self.visible.len())
                    }
                    EditorInput::BackTab | EditorInput::Left => {
                        Some((self.selected + self.visible.len() - 1) % self.visible.len())
                    }
                    _ => None,
                };
                if let Some(index) = next {
                    self.selected = index;
                    self.notice.clear();
                    return self.activate();
                }
            }
        }
        use EditorInput::*;
        self.notice.clear();
        let size = self.page_size.get().max(1);
        let back = matches!(input, Escape | CtrlC);
        match &mut self.mode {
            Mode::Confirm { next, yes } => {
                let cancel = back || (input == Enter && !*yes);
                if cancel {
                    if let Some(draft) = next.take() {
                        self.edit(draft, false)
                    } else {
                        self.mode = Mode::Browse;
                    }
                } else if input == Enter {
                    return Ok(Action::Save(next.clone()));
                } else if matches!(input, Left | Right | Up | Down | Tab | BackTab) {
                    *yes = !*yes;
                }
            }
            Mode::Edit { .. } => match input {
                Escape | CtrlC if matches!(self.page, Page::Rename) => return Ok(Action::Back),
                Escape | CtrlC => self.mode = Mode::Browse,
                Enter => return self.save_input(),
                ShiftEnter
                    if !matches!(
                        self.id(),
                        "presets" | "preset-input" | "plan-form" | "note-edit"
                    ) => {}
                AltEnter | CtrlEnter | CtrlD => {}
                other => self.typing(other),
            },
            Mode::Read(text) => {
                let pos = self.scroll.get();
                match input {
                    Escape | CtrlC => {
                        self.pending = None;
                        self.mode = Mode::Browse;
                    }
                    Home => self.scroll.set(0),
                    End => self.scroll.set(usize::MAX),
                    Up => self.scroll.set(pos.saturating_sub(1)),
                    Down => self.scroll.set(pos.saturating_add(1)),
                    PageUp => self.scroll.set(pos.saturating_sub(size)),
                    PageDown => self.scroll.set(pos.saturating_add(size)),
                    Text(t) if t.eq_ignore_ascii_case("c") && self.pending.is_none() => {
                        return Ok(Action::Copy("Selection".into(), text.text.clone()));
                    }
                    _ => {}
                }
            }
            Mode::Browse => {
                let last = self.visible.len().saturating_sub(1);
                match input {
                    Escape if !self.query.is_empty() => {
                        self.query.clear();
                        self.query_changed()
                    }
                    Escape | CtrlC => return Ok(Action::Back),
                    Home => self.selected = 0,
                    End => self.selected = last,
                    Up => self.selected = self.selected.saturating_sub(1),
                    Down => self.selected = (self.selected + 1).min(last),
                    PageUp => self.selected = self.selected.saturating_sub(size),
                    PageDown => self.selected = (self.selected + size).min(last),
                    Left | BackTab => self.change_tab(-1),
                    Right | Tab => self.change_tab(1),
                    Enter => return self.activate(),
                    Text(t) if self.searchable() => self.paste(t),
                    Backspace | CtrlBackspace | AltBackspace if self.searchable() => {
                        if input == Backspace {
                            self.query.pop();
                        } else {
                            self.query.clear()
                        }
                        self.query_changed()
                    }
                    Text(t) if matches!(self.page, Page::Presets(_)) => {
                        if t.eq_ignore_ascii_case("e") {
                            if let Page::Presets(set) = &self.page {
                                self.edit(
                                    set.get(self.selected + 1).unwrap_or_default().into(),
                                    false,
                                )
                            }
                        } else if let Ok(slot @ 0..=9) = t.parse::<usize>() {
                            self.selected = (slot + 9) % ws::SLOTS;
                        }
                    }
                    Delete if matches!(&self.page,Page::Presets(s) if s.get(self.selected+1).is_some()) => {
                        self.mode = Mode::Confirm {
                            next: None,
                            yes: false,
                        }
                    }
                    Text(t)
                        if t.eq_ignore_ascii_case("c") && matches!(self.page, Page::Status(_)) =>
                    {
                        let report = ws::Report {
                            rows: self.rows.clone(),
                            ..ws::Report::default()
                        };
                        return Ok(Action::Copy("Session status".into(), report.text()));
                    }
                    _ => {}
                }
            }
        }
        Ok(Action::Stay)
    }
}

impl NativeTuiState {
    pub(crate) fn panel(&self) -> Option<&Panel> {
        match &self.overlay {
            Some(TuiOverlay::Panel(panel)) => Some(panel.as_ref()),
            _ => None,
        }
    }

    pub(crate) fn panel_error(&self) -> Option<&str> {
        self.overlay_error.as_deref()
    }

    pub(crate) fn poll_panel(&mut self, session: &mut ShellSession, provider: &ProviderConfig) {
        if let Some((review, resume)) = session.claude_review.take() {
            self.review_claude(review, resume);
            return;
        }
        let Some(TuiOverlay::Panel(panel)) = self.overlay.as_mut() else {
            return;
        };
        if let Page::Status(title) = &panel.page {
            // Reuse the shell's latest local counters and account cache, never poll
            // the provider or the runtime just to paint a frame.
            let rows = ws::status(session, provider, title).rows;
            if rows != panel.rows {
                panel.rows = rows;
                panel.filter();
            }
        }
        if let Err(message) = panel.poll() {
            panel.mode = Mode::Browse;
            self.overlay_error = Some(message)
        }
    }

    pub(super) fn refresh_workspace(&mut self, session: &mut ShellSession) -> Result<bool, String> {
        let Some(TuiOverlay::Panel(panel)) = self.overlay.as_mut() else {
            return Ok(true);
        };
        if !matches!(panel.mode, Mode::Browse) || panel.pending.is_some() {
            return Ok(true);
        }
        match panel.page {
            Page::Flow(_) => workflows::refresh(session, panel)?,
            Page::Diff(_) => panel.list(session)?,
            Page::Tasks => {
                panel.rows = ws::tasks(session)?.rows;
                panel.filter();
                panel.notice = "Tasks updated".into();
            }
            Page::Recap => {
                let messages = ws::messages(session)?;
                panel.rows = ws::recap(session, &messages).rows;
                panel.filter();
                panel.notice = "Recap updated".into();
            }
            _ => {}
        }
        Ok(true)
    }

    fn insert_draft(&mut self, text: String) -> Result<(), String> {
        if !self.editor.buffer_preview().is_empty() {
            return Err(
                "Your draft is still in the prompt. Clear it before inserting other text.".into(),
            );
        }
        self.close_overlays();
        self.reset_slash_navigation();
        self.editor.replace_buffer(text);
        Ok(())
    }
}

pub(super) fn open(
    session: &mut ShellSession,
    provider: &ProviderConfig,
    state: &mut NativeTuiState,
    prompt: &str,
) -> Result<bool, String> {
    let (cmd, args) = ws::split(prompt);
    if matches!(cmd, "/memory" | "/mem") && args == "setup" && ws::hindsight::selected() {
        if session.is_turn_running()
            || session.has_pending_pause()
            || session.signing_in()
            || session.hindsight_job.is_some()
        {
            return Err(
                "Finish the current task, sign-in or Hindsight operation before setup.".into(),
            );
        }
        state.open_child(TuiOverlay::Setup(setup::Setup::memory(session, provider)));
        return Ok(true);
    }
    if let Some(p) = workflows::open(session, cmd, args)? {
        state.open_child(TuiOverlay::Panel(Box::new(p)));
        return Ok(true);
    }
    let panel = match cmd {
        "/status" | "/context" | "/usage" | "/stats" if args.is_empty() => {
            let title = ws::session_title(session)?;
            let usage = matches!(cmd, "/usage" | "/stats");
            if usage {
                session.refresh_native_usage(provider, true);
            }
            // Snapshot local account information once. Painting live counters must not open the vault.
            session.usage_state.account_details = account_details(provider);
            let report = ws::status(session, provider, &title);
            let mut panel = Panel::new(Page::Status(title), report.rows);
            if cmd == "/context" || usage {
                let target = if usage { "Usage" } else { "Context" };
                panel.tab = panel.tabs().iter().position(|&s| s == target).unwrap_or(0);
                panel.filter();
            }
            panel
        }
        "/recap" if args.is_empty() => {
            let chat = ws::messages(session)?;
            Panel::new(Page::Recap, ws::recap(session, &chat).rows)
        }
        "/tasks" if args.is_empty() => Panel::new(Page::Tasks, ws::tasks(session)?.rows),
        "/find" => Panel::find(ws::messages(session)?, args),
        "/copy" if args.is_empty() => {
            let replies = ws::messages(session)?
                .into_iter()
                .rev()
                .filter(|m| m.role == "assistant")
                .collect::<Vec<_>>();
            if replies.is_empty() {
                return Err("No saved reply yet. Send a prompt first.".into());
            }
            Panel::new(Page::Copy(replies), vec![])
        }
        "/presets" if args.is_empty() || args == "list" => {
            Panel::presets(Presets::load(&session.role_profile_path)?)
        }
        "/presets" => {
            let Ok(slot) = ws::preset_number(args) else {
                return Ok(false);
            };
            let set = Presets::load(&session.role_profile_path)?;
            let text = set
                .get(slot)
                .ok_or_else(|| format!("Preset {slot} is empty. Open /presets to create it."))?;
            workflows::use_template(state, text.into())?;
            return Ok(true);
        }
        "/rename" | "/name" if args.is_empty() => {
            let (_, value) = ws::rename_fields(session)?;
            let mut panel = Panel::new(Page::Rename, vec![]);
            panel.edit(value, true);
            panel
        }
        "/export" if args.is_empty() => {
            let messages = ws::messages(session)?;
            let body = ws::markdown(&ws::session_title(session)?, &messages)?;
            let id = session
                .thread_id
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
                .take(64)
                .collect::<String>();
            let count = format!("{} messages", messages.len());
            Panel::new(
                Page::Export(body),
                vec![
                    row(
                        "Export",
                        "New file",
                        format!("oppi-{id}.md"),
                        format!(
                            "{count} · Save prompts and replies inside this project. Existing files are kept."
                        ),
                    ),
                    row(
                        "Export",
                        "Clipboard",
                        "Markdown",
                        format!("{count} · Copy prompts and replies. Replaces clipboard contents."),
                    ),
                ],
            )
        }
        "/diff" => {
            let filter = changes::Filter::parse(args);
            let mut panel = Panel::new(Page::Diff(None), vec![]);
            panel.tab = filter
                .stage
                .and_then(|s| STAGES.iter().position(|&t| t == s.label()))
                .unwrap_or(0);
            panel.query = filter.path;
            panel.list(session)?;
            panel
        }
        _ => return Ok(false),
    };
    state.open_child(TuiOverlay::Panel(Box::new(panel)));
    Ok(true)
}

pub(super) fn handle(
    session: &mut ShellSession,
    provider: &mut ProviderConfig,
    state: &mut NativeTuiState,
    input: EditorInput,
) -> Result<bool, String> {
    if workflows::intercept(session, provider, state, &input)? {
        return Ok(true);
    }
    let Some(TuiOverlay::Panel(panel)) = state.overlay.as_mut() else {
        return Ok(true);
    };
    match panel.input(input)? {
        Action::Stay => {}
        Action::Back => state.back(session, provider),
        Action::Insert(text) if matches!(panel.page, Page::Presets(_)) => {
            workflows::use_template(state, text)?
        }
        Action::Insert(text) => state.insert_draft(text)?,
        Action::Copy(label, value) => {
            ws::clipboard::copy(&value)?;
            panel.notice = format!("Copied {label}");
        }
        Action::Rename(text) => {
            let title = ws::rename(session, &text)?;
            state.back(session, provider);
            session.print_text(&format!("Renamed to {title}."), false)?;
        }
        Action::Export(path) => {
            if let Page::Export(body) = &panel.page {
                let file = ws::export(Path::new(&session.cwd), &path, body)?;
                state.back(session, provider);
                session.print_text(
                    &format!("Exported conversation to {}.", file.display()),
                    false,
                )?;
            }
        }
        Action::Save(text) => {
            if let Page::Presets(set) = &panel.page {
                let slot = panel.selected + 1;
                let saved = set.save(&session.role_profile_path, slot, text.as_deref())?;
                **panel = Panel::presets(saved);
                panel.selected = slot - 1;
                let verb = if text.is_some() { "Saved" } else { "Cleared" };
                panel.notice = format!("{verb} preset {slot}");
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use EditorInput::*;

    fn msg(role: &'static str, text: &str, id: &str) -> ws::Message {
        ws::Message {
            role,
            text: text.into(),
            turn: id.into(),
        }
    }

    #[test]
    fn search_is_newest_first_and_preserves_a_multiword_filter_on_return() {
        let mut p = Panel::find(
            vec![
                msg("user", "old café noir", "1"),
                msg("user", "café", "2"),
                msg("assistant", "Café Noir — output", "3"),
            ],
            "",
        );
        p.paste("CAfÉ noir".into());
        assert_eq!(p.visible, [0, 2]);
        assert_eq!(p.current().unwrap().name, "OPPi · 3");
        p.input(Down).unwrap();
        p.input(Enter).unwrap();
        assert_eq!(
            p.input(Text("c".into())).unwrap(),
            Action::Copy("Selection".into(), "old café noir".into())
        );
        p.input(Escape).unwrap();
        assert_eq!(p.selected, 1);
        assert_eq!(p.query, "CAfÉ noir");
        p.input(Escape).unwrap();
        assert_eq!(p.visible.len(), 3);
        assert_eq!(p.input(Escape).unwrap(), Action::Back);
    }

    #[test]
    fn copy_picker_distinguishes_blocks_and_replies_without_writing_the_clipboard() {
        let mut p = Panel::new(
            Page::Copy(vec![
                msg("assistant", "> a\n~~~js\nconst a = 1;\n~~~", "2"),
                msg("assistant", "earlier", "1"),
            ]),
            vec![],
        );
        p.input(End).unwrap();
        assert_eq!(
            p.input(Enter).unwrap(),
            Action::Copy("Code 1 · js".into(), "const a = 1;".into())
        );
        p.input(Tab).unwrap();
        assert_eq!(
            p.input(Enter).unwrap(),
            Action::Copy("Full reply".into(), "earlier".into())
        );
        p.input(Left).unwrap();
        assert_eq!(p.selected, 0);
        assert_eq!(p.rows.len(), 3);
    }

    #[test]
    fn preset_paste_and_confirmation_cannot_submit_or_overwrite_a_draft() {
        let mut p = Panel::presets(Presets(BTreeMap::from([(10, "/exit".into())])));
        p.input(Text("0".into())).unwrap();
        assert_eq!(p.input(Enter).unwrap(), Action::Insert("/exit".into()));
        p.input(Delete).unwrap();
        assert_eq!(p.input(Enter).unwrap(), Action::Stay);
        assert_eq!(p.mode, Mode::Browse);
        p.input(Text("e".into())).unwrap();
        p.input(AltBackspace).unwrap();
        p.paste("review\r\nagain".into());
        assert_eq!(p.input(Enter).unwrap(), Action::Stay);
        assert!(matches!(p.mode, Mode::Confirm { yes: false, .. }));
        p.input(Escape).unwrap();
        p.input(Enter).unwrap();
        p.input(Right).unwrap();
        assert_eq!(
            p.input(Enter).unwrap(),
            Action::Save(Some("review\nagain".into()))
        );
        let mut state = NativeTuiState::default();
        state.editor.replace_buffer("my draft".into());
        assert!(state.insert_draft("/exit".into()).is_err());
        assert_eq!(state.editor.buffer_preview(), "my draft");
        state.editor.replace_buffer(String::new());
        state.insert_draft("/exit".into()).unwrap();
        assert_eq!(state.editor.buffer_preview(), "/exit");
    }

    #[test]
    fn name_and_file_editors_keep_the_default_until_a_deliberate_edit() {
        let mut p = Panel::new(Page::Rename, vec![]);
        p.edit("suggested".into(), true);
        assert_eq!(p.input(Enter).unwrap(), Action::Rename("suggested".into()));
        p.input(Text("fresh".into())).unwrap();
        assert_eq!(p.input(Enter).unwrap(), Action::Rename("fresh".into()));
        p.edit("saved".into(), true);
        p.input(Home).unwrap();
        p.paste("new\r\n".into());
        assert_eq!(p.input(Enter).unwrap(), Action::Rename("new saved".into()));
        assert_eq!(p.input(Escape).unwrap(), Action::Back);
    }

    #[test]
    fn search_can_step_through_results_and_reuse_a_prompt_without_resending() {
        let mut p = Panel::find(
            vec![
                msg("user", "write a report", "1"),
                msg("assistant", "final report", "1"),
            ],
            "report",
        );
        p.input(Enter).unwrap();
        assert_eq!(p.input(Text("e".into())).unwrap(), Action::Stay);
        p.input(Tab).unwrap();
        assert_eq!(
            p.input(Text("E".into())).unwrap(),
            Action::Insert("write a report".into())
        );
        p.input(BackTab).unwrap();
        assert_eq!(
            p.input(Text("C".into())).unwrap(),
            Action::Copy("Selection".into(), "final report".into())
        );
        p.input(Escape).unwrap();
        assert_eq!(p.query, "report");
        assert_eq!(p.selected, 0);
    }

    #[test]
    fn diff_filters_use_the_original_index_and_esc_drops_a_late_patch() {
        let mut p = Panel::new(Page::Diff(None), vec![]);
        let sample = |stage, path: &str| changes::Change {
            stage,
            path: path.into(),
            original: None,
            status: "modified",
            hidden: false,
        };
        let files = vec![
            sample(changes::Stage::Staged, "src/a"),
            sample(changes::Stage::Unstaged, "src/b"),
            sample(changes::Stage::Unstaged, "src/c"),
        ];
        p.pending = Some(Arc::new(OnceLock::from(Ok(GitRead::List(
            changes::Changes {
                files,
                branch: "main".into(),
                root: ".".into(),
            },
        )))));
        p.poll().unwrap();
        p.input(Right).unwrap();
        assert_eq!(p.visible, [0]);
        p.input(Tab).unwrap();
        p.input(Text("/C".into())).unwrap();
        assert_eq!(p.visible, [2]);
        p.read("Loading".into());
        let job = Pending::default();
        p.pending = Some(job.clone());
        p.input(Escape).unwrap();
        job.set(Ok(GitRead::Patch("late".into()))).unwrap();
        p.poll().unwrap();
        assert_eq!(p.mode, Mode::Browse);
        assert_eq!(p.current().unwrap().value, "src/c");
    }

    #[test]
    fn status_tabs_are_keyboard_accessible_and_copy_only_the_field() {
        let mut p = Panel::new(
            Page::Status("demo".into()),
            vec![
                row("Session", "Project", "abc", ""),
                row("Usage", "Input", "123", ""),
                row("Context", "Last", "99", ""),
            ],
        );
        p.input(Left).unwrap();
        assert_eq!(
            p.input(Enter).unwrap(),
            Action::Copy("Last".into(), "99".into())
        );
        p.input(Tab).unwrap();
        assert_eq!(p.current().unwrap().name, "Project");
        if let Action::Copy(_, text) = p.input(Text("c".into())).unwrap() {
            assert!(text.contains("Context") && text.contains("Project"))
        } else {
            panic!("missing report")
        }
    }
}
