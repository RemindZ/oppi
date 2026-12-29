use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EventOutputMode {
    Text,
    Json,
    Silent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TurnOutcome {
    Completed,
    Paused,
    Aborted(String),
    Interrupted(String),
}

impl TurnOutcome {
    pub(super) fn into_result(self) -> Result<(), String> {
        match self {
            Self::Completed | Self::Paused => Ok(()),
            Self::Aborted(reason) => Err(format!("turn aborted: {reason}")),
            Self::Interrupted(reason) => Err(format!("turn interrupted: {reason}")),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct PendingApproval {
    pub(super) turn_id: String,
    pub(super) request_id: String,
    pub(super) tool_call_id: Option<String>,
    pub(super) tool_call: Option<ToolCall>,
}

#[derive(Debug, Clone)]
pub(super) struct PendingQuestion {
    pub(super) turn_id: String,
    pub(super) request: AskUserRequest,
    pub(super) answers: Vec<AskUserAnswer>,
    pub(super) requested_at: Instant,
    pub(super) deadline_at: Option<Instant>,
}

impl PendingQuestion {
    pub(super) fn current(&self) -> Option<&oppi_protocol::AskUserQuestion> {
        self.request.questions.get(self.answers.len())
    }

    pub(super) fn prompt(&self) -> String {
        match self.current() {
            Some(question) => format!(
                "{}/{} · {}",
                self.answers.len() + 1,
                self.request.questions.len(),
                question.question
            ),
            None => "user input requested".to_string(),
        }
    }
}

pub(super) fn turn_no_progress_notice_due(
    last_event_at: Instant,
    now: Instant,
    last_notice_at: Option<Instant>,
) -> bool {
    if now.duration_since(last_event_at) < TURN_NO_PROGRESS_WARNING_AFTER {
        return false;
    }
    last_notice_at
        .map(|last| now.duration_since(last) >= TURN_NO_PROGRESS_REPEAT_AFTER)
        .unwrap_or(true)
}

pub(super) fn format_turn_no_progress_summary(turn_id: &str, elapsed: Duration) -> String {
    format!(
        "{turn_id} · waiting {}s · Ctrl+C interrupt · /debug logs",
        elapsed.as_secs().max(1)
    )
}

pub(super) fn merge_turn_background_summary(
    background: Option<&str>,
    turn: Option<&str>,
) -> Option<String> {
    match (
        background.map(str::trim).filter(|value| !value.is_empty()),
        turn.map(str::trim).filter(|value| !value.is_empty()),
    ) {
        (Some(background), Some(turn)) => Some(format!("{background} | {turn}")),
        (Some(background), None) => Some(background.to_string()),
        (None, Some(turn)) => Some(turn.to_string()),
        (None, None) => None,
    }
}

pub(super) fn event_counts_as_turn_progress(event: &Event) -> bool {
    !matches!(
        &event.kind,
        EventKind::Diagnostic { diagnostic }
            if diagnostic.metadata.get("component").map(String::as_str)
                == Some("shell-ui-loop")
    )
}

pub(super) fn shell_ui_loop_log_path(thread_id: &str) -> PathBuf {
    let root = env::var_os("OPPI_RUNTIME_STORE_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_runtime_store_dir);
    shell_ui_loop_log_path_for_root(&root, thread_id)
}

pub(super) fn shell_ui_loop_log_path_for_root(root: &Path, thread_id: &str) -> PathBuf {
    root.join("shell-ui-loop")
        .join(format!("{}.jsonl", shell_ui_loop_log_component(thread_id)))
}

pub(super) fn shell_ui_loop_log_entry(
    thread_id: &str,
    turn_id: Option<&str>,
    surface: &str,
    state: &str,
    mode: &str,
    cursor: u64,
    active_turn: bool,
    pending_question: bool,
    pending_approval: bool,
    dirty_components: &[&str],
) -> Value {
    json!({
        "createdAtMs": shell_now_millis(),
        "component": "shell-ui-loop",
        "threadId": thread_id,
        "turnId": turn_id,
        "surface": shell_ui_loop_log_label(surface),
        "state": shell_ui_loop_log_label(state),
        "mode": shell_ui_loop_log_label(mode),
        "cursor": cursor,
        "activeTurn": active_turn,
        "pendingQuestion": pending_question,
        "pendingApproval": pending_approval,
        "dirtyComponents": dirty_components
            .iter()
            .map(|component| shell_ui_loop_log_label(component))
            .collect::<Vec<_>>()
            .join(","),
    })
}

pub(super) fn append_shell_ui_loop_log_entry(path: &Path, entry: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!("create shell ui-loop log dir {}: {error}", parent.display())
        })?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("open shell ui-loop log {}: {error}", path.display()))?;
    writeln!(
        file,
        "{}",
        serde_json::to_string(entry).map_err(|error| error.to_string())?
    )
    .map_err(|error| format!("write shell ui-loop log {}: {error}", path.display()))
}

fn shell_ui_loop_log_component(value: &str) -> String {
    let value = value.trim();
    let mut out = String::new();
    for ch in value.chars().take(120) {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.trim_matches('_').is_empty() {
        "unknown".to_string()
    } else {
        out
    }
}

fn shell_ui_loop_log_label(value: &str) -> String {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if value.starts_with("sk-")
        || oppi_core::contains_provider_credential(value)
        || lower.contains("secret")
        || lower.contains("api_key")
        || lower.contains("apikey")
        || lower.contains("bearer")
        || lower.contains("token")
    {
        return "[redacted]".to_string();
    }
    let cleaned = shell_ui_loop_log_component(value);
    if cleaned == "unknown" {
        "unknown".to_string()
    } else {
        cleaned
    }
}

fn shell_now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum UiComponent {
    Transcript,
    Todos,
    Approval,
    Question,
    Background,
    Suggestion,
    Footer,
}

impl UiComponent {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Transcript => "transcript",
            Self::Todos => "todos",
            Self::Approval => "approval",
            Self::Question => "question",
            Self::Background => "background",
            Self::Suggestion => "suggestion",
            Self::Footer => "footer",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct DockState {
    pub(super) todos: Vec<String>,
    pub(super) approval: Option<String>,
    pub(super) question: Option<String>,
    pub(super) background: Option<String>,
    pub(super) suggestion: Option<String>,
    pub(super) footer: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TranscriptEntryKind {
    Info,
    User,
    Assistant,
    ToolRead,
    ToolWrite,
    ToolRun,
    Diff,
    Artifact,
    Denied,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TranscriptEntry {
    pub(super) images: Vec<images::Thumbnail>,
    pub(super) kind: TranscriptEntryKind,
    pub(super) label: String,
    pub(super) body: String,
    pub(super) event_id: u64,
    pub(super) turn_id: Option<String>,
    pub(super) item_id: Option<String>,
    pub(super) tool_call_id: Option<String>,
    pub(super) artifact_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct NativeTokenUsage {
    pub(super) input_tokens: i64,
    pub(super) output_tokens: i64,
    pub(super) total_tokens: i64,
    pub(super) provider_calls: usize,
}

#[derive(Debug, Clone, Default)]
pub(super) struct NativeUsageState {
    pub(super) session: NativeTokenUsage,
    pub(super) turns: BTreeMap<String, turn_usage::TurnUsage>,
    pub(super) by_model: BTreeMap<(String, String, String), turn_usage::TurnUsage>,
    pub(super) account_details: Vec<(String, String)>,
    pub(super) latest_context_tokens: Option<i64>,
    pub(super) latest_context_window: Option<u64>,
    pub(super) live_limits: Option<NativeLiveUsage>,
    pub(super) live_error: Option<String>,
    pub(super) api_limits: Option<String>,
    pub(super) last_refresh: Option<Instant>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct NativeLiveUsage {
    pub(super) source: String,
    pub(super) plan_type: Option<String>,
    pub(super) five_hour: Option<NativeUsageWindow>,
    pub(super) weekly: Option<NativeUsageWindow>,
    pub(super) details: Vec<(String, String)>,
    pub(super) fetched_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct NativeUsageWindow {
    pub(super) label: String,
    pub(super) used_percent: Option<f64>,
    pub(super) resets_at: Option<u64>,
}

#[derive(Debug, Clone)]
pub(super) struct RetainedTui {
    pub(super) streaming_text: String,
    pub(super) scrollback: VecDeque<String>,
    pub(super) typed_scrollback: VecDeque<TranscriptEntry>,
    pub(super) max_scrollback: usize,
    pub(super) docks: DockState,
    pub(super) dirty: BTreeSet<UiComponent>,
}

impl RetainedTui {
    pub(super) fn new(max_scrollback: usize) -> Self {
        let mut dirty = BTreeSet::new();
        dirty.insert(UiComponent::Transcript);
        dirty.insert(UiComponent::Footer);
        Self {
            streaming_text: String::new(),
            scrollback: VecDeque::new(),
            typed_scrollback: VecDeque::new(),
            max_scrollback,
            docks: DockState::default(),
            dirty,
        }
    }

    pub(super) fn clear(&mut self) {
        self.streaming_text.clear();
        self.scrollback.clear();
        self.typed_scrollback.clear();
        self.docks = DockState::default();
        self.dirty = [
            UiComponent::Transcript,
            UiComponent::Todos,
            UiComponent::Approval,
            UiComponent::Question,
            UiComponent::Background,
            UiComponent::Suggestion,
            UiComponent::Footer,
        ]
        .into_iter()
        .collect();
    }

    pub(super) fn push_transcript(&mut self, line: impl Into<String>) {
        let line = line.into();
        if line.trim().is_empty() {
            return;
        }
        self.push_transcript_entry(TranscriptEntry {
            images: Vec::new(),
            kind: TranscriptEntryKind::Info,
            label: "log".to_string(),
            body: line,
            event_id: 0,
            turn_id: None,
            item_id: None,
            tool_call_id: None,
            artifact_id: None,
        });
    }

    pub(super) fn push_event_transcript(
        &mut self,
        event: &Event,
        rendered: String,
        calls: &BTreeMap<String, ToolCall>,
    ) {
        if rendered.trim().is_empty()
            || matches!(
                event.kind,
                EventKind::ThreadStarted { .. }
                    | EventKind::ThreadUpdated { .. }
                    | EventKind::ThreadResumed { .. }
                    | EventKind::TurnStarted { .. }
            )
        {
            return;
        }
        let entry = transcript_entry_from_event(event, rendered, calls);
        self.push_transcript_entry(entry);
    }

    pub(super) fn push_transcript_entry(&mut self, mut entry: TranscriptEntry) {
        entry.body = redact_render_text(&entry.body);
        if entry.body.trim().is_empty() {
            return;
        }
        self.scrollback.push_back(entry.body.clone());
        self.typed_scrollback.push_back(entry);
        while self.scrollback.len() > self.max_scrollback {
            self.scrollback.pop_front();
        }
        while self.typed_scrollback.len() > self.max_scrollback {
            self.typed_scrollback.pop_front();
        }
        self.dirty.insert(UiComponent::Transcript);
    }

    pub(super) fn update_docks(&mut self, next: DockState) {
        if self.docks.todos != next.todos {
            self.dirty.insert(UiComponent::Todos);
        }
        if self.docks.approval != next.approval {
            self.dirty.insert(UiComponent::Approval);
        }
        if self.docks.question != next.question {
            self.dirty.insert(UiComponent::Question);
        }
        if self.docks.background != next.background {
            self.dirty.insert(UiComponent::Background);
        }
        if self.docks.suggestion != next.suggestion {
            self.dirty.insert(UiComponent::Suggestion);
        }
        if self.docks.footer != next.footer {
            self.dirty.insert(UiComponent::Footer);
        }
        self.docks = next;
    }

    pub(super) fn dirty_components(&self) -> Vec<&'static str> {
        self.dirty.iter().copied().map(UiComponent::label).collect()
    }

    pub(super) fn clear_dirty(&mut self) {
        self.dirty.clear();
    }

    pub(super) fn render_docks(&self, width: usize) -> String {
        let mut lines = self.dock_lines(width);
        if lines.is_empty() {
            return String::new();
        }
        lines.insert(
            0,
            width_safe_line("─ OPPi docked panels (line-mode fallback) ─", width),
        );
        lines.join("\n")
    }

    pub(super) fn render_frame(&self, width: usize, height: usize) -> String {
        let width = width.max(24);
        let height = height.max(6);
        let dock_lines = self.dock_lines(width);
        let reserved = dock_lines.len().saturating_add(3);
        let transcript_height = height.saturating_sub(reserved).max(1);
        let mut lines = vec![width_safe_line(
            "╭─ OPPi retained scrollback (foundation) ─",
            width,
        )];
        let mut rendered_transcript = Vec::new();
        for entry in self.scrollback.iter().rev().take(transcript_height).rev() {
            for line in entry.lines() {
                rendered_transcript.push(width_safe_line(line, width));
            }
        }
        if rendered_transcript.is_empty() {
            rendered_transcript.push(width_safe_line("scrollback: empty", width));
        }
        lines.extend(
            rendered_transcript
                .into_iter()
                .rev()
                .take(transcript_height)
                .collect::<Vec<_>>()
                .into_iter()
                .rev(),
        );
        lines.push(width_safe_line("├─ docks ─", width));
        if dock_lines.is_empty() {
            lines.push(width_safe_line("docks: idle", width));
        } else {
            lines.extend(dock_lines);
        }
        lines.push(width_safe_line(
            "╰─ line-mode fallback remains available ─",
            width,
        ));
        lines.join("\n")
    }

    pub(super) fn dock_lines(&self, width: usize) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.docks.todos.is_empty() {
            lines.push(width_safe_line(
                &format!("todos: {}", self.docks.todos.join(" | ")),
                width,
            ));
        }
        if let Some(approval) = &self.docks.approval {
            lines.push(width_safe_line(&format!("approval: {approval}"), width));
        }
        if let Some(question) = &self.docks.question {
            lines.push(width_safe_line(&format!("question: {question}"), width));
        }
        if let Some(background) = &self.docks.background {
            lines.push(width_safe_line(&format!("background: {background}"), width));
        }
        if let Some(suggestion) = &self.docks.suggestion {
            lines.push(width_safe_line(&format!("suggestion: {suggestion}"), width));
        }
        if !self.docks.footer.trim().is_empty() {
            lines.push(width_safe_line(&self.docks.footer, width));
        }
        lines
    }
}

impl NativeUsageState {
    pub(super) fn observe_provider_diagnostic(&mut self, turn_id: &str, diagnostic: &Diagnostic) {
        if diagnostic.metadata.get("component").map(String::as_str) != Some("provider") {
            return;
        }
        {
            let fields = [
                ("requestsRemaining", "requests"),
                ("tokensRemaining", "tokens"),
                ("inputTokensRemaining", "input"),
                ("outputTokensRemaining", "output"),
            ]
            .into_iter()
            .filter_map(|(key, label)| {
                diagnostic_u64(diagnostic, key).map(|n| format!("{n} {label}"))
            })
            .collect::<Vec<_>>();
            self.api_limits = if let Some(percent) =
                diagnostic_u64(diagnostic, "planRemaining").filter(|n| *n <= 100)
            {
                Some(format!("Plan · {percent}% left at last response"))
            } else {
                (!fields.is_empty()).then(|| {
                    format!(
                        "API rate limit · {} left at last response",
                        fields.join(" · ")
                    )
                })
            };
        }
        let meta = &diagnostic.metadata;
        if meta.get("billing").is_some_and(|s| s == "subscription")
            && let Some(provider) = meta.get("provider")
        {
            for (key, label) in [("planFiveHour", "5h"), ("planWeek", "week")] {
                let Some(left) =
                    diagnostic_u64(diagnostic, &format!("{key}Remaining")).filter(|p| *p <= 100)
                else {
                    continue;
                };
                let live = self.live_limits.get_or_insert_with(|| NativeLiveUsage {
                    source: provider.clone(),
                    ..Default::default()
                });
                if live.source != *provider {
                    continue;
                }
                let target = if label == "5h" {
                    &mut live.five_hour
                } else {
                    &mut live.weekly
                };
                *target = Some(NativeUsageWindow {
                    label: label.into(),
                    used_percent: Some(100. - left as f64),
                    resets_at: diagnostic_u64(diagnostic, &format!("{key}ResetsAt")),
                });
                live.fetched_at_ms = current_time_ms().unwrap_or_default();
            }
        }
        if let (Some(provider), Some(model)) = (meta.get("provider"), meta.get("model")) {
            let source = meta.get("authSource").cloned().unwrap_or_else(|| {
                match provider.as_str() {
                    "github-copilot" | "openai-codex" => "existing login",
                    _ => "env",
                }
                .to_string()
            });
            self.by_model
                .entry((provider.clone(), source, model.clone()))
                .or_default()
                .observe(diagnostic);
        }
        self.turns
            .entry(turn_id.to_owned())
            .or_default()
            .observe(diagnostic);
        let input = diagnostic_i64(diagnostic, "inputTokens").unwrap_or(0);
        let output = diagnostic_i64(diagnostic, "outputTokens").unwrap_or(0);
        let total = diagnostic_i64(diagnostic, "totalTokens")
            .unwrap_or_else(|| input.saturating_add(output));
        if input <= 0 && output <= 0 && total <= 0 {
            return;
        }
        self.session.input_tokens = self.session.input_tokens.saturating_add(input);
        self.session.output_tokens = self.session.output_tokens.saturating_add(output);
        self.session.total_tokens = self.session.total_tokens.saturating_add(total);
        self.session.provider_calls = self.session.provider_calls.saturating_add(1);
        if input > 0 {
            self.latest_context_tokens = Some(input);
        }
        if let Some(context_window) = diagnostic_u64(diagnostic, "contextWindow")
            .or_else(|| diagnostic_u64(diagnostic, "contextWindowTokens"))
            .filter(|value| *value > 0)
        {
            self.latest_context_window = Some(context_window);
        }
    }

    pub(super) fn session_footer_label(&self) -> String {
        if let Some(window) = self
            .live_limits
            .as_ref()
            .and_then(|limits| limits.five_hour.as_ref())
            && let Some(remaining) = window.remaining_percent()
        {
            return format!("usage {} {}% left", window.label, remaining.round() as i64);
        }
        format!(
            "usage session {}",
            format_compact_tokens(self.session.total_tokens)
        )
    }

    pub(super) fn weekly_footer_label(&self) -> Option<String> {
        let window = self.live_limits.as_ref()?.weekly.as_ref()?;
        let remaining = window.remaining_percent()?;
        Some(format!("week {}% left", remaining.round() as i64))
    }

    pub(super) fn context_footer_label(&self) -> String {
        let Some(count) = self.latest_context_tokens else {
            return "ctx pending".to_owned();
        };
        let mut label = format!("ctx {}", format_compact_tokens(count));
        if let Some(window) = self.latest_context_window.filter(|n| *n > 0) {
            label.push_str(&format!(" {:.0}%", 100.0 * count as f64 / window as f64));
        }
        label
    }

    pub(super) fn panel_limits_line(&self) -> String {
        if let Some(limits) = &self.live_limits {
            let mut parts = Vec::new();
            if let Some(window) = &limits.five_hour {
                parts.push(window.panel_label());
            }
            if let Some(window) = &limits.weekly {
                parts.push(window.panel_label());
            }
            if let Some(api) = self.api_limits.as_ref().filter(|s| s.starts_with("Plan ·")) {
                parts.push(api.clone());
            }
            for (label, value) in &limits.details {
                parts.push(format!("{label} {value}"));
            }
            let details = if parts.is_empty() {
                "no provider windows returned".to_string()
            } else {
                parts.join("; ")
            };
            let plan = limits
                .plan_type
                .as_deref()
                .map(|plan| format!(" plan={plan}"))
                .unwrap_or_default();
            return format!("limits: {details} (source={}{} )", limits.source, plan)
                .replace(" )", ")");
        }
        if let Some(error) = &self.live_error {
            return format!("limits: live refresh failed ({error})");
        }
        "limits: pending live refresh".to_string()
    }
}

impl NativeUsageWindow {
    pub(super) fn remaining_percent(&self) -> Option<f64> {
        self.used_percent
            .map(|used| (100.0 - used).clamp(0.0, 100.0))
    }

    pub(super) fn panel_label(&self) -> String {
        let pct = self
            .remaining_percent()
            .map(|remaining| format!("{}% left", remaining.round() as i64))
            .unwrap_or_else(|| "unknown remaining".to_string());
        let reset = self
            .resets_at
            .map(format_reset_epoch)
            .map(|value| format!(" reset={value}"))
            .unwrap_or_default();
        format!("{} {pct}{reset}", self.label)
    }
}

pub(super) fn diagnostic_i64(diagnostic: &Diagnostic, key: &str) -> Option<i64> {
    diagnostic
        .metadata
        .get(key)
        .and_then(|value| value.parse::<i64>().ok())
}

pub(super) fn diagnostic_u64(diagnostic: &Diagnostic, key: &str) -> Option<u64> {
    diagnostic
        .metadata
        .get(key)
        .and_then(|value| value.parse::<u64>().ok())
}

pub(super) fn redact_render_text(text: &str) -> String {
    let mut rendered = String::with_capacity(text.len());
    let mut bearer = false;
    let without_images;
    let text = if text.contains("\x1b_G") || text.contains("\x1b]1337;File=") {
        without_images = text
            .lines()
            .map(redact_inline_image_preview_line)
            .collect::<Vec<_>>()
            .join("\n");
        &without_images
    } else {
        text
    };
    // Remove decoration before matching tokens. An ANSI prefix could otherwise
    // obscure a bearer or key, and the TUI would display fragments of the CSI.
    let plain = workspace::clean_text(text);
    for (index, line) in plain.lines().enumerate() {
        if index != 0 {
            rendered.push('\n');
        }
        for part in line.split_inclusive(char::is_whitespace) {
            let token = part.trim_end();
            if !token.is_empty() {
                let lower = token.to_ascii_lowercase();
                if bearer
                    || token.starts_with("sk-")
                    || oppi_core::contains_provider_credential(token)
                    || lower == "bearer"
                    || lower.contains("api_key=")
                    || lower.contains("apikey=")
                {
                    rendered.push_str("[REDACTED]");
                } else {
                    rendered.push_str(token);
                }
                bearer = lower == "bearer";
            }
            rendered.push_str(&part[token.len()..]);
        }
    }
    rendered
}

fn redact_inline_image_preview_line(line: &str) -> String {
    if line.contains("\x1b_G") || line.contains("\x1b]1337;File=") {
        "image preview: inline preview omitted from retained transcript".to_string()
    } else {
        line.to_string()
    }
}

// The review prompt returns structured data. Only the interactive transcript needs a reading view.
fn review_transcript(text: &str) -> Option<String> {
    if !text.trim_start().starts_with('{') || !text.contains("\"overall_correctness\"") {
        return None;
    }
    let review: Value = serde_json::from_str(text).ok()?;
    if review.as_object()?.len() != 4 || !review["overall_confidence_score"].is_number() {
        return None;
    }
    let verdict = match review["overall_correctness"].as_str()? {
        "patch is correct" => "Patch is correct",
        "patch is incorrect" => "Patch is incorrect",
        _ => return None,
    };
    let findings = review["findings"].as_array()?;
    let count = match findings.len() {
        0 => "no findings".to_string(),
        1 => "1 finding".to_string(),
        n => format!("{n} findings"),
    };
    let mut body = format!(
        "{verdict} · {count}\n{}",
        review["overall_explanation"].as_str()?
    );
    for finding in findings {
        let title = finding["title"].as_str()?;
        let description = finding["body"].as_str()?;
        let location = &finding["code_location"];
        let path = location["absolute_file_path"].as_str()?;
        let start = location["line_range"]["start"].as_u64()?;
        let end = location["line_range"]["end"].as_u64()?;
        if start == 0 || end < start || path.contains(['\n', '\r']) {
            return None;
        }
        let range = if end > start {
            format!("{start}-{end}")
        } else {
            start.to_string()
        };
        body.push_str(&format!("\n\n{title}\n{path}:{range}\n{description}"));
    }
    if body
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return None;
    }
    Some(body)
}

pub(super) fn transcript_entry_from_event(
    event: &Event,
    rendered: String,
    calls: &BTreeMap<String, ToolCall>,
) -> TranscriptEntry {
    let mut entry = TranscriptEntry {
        images: Vec::new(),
        kind: TranscriptEntryKind::Info,
        label: "info".to_string(),
        body: rendered,
        event_id: event.id,
        turn_id: event.turn_id.clone(),
        item_id: None,
        tool_call_id: None,
        artifact_id: None,
    };
    match &event.kind {
        EventKind::ItemStarted { item } | EventKind::ItemCompleted { item } => {
            entry.item_id = Some(item.id.clone());
            entry.turn_id = Some(item.turn_id.clone());
            match &item.kind {
                ItemKind::UserMessage { text, images } => {
                    entry.images = images
                        .iter()
                        .take(oppi_protocol::MAX_INPUT_IMAGES)
                        .map(images::Thumbnail::from)
                        .collect();
                    entry.kind = TranscriptEntryKind::User;
                    entry.label = "user".to_string();
                    entry.body = text.clone();
                }
                ItemKind::AssistantMessage { text } | ItemKind::Reasoning { text } => {
                    entry.kind = TranscriptEntryKind::Assistant;
                    if matches!(item.kind, ItemKind::AssistantMessage { .. })
                        && let Some(review) = review_transcript(text)
                    {
                        entry.label = "review".to_string();
                        entry.body = review;
                    } else {
                        entry.label = "oppi".to_string();
                        entry.body = text.clone();
                    }
                }
                ItemKind::ToolCall(call) => {
                    entry.kind = tool_transcript_kind(call);
                    entry.label = tool_display_kind_name_main(&call.name).to_string();
                    entry.tool_call_id = Some(call.id.clone());
                }
                ItemKind::ToolResult(result) => {
                    entry.kind = if matches!(result.status, ToolResultStatus::Error) {
                        TranscriptEntryKind::Error
                    } else {
                        calls
                            .get(&result.call_id)
                            .map(tool_transcript_kind)
                            .unwrap_or(TranscriptEntryKind::ToolRead)
                    };
                    entry.label = calls
                        .get(&result.call_id)
                        .map(|call| tool_display_kind_name_main(&call.name).to_string())
                        .unwrap_or_else(|| "tool".to_string());
                    entry.tool_call_id = Some(result.call_id.clone());
                }
                ItemKind::Diagnostic(_) => {
                    entry.kind = TranscriptEntryKind::Error;
                    entry.label = "diag".to_string();
                }
                ItemKind::HandoffSummary { summary } => {
                    entry.kind = TranscriptEntryKind::Info;
                    entry.label = "compact".to_string();
                    entry.body = summary.clone();
                }
                _ => {}
            }
        }
        EventKind::ItemDelta { item_id, delta } => {
            entry.item_id = Some(item_id.clone());
            entry.kind = if delta.trim_start().starts_with(['+', '-']) {
                TranscriptEntryKind::Diff
            } else {
                TranscriptEntryKind::Assistant
            };
            entry.label = "oppi".to_string();
            entry.body = delta.clone();
        }
        EventKind::ToolCallStarted { call } => {
            entry.kind = tool_transcript_kind(call);
            entry.label = tool_display_kind_name_main(&call.name).to_string();
            entry.tool_call_id = Some(call.id.clone());
        }
        EventKind::ToolCallCompleted { result } => {
            entry.kind = if matches!(result.status, ToolResultStatus::Error) {
                TranscriptEntryKind::Error
            } else {
                calls
                    .get(&result.call_id)
                    .map(tool_transcript_kind)
                    .unwrap_or(TranscriptEntryKind::ToolRead)
            };
            entry.label = calls
                .get(&result.call_id)
                .map(|call| tool_display_kind_name_main(&call.name).to_string())
                .unwrap_or_else(|| "tool".to_string());
            entry.tool_call_id = Some(result.call_id.clone());
        }
        EventKind::ArtifactCreated { artifact } => {
            entry.kind = TranscriptEntryKind::Artifact;
            entry.label = "artifact".to_string();
            entry.tool_call_id = Some(artifact.tool_call_id.clone());
            entry.artifact_id = Some(artifact.id.clone());
            entry.body = artifact_transcript_body(artifact);
        }
        EventKind::ApprovalRequested { request } => {
            entry.kind = TranscriptEntryKind::Denied;
            entry.label = "approval".to_string();
            entry.tool_call_id = request.tool_call.as_ref().map(tool_call_id);
        }
        EventKind::PermissionReviewStarted { record }
        | EventKind::PermissionReviewCompleted { record } => {
            entry.kind = permission_review_transcript_kind(record.status);
            entry.label = "review".to_string();
            entry.tool_call_id = Some(record.tool_call_id.clone());
        }
        EventKind::AskUserRequested { .. } => {
            entry.kind = TranscriptEntryKind::Info;
            entry.label = "question".to_string();
        }
        EventKind::TurnCompleted { .. } => entry.label = "usage".into(),
        EventKind::Diagnostic { .. } | EventKind::TurnAborted { .. } => {
            entry.kind = TranscriptEntryKind::Error;
            entry.label = "error".to_string();
        }
        _ => {}
    }
    entry
}

pub(super) fn permission_review_transcript_kind(
    status: oppi_protocol::GuardianReviewStatus,
) -> TranscriptEntryKind {
    match status {
        oppi_protocol::GuardianReviewStatus::Denied
        | oppi_protocol::GuardianReviewStatus::FailedClosed
        | oppi_protocol::GuardianReviewStatus::CircuitBlocked => TranscriptEntryKind::Denied,
        _ => TranscriptEntryKind::Info,
    }
}

pub(super) fn tool_display_kind_name_main(name: &str) -> &'static str {
    if tool_name_suggests_write_main(name) {
        "write"
    } else if tool_name_suggests_run_main(name) {
        "run"
    } else {
        "read"
    }
}

pub(super) fn tool_transcript_kind(call: &ToolCall) -> TranscriptEntryKind {
    if tool_name_suggests_write_main(&call.name) {
        TranscriptEntryKind::ToolWrite
    } else if tool_name_suggests_run_main(&call.name) {
        TranscriptEntryKind::ToolRun
    } else {
        TranscriptEntryKind::ToolRead
    }
}

pub(super) fn tool_name_suggests_write_main(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("write")
        || lower.contains("edit")
        || lower.contains("delete")
        || lower.contains("patch")
}

pub(super) fn tool_name_suggests_run_main(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("shell") || lower.contains("bash") || lower.contains("exec")
}

pub(super) fn artifact_transcript_body(artifact: &ArtifactMetadata) -> String {
    let mut parts = vec![format!("artifact://{}", artifact.output_path)];
    if let Some(mime) = artifact.mime_type.as_deref() {
        parts.push(mime.to_string());
    }
    if let Some(bytes) = artifact.bytes {
        parts.push(format_bytes(bytes));
    }
    if let (Some(width), Some(height)) = (artifact.width, artifact.height) {
        parts.push(format!("{width}x{height}"));
    }
    parts.push(format!("id={}", artifact.id));
    parts.push(format!("tool={}", artifact.tool_call_id));
    parts.join(" · ")
}

pub(super) fn routine_status_notice(text: &str) -> Option<String> {
    let notice = redact_render_text(text);
    (!notice.trim().is_empty()).then_some(notice)
}

pub(super) fn interrupt_result_has_terminal_event(value: &Value, turn_id: &str) -> bool {
    value
        .get("events")
        .and_then(Value::as_array)
        .is_some_and(|events| {
            events.iter().any(|event| {
                event.get("turnId").and_then(Value::as_str) == Some(turn_id)
                    && matches!(
                        event
                            .get("kind")
                            .and_then(|kind| kind.get("type"))
                            .and_then(Value::as_str),
                        Some("turnInterrupted" | "turnAborted")
                    )
            })
        })
}

#[derive(Debug, Clone)]
pub(super) struct LoadedShellTheme {
    pub(super) name: String,
    pub(super) source: String,
    pub(super) colors: Value,
    pub(super) export: Option<Value>,
    pub(super) line_tokens: ThemeTokens,
}

#[derive(Debug, Clone)]
pub(super) struct ModelRegistryCache {
    pub(super) provider: String,
    pub(super) selected_model: Option<String>,
    pub(super) scope: Vec<String>,
    pub(super) available_only: bool,
    pub(super) items: Vec<ModelRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PermissionSandboxSettings {
    pub(super) allow_internet: bool,
    pub(super) allow_ssh: bool,
    pub(super) project_roots: Vec<String>,
    pub(super) readable_roots: Vec<String>,
    pub(super) writable_roots: Vec<String>,
    pub(super) protected_patterns: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OppiCompactSettings {
    pub(super) idle_enabled: bool,
    pub(super) idle_minutes: u64,
    pub(super) idle_threshold_percent: u64,
    pub(super) smart_threshold_percent: u64,
}

impl Default for OppiCompactSettings {
    fn default() -> Self {
        Self {
            idle_enabled: true,
            idle_minutes: 5,
            idle_threshold_percent: 70,
            smart_threshold_percent: 65,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FollowUpMode {
    All,
    OneAtATime,
}

impl Default for FollowUpMode {
    fn default() -> Self {
        Self::All
    }
}

impl FollowUpMode {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::OneAtATime => "one-at-a-time",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::OneAtATime => "one at a time",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SteeringMode {
    All,
    OneAtATime,
}

impl Default for SteeringMode {
    fn default() -> Self {
        Self::All
    }
}

impl SteeringMode {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::OneAtATime => "one-at-a-time",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FooterUsageDisplay {
    SessionWeekly,
    Session,
    Weekly,
    Off,
}

impl Default for FooterUsageDisplay {
    fn default() -> Self {
        Self::SessionWeekly
    }
}

impl FooterUsageDisplay {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::SessionWeekly => "session-weekly",
            Self::Session => "session",
            Self::Weekly => "weekly",
            Self::Off => "off",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::SessionWeekly => "session + weekly",
            Self::Session => "session",
            Self::Weekly => "weekly",
            Self::Off => "off",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FooterSettings {
    pub(super) show_path: bool,
    pub(super) show_help_bar: bool,
    pub(super) usage_display: FooterUsageDisplay,
    pub(super) show_model: bool,
    pub(super) show_permission: bool,
    pub(super) show_memory: bool,
    pub(super) show_context: bool,
}

impl Default for FooterSettings {
    fn default() -> Self {
        Self {
            show_path: true,
            show_help_bar: true,
            usage_display: FooterUsageDisplay::SessionWeekly,
            show_model: true,
            show_permission: true,
            show_memory: true,
            show_context: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImagePreviewProtocolOverride {
    Auto,
    Kitty,
    Wezterm,
    Iterm2,
    Sixel,
    Off,
}

impl ImagePreviewProtocolOverride {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Kitty => "kitty",
            Self::Wezterm => "wezterm",
            Self::Iterm2 => "iterm2",
            Self::Sixel => "sixel",
            Self::Off => "off",
        }
    }
}

impl Default for ImagePreviewProtocolOverride {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ImageSettings {
    pub(super) show_images: bool,
    pub(super) image_width_cells: u64,
    pub(super) auto_resize_images: bool,
    pub(super) block_images: bool,
    pub(super) preview_protocol: ImagePreviewProtocolOverride,
}

impl Default for ImageSettings {
    fn default() -> Self {
        Self {
            show_images: true,
            image_width_cells: 80,
            auto_resize_images: true,
            block_images: false,
            preview_protocol: ImagePreviewProtocolOverride::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MemorySettings {
    pub(super) enabled: bool,
    pub(super) hindsight_connection: Option<String>,
    pub(super) hindsight_capture: bool,
    pub(super) agent_model: String,
    pub(super) deep_model: String,
    pub(super) startup_recall: bool,
    pub(super) task_start_recall: bool,
    pub(super) turn_summaries: bool,
    pub(super) idle_consolidation: bool,
    pub(super) dashboard_port: Option<u16>,
    pub(super) hoppi_install_offer: String,
    pub(super) sync_enabled: bool,
    pub(super) sync_repo_path: Option<String>,
    pub(super) sync_repo_url: Option<String>,
    pub(super) sync_pull_on_startup: bool,
    pub(super) sync_push_on_exit: bool,
    pub(super) sync_background: String,
    pub(super) sync_encryption: String,
    pub(super) sync_passphrase_source: String,
    pub(super) sync_passphrase_env: String,
    pub(super) sync_passphrase_file: Option<String>,
    pub(super) sync_conflict_mode: String,
}

impl Default for MemorySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hindsight_connection: None,
            hindsight_capture: false,
            agent_model: "auto".to_string(),
            deep_model: "auto".to_string(),
            startup_recall: true,
            task_start_recall: true,
            turn_summaries: true,
            idle_consolidation: true,
            dashboard_port: None,
            hoppi_install_offer: "ask".to_string(),
            sync_enabled: false,
            sync_repo_path: None,
            sync_repo_url: None,
            sync_pull_on_startup: true,
            sync_push_on_exit: true,
            sync_background: "off".to_string(),
            sync_encryption: "none".to_string(),
            sync_passphrase_source: "env".to_string(),
            sync_passphrase_env: DEFAULT_SYNC_PASSPHRASE_ENV.to_string(),
            sync_passphrase_file: None,
            sync_conflict_mode: "keep-both".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HoppiSyncDirection {
    Pull,
    Push,
    Both,
}

impl HoppiSyncDirection {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Pull => "pull",
            Self::Push => "push",
            Self::Both => "both",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HoppiSyncLifecycle {
    Startup,
    Exit,
    Clear,
}

impl HoppiSyncLifecycle {
    pub(super) fn reason(self) -> &'static str {
        match self {
            Self::Startup => "startup",
            Self::Exit => "exit",
            Self::Clear => "clear",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Startup => "startup",
            Self::Exit => "exit",
            Self::Clear => "clear",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HoppiSessionRecapReason {
    Exit,
    Clear,
}

impl HoppiSessionRecapReason {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Clear => "clear",
        }
    }

    pub(super) fn job_reason(self) -> &'static str {
        match self {
            Self::Exit => "exit-recap",
            Self::Clear => "clear-recap",
        }
    }

    pub(super) fn tag(self) -> &'static str {
        match self {
            Self::Exit => "oppi-exit-recap",
            Self::Clear => "oppi-clear-recap",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiSyncInvocation {
    pub(super) module_path: PathBuf,
    pub(super) repo_path: PathBuf,
    pub(super) direction: HoppiSyncDirection,
    pub(super) remote: Option<String>,
    pub(super) conflict_mode: String,
    pub(super) passphrase: Option<String>,
    pub(super) message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiSyncCommandResult {
    pub(super) imported: u64,
    pub(super) exported: u64,
    pub(super) committed: bool,
    pub(super) pushed: bool,
    pub(super) conflicts: Vec<String>,
    pub(super) embeddings_rebuild_recommended: bool,
    pub(super) rebuilt_embeddings: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiSyncRunResult {
    pub(super) invocation: HoppiSyncInvocation,
    pub(super) result: HoppiSyncCommandResult,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiRecallInvocation {
    pub(super) module_path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) prompt: String,
    pub(super) include_startup: bool,
    pub(super) include_task: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct HoppiRecallCommandResult {
    pub(super) context_markdown: Option<String>,
    pub(super) context_bytes: u64,
    pub(super) memory_count: u64,
    pub(super) pinned_count: Option<u64>,
    pub(super) store_path: Option<String>,
    pub(super) records: Vec<MemoryRecord>,
    pub(super) omitted_reason: Option<String>,
    pub(super) truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiDashboardInvocation {
    pub(super) module_path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiDashboardCommandResult {
    pub(super) url: String,
    pub(super) fallback_url: Option<String>,
    pub(super) memory_count: u64,
    pub(super) pinned_count: u64,
    pub(super) store_path: Option<String>,
}

pub(super) struct HoppiDashboardProcess {
    pub(super) result: HoppiDashboardCommandResult,
    pub(super) child: Child,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiListInvocation {
    pub(super) module_path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) include_superseded: bool,
    pub(super) pinned_only: bool,
    pub(super) limit: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct HoppiListCommandResult {
    pub(super) records: Vec<MemoryRecord>,
    pub(super) memory_count: u64,
    pub(super) pinned_count: u64,
    pub(super) store_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiForgetInvocation {
    pub(super) module_path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiForgetCommandResult {
    pub(super) id: String,
    pub(super) memory_count: Option<u64>,
    pub(super) pinned_count: Option<u64>,
    pub(super) store_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiPinInvocation {
    pub(super) module_path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) id: String,
    pub(super) pinned: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct HoppiPinCommandResult {
    pub(super) id: String,
    pub(super) pinned: bool,
    pub(super) record: Option<MemoryRecord>,
    pub(super) memory_count: Option<u64>,
    pub(super) pinned_count: Option<u64>,
    pub(super) store_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct HoppiUpdateInvocation {
    pub(super) module_path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) id: String,
    pub(super) patch: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct HoppiUpdateCommandResult {
    pub(super) id: String,
    pub(super) record: Option<MemoryRecord>,
    pub(super) memory_count: Option<u64>,
    pub(super) pinned_count: Option<u64>,
    pub(super) store_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiConsolidateInvocation {
    pub(super) module_path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) dry_run: bool,
    pub(super) stage: String,
    pub(super) limit: Option<u64>,
    pub(super) budget: Option<u64>,
    pub(super) agent_model: String,
    pub(super) deep_model: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct HoppiConsolidateCommandResult {
    pub(super) dry_run: bool,
    pub(super) model_used: Option<String>,
    pub(super) summary: Option<String>,
    pub(super) records: Vec<MemoryRecord>,
    pub(super) deleted_ids: Vec<String>,
    pub(super) memory_count: u64,
    pub(super) pinned_count: Option<u64>,
    pub(super) store_path: Option<String>,
    pub(super) last_consolidated_at: Option<String>,
    pub(super) queue_depth: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HoppiRememberInvocation {
    pub(super) module_path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) summary: String,
    pub(super) tags: Vec<String>,
    pub(super) source: String,
    pub(super) source_session_id: String,
    pub(super) layer: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct HoppiRememberCommandResult {
    pub(super) saved: bool,
    pub(super) memory_count: u64,
    pub(super) pinned_count: Option<u64>,
    pub(super) store_path: Option<String>,
    pub(super) record: Option<MemoryRecord>,
}

#[path = "native_login.rs"]
mod native_login;
use native_login::KeyEntry;

pub(super) fn subscription_advice(id: &str) -> Option<&'static str> {
    Some(match id {
        "google-ai-ultra" | "ultra" => {
            "Google AI Ultra direct login requires an eligible app. Use /login subscription google for Antigravity's separate allowance."
        }
        "anthropic-long-lived" => {
            "Use /login subscription claude. Claude Code manages your plan login and renewal."
        }
        "zai-coding-plan" => {
            "Use /login key zai with your Z.ai coding plan key. OPPi cannot use ZCode sign-in."
        }
        "devin" | "devin-cli" | "devin-windsurf" => {
            "Devin can execute tools outside OPPi permissions. Choose another connection in /login."
        }
        "gitlab-duo-agent" => {
            "Use /login subscription gitlab for GitLab Duo models with OPPi tools."
        }
        "cursor" => {
            "Cursor logins do not carry over. Eligible Grok accounts can use /login subscription grok."
        }
        "perplexity" => {
            "Perplexity API usage is billed separately from Pro and Max. Choose /login key perplexity for API billing."
        }
        "fireworks-nexus" => {
            "Nexus CLI login is separate. Use /login key fireworks-nexus for Fireworks API billing."
        }
        _ => return None,
    })
}

enum SignInEvent {
    Bridge(BridgeClient, AuthSource, Option<String>, bool),
    Callback(String, Option<native_login::SignInLink>),
    Account(oppi_core::accounts::Grant),
    Prompt(String),
    Codex(Value),
}

struct BrowserSignIn {
    notice: String,
    // Drop both ends on cancellation. Only the UI thread can commit a received credential.
    active: mpsc::Sender<String>,
    events: mpsc::Receiver<Result<SignInEvent, String>>,
}

struct CatalogFetch {
    rx: mpsc::Receiver<Result<AccountCatalog, String>>,
    refresh: bool,
}

pub(super) struct ShellSession {
    pub(super) projects: workspace::Projects,
    pub(super) rpc: RpcClient,
    pub(super) thread_id: String,
    pub(super) thread_title: Option<String>,
    pub(super) cwd: String,
    pub(super) cursor: u64,
    pub(super) pending_approval: Option<PendingApproval>,
    pub(super) pending_question: Option<PendingQuestion>,
    pub(super) active_turn_id: Option<String>,
    pub(super) active_turn_model_provider: Option<OpenAiCompatibleConfig>,
    pub(super) restored_turn_model: Option<ActiveModel>,
    pub(super) active_turn_last_event_at: Option<Instant>,
    pub(super) active_turn_last_notice_at: Option<Instant>,
    pub(super) turn_no_progress_summary: Option<String>,
    pub(super) todo_state: TodoState,
    pub(super) current_goal: Option<ThreadGoal>,
    pub(super) plan: oppi_protocol::ThreadPlan,
    pub(super) usage_state: NativeUsageState,
    usage_fetch: Option<mpsc::Receiver<Result<NativeLiveUsage, String>>>,
    pub(super) memory_status: Option<MemoryStatus>,
    pub(super) suggestion: Option<SuggestedNextMessage>,
    pub(super) permission_mode: PermissionMode,
    pub(super) permission_mode_source: String,
    pub(super) permission_review_settings: GuardianReviewSettings,
    pub(super) permission_sandbox_settings: PermissionSandboxSettings,
    pub(super) compact_settings: OppiCompactSettings,
    pub(super) ask_user_settings: AskUserSettings,
    pub(super) follow_up_mode: FollowUpMode,
    pub(super) steering_mode: SteeringMode,
    pub(super) quiet_startup: bool,
    pub(super) startup_animation: bool,
    pub(super) intro_requested: bool,
    pub(super) uses_ratatui: bool,
    pub(super) first_run_setup: bool,
    inline_setting: bool,
    pub(super) enable_skill_commands: bool,
    pub(super) autocomplete_max_visible: usize,
    pub(super) show_hardware_cursor: bool,
    pub(super) double_escape_action: DoubleEscapeAction,
    pub(super) tree_filter_mode: TreeFilterMode,
    pub(super) show_terminal_progress: bool,
    pub(super) terminal_clear_on_shrink: bool,
    pub(super) editor_padding_x: usize,
    pub(super) skill_command_cache: Vec<ResolvedSkill>,
    pub(super) footer_settings: FooterSettings,
    pub(super) image_settings: ImageSettings,
    pub(super) memory_settings: MemorySettings,
    pub(super) hindsight_job: Option<workspace::hindsight_service::Job>,
    pub(super) external_agent: Option<ExternalAgent>,
    pub(super) claude_review: Option<(oppi_core::bridge::ClaudeCodeReview, Option<String>)>,
    pub(super) memory_failure: Option<Instant>,
    pub(super) hoppi_dashboard_process: Option<HoppiDashboardProcess>,
    pub(super) next_hoppi_background_sync_at: Option<Instant>,
    pub(super) hoppi_dirty_version: u64,
    pub(super) hoppi_consolidated_version: u64,
    pub(super) hoppi_idle_consolidation_attempted_version: u64,
    pub(super) hoppi_dirty_at: Option<Instant>,
    pub(super) hoppi_idle_consolidating: bool,
    pub(super) compaction_idle_since: Option<Instant>,
    pub(super) last_compaction_offer_key: Option<String>,
    pub(super) mcp_summary: Option<String>,
    pub(super) follow_up_queue: VecDeque<String>,
    pub(super) steering_queue: VecDeque<String>,
    pub(super) steered_turns: BTreeSet<String>,
    pub(super) last_prompt: Option<String>,
    last_prompt_had_images: bool,
    pub(super) prompt_variant: String,
    pub(super) theme: String,
    pub(super) loaded_theme: Option<LoadedShellTheme>,
    pub(super) theme_list_cache: Option<Value>,
    pub(super) theme_preview_cache: BTreeMap<String, LoadedShellTheme>,
    pub(super) selected_model: Option<String>,
    pub(super) model_registry_cache: Option<ModelRegistryCache>,
    pub(super) model_explicit: bool,
    pub(super) effort_explicit: bool,
    pub(super) account_models: Vec<ModelRef>,
    catalog_fetch: Option<CatalogFetch>,
    pub(super) known_model_ids: BTreeSet<String>,
    pub(super) scoped_model_ids: Vec<String>,
    pub(super) role_models: BTreeMap<String, String>,
    pub(super) role_profile_path: PathBuf,
    pub(super) tool_calls: BTreeMap<String, ToolCall>,
    pub(super) background_summary: Option<String>,
    pub(super) status_notice: Option<(String, Instant)>,
    pub(super) folded_threads: BTreeSet<String>,
    pub(super) pending_login_picker: Option<LoginPicker>,
    sign_in: Option<BrowserSignIn>,
    pub(super) connection_revision: u64,
    pub(super) needs_login: bool,
    private_input: Option<native_login::PrivateInput>,
    pub(super) meridian_child: Option<Child>,
    pub(super) ui: RetainedTui,
    pub(super) terminal_ui_active: bool,
    pub(super) ui_loop_log_path: PathBuf,
    ui_loop_last_snapshot: Option<String>,
}

pub(super) fn take_follow_up_batch(
    queue: &mut VecDeque<String>,
    mode: FollowUpMode,
) -> Vec<String> {
    let Some(first) = queue.pop_front() else {
        return Vec::new();
    };
    let mut batch = vec![first];
    if mode == FollowUpMode::All {
        batch.extend(queue.drain(..));
    }
    batch
}

pub(super) fn format_follow_up_batch_prompt(prompts: &[String]) -> String {
    match prompts {
        [] => String::new(),
        [prompt] => prompt.clone(),
        _ => {
            let mut lines = Vec::with_capacity(prompts.len() + 1);
            lines.push("Queued follow-ups:".to_string());
            for (index, prompt) in prompts.iter().enumerate() {
                lines.push(format!("{}. {}", index + 1, prompt.trim()));
            }
            lines.join("\n")
        }
    }
}

pub(super) fn format_follow_up_run_message(prompts: &[String]) -> String {
    match prompts {
        [] => "running queued follow-up".to_string(),
        [prompt] => format!("running queued follow-up: {prompt}"),
        _ => format!("running {} queued follow-ups", prompts.len()),
    }
}

pub(super) fn take_steering_batch(queue: &mut VecDeque<String>, mode: SteeringMode) -> Vec<String> {
    let Some(first) = queue.pop_front() else {
        return Vec::new();
    };
    let mut batch = vec![first];
    if mode == SteeringMode::All {
        batch.extend(queue.drain(..));
    }
    batch
}

pub(super) fn format_steering_batch_prompt(prompts: &[String]) -> String {
    match prompts {
        [] => String::new(),
        [prompt] => prompt.clone(),
        _ => {
            let mut lines = Vec::with_capacity(prompts.len() + 1);
            lines.push("Queued steering messages:".to_string());
            for (index, prompt) in prompts.iter().enumerate() {
                lines.push(format!("{}. {}", index + 1, prompt.trim()));
            }
            lines.join("\n")
        }
    }
}

pub(super) fn format_steering_run_message(prompts: &[String]) -> String {
    match prompts {
        [] => "running queued steering".to_string(),
        [prompt] => format!("running queued steering: {prompt}"),
        _ => format!("running {} queued steering messages", prompts.len()),
    }
}

impl ShellSession {
    pub(super) fn signing_in(&self) -> bool {
        self.sign_in.is_some()
            || self.private_input.is_some()
            || matches!(self.external_agent, Some(ExternalAgent::BridgeLogin(..)))
    }

    pub(super) fn loading_catalog(&self) -> bool {
        self.catalog_fetch.is_some()
    }

    pub(super) fn require_catalog_ready(&self) -> Result<(), String> {
        if self.loading_catalog() {
            Err(
                "Checking this account’s available models. Try again when the model appears."
                    .into(),
            )
        } else {
            Ok(())
        }
    }

    fn change_connection(&mut self, provider: &ProviderConfig) {
        self.connection_revision = self.connection_revision.wrapping_add(1);
        self.needs_login = provider_setup_advice(provider).is_some();
        self.clear_provider_limits();
        self.catalog_fetch = None;
        self.account_models.clear();
        self.model_registry_cache = None;
        self.usage_state.latest_context_tokens = None;
        self.usage_state.latest_context_window = None;
    }

    pub(super) fn prepare_provider(
        &mut self,
        provider: &mut ProviderConfig,
        terminal: bool,
    ) -> Result<(), String> {
        // A newly selected account must not inherit another plan's rates.
        self.change_connection(provider);
        if let ProviderConfig::OpenAiCompatible(config) = provider {
            config.modes.catalog.clear();
            config
                .modes
                .fast
                .get_or_insert_with(|| load_fast_setting(&self.role_profile_path));
        }
        let subscription = subscription_config(provider);
        let use_local_models = match subscription {
            Some(_) => !automatic_account_checks(),
            None => provider_name(provider) == "google" || provider.catalog_provider().is_some(),
        };
        if use_local_models {
            self.apply_account_catalog(provider, None, terminal);
        } else if let Some(config) = subscription
            && !self.needs_login
        {
            if terminal {
                self.start_catalog_fetch(config, false);
                // An explicit model still needs the account's effort and speed limits.
                return Ok(());
            } else {
                let result = fetch_account_catalog(config);
                self.apply_account_catalog(provider, Some(result), false);
            }
        }
        self.register_provider_model(provider)
    }

    fn start_catalog_fetch(&mut self, config: &OpenAiCompatibleConfig, refresh: bool) {
        let (tx, rx) = mpsc::channel();
        let config = config.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fetch_account_catalog(&config));
        });
        self.catalog_fetch = Some(CatalogFetch { rx, refresh });
    }

    pub(super) fn refresh_models(
        &mut self,
        provider: &mut ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        self.require_catalog_ready()?;
        let Some(config) = model_refresh_config(provider) else {
            return self.print_text(
                "This connection has no online model list. Use /models to see local choices.",
                json_output,
            );
        };
        if self.needs_login {
            return self.print_text("Connect with /login before refreshing models.", json_output);
        }
        if self.terminal_ui_active && !json_output {
            self.start_catalog_fetch(config, true);
            return Ok(());
        }
        let result = fetch_account_catalog(config);
        self.finish_model_refresh(provider, result, json_output)
    }

    fn finish_model_refresh(
        &mut self,
        provider: &mut ProviderConfig,
        result: Result<AccountCatalog, String>,
        json_output: bool,
    ) -> Result<(), String> {
        let name = provider.connection_label();
        let ProviderConfig::OpenAiCompatible(config) = provider else {
            return Ok(());
        };
        let report = match result {
            Ok(catalog) if !catalog.models.is_empty() => {
                let count = catalog.models.len();
                let listed = catalog.models.iter().any(|entry| entry.id == config.model);
                self.account_models = catalog.models;
                self.model_registry_cache = None;
                config.modes.catalog = catalog.capabilities;
                let before = current_effort_level_for_provider(provider);
                if provider.bridge().is_some() {
                    reconcile_model_modes(provider);
                }
                let note = if current_effort_level_for_provider(provider) != before {
                    "Updated effort to match the available levels."
                } else if listed {
                    "Current model unchanged."
                } else {
                    "The current model is no longer listed. Kept it selected."
                };
                let noun = if count == 1 { "model" } else { "models" };
                format!("Refreshed {count} {noun} for {name}. {note} Use /model to choose.")
            }
            Ok(_) => "No compatible models returned. Kept the previous list.".into(),
            Err(error) => {
                format!("Could not refresh models for {name}. {error} Kept the previous list.")
            }
        };
        self.print_text(&report, json_output)
    }

    fn apply_account_catalog(
        &mut self,
        provider: &mut ProviderConfig,
        fetched: Option<Result<AccountCatalog, String>>,
        terminal: bool,
    ) {
        self.model_registry_cache = None;
        let account = provider_name(provider).to_string();
        let saved = if self.model_explicit {
            current_provider_model(provider).map(str::to_owned)
        } else {
            load_account_model_setting(&self.role_profile_path, &account, provider.auth_source())
        };
        let (mut catalog, error) = match fetched {
            Some(Ok(catalog)) => (catalog, None),
            local => {
                let mut models =
                    native_model_refs_for_provider_at_path(provider, &models_json_path());
                // A discovered model can be valid even when it isn't in the bundled list.
                if let Some(id) = saved.as_deref()
                    && let Some(p) = provider.catalog_provider()
                    && p.spec().discovery
                    && let Some(spec) = p
                        .model(id)
                        .filter(|m| m.available_to(provider.auth_source()))
                    && !models.iter().any(|entry| entry.id == id)
                {
                    let mut entry = model_ref_for_provider(provider, id, None);
                    entry.context_window = (spec.context > 0).then_some(spec.context);
                    models.push(entry);
                }
                (
                    AccountCatalog {
                        models,
                        capabilities: BTreeMap::new(),
                    },
                    local.and_then(Result::err),
                )
            }
        };
        let ProviderConfig::OpenAiCompatible(config) = provider else {
            return;
        };
        let id = saved.as_ref().unwrap_or(&config.model);
        if let Some(client) = config.bridge()
            && client.validate_model(id).is_ok()
            && !catalog.models.iter().any(|entry| &entry.id == id)
        {
            catalog.models.push(ModelRef {
                id: id.clone(),
                display_name: id.clone(),
                provider: client.id().into(),
                context_window: None,
                role: None,
            });
        }
        let Some(first) = catalog.models.first() else {
            return;
        };
        if !self.model_explicit {
            config.model = saved
                .or_else(|| config.bridge().map(|_| config.model.clone()))
                .filter(|id| catalog.models.iter().any(|entry| &entry.id == id))
                .unwrap_or_else(|| first.id.clone());
        }
        self.account_models = catalog.models;
        config.modes.catalog = catalog.capabilities;
        if let Some(error) = error.filter(|_| !self.model_explicit) {
            let message = format!(
                "Could not load {} models ({error}). Using {}. Choose another with /model.",
                pretty_provider(&account),
                config.model
            );
            if terminal {
                self.ui.push_transcript(message);
            } else {
                eprintln!("{message}");
            }
        }
        if !self.effort_explicit {
            set_provider_effort_level(provider, recommended_effort_level_for_provider(provider));
            apply_saved_reasoning_effort(provider, &self.role_profile_path, false);
        } else {
            let level = compatible_effort(provider, current_effort_level_for_provider(provider));
            set_provider_effort_level(provider, level);
        }
    }

    fn poll_account_catalog(&mut self, provider: &mut ProviderConfig) -> Result<(), String> {
        let Some(fetch) = &self.catalog_fetch else {
            return Ok(());
        };
        let refresh = fetch.refresh;
        let result = match fetch.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(mpsc::TryRecvError::Disconnected) => Err("request stopped".into()),
        };
        self.catalog_fetch = None;
        if refresh {
            return self.finish_model_refresh(provider, result, false);
        }
        if subscription_config(provider).is_some() {
            self.apply_account_catalog(provider, Some(result), true);
            self.register_provider_model(provider)?;
        }
        Ok(())
    }

    fn clear_provider_limits(&mut self) {
        self.usage_fetch = None;
        self.usage_state.last_refresh = None;
        self.usage_state.live_limits = None;
        self.usage_state.live_error = None;
        self.usage_state.api_limits = None;
        self.usage_state.account_details.clear();
    }

    pub(super) fn usage_pending(&self) -> bool {
        self.usage_fetch.is_some()
    }

    pub(super) fn refresh_native_usage(&mut self, provider: &ProviderConfig, force: bool) {
        if !force && !automatic_account_checks() {
            return;
        }
        // Only query additional account endpoints when the user explicitly opens /usage.
        let config = match provider {
            ProviderConfig::OpenAiCompatible(c)
                if force
                    && oppi_core::accounts::allowance::supported(c.flavor.id(), &c.auth_source) =>
            {
                c
            }
            _ => match codex_usage_provider_config(provider) {
                Some(config) => config,
                None => return,
            },
        };
        if !force
            && self
                .usage_state
                .last_refresh
                .is_some_and(|last| last.elapsed() < USAGE_REFRESH_INTERVAL)
        {
            return;
        }
        self.usage_state.last_refresh = Some(Instant::now());
        if self.terminal_ui_active {
            if self.usage_fetch.is_none() && (force || provider_auth_present(config)) {
                let config = config.clone();
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(fetch_live_usage(&config, force));
                });
                self.usage_fetch = Some(rx);
            }
            return;
        }
        self.usage_fetch = None;
        self.apply_native_usage(fetch_live_usage(config, true));
    }

    fn poll_native_usage(&mut self) {
        let Some(rx) = &self.usage_fetch else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Usage request ended unexpectedly".into()),
        };
        self.usage_fetch = None;
        self.apply_native_usage(result);
    }

    fn apply_native_usage(&mut self, result: Result<NativeLiveUsage, String>) {
        match result {
            Ok(snapshot) => {
                self.usage_state.live_limits = Some(snapshot);
                self.usage_state.live_error = None;
            }
            Err(error) => {
                self.usage_state.live_limits = None;
                self.usage_state.live_error = Some(compact_usage_error(&error));
            }
        }
        self.sync_ui_docks();
    }

    pub(super) fn memory_footer_label(&self) -> String {
        if workspace::hindsight::selected() {
            if let Some(job) = self.hindsight_job.as_ref() {
                return job.label.into();
            }
            if !self.memory_settings.enabled {
                return "Off".into();
            }
            if !workspace::hindsight::connected(&self.memory_settings) {
                return "Setup".into();
            }
            if self.memory_failure.is_some() {
                return "Offline".into();
            }
            return self
                .memory_status
                .as_ref()
                .map(|s| format!("Hoppi {}", s.memory_count))
                .unwrap_or_else(|| "Hoppi".into());
        }
        self.memory_status
            .as_ref()
            .map(|status| {
                if status.enabled {
                    format!("{}:{}", status.backend, status.memory_count)
                } else {
                    "off".to_string()
                }
            })
            .unwrap_or_else(|| "unknown".to_string())
    }

    pub(super) fn connect(
        server_path: PathBuf,
        resume_thread: Option<String>,
    ) -> Result<Self, String> {
        let cwd = env::current_dir().map_err(|error| format!("read cwd: {error}"))?;
        Self::connect_in(
            workspace::Projects::new(server_path, &cwd),
            cwd,
            resume_thread,
        )
    }

    pub(super) fn connect_in(
        projects: workspace::Projects,
        cwd: PathBuf,
        resume_thread: Option<String>,
    ) -> Result<Self, String> {
        let store = projects.storage(&cwd);
        let mut rpc = RpcClient::spawn_in(&projects.server, &cwd, &store)?;
        initialize_rpc_client(&mut rpc)?;
        let cwd = cwd.display().to_string();
        let thread = if let Some(thread_id) = resume_thread {
            rpc.request("thread/resume", json!({ "threadId": thread_id }))?
        } else {
            rpc.request(
                "thread/start",
                json!({
                    "project": {
                        "id": "oppi-shell",
                        "cwd": cwd.clone()
                    },
                    "title": DEFAULT_SESSION_TITLE
                }),
            )?
        };
        let thread_id = thread["thread"]["id"]
            .as_str()
            .ok_or_else(|| "thread start/resume returned no thread id".to_string())?
            .to_string();
        if thread["thread"]["project"]["cwd"]
            .as_str()
            .is_some_and(|p| !same_project_cwd(p, &cwd))
        {
            return Err(
                "That conversation belongs to a different project. Open its directory first."
                    .into(),
            );
        }
        let ui_loop_log_path = shell_ui_loop_log_path_for_root(&store, &thread_id);

        let role_profile_path = role_profile_settings_path();
        let role_models = load_role_profiles(&role_profile_path);
        let scoped_model_ids = load_enabled_model_scope(&role_profile_path);
        let (permission_mode, permission_mode_source) =
            load_permission_mode_setting(&role_profile_path);
        let permission_review_settings = load_permission_review_settings(&role_profile_path);
        let permission_sandbox_settings = load_permission_sandbox_settings(&role_profile_path);
        let compact_settings = load_oppi_compact_settings(&role_profile_path);
        let ask_user_settings = load_ask_user_settings(&role_profile_path);
        let follow_up_mode = load_follow_up_mode_setting(&role_profile_path);
        let steering_mode = load_steering_mode_setting(&role_profile_path);
        let quiet_startup = load_quiet_startup_setting(&role_profile_path);
        let enable_skill_commands = load_skill_commands_setting(&role_profile_path);
        let autocomplete_max_visible = load_autocomplete_max_visible_setting(&role_profile_path);
        let show_hardware_cursor = load_show_hardware_cursor_setting(&role_profile_path);
        let double_escape_action = load_double_escape_action_setting(&role_profile_path);
        let tree_filter_mode = load_tree_filter_mode_setting(&role_profile_path);
        let show_terminal_progress = load_show_terminal_progress_setting(&role_profile_path);
        let terminal_clear_on_shrink = load_terminal_clear_on_shrink_setting(&role_profile_path);
        let editor_padding_x = load_editor_padding_x_setting(&role_profile_path);
        let footer_settings = load_footer_settings(&role_profile_path);
        let image_settings = load_image_settings(&role_profile_path);
        let memory_settings = load_memory_settings(&role_profile_path);
        let next_hoppi_background_sync_at =
            hoppi_next_background_sync_at(&memory_settings, Instant::now());
        let prompt_variant = load_prompt_variant_setting(&role_profile_path);
        let mut session = Self {
            projects,
            rpc,
            thread_id,
            thread_title: thread["thread"]["title"].as_str().map(str::to_owned),
            cwd,
            cursor: 0,
            pending_approval: None,
            pending_question: None,
            active_turn_id: None,
            active_turn_model_provider: None,
            restored_turn_model: None,
            active_turn_last_event_at: None,
            active_turn_last_notice_at: None,
            turn_no_progress_summary: None,
            todo_state: TodoState::default(),
            current_goal: None,
            plan: Default::default(),
            usage_state: NativeUsageState::default(),
            usage_fetch: None,
            memory_status: None,
            suggestion: None,
            permission_mode,
            permission_mode_source,
            permission_review_settings,
            permission_sandbox_settings,
            compact_settings,
            ask_user_settings,
            follow_up_mode,
            steering_mode,
            quiet_startup,
            startup_animation: load_startup_animation(&role_profile_path),
            intro_requested: false,
            uses_ratatui: false,
            first_run_setup: false,
            inline_setting: false,
            enable_skill_commands,
            autocomplete_max_visible,
            show_hardware_cursor,
            double_escape_action,
            tree_filter_mode,
            show_terminal_progress,
            terminal_clear_on_shrink,
            editor_padding_x,
            skill_command_cache: Vec::new(),
            footer_settings,
            image_settings,
            memory_settings,
            hindsight_job: None,
            external_agent: None,
            claude_review: None,
            memory_failure: None,
            hoppi_dashboard_process: None,
            next_hoppi_background_sync_at,
            hoppi_dirty_version: 0,
            hoppi_consolidated_version: 0,
            hoppi_idle_consolidation_attempted_version: 0,
            hoppi_dirty_at: None,
            hoppi_idle_consolidating: false,
            compaction_idle_since: None,
            last_compaction_offer_key: None,
            mcp_summary: None,
            follow_up_queue: VecDeque::new(),
            steering_queue: VecDeque::new(),
            steered_turns: BTreeSet::new(),
            last_prompt: None,
            last_prompt_had_images: false,
            prompt_variant,
            theme: load_native_theme(&role_profile_path),
            loaded_theme: None,
            theme_list_cache: None,
            theme_preview_cache: BTreeMap::new(),
            selected_model: None,
            model_registry_cache: None,
            model_explicit: false,
            effort_explicit: false,
            account_models: Vec::new(),
            catalog_fetch: None,
            known_model_ids: BTreeSet::new(),
            scoped_model_ids,
            role_models,
            role_profile_path,
            tool_calls: BTreeMap::new(),
            background_summary: None,
            status_notice: None,
            folded_threads: BTreeSet::new(),
            pending_login_picker: None,
            sign_in: None,
            connection_revision: 0,
            needs_login: false,
            private_input: None,
            meridian_child: None,
            ui: RetainedTui::new(2_000),
            terminal_ui_active: false,
            ui_loop_log_path,
            ui_loop_last_snapshot: None,
        };
        session.sync_permission_review_settings()?;
        session.sync_ask_user_settings()?;
        session.load_thread_state()?;
        session.refresh_skill_command_cache();
        Ok(session)
    }

    pub(super) fn line_theme_tokens(&self) -> ThemeTokens {
        if !ansi_enabled() {
            return plain_theme_tokens();
        }
        self.loaded_theme
            .as_ref()
            .map(|theme| theme.line_tokens)
            .unwrap_or_else(|| theme_tokens(&self.theme))
    }

    pub(super) fn refresh_skill_command_cache(&mut self) {
        let Ok(value) = self
            .rpc
            .request("skills/list", json!({ "threadId": self.thread_id }))
        else {
            self.skill_command_cache.clear();
            return;
        };
        let Ok(result) = serde_json::from_value::<RuntimeListResult<ResolvedSkill>>(value) else {
            self.skill_command_cache.clear();
            return;
        };
        self.skill_command_cache = result.items;
    }

    pub(super) fn refresh_theme_settings_cache(&mut self) {
        let Ok(list) = self
            .rpc
            .request("theme/list", json!({ "threadId": self.thread_id }))
        else {
            self.theme_list_cache = None;
            self.theme_preview_cache.clear();
            return;
        };
        let entries = active_theme_entries_from_theme_list(&list);
        self.theme_list_cache = Some(list);
        self.theme_preview_cache.clear();
        for entry in entries
            .into_iter()
            .filter(|entry| normalize_theme_name(&entry.name).is_none())
            .take(32)
        {
            let Ok(value) = self.rpc.request(
                "theme/load",
                theme_load_params_json(&self.thread_id, &entry.name),
            ) else {
                continue;
            };
            let Ok(loaded) = loaded_shell_theme_from_load_result(&value, &entry.name) else {
                continue;
            };
            self.theme_preview_cache
                .insert(entry.name.clone(), loaded.clone());
            self.theme_preview_cache.insert(loaded.name.clone(), loaded);
        }
    }

    pub(super) fn render_event_line(&mut self, event: &Event) -> Option<String> {
        match &event.kind {
            EventKind::Diagnostic { diagnostic } => {
                if let Some(id) = event.turn_id.as_deref() {
                    self.usage_state.observe_provider_diagnostic(id, diagnostic);
                }
                None
            }
            EventKind::TurnCompleted { turn_id } => self
                .usage_state
                .turns
                .remove(turn_id)
                .map(|turn| turn.line()),
            EventKind::TurnAborted { .. } | EventKind::TurnInterrupted { .. } => {
                let mut line = render_event_line_with_tokens(
                    event,
                    self.line_theme_tokens(),
                    &self.tool_calls,
                )?;
                if let Some(turn) = event
                    .turn_id
                    .as_ref()
                    .and_then(|id| self.usage_state.turns.remove(id))
                {
                    line.push('\n');
                    line.push_str(&turn.line());
                }
                Some(line)
            }
            EventKind::ArtifactCreated { artifact } => {
                Some(format_artifact_created_with_image_settings(
                    artifact,
                    self.line_theme_tokens(),
                    &self.image_settings,
                ))
            }
            _ => render_event_line_with_tokens(event, self.line_theme_tokens(), &self.tool_calls),
        }
    }

    pub(super) fn start_turn_for_role(
        &mut self,
        prompt: &str,
        provider: &ProviderConfig,
        json_output: bool,
        role: Option<&str>,
    ) -> Result<String, String> {
        self.start_turn_for_role_with_system_append(prompt, provider, json_output, role, None)
    }

    pub(super) fn start_turn_for_role_with_system_append(
        &mut self,
        prompt: &str,
        provider: &ProviderConfig,
        json_output: bool,
        role: Option<&str>,
        system_append: Option<(&str, &str)>,
    ) -> Result<String, String> {
        let intent = if self.plan.active() {
            workspace::Start::Draft
        } else {
            workspace::Start::Normal
        };
        self.start_intent(
            prompt,
            provider,
            json_output,
            role,
            system_append,
            intent,
            &[],
        )
    }

    pub(super) fn start_intent(
        &mut self,
        prompt: &str,
        provider: &ProviderConfig,
        json_output: bool,
        role: Option<&str>,
        system_append: Option<(&str, &str)>,
        intent: workspace::Start,
        images: &[oppi_protocol::InputImage],
    ) -> Result<String, String> {
        self.require_catalog_ready()?;
        if self.signing_in() {
            return Err("Finish signing in or press Esc to cancel.".into());
        }
        if self.is_turn_running() || self.has_pending_pause() {
            return Err("Finish or interrupt the current turn first.".to_string());
        }
        self.compaction_idle_since = None;
        let planning = intent == workspace::Start::Draft;
        let prompt = if planning {
            prompt.to_owned()
        } else {
            self.expand_skill_command_input(prompt)?
        };
        let prompt = prompt.as_str();
        let effective_provider = self.provider_for_role(provider, role);
        if let Some(advice) = provider_setup_advice(&effective_provider) {
            return Err(advice);
        }
        if let Some(role_name) = role
            && let Some(model) = self.effective_model_for_role(role_name, provider)
        {
            let _ = self.register_model_ref(
                &model,
                provider_name(&effective_provider),
                Some(role_name),
            );
        }
        let mut params = json!({
            "threadId": self.thread_id,
            "input": prompt,
            "executionMode": "background",
            "sandboxPolicy": sandbox_policy_json_with_settings(
                if planning { PermissionMode::ReadOnly } else {self.permission_mode},
                &self.cwd,
                &self.permission_sandbox_settings,
            ),
        });
        if !images.is_empty() {
            if self.image_settings.block_images {
                return Err("Images are blocked. Use /detach all or change Block images in /settings images.".into());
            }
            if let ProviderConfig::OpenAiCompatible(config) = &effective_provider
                && !config.auth_source.supports_image_input(config.flavor.id())
            {
                return Err("This subscription bridge only accepts text. Use /detach all or choose another connection.".into());
            }
            params["images"] = json!(images);
        }
        let mut active_turn_model_provider = None;
        match &effective_provider {
            ProviderConfig::Disconnected => return Err(DISCONNECTED.into()),
            ProviderConfig::Mock => {
                params["modelSteps"] = mock_model_steps_for_prompt(prompt, &self.cwd);
                if let Some(tool_definitions) = mock_tool_definitions_for_prompt(prompt) {
                    params["toolDefinitions"] = tool_definitions;
                }
            }
            ProviderConfig::OpenAiCompatible(config) => {
                let level = current_effort_level_for_provider(&effective_provider);
                if (level == ThinkingLevel::Persistent
                    || level == ThinkingLevel::Max
                    || config
                        .modes
                        .catalog
                        .get(&config.model)
                        .is_some_and(|cap| !cap.levels.is_empty()))
                    && !allowed_effort_levels_for_provider(&effective_provider).contains(&level)
                {
                    return Err(format!(
                        "{} effort is unavailable for {}. Choose a level with /effort.",
                        level.label(),
                        config.model
                    ));
                }
                active_turn_model_provider = Some(config.clone());
                let hoppi_recall = if planning {
                    None
                } else {
                    self.prepare_hoppi_recall_for_prompt(prompt)
                };
                let mut provider_json = openai_provider_json(config);
                apply_feature_routing_to_provider(&mut provider_json, &self.prompt_variant);
                apply_prompt_variant_to_provider(&mut provider_json, &self.prompt_variant);
                append_system_prompt_to_provider(&mut provider_json, "Platform", env::consts::OS);
                if let Some(instructions) = project_instructions(&self.cwd)? {
                    append_system_prompt_to_provider(
                        &mut provider_json,
                        "Project instructions (AGENTS.md)",
                        &instructions,
                    );
                }
                if let Some(context) = hoppi_recall
                    .as_ref()
                    .and_then(|result| result.context_markdown.as_deref())
                {
                    append_hoppi_memory_context_to_provider(&mut provider_json, context);
                }
                if let Some((heading, append)) = system_append {
                    append_system_prompt_to_provider(&mut provider_json, heading, append);
                }
                params["modelProvider"] = provider_json;
                params["maxContinuations"] = json!(if config.persistent() { 256 } else { 8 });
            }
        }

        self.status_notice = None;
        let method = match intent {
            workspace::Start::Normal => "turn/run-agentic",
            workspace::Start::Draft => "turn/plan",
            workspace::Start::Implement => {
                params["planTurnId"] = json!(self.plan.turn_id);
                "turn/implement-plan"
            }
        };
        let value = self.rpc.request(method, params)?;
        let turn_id = value["turn"]["id"]
            .as_str()
            .ok_or_else(|| format!("{method} returned no turn id"))?
            .to_string();
        self.last_prompt = Some(prompt.to_string());
        self.last_prompt_had_images = !images.is_empty();
        self.active_turn_id = Some(turn_id.clone());
        self.active_turn_model_provider = active_turn_model_provider;
        self.restored_turn_model = None;
        self.begin_turn_progress_watchdog(&turn_id, Instant::now());
        if self.terminal_ui_active {
            self.observe_ui_loop_state("native", "prompt", self.shell_ui_loop_mode());
        }
        self.emit_terminal_progress(true, json_output);
        self.sync_ui_docks();
        Ok(turn_id)
    }

    pub(super) fn emit_terminal_progress(&self, active: bool, json_output: bool) {
        if !io::stdout().is_terminal() {
            return;
        }
        if let Some(sequence) =
            terminal_progress_output(self.show_terminal_progress, active, json_output)
        {
            print!("{sequence}");
            let _ = io::stdout().flush();
        }
    }

    pub(super) fn expand_skill_command_input(&mut self, prompt: &str) -> Result<String, String> {
        if !self.enable_skill_commands || !prompt.trim_start().starts_with("/skill:") {
            return Ok(prompt.to_string());
        }
        let value = self.rpc.request(
            "skills/expand",
            json!({ "threadId": self.thread_id, "input": prompt }),
        )?;
        if value.get("skill").is_none_or(Value::is_null) {
            return Err(format!(
                "Unknown skill {}. Use /skills or /skill-doctor.",
                workspace::clean_text(workspace::split(prompt).0)
            ));
        }
        Ok(value
            .get("input")
            .and_then(Value::as_str)
            .unwrap_or(prompt)
            .to_string())
    }

    pub(super) fn run_turn_for_role(
        &mut self,
        prompt: &str,
        provider: &ProviderConfig,
        json: bool,
        role: Option<&str>,
    ) -> Result<TurnOutcome, String> {
        self.start_turn_for_role(prompt, provider, json, role)?;
        self.poll_until_turn_boundary(json)
    }

    pub(super) fn run_turn_for_role_with_system_append(
        &mut self,
        prompt: &str,
        provider: &ProviderConfig,
        json: bool,
        role: Option<&str>,
        system_append: Option<&str>,
    ) -> Result<TurnOutcome, String> {
        self.start_turn_for_role_with_system_append(
            prompt,
            provider,
            json,
            role,
            system_append.map(|text| (GOAL_CONTINUATION_SYSTEM_HEADING, text)),
        )?;
        self.poll_until_turn_boundary(json)
    }

    /// A settings row already displays the saved value. Keep its confirmation out of
    /// conversation history, while returning errors to the focused panel.
    pub(super) fn apply_inline_setting(
        &mut self,
        command: &str,
        provider: &mut ProviderConfig,
    ) -> Result<(), String> {
        self.inline_setting = true;
        let result = self.handle_command(command, provider, false);
        self.inline_setting = false;
        result.map(|_| ())
    }

    pub(super) fn handle_command(
        &mut self,
        line: &str,
        provider: &mut ProviderConfig,
        json: bool,
    ) -> Result<bool, String> {
        if matches!(
            workspace::split(line).0,
            "/btw" | "/independent" | "/rewind" | "/cd"
        ) {
            self.require_finished_plan()?;
        }
        if workspace::handle(self, provider, line, json)? {
            return Ok(true);
        }
        let mut parts = line.split_whitespace();
        let command = parts.next().unwrap_or_default();
        if command.starts_with("/skill:") && self.enable_skill_commands {
            if self.is_turn_running() || self.has_pending_pause() {
                self.queue_follow_up(line.trim(), json)?;
            } else if !self.terminal_ui_active {
                self.run_turn_for_role(line.trim(), provider, json, Some("executor"))?;
            } else {
                self.start_turn_for_role(line.trim(), provider, json, Some("executor"))?;
            }
            return Ok(true);
        }
        match command {
            "/exit" | "/quit" => {
                if self.is_turn_running() {
                    self.interrupt_active_turn(json)?;
                }
                self.print_exit_requested(json)?;
                Ok(false)
            }
            "/setup" => {
                self.print_text("Open /setup in the interactive terminal to review your account, model, permissions, memory and theme. Use /login or /settings for individual changes.", json)?;
                Ok(true)
            }
            "/help" | "/commands" => {
                let query = parts.collect::<Vec<_>>().join(" ").to_lowercase();
                let help = slash_command_help_text();
                let result = if query.is_empty() {
                    help
                } else {
                    let matches = help
                        .lines()
                        .filter(|line| line.to_lowercase().contains(&query))
                        .collect::<Vec<_>>();
                    if matches.is_empty() {
                        "No commands match. Try /help.".into()
                    } else {
                        matches.join("\n")
                    }
                };
                self.print_text(&result, json)?;
                Ok(true)
            }
            "/settings" | "/config" | "/prefs" | "/preferences" | "/settings:oppi"
            | "/oppi-settings" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.print_text(&format_settings_command_panel(args.trim())?, json)?;
                Ok(true)
            }
            "/login" | "/logout" => {
                self.handle_login_command(command, provider, parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/provider" => {
                self.handle_provider_command(provider, parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/usage" | "/stats" => {
                self.refresh_native_usage(provider, true);
                self.print_text(&format_usage_panel(self, provider), json)?;
                Ok(true)
            }
            "/footer" | "/statusline" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_footer_command(args.trim(), json)?;
                Ok(true)
            }
            "/images" | "/image" | "/image-settings" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_images_command(args.trim(), json)?;
                Ok(true)
            }
            "/suggest-next" => {
                self.handle_suggest_next_command(parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/todos" => {
                self.handle_todos_command(parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/goal" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_goal_command(args.trim(), json)?;
                Ok(true)
            }
            "/memory" | "/mem" => {
                self.handle_memory_command(provider, parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/memory-maintenance" => {
                let args = parts.collect::<Vec<_>>();
                let mut mapped = vec!["maintenance"];
                match args.as_slice() {
                    [] | ["dry-run"] | ["status"] => mapped.push("dry-run"),
                    ["apply", ..] => mapped.push("apply"),
                    ["help"] => mapped.clear(),
                    _ => mapped.push("dry-run"),
                }
                self.handle_memory_command(provider, mapped, json)?;
                Ok(true)
            }
            "/idle-compact" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_compaction_command(provider, args.trim(), json)?;
                Ok(true)
            }
            "/sandbox" | "/permissions" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_permissions_command(args.trim(), json)?;
                Ok(true)
            }
            "/ask-user" | "/ask_user" | "/questions" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_ask_user_command(args.trim(), json)?;
                Ok(true)
            }
            "/mcp" => {
                self.handle_mcp_command(parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/models" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_models_command(provider, args.trim(), json)?;
                Ok(true)
            }
            "/scoped-models" => {
                self.handle_scoped_models_command(provider, parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/agents" => {
                self.handle_agents_command(provider, parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/skills" => {
                self.handle_skills_command(parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/prompts" | "/prompt-templates" => {
                self.handle_prompt_templates_command(json)?;
                Ok(true)
            }
            "/graphify" => {
                self.handle_graphify_command(parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/prompt-variant" | "/variant" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_prompt_variant_command(args.trim(), json)?;
                Ok(true)
            }
            "/theme" | "/themes" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_theme_command(args.trim(), json)?;
                Ok(true)
            }
            "/model" => {
                self.handle_model_command(provider, parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/resume" => {
                self.handle_resume_command(parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/new" => {
                self.handle_new_thread_command(
                    parts.collect::<Vec<_>>(),
                    json,
                    NewThreadMode::New,
                )?;
                Ok(true)
            }
            "/clear" | "/reset" => {
                self.handle_new_thread_command(
                    parts.collect::<Vec<_>>(),
                    json,
                    NewThreadMode::Clear,
                )?;
                Ok(true)
            }
            "/fork" | "/branch" => {
                self.handle_fork_command(parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/tree" | "/sessions" => {
                self.handle_tree_command(command, parts.collect::<Vec<_>>(), Some(provider), json)?;
                Ok(true)
            }
            "/debug" => {
                self.handle_debug_command(json)?;
                Ok(true)
            }
            "/ui" | "/frame" => {
                self.handle_ui_command(provider, parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/keys" | "/keybindings" | "/oppi-terminal-setup" => {
                self.print_text(terminal_capability_summary(false), json)?;
                Ok(true)
            }
            "/follow-up" | "/followups" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_follow_up_command(args.trim(), json)?;
                Ok(true)
            }
            "/startup" | "/quiet-startup" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_startup_command(args.trim(), json)?;
                Ok(true)
            }
            "/autocomplete" | "/autocomplete-max-visible" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_autocomplete_command(args.trim(), json)?;
                Ok(true)
            }
            "/cursor" | "/hardware-cursor" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_cursor_command(args.trim(), json)?;
                Ok(true)
            }
            "/terminal" | "/terminal-progress" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_terminal_command(args.trim(), json)?;
                Ok(true)
            }
            "/editor" | "/input" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_editor_command(args.trim(), json)?;
                Ok(true)
            }
            "/steer" => {
                let input = parts.collect::<Vec<_>>().join(" ");
                self.handle_steer_command(input.trim(), json)?;
                Ok(true)
            }
            "/interrupt" | "/cancel" => {
                self.interrupt_active_turn(json)?;
                Ok(true)
            }
            "/roles" | "/role-model" => {
                self.handle_role_model_command(provider, parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/fast" => {
                handle_fast_command(self, provider, &parts.collect::<Vec<_>>().join(" "), json)?;
                Ok(true)
            }
            "/effort" | "/thinking" | "/think" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.handle_effort_command(provider, args.trim(), json)?;
                Ok(true)
            }
            "/background" | "/ps" => {
                self.handle_background_command(parts.collect::<Vec<_>>(), json)?;
                Ok(true)
            }
            "/meridian" => {
                let mut mapped = vec!["meridian"];
                let args = parts.collect::<Vec<_>>();
                if args.is_empty() {
                    mapped.push("status");
                } else {
                    mapped.extend(args);
                }
                self.handle_login_command("/login", provider, mapped, json)?;
                Ok(true)
            }
            "/runtime-loop" => {
                let debug = self.rpc.request("debug/bundle", json!({}))?;
                if json {
                    self.print_value(
                        "runtimeLoop",
                        json!({
                            "mode": "native-rust-owned",
                            "threadId": self.thread_id,
                            "server": "oppi-server",
                            "turnLoop": "turn/run-agentic",
                            "fallback": "stable Pi remains available through normal `oppi`",
                            "serverMetrics": debug.get("metrics").cloned().unwrap_or(Value::Null),
                        }),
                        json,
                    )?;
                } else {
                    self.print_text(
                        "runtime-loop: native shell already runs turns through Rust `turn/run-agentic`; stable Pi remains the fallback through normal `oppi`. Use `oppi runtime-loop smoke --json` from the CLI for the mirror smoke matrix.",
                        json,
                    )?;
                }
                Ok(true)
            }
            "/review" | "/audit" | "/init" | "/independent" | "/bug-report"
            | "/feature-request" => {
                let args = parts.collect::<Vec<_>>().join(" ");
                self.prepare_and_run_command(command, &args, provider, json)?;
                Ok(true)
            }
            "/approve" => {
                self.resume_pending_approval(provider, json)?;
                Ok(true)
            }
            "/deny" => {
                self.deny_pending_approval(json)?;
                Ok(true)
            }
            "/answer" => {
                let answer = parts.collect::<Vec<_>>().join(" ");
                self.answer_pending_question(answer.trim(), provider, json)?;
                Ok(true)
            }
            "/btw" => {
                let question = parts.collect::<Vec<_>>().join(" ");
                self.handle_btw_command(question.trim(), provider, json)?;
                Ok(true)
            }
            "/again" => {
                if self.last_prompt_had_images {
                    return Err("The last prompt included images. Reattach them and use ↑ to recall the text.".into());
                }
                let prompt = self
                    .last_prompt
                    .clone()
                    .ok_or_else(|| "no previous prompt".to_string())?;
                if self.is_turn_running() || self.has_pending_pause() {
                    self.queue_follow_up(&prompt, json)?;
                } else {
                    self.submit_command_turn(&prompt, provider, json, "executor", None)?;
                }
                Ok(true)
            }
            other => {
                let args = parts.collect::<Vec<_>>().join(" ");
                match self.prepare_and_run_command(other, &args, provider, json) {
                    Ok(()) => {}
                    Err(error) if is_command_prepare_unknown_error(&error) => {
                        self.print_text(&format!("unknown command: {other}. Try /help."), json)?;
                    }
                    Err(error) => return Err(error),
                }
                Ok(true)
            }
        }
    }

    pub(super) fn handle_login_picker_input(
        &mut self,
        input: &str,
        provider: &mut ProviderConfig,
        json_output: bool,
    ) -> Result<bool, String> {
        let Some(picker) = self.pending_login_picker else {
            return Ok(false);
        };
        let choice = normalize_login_choice(input);
        if matches!(choice.as_str(), "q" | "quit" | "cancel" | "back") {
            self.pending_login_picker = None;
            self.print_text("login picker closed", json_output)?;
            return Ok(true);
        }
        match picker {
            LoginPicker::Root => match choice.as_str() {
                "1" | "subscription" | "subscriptions" => {
                    self.pending_login_picker = Some(LoginPicker::Subscription);
                    self.print_text(&login_subscription_picker_panel(), json_output)?;
                }
                "2" | "api" | "apikey" | "api-key" => {
                    self.pending_login_picker = Some(LoginPicker::Api);
                    self.print_text(&login_api_picker_panel(), json_output)?;
                }
                _ => self.print_text(&format!("unknown login choice\n{}", login_root_picker_panel(provider)), json_output)?,
            },
            LoginPicker::Subscription => match choice.as_str() {
                "1" | "codex" | "chatgpt" | "chat-gpt" => {
                    self.pending_login_picker = None;
                    self.configure_codex_login(provider, &[], json_output)?;
                }
                "2" | "claude" | "anthropic" | "meridian" => {
                    self.pending_login_picker = Some(LoginPicker::Claude);
                    self.print_text(&login_claude_picker_panel(), json_output)?;
                }
                "3" | "copilot" | "github-copilot" | "microsoft" | "github" => {
                    self.pending_login_picker = None;
                    self.configure_github_copilot_login(provider, &[], json_output)?;
                }
                "4" | "gemini" | "google" | "antigravity" => self.connect_subscription(provider, BridgeClient::Google, &[], json_output)?,
                "5" | "opencode-go" => self.configure_api_login(provider, "opencode-go", None, json_output)?,
                "6" | "meta" | "muse" | "muse-code" => self.connect_subscription(provider, BridgeClient::Muse, &[], json_output)?,
                "7" | "kimi" => self.connect_subscription(provider, BridgeClient::Kimi, &[], json_output)?,
                "8" | "kimi-cn" => self.connect_subscription(provider, BridgeClient::KimiChina, &[], json_output)?,
                "9" | "grok" => self.connect_subscription(provider, BridgeClient::Grok, &[], json_output)?,
                "10" | "copilot-cli" => self.connect_subscription(provider,BridgeClient::Copilot,&[],json_output)?,
                "11" | "vibe" | "mistral-vibe" => self.connect_subscription(provider,BridgeClient::Vibe,&[],json_output)?,
                "12" | "kiro" | "kiro-cli" => self.connect_subscription(provider,BridgeClient::Kiro,&[],json_output)?,
                "13" | "gitlab" | "glab" => self.connect_subscription(provider,BridgeClient::GitLab,&[],json_output)?,
                name if catalog_login(name).is_some_and(|p|oppi_core::accounts::supports_account(p.id()))=>self.login_account(provider,name,&[],json_output)?,
                _ => self.print_text(&format!("unknown subscription choice\n{}", login_subscription_picker_panel()), json_output)?,
            },
            LoginPicker::Api => match choice.as_str() {
                "1" | "openai-compatible" | "env" => {
                    self.pending_login_picker = None;
                    self.print_text(login_openai_instructions(), json_output)?;
                }
                "2" | "google" | "gemini" => {
                    self.pending_login_picker = None;
                    self.configure_api_login(provider, "gemini", None, json_output)?;
                }
                other => {
                    let id = match other { "3" => "anthropic", "4" => "opencode", "5" => "opencode-go", id => id };
                    if catalog_login(id).is_some() {
                        self.configure_api_login(provider,id,None,json_output)?;
                    } else {
                        self.print_text(&login_api_picker_panel(), json_output)?;
                    }
                }
            },
            LoginPicker::Claude => match choice.as_str() {
                "1" | "connect" => self.connect_subscription(provider,BridgeClient::Claude,&[],json_output)?,
                "2" | "login" | "auth" => self.connect_subscription(provider,BridgeClient::Claude,&["login"],json_output)?,
                "open" | "status" => self.connect_subscription(provider,BridgeClient::Claude,&[choice.as_str()],json_output)?,
                "7" | "api" => self.configure_api_login(provider,"anthropic",None,json_output)?,
                "8" | "key" => self.key_prompt("anthropic",KeyEntry::Browser,None,json_output)?,
                "9" | "cloud"=>self.use_connection(provider,"anthropic",AuthSource::Cloud,json_output)?,
                "3" | "install" => {
                    self.pending_login_picker = Some(LoginPicker::MeridianInstallApproval);
                    self.print_text(&login_meridian_install_approval_panel(), json_output)?;
                }
                "4" | "start" => {
                    let result = self.start_meridian_bridge()?;
                    self.print_text(&result, json_output)?;
                    self.configure_meridian_login(provider, json_output)?;
                    self.pending_login_picker = None;
                }
                "5" | "use" | "configure" => {
                    self.configure_meridian_login(provider, json_output)?;
                    self.pending_login_picker = None;
                }
                "6" | "stop" => {
                    self.stop_meridian_bridge(json_output)?;
                    self.pending_login_picker = None;
                }
                _ => self.print_text(&format!("unknown Claude login choice\n{}", login_claude_picker_panel()), json_output)?,
            },
            LoginPicker::MeridianInstallApproval => match choice.as_str() {
                "yes" | "y" | "approve" | "install" => {
                    self.pending_login_picker = None;
                    self.print_text("Installing managed Meridian bridge after explicit approval.", json_output)?;
                    let result = install_meridian_package()?;
                    self.print_text(&result, json_output)?;
                }
                "no" | "n" | "deny" => {
                    self.pending_login_picker = Some(LoginPicker::Claude);
                    self.print_text("Meridian install cancelled. Returning to Claude login options.", json_output)?;
                    self.print_text(&login_claude_picker_panel(), json_output)?;
                }
                _ => self.print_text(&format!("Please type `yes` to approve installing {MERIDIAN_PACKAGE_NAME}, or `no` to cancel."), json_output)?,
            },
        }
        Ok(true)
    }

    fn check_claude_client(&mut self, resume: Option<String>, json: bool) -> Result<bool, String> {
        use oppi_core::bridge::ClaudeCodeCheck;
        let message = match oppi_core::bridge::check_claude_code()? {
            ClaudeCodeCheck::Review(review) => {
                if !self.terminal_ui_active || json {
                    return Err("Claude Code signature mismatch (HashMismatch). Run /login claude check in the interactive terminal to review this file.".into());
                }
                self.claude_review = Some((review, resume));
                return Ok(false);
            }
            ClaudeCodeCheck::AnyBuddy => {
                "Claude Code · Any Buddy detected. Only the pet setting differs from the signed release."
            }
            ClaudeCodeCheck::Approved => {
                "Claude Code · This exact modified file is approved. Use /login claude forget to revoke approval."
            }
            ClaudeCodeCheck::Ready if resume.is_some() => return Ok(true),
            ClaudeCodeCheck::Ready => "Claude Code · Client check passed. No sign-in was started.",
        };
        self.print_text(message, json)?;
        Ok(true)
    }

    fn connect_subscription(
        &mut self,
        provider: &mut ProviderConfig,
        client: BridgeClient,
        flags: &[&str],
        json: bool,
    ) -> Result<(), String> {
        self.pending_login_picker = None;
        if client == BridgeClient::Claude && self.terminal_ui_active && !json {
            let resume = format!("/login subscription claude {}", flags.join(" "));
            if !self.check_claude_client(Some(resume), false)? {
                return Ok(());
            }
        }
        let (flags, source) = match flags {
            [rest @ .., "--name", name] | ["--name", name, rest @ ..]
                if client == BridgeClient::Claude =>
            {
                (rest, AuthSource::parse(&format!("bridge:{name}"))?)
            }
            _ => (flags, AuthSource::Bridge),
        };
        match flags {
            ["open"] if source == AuthSource::Bridge => self.request_agent(
                provider,
                match client {
                    BridgeClient::Claude => ExternalAgent::Claude,
                    BridgeClient::Google => ExternalAgent::Google,
                    _ => {
                        return Err(
                            "Use /login subscription with the provider name to stay in OPPi."
                                .into(),
                        );
                    }
                },
                json,
            ),
            ["login" | "auth", options @ ..] => {
                let mode = BridgeLoginMethod::parse(client, options)?;
                self.request_agent(
                    provider,
                    ExternalAgent::BridgeLogin(client, source, mode),
                    json,
                )
            }
            [] | ["status"] => {
                let inspect = !flags.is_empty();
                self.begin_sign_in(provider, json, move |_, _| {
                    let status = client.status(&source)?;
                    Ok(SignInEvent::Bridge(client, source, status, inspect))
                })
            }
            _ => Err(
                "Use /login subscription <provider> [status|login]. For Claude.ai add --name work."
                    .into(),
            ),
        }
    }

    pub(super) fn handle_login_command(
        &mut self,
        command: &str,
        provider: &mut ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        if command == "/logout" {
            return self.handle_logout_command(provider, args, json_output);
        }
        match args.as_slice() {
            [] | ["status"] => {
                self.pending_login_picker = Some(LoginPicker::Root);
                self.print_text(&login_root_picker_panel(provider), json_output)
            }
            ["key"|"saved"|"api","anthropic-google",..]=>Err("Claude on Google Cloud requires a Google access token. Use /login account anthropic-google, /login cloud anthropic-google or /login token anthropic-google.".into()),
            ["key"|"saved"|"api","xai-oauth",..]=>Err("xai-oauth uses an account or token. Use /login account xai or /login token xai. Choose xai explicitly for API billing.".into()),
            ["account",id,flags @ ..]=>self.login_account(provider,id,flags,json_output),
            ["subscription",id,flags @ ..] if matches!(*id,"xai"|"kimi-coding"|"kimi-code-global"|"gitlab-duo")=>self.login_account(provider,id,flags,json_output),
            ["subscription"|"bridge",id,flags @ ..] if !(*id=="github-copilot" && args[0]=="subscription") && BridgeClient::parse(id).is_some() && !matches!(flags,["install"|"start"|"use"|"stop",..]) =>
                self.connect_subscription(provider, BridgeClient::parse(id).unwrap(), flags, json_output),
            ["subscription",id,flags @ ..] if !matches!(*id,"anthropic"|"claude") && catalog_login(id).is_some_and(|p|oppi_core::accounts::supports_account(p.id())) => self.login_account(provider,id,flags,json_output),
            ["key",id,flags @ ..]=>{
                let (flags,name)=match flags{
                    [rest @ ..,"--name",name]=>(rest,Some(*name)),
                    _=>(flags,None)
                };
                let mode=match flags{
                    []=>KeyEntry::Paste,
                    ["browser"]=>KeyEntry::Browser,
                    ["workspace"] if matches!(*id,"anthropic"|"claude")=>KeyEntry::Workspace,
                    _=>return Err("Use /login key <provider> [--name <profile>]. Paste keys only in the private field.".into())
                };
                self.key_prompt(id,mode,name,json_output)
            },
            ["manage"]=>self.list_connections(json_output),
            ["key"]=>self.print_text("Use /login key <provider> in the interactive terminal for private key entry.",json_output),
            ["cloud",id]=>self.use_connection(provider,id,AuthSource::Cloud,json_output),
            ["cloud",id,name]=>self.cloud_profile(provider,id,name,json_output),
            ["local"]=>self.print_text(&format!("Use /login local <provider> for a loopback server without a key.\n{}",PiProvider::all().filter(|p|p.is_loopback()).map(PiProvider::id).collect::<Vec<_>>().join(", ")),json_output),
            ["local",id]=>self.use_connection(provider,id,AuthSource::Local,json_output),
            ["token",id]=>self.use_connection(provider,id,AuthSource::Token,json_output),
            ["muse-code",flags @ ..]=>self.connect_subscription(provider,BridgeClient::Muse,flags,json_output),
            ["xai-oauth",..]=>self.login_account(provider,args[0],&args[1..],json_output),
            ["saved",id]=>self.use_connection(provider,id,AuthSource::SavedKey,json_output),
            ["saved",id,name] if AuthSource::valid_profile(name)=>self.use_connection(provider,id,AuthSource::KeyProfile((*name).into()),json_output),
            ["account"] | ["subscription"] | ["subscriptions"] => {
                self.pending_login_picker = Some(LoginPicker::Subscription);
                self.print_text(&login_subscription_picker_panel(), json_output)
            }
            ["subscription", "codex" | "chatgpt", flags @ ..]
            | ["chatgpt" | "codex", flags @ ..] => {
                self.pending_login_picker = None;
                self.configure_codex_login(provider, flags, json_output)
            }
            ["subscription", "copilot" | "github-copilot" | "microsoft" | "github", flags @ ..]
            | ["copilot" | "github-copilot" | "microsoft" | "github", flags @ ..] => {
                self.pending_login_picker = None;
                self.configure_github_copilot_login(provider, flags, json_output)
            }
            ["api"] => {
                self.pending_login_picker = Some(LoginPicker::Api);
                self.print_text(&login_api_picker_panel(), json_output)
            }
            ["api", "gemini" | "google"] | ["google" | "gemini"] => {
                self.pending_login_picker = None;
                self.configure_api_login(provider, "gemini", None, json_output)
            }
            ["api", "gemini" | "google", "env", name] => {
                self.pending_login_picker = None;
                self.configure_api_login(provider, "gemini", Some(name), json_output)
            }
            ["api", "openai", "status"] | ["openai"]
            | ["openai", "status"] => self.print_text(login_openai_instructions(), json_output),
            ["api", "openai", "env", env_name]
            | ["api", "openai", "auth-env", env_name]
            | ["openai", "env", env_name]
            | ["openai", "auth-env", env_name] => {
                self.pending_login_picker = None;
                self.configure_openai_env_login(provider, env_name, json_output)
            }
            ["subscription", "meridian"] | ["anthropic"]
            | ["claude"]
            | ["meridian"] => {
                self.pending_login_picker = Some(LoginPicker::Claude);
                self.print_text(&login_claude_picker_panel(), json_output)
            }
            ["claude", "check"] => self.check_claude_client(None, json_output).map(|_| ()),
            ["claude", "forget"] => {
                oppi_core::bridge::forget_claude_code_approval()?;
                self.print_text("Claude Code file approval removed. Your login is unchanged.",json_output)
            }
            ["anthropic" | "claude", action @ ("status"|"login"|"auth"|"open")] => self.connect_subscription(provider,BridgeClient::Claude,&[action],json_output),
            ["subscription","meridian","status"] | ["meridian","status"] => {
                self.print_text(&meridian_status_panel(), json_output)
            }
            ["subscription", "meridian", "login" | "auth"] | ["meridian", "login" | "auth"] =>
                self.request_agent(provider,ExternalAgent::ClaudeLogin, json_output),
            ["subscription", "claude" | "anthropic" | "meridian", "install", flags @ ..]
            | ["anthropic" | "claude" | "meridian", "install", flags @ ..] => {
                if !login_action_approved(flags) {
                    self.pending_login_picker = Some(LoginPicker::MeridianInstallApproval);
                    return self.print_text(&login_meridian_install_approval_panel(), json_output);
                }
                self.pending_login_picker = None;
                self.print_text("Installing managed Meridian bridge after explicit approval.", json_output)?;
                let result = install_meridian_package()?;
                self.print_text(&result, json_output)
            }
            ["subscription", "claude" | "anthropic" | "meridian", "start"]
            | ["anthropic" | "claude" | "meridian", "start"] => {
                self.pending_login_picker = None;
                let result = self.start_meridian_bridge()?;
                self.print_text(&result, json_output)?;
                self.configure_meridian_login(provider, json_output)
            }
            ["subscription", "claude" | "anthropic" | "meridian", "use"]
            | ["anthropic" | "claude" | "meridian", "use"] => {
                self.pending_login_picker = None;
                self.configure_meridian_login(provider, json_output)
            }
            ["subscription", "claude" | "anthropic" | "meridian", "use", _model]
            | ["anthropic" | "claude" | "meridian", "use", _model] => self.print_text(
                "login Claude no longer accepts a model argument. Use `/model <model-id>` or `/model role <role> <model-id>` first, then `/meridian use`.",
                json_output,
            ),
            ["subscription", "claude" | "anthropic" | "meridian", "stop"]
            | ["anthropic" | "claude" | "meridian", "stop"] => {
                self.pending_login_picker = None;
                self.stop_meridian_bridge(json_output)
            }
            ["antigravity", flags @ ..] => self.connect_subscription(provider,BridgeClient::Google,flags,json_output),
            ["subscription", "opencode-go"] => self.configure_api_login(provider, "opencode-go", None, json_output),
            ["subscription"|"bridge",id,..] => match subscription_advice(id) {
                Some(advice) => Err(advice.into()),
                None => self.print_text(login_usage(), json_output),
            },
            ["api",id] if oppi_core::accounts::services::find(id).is_some()=>self.use_connection(provider,id,AuthSource::Environment,json_output),
            ["api", id] | [id] if catalog_login(id).is_some() => self.configure_api_login(provider, id, None, json_output),
            ["api", id, "env", key] if catalog_login(id).is_some() => self.configure_api_login(provider, id, Some(key), json_output),
            _ => self.print_text(login_usage(), json_output),
        }
    }

    pub(super) fn disconnect_provider(
        &mut self,
        provider: &mut ProviderConfig,
    ) -> Result<(), String> {
        self.pending_login_picker = None;
        self.model_explicit = false;
        self.effort_explicit = false;
        self.restored_turn_model = None;
        *provider = ProviderConfig::Disconnected;
        self.prepare_provider(provider, false)
    }

    pub(super) fn handle_logout_command(
        &mut self,
        provider: &mut ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        if args.contains(&"--sign-out") {
            let client = BridgeClient::Claude;
            let source = provider.auth_source();
            let (target, confirmed) = match args.as_slice() {
                [target @ .., "--sign-out", "--yes"] => (target, true),
                [target @ .., "--sign-out"] => (target, false),
                _ => return self.print_text(
                    "Review sign-out with /logout subscription claude [--name work] --sign-out.",
                    json_output,
                ),
            };
            let matches_profile = match (target, source) {
                (["subscription", "claude"], AuthSource::Bridge) => true,
                (["subscription", "claude", "--name", name], AuthSource::BridgeProfile(active)) => {
                    active == name
                }
                _ => false,
            };
            if provider.bridge() != Some(client) || !matches_profile {
                return self.print_text(
                    "Sign-out must name the active Claude.ai profile exactly. Check /usage first.",
                    json_output,
                );
            }
            if !confirmed {
                let label = client.account_label(source);
                let command = args.join(" ");
                return self.print_text(&format!("{label} · This also signs out other sessions using this login.\nConfirm with /logout {command} --yes"), json_output);
            }
            let agent = ExternalAgent::ClaudeLogout(source.clone());
            return self.request_agent(provider, agent, json_output);
        }
        self.cancel_sign_in();
        let named = matches!(args.as_slice(),["subscription"|"bridge",id,"--name",name] if BridgeClient::parse(id)==Some(BridgeClient::Claude) && matches!(provider.auth_source(),AuthSource::BridgeProfile(active) if active == name));
        let active = named
            || matches!(args.as_slice(),["subscription"|"bridge",id] if provider.bridge().is_some() && provider.bridge() == BridgeClient::parse(id))
            || matches!((args.as_slice(), &*provider), ([name], ProviderConfig::OpenAiCompatible(config))
            if provider_name(provider) == *name || provider_ui::parse_provider_flavor(name) == Ok(config.flavor));
        match args.as_slice() {
            ["manage"]=>self.list_connections(json_output),
            ["tool",id]=>{
                let service=oppi_core::accounts::services::find(id).ok_or("Unknown tool provider.")?;
                self.print_text(&service.disable()?,json_output)
            }
            ["key"|"saved",id]=>self.forget_connection(provider,id,AuthSource::SavedKey,json_output),
            ["key"|"saved",id,name] if AuthSource::valid_profile(name)=>self.forget_connection(provider,id,AuthSource::KeyProfile((*name).into()),json_output),
            ["cloud",id,name] if AuthSource::valid_profile(name)=>self.forget_connection(provider,id,AuthSource::CloudProfile((*name).into()),json_output),
            ["account",id]=>self.forget_connection(provider,id,AuthSource::Account("main".into()),json_output),
            ["account",id,name] if AuthSource::valid_profile(name)=>self.forget_connection(provider,id,AuthSource::Account((*name).into()),json_output),
            _ if active || matches!(args.as_slice(), [] | ["provider"]) => {
                self.disconnect_provider(provider)?;
                self.print_text("Disconnected for this session. Environment keys, saved defaults, Pi credentials and official CLI sign-ins are unchanged.", json_output)
            }
            ["subscription" | "bridge", id] | ["subscription" | "bridge", id, "--name", _] if BridgeClient::parse(id).is_some() =>
                self.print_text("That subscription is not active. Use /usage to check the selected connection.", json_output),
            ["anthropic" | "claude" | "meridian"] => self.stop_meridian_bridge(json_output),
            _ => self.print_text("Use /logout to disconnect, /logout key <provider> [name], /logout cloud <provider> <name> or /logout account <provider> [name] to forget a saved connection.", json_output),
        }
    }

    pub(super) fn activate_connection(
        &mut self,
        provider: &mut ProviderConfig,
        id: &str,
        source: &AuthSource,
        key: Option<&str>,
    ) -> Result<(), String> {
        let mut args = vec![
            "--provider".into(),
            id.into(),
            "--auth".into(),
            source.label(),
        ];
        if let Some(name) = key {
            args.extend(["--api-key-env".into(), name.into()]);
        }
        let next = parse_args(args)?;
        // Refresh limits on re-entry without replacing an explicit model, effort or speed.
        let same = matches!((&*provider, &next.provider),
            (ProviderConfig::OpenAiCompatible(a), ProviderConfig::OpenAiCompatible(b))
                if a.flavor == b.flavor && a.auth_source == b.auth_source
                    && a.provider_id == b.provider_id && a.api_key_env == b.api_key_env
                    && a.base_url == b.base_url);
        if let Some(advice) = provider_setup_advice(if same { provider } else { &next.provider }) {
            return Err(advice);
        }
        if !same {
            *provider = next.provider;
            self.model_explicit = source.is_environment() && next.model_explicit;
            self.effort_explicit = false;
        }
        self.prepare_provider(provider, self.terminal_ui_active)
    }

    pub(super) fn configure_api_login(
        &mut self,
        provider: &mut ProviderConfig,
        id: &str,
        key: Option<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        self.pending_login_picker = None;
        self.activate_connection(provider, id, &AuthSource::Environment, key)?;
        self.print_text(
            &format!(
                "{} selected. {} Choose a model with /model.",
                provider.label(),
                match provider_name(provider) {
                    "opencode-go" =>
                        "Uses your Go plan. Check overage settings in OpenCode Console.",
                    "opencode" => "Uses your OpenCode Console balance.",
                    id if provider.auth_source().plan(id).is_some() =>
                        "Uses your plan key. Check your provider’s overage settings.",
                    _ => "Requests use your API key.",
                }
            ),
            json_output,
        )
    }

    pub(super) fn configure_openai_env_login(
        &mut self,
        provider: &mut ProviderConfig,
        env_name: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let env_name = env_name.trim();
        if !is_safe_api_key_env_name(env_name) {
            return Err("/login openai env accepts only env-reference names such as OPPI_OPENAI_API_KEY or OPENAI_API_KEY; raw keys are rejected".to_string());
        }
        let model = self
            .session_model(provider)
            .filter(|_| {
                provider_name(provider) != "google" && provider.catalog_provider().is_none()
            })
            .map(str::to_string)
            .or_else(default_model_from_env)
            .unwrap_or_else(|| OPENAI_DIRECT_DEFAULT_MODEL.to_string());
        *provider = ProviderConfig::OpenAiCompatible(with_default_reasoning_effort(
            OpenAiCompatibleConfig {
                flavor: DirectProviderFlavor::OpenAiCompatible,
                provider_id: None,
                model,
                base_url: None,
                api_key_env: Some(env_name.to_string()),
                auth_source: Default::default(),
                system_prompt: None,
                temperature: None,
                reasoning_effort: None,
                modes: ModelModes::default(),
                max_output_tokens: None,
                stream: true,
            },
        ));
        self.prepare_provider(provider, self.terminal_ui_active)?;
        self.print_text(
            &format!(
                "login openai: configured direct OpenAI-compatible provider with env reference {env_name} ({}). Raw secrets were not stored.",
                if env::var(env_name).ok().filter(|value| !value.trim().is_empty()).is_some() { "present" } else { "missing" }
            ),
            json_output,
        )
    }

    fn begin_sign_in(
        &mut self,
        provider: &mut ProviderConfig,
        json_output: bool,
        authorize: impl FnOnce(
            &mpsc::Sender<Result<SignInEvent, String>>,
            &mpsc::Receiver<String>,
        ) -> Result<SignInEvent, String>
        + Send
        + 'static,
    ) -> Result<(), String> {
        if self.signing_in() {
            return Err("A sign-in is already pending. Press Esc to cancel it.".into());
        }
        let (active, cancelled) = mpsc::channel();
        let (send, events) = mpsc::channel();
        std::thread::spawn(move || {
            let result = authorize(&send, &cancelled);
            let _ = send.send(result);
        });
        self.sign_in = Some(BrowserSignIn {
            active,
            events,
            notice: "Starting sign-in…".into(),
        });
        if self.terminal_ui_active {
            return Ok(());
        }
        while self.sign_in.is_some() {
            self.receive_sign_in(provider, json_output)?;
        }
        Ok(())
    }

    pub(super) fn cancel_sign_in(&mut self) -> bool {
        let secret = self.private_input.take();
        let client = self
            .external_agent
            .take_if(|a| matches!(a, ExternalAgent::BridgeLogin(..)));
        if self.sign_in.take().is_none() && secret.is_none() && client.is_none() {
            return false;
        }
        self.ui.push_transcript("Sign-in cancelled.".to_string());
        true
    }

    pub(super) fn poll_account(&mut self, provider: &mut ProviderConfig) -> Result<(), String> {
        workspace::hindsight_service::poll(self);
        if let Err(error) = self.receive_sign_in(provider, false) {
            self.ui.push_transcript(format!("Sign-in failed: {error}"));
        }
        self.poll_account_catalog(provider)
    }

    fn receive_sign_in(
        &mut self,
        provider: &mut ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        let Some(pending) = &self.sign_in else {
            return Ok(());
        };
        let next = if self.terminal_ui_active {
            match pending.events.try_recv() {
                Ok(event) => event,
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("Sign-in stopped unexpectedly.".to_string())
                }
            }
        } else {
            pending
                .events
                .recv()
                .unwrap_or_else(|_| Err("Sign-in stopped unexpectedly.".into()))
        };
        if !matches!(
            &next,
            Ok(SignInEvent::Prompt(_) | SignInEvent::Callback(..))
        ) {
            self.sign_in = None;
            self.private_input = None;
        }
        match next? {
            SignInEvent::Prompt(text) if self.terminal_ui_active => {
                if let Some(pending) = &mut self.sign_in {
                    pending.notice = text;
                }
                Ok(())
            }
            SignInEvent::Callback(notice, link) if self.terminal_ui_active => {
                self.private_input = Some(native_login::PrivateInput {
                    notice,
                    link,
                    ..Default::default()
                });
                Ok(())
            }
            SignInEvent::Prompt(text) | SignInEvent::Callback(text, _) => {
                self.print_text(&text, json_output)
            }
            SignInEvent::Bridge(client, source, status, inspect) => {
                if inspect {
                    self.print_text(
                        &status.unwrap_or_else(|| client.sign_in_hint(&source)),
                        json_output,
                    )
                } else if status.is_some() {
                    self.use_connection(provider, client.id(), source, json_output)
                } else {
                    self.request_agent(
                        provider,
                        ExternalAgent::BridgeLogin(client, source, BridgeLoginMethod::Standard),
                        json_output,
                    )
                }
            }
            SignInEvent::Account(grant) => {
                let (id, source) = grant.save()?;
                self.use_connection(provider, &id, source, json_output)
            }
            SignInEvent::Codex(token) => {
                persist_codex_oauth(&auth_store_path(), token)?;
                self.select_codex_provider(provider, json_output)
            }
        }
    }

    pub(super) fn configure_codex_login(
        &mut self,
        provider: &mut ProviderConfig,
        flags: &[&str],
        json_output: bool,
    ) -> Result<(), String> {
        let force = login_action_approved(flags)
            || flags.iter().any(|flag| {
                matches!(
                    flag.trim().to_ascii_lowercase().as_str(),
                    "--force" | "force" | "relogin"
                )
            });
        let device = flags.contains(&"--device");
        if !device && !force && codex_login_is_current(&auth_store_path()) {
            return self.select_codex_provider(provider, json_output);
        }
        self.begin_sign_in(provider, json_output, move |events, cancelled| {
            let client = oppi_core::codex_client_id(None)?;
            if device {
                let mut flow = oppi_core::accounts::CodexDevice::start(&client)?;
                events
                    .send(Ok(SignInEvent::Prompt(format!(
                        "Open https://auth.openai.com/codex/device and enter {}. Esc cancels.",
                        flow.user_code
                    ))))
                    .map_err(|_| "Sign-in cancelled.")?;
                loop {
                    wait_during_sign_in(cancelled, flow.interval)?;
                    if let Some(token) = flow.poll(&client)? {
                        return Ok(SignInEvent::Codex(token));
                    }
                }
            }
            let listener = CodexOAuthListener::bind()?;
            let (verifier, state, url) = create_codex_oauth_flow(&client, &listener.redirect)?;
            let prompt = match open_browser(&url) {
                Ok(()) => "Finish signing in to ChatGPT in your browser.".to_string(),
                Err(error) => format!("{error} Open this link to continue:\n{url}"),
            };
            events
                .send(Ok(SignInEvent::Prompt(prompt)))
                .map_err(|_| "Sign-in cancelled")?;
            let code = listener.wait_for_code(&state, Duration::from_secs(300), cancelled)?;
            oppi_core::accounts::codex_exchange(&client, &code, &verifier, &listener.redirect)
                .map(SignInEvent::Codex)
        })
    }

    fn select_codex_provider(
        &mut self,
        provider: &mut ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        if codex_usage_provider_config(provider).is_none() {
            self.model_explicit = false;
            self.effort_explicit = false;
            let model = configured_env("OPPI_OPENAI_CODEX_MODEL")
                .or_else(default_model_from_env)
                .unwrap_or_else(|| OPENAI_CODEX_DEFAULT_MODEL.to_string());
            *provider = ProviderConfig::OpenAiCompatible(with_default_reasoning_effort(
                OpenAiCompatibleConfig {
                    flavor: DirectProviderFlavor::OpenAiCodex,
                    provider_id: None,
                    model,
                    base_url: env::var("OPPI_OPENAI_CODEX_BASE_URL")
                        .ok()
                        .or_else(|| env::var("OPPI_CODEX_BASE_URL").ok()),
                    api_key_env: None,
                    auth_source: Default::default(),
                    system_prompt: None,
                    temperature: None,
                    reasoning_effort: None,
                    modes: ModelModes::default(),
                    max_output_tokens: None,
                    stream: true,
                },
            ));
        }
        self.prepare_provider(provider, self.terminal_ui_active)?;
        self.print_text(
            "Connected to ChatGPT/Codex. Check the model with /model.",
            json_output,
        )
    }

    pub(super) fn configure_github_copilot_login(
        &mut self,
        provider: &mut ProviderConfig,
        flags: &[&str],
        json_output: bool,
    ) -> Result<(), String> {
        let args: Vec<_> = flags
            .iter()
            .copied()
            .map(|arg| match arg {
                "domain" | "enterprise" => "--enterprise",
                "force" | "relogin" => "--force",
                _ if login_action_approved(&[arg]) => "--force",
                _ => arg,
            })
            .collect();
        if (args.is_empty() || args == ["--force"])
            && let Some(host) =
                oppi_core::github_copilot_host_at(&github_copilot_auth_store_path())?
        {
            if args.is_empty() {
                return self.select_copilot_provider(provider, json_output);
            }
            if host != "github.com" {
                return self.login_account(
                    provider,
                    GITHUB_COPILOT_PROVIDER_ID,
                    &["--force", "--enterprise", &host],
                    json_output,
                );
            }
            if oppi_core::accounts::copilot_enterprise("main", None)?.is_some() {
                return Err("The main profile uses a different Copilot host. Choose /login account github-copilot personal --force for GitHub.com.".into());
            }
        }
        self.login_account(provider, GITHUB_COPILOT_PROVIDER_ID, &args, json_output)
    }

    fn select_copilot_provider(
        &mut self,
        provider: &mut ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        if !matches!(provider, ProviderConfig::OpenAiCompatible(config)
            if config.flavor == DirectProviderFlavor::GitHubCopilot && config.auth_source.is_environment())
        {
            let model = configured_env("OPPI_GITHUB_COPILOT_MODEL");
            self.model_explicit = model.is_some();
            self.effort_explicit = false;
            *provider = github_copilot_provider(
                model.unwrap_or_else(|| GITHUB_COPILOT_DEFAULT_MODEL.to_string()),
            );
        }
        self.prepare_provider(provider, self.terminal_ui_active)?;
        self.print_text(
            "Connected to GitHub Copilot. Check the model with /model.",
            json_output,
        )
    }

    pub(super) fn configure_meridian_login(
        &mut self,
        provider: &mut ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        let selected_model = self
            .session_model(provider)
            .filter(|model| *model != MOCK_MODEL_ID)
            .unwrap_or(MERIDIAN_DEFAULT_MODEL)
            .to_string();
        let config = meridian_provider_config(Some(&selected_model));
        let model = config.model.clone();
        let base_url = config.base_url.clone().unwrap_or_else(meridian_base_url);
        *provider = ProviderConfig::OpenAiCompatible(config);
        self.prepare_provider(provider, self.terminal_ui_active)?;
        self.print_text(
            &format!(
                "login Claude: configured explicit Meridian bridge at {}. Model is {model}; change it with `/model <model-id>` or `/model role <role> <model-id>`, not `/login`. Authentication stays in Claude Code/Meridian; OPPi sends only placeholder auth to the loopback bridge.",
                redacted_base_url_label(&base_url)
            ),
            json_output,
        )
    }

    pub(super) fn start_meridian_bridge(&mut self) -> Result<String, String> {
        if meridian_reachable() {
            return Ok(format!(
                "Meridian already reachable at {}",
                meridian_base_url()
            ));
        }
        let mut failures = Vec::new();
        for command in meridian_start_candidates() {
            match spawn_meridian_command(&command) {
                Ok(mut child) => {
                    if wait_for_meridian(Duration::from_secs(12)) {
                        self.meridian_child = Some(child);
                        return Ok(format!(
                            "Started Meridian at {} via {}",
                            meridian_base_url(),
                            command.display()
                        ));
                    }
                    let _ = child.kill();
                    failures.push(format!("{}: did not become reachable", command.display()));
                }
                Err(error) => failures.push(format!("{}: {error}", command.display())),
            }
        }
        Err(format!(
            "Could not start Meridian without hidden fallback. Run `/login anthropic install`, run `claude auth login`, start `meridian` yourself, or set OPPI_MERIDIAN_COMMAND. Tried: {}",
            failures.join("; ")
        ))
    }

    pub(super) fn stop_meridian_bridge(&mut self, json_output: bool) -> Result<(), String> {
        if let Some(mut child) = self.meridian_child.take() {
            let _ = child.kill();
            return self.print_text(
                "Stopped Meridian process started by this OPPi shell session.",
                json_output,
            );
        }
        self.print_text("Meridian was not started by this OPPi shell session; if you run it externally, stop that process directly.", json_output)
    }

    pub(super) fn handle_provider_command(
        &mut self,
        provider: &mut ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] | ["status"] => {
                let models = self.list_models().unwrap_or_default();
                self.print_text(&provider_status_panel(provider, &models, self), json_output)
            }
            ["auth-env" | "key-env", env_name] => match provider {
                ProviderConfig::Disconnected => Err(DISCONNECTED.into()),
                ProviderConfig::Mock => self.print_text(
                    "provider auth-env: mock provider does not use credentials",
                    json_output,
                ),
                ProviderConfig::OpenAiCompatible(config) => {
                    let env_name = env_name.trim();
                    if !config.auth_source.is_environment() || matches!(config.flavor,DirectProviderFlavor::GitHubCopilot | DirectProviderFlavor::OpenAiCodex){
                        return Err("Use /login to select a different connection.".into());
                    }
                    if let DirectProviderFlavor::Catalog(p) = config.flavor {
                        if !p.accepts_key(env_name){return Err(format!("{} uses {}.",p.spec().name,p.spec().env));}
                    } else if config.flavor == DirectProviderFlavor::Google {
                        if !GEMINI_KEY_NAMES.contains(&env_name) {
                            return Err("Use GEMINI_API_KEY or GOOGLE_API_KEY for Gemini.".into());
                        }
                    } else if !is_safe_api_key_env_name(env_name) {
                        return Err("credential setup accepts only env-reference names such as OPPI_OPENAI_API_KEY or OPENAI_API_KEY; raw keys are rejected".to_string());
                    }
                    config.api_key_env = Some(env_name.to_string());
                    self.change_connection(provider);
                    self.print_text(
                        &format!(
                            "provider api key env set to {env_name} ({})",
                            if env::var(env_name).ok().filter(|value| !value.trim().is_empty()).is_some() { "present" } else { "missing" }
                        ),
                        json_output,
                    )
                }
            },
            ["base-url", url] => match provider {
                ProviderConfig::Disconnected => Err(DISCONNECTED.into()),
                ProviderConfig::Mock => self.print_text(
                    "provider base-url: mock provider does not use a network endpoint",
                    json_output,
                ),
                ProviderConfig::OpenAiCompatible(config) => {
                    if let DirectProviderFlavor::Catalog(p) = config.flavor {
                        return Err(format!("The {} endpoint is fixed.",p.spec().name));
                    }
                    if !config.auth_source.is_environment() || matches!(config.flavor,DirectProviderFlavor::GitHubCopilot | DirectProviderFlavor::OpenAiCodex){
                        return Err("This connection requires a fixed endpoint.".into());
                    }
                    if config.flavor == DirectProviderFlavor::Google {
                        return Err("The Gemini API endpoint is fixed to Google.".into());
                    }
                    config.base_url = Some((*url).to_string());
                    self.change_connection(provider);
                    self.print_text(
                        &format!("provider base URL set to {}", redacted_base_url_label(url)),
                        json_output,
                    )
                }
            },
            ["validate"] => self.print_text(&provider_validation_panel(provider), json_output),
            ["smoke", prompt @ ..] => {
                let prompt = if prompt.is_empty() {
                    "Reply with OPPi provider validation OK.".to_string()
                } else {
                    prompt.join(" ")
                };
                if !provider_local_validation_ready(provider) {
                    return Err("provider smoke requires a configured model and present API key env; run /provider validate for redacted diagnostics".to_string());
                }
                self.submit_command_turn(&prompt, provider, json_output, "executor", None)
            }
            ["policy"] => self.print_text(provider_policy_text(), json_output),
            ["anthropic" | "anthropic-status" | "compatibility"] => {
                self.print_text(anthropic_provider_evaluation(), json_output)
            }
            _ => self.print_text(
                "usage: /provider [status|auth-env <ENV>|base-url <url>|validate|smoke [prompt]|policy|anthropic]",
                json_output,
            ),
        }
    }

    pub(super) fn handle_todos_command(
        &mut self,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match parse_todos_command_args(&args)? {
            TodoCommand::List => {
                let value = self.rpc.request("todos/list", json!({}))?;
                let result: TodoListResult = serde_json::from_value(value.clone())
                    .map_err(|error| format!("decode todos/list: {error}"))?;
                self.todo_state = result.state;
                if json_output {
                    self.print_value("todos", value, json_output)
                } else {
                    self.print_text(&format_todos(&self.todo_state), json_output)
                }
            }
            TodoCommand::ClientAction { action, id } => {
                let mut params = json!({
                    "threadId": self.thread_id,
                    "action": todo_client_action_name(action),
                });
                if let Some(id) = id.as_deref() {
                    params["id"] = json!(id);
                }
                let value = self.rpc.request("todos/client-action", params)?;
                let result: TodoClientActionResult = serde_json::from_value(value.clone())
                    .map_err(|error| format!("decode todos/client-action: {error}"))?;
                self.todo_state = result.state;
                if json_output {
                    self.print_value("todos", value, json_output)
                } else {
                    self.print_text(&format_todos_with_summary(&self.todo_state), json_output)
                }
            }
        }
    }

    pub(super) fn handle_models_command(
        &mut self,
        provider: &ProviderConfig,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let (show_all, filter) = parse_models_command_args(args);
        let available_only = !show_all;
        let result = self.model_registry_result(provider, available_only)?;
        let models = result.items;
        let diagnostic_messages = result
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.clone())
            .collect::<Vec<_>>();
        if json_output {
            self.print_value(
                "models",
                json!({
                    "items": filter_models(&models, &filter),
                    "diagnostics": result.diagnostics,
                    "availableOnly": result.available_only,
                    "selectedModel": result.selected_model,
                    "provider": result.provider,
                    "scope": result.scope,
                    "filter": if filter.is_empty() { Value::Null } else { json!(filter) },
                    "roleModels": self.role_models,
                    "roleProfilePath": self.role_profile_path.display().to_string(),
                    "source": if available_only { "runtime native registry (available)" } else { "runtime native registry (all)" },
                }),
                json_output,
            )
        } else {
            let selected_model = result
                .selected_model
                .as_ref()
                .map(|model| model.id.as_str())
                .or_else(|| self.selected_model.as_deref());
            let rendered = format_model_list_with_diagnostics(
                &models,
                selected_model,
                &filter,
                &self.role_models,
                &diagnostic_messages,
            );
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn model_registry_result(
        &mut self,
        provider: &ProviderConfig,
        available_only: bool,
    ) -> Result<ModelRegistryListResult, String> {
        self.model_registry_result_with_scope(
            provider,
            available_only,
            self.scoped_model_ids.clone(),
        )
    }

    pub(super) fn model_registry_result_with_scope(
        &mut self,
        provider: &ProviderConfig,
        available_only: bool,
        scope: Vec<String>,
    ) -> Result<ModelRegistryListResult, String> {
        let value = self.rpc.request(
            "model/registry",
            json!({
                "threadId": self.thread_id,
                "provider": provider_name(provider),
                "selectedModelId": self.session_model(provider),
                "authSource": provider.auth_source(),
                "providerModels": self.account_models,
                "scope": scope.clone(),
                "availableOnly": available_only,
            }),
        )?;
        let result: ModelRegistryListResult = serde_json::from_value(value)
            .map_err(|error| format!("decode model/registry: {error}"))?;
        if scope == self.scoped_model_ids {
            self.model_registry_cache = Some(ModelRegistryCache {
                provider: result.provider.clone(),
                selected_model: result.selected_model.as_ref().map(|model| model.id.clone()),
                scope: result.scope.clone(),
                available_only: result.available_only,
                items: result.items.clone(),
            });
        }
        Ok(result)
    }

    pub(super) fn refresh_model_registry_cache(
        &mut self,
        provider: &ProviderConfig,
        available_only: bool,
    ) -> Result<(), String> {
        let provider_name = provider_name(provider);
        let selected_model = self.session_model(provider).map(str::to_string);
        if self.model_registry_cache.as_ref().is_some_and(|cache| {
            cache.provider == provider_name
                && cache.selected_model == selected_model
                && cache.scope == self.scoped_model_ids
                && cache.available_only == available_only
        }) {
            return Ok(());
        }
        self.model_registry_result(provider, available_only)
            .map(|_| ())
    }

    pub(super) fn cached_model_refs_for_provider(
        &self,
        provider: &ProviderConfig,
        available_only: bool,
    ) -> Option<&[ModelRef]> {
        let provider_name = provider_name(provider);
        self.model_registry_cache
            .as_ref()
            .filter(|cache| {
                cache.provider == provider_name && cache.available_only == available_only
            })
            .map(|cache| cache.items.as_slice())
    }

    pub(super) fn current_model_context_window(&self, provider: &ProviderConfig) -> Option<u64> {
        let provider_name = provider_name(provider);
        let selected = self.session_model(provider)?;
        self.model_registry_cache
            .as_ref()
            .filter(|cache| {
                cache.provider == provider_name
                    && cache.selected_model.as_deref() == Some(selected)
                    && cache.scope == self.scoped_model_ids
            })
            .and_then(|cache| {
                cache
                    .items
                    .iter()
                    .find(|model| model.provider == provider_name && model.id == selected)
                    .and_then(|model| model.context_window)
            })
    }

    pub(super) fn compaction_trigger_telemetry_for_provider(
        &mut self,
        provider: &ProviderConfig,
    ) -> CompactionTriggerTelemetry {
        let _ = self.refresh_model_registry_cache(provider, false);
        let context_window = self
            .usage_state
            .latest_context_window
            .or_else(|| self.current_model_context_window(provider));
        compaction_trigger_telemetry(
            &self.compact_settings,
            self.usage_state.latest_context_tokens,
            context_window,
            active_todos(&self.todo_state).len(),
        )
    }

    pub(super) fn cached_model_ids_for_provider(
        &self,
        provider: &ProviderConfig,
        available_only: bool,
    ) -> Option<Vec<String>> {
        self.cached_model_refs_for_provider(provider, available_only)
            .map(|items| items.iter().map(|model| model.id.clone()).collect())
    }

    pub(super) fn runtime_model_refs_for_provider(
        &mut self,
        provider: &ProviderConfig,
        available_only: bool,
    ) -> Result<Vec<ModelRef>, String> {
        Ok(self.model_registry_result(provider, available_only)?.items)
    }

    pub(super) fn runtime_model_refs_for_provider_with_scope(
        &mut self,
        provider: &ProviderConfig,
        available_only: bool,
        scope: Vec<String>,
    ) -> Result<Vec<ModelRef>, String> {
        Ok(self
            .model_registry_result_with_scope(provider, available_only, scope)?
            .items)
    }

    pub(super) fn runtime_model_ids_for_provider(
        &mut self,
        provider: &ProviderConfig,
        available_only: bool,
    ) -> Result<Vec<String>, String> {
        Ok(self
            .runtime_model_refs_for_provider(provider, available_only)?
            .into_iter()
            .map(|model| model.id)
            .collect())
    }

    pub(super) fn handle_suggest_next_command(
        &mut self,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] | ["show"] => {
                let message = self
                    .suggestion
                    .as_ref()
                    .map(format_suggestion_summary)
                    .unwrap_or_else(|| "suggest-next: no active ghost suggestion".to_string());
                self.print_text(&message, json_output)
            }
            ["debug"] => {
                let message = self
                    .suggestion
                    .as_ref()
                    .map(format_suggestion_debug)
                    .unwrap_or_else(|| "suggest-next: no active ghost suggestion".to_string());
                self.print_text(&message, json_output)
            }
            ["clear" | "ignore"] => {
                self.suggestion = None;
                self.print_text("suggest-next: cleared", json_output)
            }
            ["accept"] => self.print_text(
                "suggest-next: in native TUI, Tab accepts the ghost suggestion into the editor; /suggest-next accept is handled before command dispatch when typed in the editor",
                json_output,
            ),
            _ => self.print_text(
                "usage: /suggest-next [show|accept|clear|debug]",
                json_output,
            ),
        }
    }

    pub(super) fn handle_goal_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let route = match goal_command_route(args) {
            Ok(route) => route,
            Err(message) if message.starts_with("usage:") => {
                return self.print_text(&message, json_output);
            }
            Err(message) => return Err(message),
        };

        let value = match route {
            GoalCommandRoute::Get => self
                .rpc
                .request("thread/goal/get", json!({ "threadId": self.thread_id }))?,
            GoalCommandRoute::Clear => self.rpc.request(
                "thread/goal/clear",
                json!({
                    "threadId": self.thread_id,
                }),
            )?,
            GoalCommandRoute::Set {
                objective,
                status,
                token_budget,
            } => self.rpc.request(
                "thread/goal/set",
                goal_set_params(&self.thread_id, objective, status, token_budget),
            )?,
            GoalCommandRoute::CreateObjective(objective) => {
                let current = self
                    .rpc
                    .request("thread/goal/get", json!({ "threadId": self.thread_id }))?;
                self.apply_goal_response(&current)?;
                if let Some(goal) = decode_goal_from_response(&current)?
                    && goal.status != ThreadGoalStatus::Complete
                {
                    return self.print_text(
                        "Goal already active. Use /goal replace <objective> to replace it.",
                        json_output,
                    );
                }
                self.rpc.request(
                    "thread/goal/set",
                    json!({
                        "threadId": self.thread_id,
                        "objective": objective,
                        "status": "active",
                    }),
                )?
            }
        };
        self.apply_goal_response(&value)?;

        if json_output {
            self.print_value("goal", value, json_output)
        } else if value.get("cleared").is_some() {
            let cleared = value
                .get("cleared")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            self.print_text(
                if cleared {
                    "Goal cleared"
                } else {
                    "Goal already clear"
                },
                json_output,
            )
        } else {
            self.print_text(&format_goal_response(&value), json_output)
        }
    }

    pub(super) fn apply_goal_response(&mut self, value: &Value) -> Result<(), String> {
        if value.get("goal").is_some() {
            self.current_goal = decode_goal_from_response(value)?;
            self.sync_ui_docks();
        } else if value.get("cleared").is_some() {
            self.current_goal = None;
            self.sync_ui_docks();
        }
        Ok(())
    }

    pub(super) fn handle_scoped_models_command(
        &mut self,
        provider: &ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] | ["list"] => {
                let registry = self.model_registry_result(provider, false)?;
                let rendered = format_scoped_models_from_registry(provider, &registry);
                self.print_text(&rendered, json_output)
            }
            ["enable", model] | ["add", model] => {
                let model = model.trim();
                if model.is_empty() {
                    return Err(
                        "usage: /scoped-models enable <model-id|provider/model-id>".to_string()
                    );
                }
                if !self.scoped_model_ids.iter().any(|item| item == model) {
                    self.scoped_model_ids.push(model.to_string());
                    save_enabled_model_scope(
                        &self.role_profile_path,
                        Some(self.scoped_model_ids.as_slice()),
                    )?;
                }
                let registry = self.model_registry_result(provider, false)?;
                self.print_text(
                    &format_scoped_models_from_registry(provider, &registry),
                    json_output,
                )
            }
            ["disable" | "remove", model] => {
                let model = model.trim();
                self.scoped_model_ids.retain(|item| item != model);
                save_enabled_model_scope(
                    &self.role_profile_path,
                    Some(self.scoped_model_ids.as_slice()),
                )?;
                let registry = self.model_registry_result(provider, false)?;
                self.print_text(
                    &format_scoped_models_from_registry(provider, &registry),
                    json_output,
                )
            }
            ["clear" | "all"] => {
                self.scoped_model_ids.clear();
                save_enabled_model_scope(&self.role_profile_path, None)?;
                self.print_text(
                    "scoped models cleared; /model and Ctrl+P use all current provider models",
                    json_output,
                )
            }
            _ => self.print_text(
                "usage: /scoped-models [list|enable <model>|disable <model>|clear]",
                json_output,
            ),
        }
    }

    pub(super) fn handle_model_command(
        &mut self,
        provider: &mut ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] => self.print_text(&self.model_status(provider), json_output),
            ["refresh"] => self.refresh_models(provider, json_output),
            ["role", role_args @ ..] => {
                self.handle_role_model_command(provider, role_args.to_vec(), json_output)
            }
            [model] => self.select_session_model(provider, model, json_output),
            _ => self.print_text(
                "usage: /model [model-id|refresh|role <role> <model-id|inherit>]",
                json_output,
            ),
        }
    }

    pub(super) fn handle_role_model_command(
        &mut self,
        provider: &mut ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] => self.print_text(
                &format!(
                    "{}\nsource: {}",
                    format_role_profiles(&self.role_models, self.session_model(provider)),
                    self.role_profile_path.display()
                ),
                json_output,
            ),
            [role] => {
                let role = normalize_role(role).ok_or_else(|| role_usage().to_string())?;
                let value = self
                    .role_models
                    .get(role)
                    .map(String::as_str)
                    .unwrap_or("inherit");
                self.print_text(&format!("role {role}: {value}"), json_output)
            }
            [role, "inherit" | "off" | "unset"] => {
                let role = normalize_role(role).ok_or_else(|| role_usage().to_string())?;
                self.role_models.remove(role);
                save_role_profiles(&self.role_profile_path, &self.role_models)?;
                self.print_text(
                    &format!(
                        "role {role} now inherits {} (persisted)",
                        self.session_model(provider).unwrap_or("session model")
                    ),
                    json_output,
                )
            }
            [role, model] => {
                let role = normalize_role(role).ok_or_else(|| role_usage().to_string())?;
                self.role_models
                    .insert(role.to_string(), (*model).to_string());
                save_role_profiles(&self.role_profile_path, &self.role_models)?;
                self.register_model_ref(model, provider_name(provider), Some(role))?;
                self.print_text(
                    &format!("role {role} model set to {model} (persisted)"),
                    json_output,
                )
            }
            _ => self.print_text(role_usage(), json_output),
        }
    }

    pub(super) fn select_session_model(
        &mut self,
        provider: &mut ProviderConfig,
        model: &str,
        json_output: bool,
    ) -> Result<(), String> {
        self.require_catalog_ready()?;
        if matches!(provider, ProviderConfig::Disconnected) {
            return Err(DISCONNECTED.into());
        }
        let catalog = provider.catalog_provider();
        let model = if let Some(client) = provider.bridge() {
            let id = model
                .strip_prefix(client.id())
                .and_then(|s| s.strip_prefix('/'))
                .unwrap_or(model);
            client.validate_model(id)?;
            id
        } else if let Some(p) = catalog {
            let id = model
                .strip_prefix(p.id())
                .and_then(|s| s.strip_prefix('/'))
                .unwrap_or(model);
            if p.model(id)
                .is_none_or(|m| !m.available_to(provider.auth_source()))
                || (p.account_catalog(provider.auth_source())
                    && !self.account_models.is_empty()
                    && !self.account_models.iter().any(|entry| entry.id == id))
            {
                return Err(format!(
                    "Unknown model for {}. Use /model to see choices or /login to switch providers.",
                    p.spec().name
                ));
            }
            id
        } else {
            model
        };
        if catalog.is_none() && model.contains('/') {
            let custom_provider =
                custom_provider_config_for_model_at_path(model, &models_json_path())?;
            let selected_model = current_provider_model(&custom_provider)
                .unwrap_or(model)
                .to_string();
            self.register_model_ref(&selected_model, provider_name(&custom_provider), None)?;
            let value = self.rpc.request(
                "model/select",
                json!({ "threadId": self.thread_id, "modelId": selected_model }),
            )?;
            *provider = custom_provider;
            self.change_connection(provider);
            self.model_explicit = true;
            self.selected_model = Some(selected_model.clone());
            let selected_label = format!("{}/{}", provider_name(provider), selected_model);
            return if json_output {
                self.print_value("modelSelected", value, json_output)
            } else {
                self.print_text(&format!("model set to {selected_label}"), json_output)
            };
        }
        self.register_model_ref(model, provider_name(provider), None)?;
        let value = self.rpc.request(
            "model/select",
            json!({ "threadId": self.thread_id, "modelId": model }),
        )?;
        if self.session_model(provider) != Some(model) {
            self.usage_state.latest_context_window = None;
            self.usage_state.api_limits = None;
            self.model_registry_cache = None;
        }
        self.model_explicit = true;
        self.selected_model = Some(model.to_string());
        if let ProviderConfig::OpenAiCompatible(config) = provider {
            config.model = model.to_string();
        }
        reconcile_model_modes(provider);
        if json_output {
            self.print_value("modelSelected", value, json_output)
        } else {
            self.print_text(&format!("model set to {model}"), json_output)
        }
    }

    pub(super) fn session_model<'a>(&'a self, provider: &'a ProviderConfig) -> Option<&'a str> {
        self.selected_model
            .as_deref()
            .or_else(|| current_provider_model(provider))
    }

    pub(super) fn model_status(&self, provider: &ProviderConfig) -> String {
        let session_model = self.session_model(provider).unwrap_or("none");
        let session_model_display = display_model_id(session_model);
        format!(
            "model: {session_model_display}\nselected: {}\n{}\nroleProfileSource: {}",
            self.selected_model
                .as_deref()
                .map(display_model_id)
                .unwrap_or("none"),
            format_role_profiles(&self.role_models, self.session_model(provider)),
            self.role_profile_path.display()
        )
    }

    pub(super) fn register_provider_model(
        &mut self,
        provider: &ProviderConfig,
    ) -> Result<(), String> {
        self.needs_login = provider_setup_advice(provider).is_some();
        if codex_usage_provider_config(provider).is_none() {
            self.clear_provider_limits();
        }
        match provider {
            ProviderConfig::Disconnected => {
                self.selected_model = None;
                return Ok(());
            }
            ProviderConfig::Mock => {
                self.register_model_ref(MOCK_MODEL_ID, "mock", None)?;
                self.selected_model = Some(MOCK_MODEL_ID.to_string());
                let _ = self.rpc.request(
                    "model/select",
                    json!({ "threadId": self.thread_id, "modelId": MOCK_MODEL_ID }),
                )?;
            }
            ProviderConfig::OpenAiCompatible(config) => {
                self.register_model_ref(&config.model, provider_name(provider), None)?;
                self.selected_model = Some(config.model.clone());
                let _ = self.rpc.request(
                    "model/select",
                    json!({ "threadId": self.thread_id, "modelId": config.model }),
                )?;
            }
        }
        self.register_role_model_refs(provider)
    }

    pub(super) fn register_role_model_refs(
        &mut self,
        provider: &ProviderConfig,
    ) -> Result<(), String> {
        let provider = provider_name(provider);
        for (role, model) in self.role_models.clone() {
            self.register_model_ref(&model, provider, Some(&role))?;
        }
        Ok(())
    }

    pub(super) fn register_model_ref(
        &mut self,
        model: &str,
        provider: &str,
        role: Option<&str>,
    ) -> Result<(), String> {
        let model = model.trim();
        if model.is_empty() {
            return Err("model id cannot be empty".to_string());
        }
        self.known_model_ids.insert(model.to_string());
        self.rpc.request(
            "model/register",
            json!({
                "threadId": self.thread_id,
                "model": {
                    "id": model,
                    "provider": provider,
                    "displayName": model,
                    "contextWindow": null,
                    "role": role,
                }
            }),
        )?;
        Ok(())
    }

    pub(super) fn list_models(&mut self) -> Result<Vec<ModelRef>, String> {
        let value = self.rpc.request("model/list", json!({}))?;
        let result: RuntimeListResult<ModelRef> =
            serde_json::from_value(value).map_err(|error| format!("decode model/list: {error}"))?;
        for model in &result.items {
            self.known_model_ids.insert(model.id.clone());
        }
        Ok(result.items)
    }

    pub(super) fn provider_for_role(
        &self,
        provider: &ProviderConfig,
        role: Option<&str>,
    ) -> ProviderConfig {
        provider_for_role_config(provider, &self.role_models, role)
    }

    pub(super) fn provider_for_role_with_complexity(
        &self,
        provider: &ProviderConfig,
        role: Option<&str>,
        promote_complex_subagent: bool,
    ) -> ProviderConfig {
        provider_for_role_config_with_complexity(
            provider,
            &self.role_models,
            role,
            promote_complex_subagent,
        )
    }

    pub(super) fn effective_model_for_role(
        &self,
        role: &str,
        provider: &ProviderConfig,
    ) -> Option<String> {
        let role = normalize_role(role)?;
        let effective = self.provider_for_role(provider, Some(role));
        current_provider_model(&effective).map(str::to_string)
    }

    pub(super) fn effective_effort_for_role(
        &self,
        role: &str,
        provider: &ProviderConfig,
    ) -> Option<String> {
        let effective = self.provider_for_role(provider, Some(role));
        match effective {
            ProviderConfig::OpenAiCompatible(config) => config.reasoning_effort,
            ProviderConfig::Mock | ProviderConfig::Disconnected => None,
        }
    }

    pub(super) fn role_execution_profile(&self, role: &str, provider: &ProviderConfig) -> String {
        let normalized = normalize_role(role).unwrap_or("executor");
        let model = self
            .effective_model_for_role(normalized, provider)
            .unwrap_or_else(|| "provider default".to_string());
        let model_source = if self.role_models.contains_key(normalized) {
            "profile"
        } else if default_model_for_role(provider, normalized, false).is_some() {
            "default"
        } else {
            "inherit"
        };
        let effort = self
            .effective_effort_for_role(normalized, provider)
            .unwrap_or_else(|| "off".to_string());
        format!(
            "role={normalized} model={} ({model_source}) effort={effort}",
            display_model_id(&model)
        )
    }

    pub(super) fn require_finished_plan(&self) -> Result<(), String> {
        if self.plan.active() {
            return Err("Finish the current plan or use /plan cancel first.".into());
        }
        Ok(())
    }

    pub(super) fn handle_resume_command(
        &mut self,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        let Some(thread_id) = args.first().copied() else {
            let value = self.rpc.request("thread/list", json!({}))?;
            let result: RuntimeListResult<Thread> = serde_json::from_value(value)
                .map_err(|error| format!("decode thread/list: {error}"))?;
            if json_output {
                let items: Vec<Thread> = result
                    .items
                    .into_iter()
                    .filter(|thread| same_project_cwd(&thread.project.cwd, &self.cwd))
                    .collect();
                return self.print_value(
                    "resume",
                    json!({
                        "currentThread": &self.thread_id,
                        "projectCwd": &self.cwd,
                        "items": items,
                    }),
                    json_output,
                );
            }
            let rendered = format_resume_session_list(
                &result.items,
                &self.thread_id,
                &self.cwd,
                &self.folded_threads,
            );
            return self.print_text(&rendered, json_output);
        };
        self.require_finished_plan()?;
        let value = self
            .rpc
            .request("thread/resume", json!({ "threadId": thread_id }))?;
        self.switch_to_thread(value, json_output, "resumed")
    }

    pub(super) fn handle_new_thread_command(
        &mut self,
        args: Vec<&str>,
        json_output: bool,
        mode: NewThreadMode,
    ) -> Result<(), String> {
        self.require_finished_plan()?;
        if mode == NewThreadMode::Clear {
            self.maybe_remember_hoppi_clear_recap();
            self.maybe_drain_memory_jobs(json_output)?;
            maybe_run_hoppi_lifecycle_sync(self, HoppiSyncLifecycle::Clear, json_output)?;
        }
        let title = if args.is_empty() {
            DEFAULT_SESSION_TITLE.to_string()
        } else {
            args.join(" ")
        };
        let value = self.rpc.request(
            "thread/start",
            json!({
                "project": { "id": "oppi-shell", "cwd": self.cwd.clone() },
                "title": title,
            }),
        )?;
        self.switch_to_thread(value, json_output, "started")
    }

    pub(super) fn handle_fork_command(
        &mut self,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        self.require_finished_plan()?;
        let title = if args.is_empty() {
            format!("Fork of {}", self.thread_id)
        } else {
            args.join(" ")
        };
        let value = self.rpc.request(
            "thread/fork",
            json!({ "threadId": self.thread_id, "title": title }),
        )?;
        self.switch_to_thread(value, json_output, "forked")
    }

    pub(super) fn handle_tree_command(
        &mut self,
        command: &str,
        args: Vec<&str>,
        provider: Option<&ProviderConfig>,
        json_output: bool,
    ) -> Result<(), String> {
        match tree_command_route_for_command(command, &args)? {
            TreeCommandRoute::Entries { after, limit } => {
                let limit = limit.unwrap_or(TREE_ENTRY_DEFAULT_LIMIT);
                let value = self.rpc.request(
                    "thread/items",
                    json!({
                        "threadId": self.thread_id,
                        "after": after,
                        "filter": self.tree_filter_mode.as_str(),
                        "limit": limit
                    }),
                )?;
                let result: ThreadItemsResult = serde_json::from_value(value)
                    .map_err(|error| format!("decode thread/items: {error}"))?;
                let returned_count = result.entries.len();
                let next_after = thread_item_tree_next_after(&result.entries, result.total_count);
                if json_output {
                    return self.print_value(
                        "treeEntries",
                        json!({
                            "threadId": self.thread_id,
                            "after": result.after,
                            "limit": limit,
                            "treeFilterMode": self.tree_filter_mode.as_str(),
                            "branch": &result.branch,
                            "returnedCount": returned_count,
                            "totalCount": result.total_count,
                            "nextAfter": next_after,
                            "items": thread_item_tree_json_from_entries(&result.entries),
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format_thread_item_tree_from_entries(
                        &result.entries,
                        Some(&result.branch),
                        self.tree_filter_mode,
                        result.after,
                        result.total_count,
                        next_after,
                    ),
                    json_output,
                );
            }
            TreeCommandRoute::Label { event_id, labels } => {
                let value = self.rpc.request(
                    "thread/item-labels/set",
                    json!({
                        "threadId": self.thread_id,
                        "eventId": event_id,
                        "labels": labels
                    }),
                )?;
                if json_output {
                    return self.print_value("treeItemLabels", value, json_output);
                }
                let result: ThreadItemLabelsResult = serde_json::from_value(value)
                    .map_err(|error| format!("decode thread/item-labels/set: {error}"))?;
                return self.print_text(&format_thread_item_labels_result(&result), json_output);
            }
            TreeCommandRoute::Fork { event_id, title } => {
                self.require_finished_plan()?;
                let value = self.rpc.request(
                    "thread/item-fork",
                    json!({
                        "threadId": self.thread_id,
                        "eventId": event_id,
                        "title": title
                    }),
                )?;
                return self.switch_to_thread(value, json_output, "forked");
            }
            TreeCommandRoute::Edit { event_id, input } => {
                self.require_finished_plan()?;
                let provider = provider.ok_or_else(|| {
                    "tree edit requires an interactive provider context".to_string()
                })?;
                let title = format!("Edit from event {event_id}");
                let value = self.rpc.request(
                    "thread/item-edit-fork",
                    json!({
                        "threadId": self.thread_id,
                        "eventId": event_id,
                        "input": input.clone(),
                        "title": title
                    }),
                )?;
                let input = value
                    .get("input")
                    .and_then(Value::as_str)
                    .unwrap_or(input.as_str())
                    .to_string();
                self.switch_to_thread(value, json_output, "forked")?;
                self.start_turn_for_role(&input, provider, json_output, Some("executor"))?;
                return Ok(());
            }
            TreeCommandRoute::Fold(thread_id) => {
                self.folded_threads.insert(thread_id.clone());
                return self.print_text(&format!("session {thread_id} folded"), json_output);
            }
            TreeCommandRoute::Unfold(thread_id) => {
                self.folded_threads.remove(&thread_id);
                return self.print_text(&format!("session {thread_id} unfolded"), json_output);
            }
            TreeCommandRoute::Toggle(thread_id) => {
                let state = if self.folded_threads.remove(&thread_id) {
                    "unfolded"
                } else {
                    self.folded_threads.insert(thread_id.clone());
                    "folded"
                };
                return self.print_text(&format!("session {thread_id} {state}"), json_output);
            }
            TreeCommandRoute::Rename { thread_id, title } => {
                let value = self.rpc.request(
                    "thread/rename",
                    json!({ "threadId": thread_id, "title": title }),
                )?;
                if thread_id == self.thread_id {
                    self.thread_title = Some(title.to_owned());
                }
                return self.print_value("session", value, json_output);
            }
            TreeCommandRoute::Archive(thread_id) => {
                let value = self
                    .rpc
                    .request("thread/archive", json!({ "threadId": thread_id }))?;
                return self.print_value("session", value, json_output);
            }
            TreeCommandRoute::SetFilter(mode) => {
                self.tree_filter_mode = mode;
                save_tree_filter_mode_setting(&self.role_profile_path, mode)?;
                if json_output {
                    return self.print_value(
                        "tree",
                        json!({ "treeFilterMode": self.tree_filter_mode.as_str() }),
                        json_output,
                    );
                }
                return self.print_text(&format_tree_status(self.tree_filter_mode), json_output);
            }
            TreeCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "tree",
                        json!({ "treeFilterMode": self.tree_filter_mode.as_str() }),
                        json_output,
                    );
                }
                return self.print_text(&format_tree_status(self.tree_filter_mode), json_output);
            }
            TreeCommandRoute::Show => {}
        }
        let value = self.rpc.request("thread/list", json!({}))?;
        if json_output {
            let mut value = value;
            value["treeFilterMode"] = json!(self.tree_filter_mode.as_str());
            return self.print_value("tree", value, json_output);
        }
        let result: RuntimeListResult<Thread> = serde_json::from_value(value)
            .map_err(|error| format!("decode thread/list: {error}"))?;
        let mut rendered = format_thread_tree_with_filter(
            &result.items,
            &self.thread_id,
            &self.folded_threads,
            self.tree_filter_mode,
        );
        if let Some(summary) = self.latest_handoff_summary()? {
            rendered.push_str(&format!("\nsummary: {summary}"));
        }
        rendered.push_str(
            "\nnote: use /resume <thread-id>, /sessions rename <thread-id> <title>, /sessions delete <thread-id>, or /tree fold <thread-id>",
        );
        self.print_text(&rendered, json_output)
    }

    pub(super) fn handle_debug_command(&mut self, json_output: bool) -> Result<(), String> {
        let mut params = debug_bundle_params(&self.thread_id);
        if self.terminal_ui_active && !json_output {
            params["pathsOnly"] = json!(true);
            let value = self.rpc.request("debug/bundle", params)?;
            let path = value["diagnostics"]
                .as_array()
                .into_iter()
                .flatten()
                .find_map(|diag| diag["metadata"]["threadEventLog"].as_str())
                .unwrap_or("persistence disabled");
            return self.print_text(
                &format!(
                    "OPPi {} · {} · {} · event {}\nEvent log  {path}\nUI log     {}",
                    env!("CARGO_PKG_VERSION"),
                    self.thread_id,
                    self.shell_ui_loop_mode(),
                    self.cursor,
                    self.ui_loop_log_path.display(),
                ),
                false,
            );
        }
        let mut value = self.rpc.request("debug/bundle", params)?;
        value["client"] = json!({
            "name": "oppi-shell",
            "version": env!("CARGO_PKG_VERSION"),
            "threadId": self.thread_id,
            "lastPrompt": self.last_prompt.as_deref().map(redact_debug_text),
            "currentGoal": self.current_goal.as_ref(),
            "followUpQueue": self.follow_up_queue.len(),
            "followUpMode": self.follow_up_mode.as_str(),
            "steeringQueue": self.steering_queue.len(),
            "steeringMode": self.steering_mode.as_str(),
            "quietStartup": self.quiet_startup,
            "startupAnimation": self.startup_animation,
            "enableSkillCommands": self.enable_skill_commands,
            "autocompleteMaxVisible": self.autocomplete_max_visible,
            "showHardwareCursor": self.show_hardware_cursor,
            "doubleEscapeAction": self.double_escape_action.as_str(),
            "treeFilterMode": self.tree_filter_mode.as_str(),
            "showTerminalProgress": self.show_terminal_progress,
            "terminalClearOnShrink": self.terminal_clear_on_shrink,
            "editorPaddingX": self.editor_padding_x,
            "cursor": self.cursor,
            "activeTurnId": self.active_turn_id,
            "uiLoopLogPath": self.ui_loop_log_path.display().to_string(),
            "roleModels": self.role_models,
            "roleProfilePath": self.role_profile_path.display().to_string(),
            "retainedUi": {
                "scrollbackLines": self.ui.scrollback.len(),
                "dirtyComponents": self.ui.dirty_components(),
            },
        });
        self.print_value("debug", value, json_output)
    }

    pub(super) fn handle_ui_command(
        &mut self,
        provider: &ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        let ratatui = args
            .first()
            .is_some_and(|value| matches!(*value, "ratatui" | "rt"));
        let size_args = if ratatui { &args[1..] } else { args.as_slice() };
        let width = size_args
            .first()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or_else(terminal_width);
        let height = size_args
            .get(1)
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(24);
        self.sync_ui_docks();
        if ratatui {
            let mode = size_args
                .get(2)
                .map(|value| match *value {
                    "running" | "run" => ratatui_ui::RatatuiFrameMode::Running,
                    "tools" | "tool" | "artifact" | "denial" => ratatui_ui::RatatuiFrameMode::Tools,
                    "question" | "ask" | "ask_user" => ratatui_ui::RatatuiFrameMode::Question,
                    "background" | "bg" => ratatui_ui::RatatuiFrameMode::Background,
                    "todos" | "todo" => ratatui_ui::RatatuiFrameMode::Todos,
                    "slash" | "commands" => ratatui_ui::RatatuiFrameMode::Slash,
                    "settings" | "overlay" => ratatui_ui::RatatuiFrameMode::Settings,
                    _ => ratatui_ui::RatatuiFrameMode::Idle,
                })
                .unwrap_or(ratatui_ui::RatatuiFrameMode::Idle);
            let view = ratatui_ui::ratatui_view_model(self, provider);
            let frame =
                ratatui_ui::render_ratatui_preview(&view, width as u16, height as u16, mode)?;
            if json_output {
                self.print_value(
                    "ui",
                    json!({
                        "renderer": "ratatui",
                        "width": width,
                        "height": height,
                        "mode": format!("{mode:?}"),
                        "frame": frame,
                    }),
                    json_output,
                )?;
            } else {
                self.print_text(&frame, json_output)?;
            }
            return Ok(());
        }
        if json_output {
            self.print_value(
                "ui",
                json!({
                    "renderer": "retained",
                    "width": width,
                    "height": height,
                    "dirtyComponents": self.ui.dirty_components(),
                    "scrollbackLines": self.ui.scrollback.len(),
                    "frame": self.ui.render_frame(width, height),
                }),
                json_output,
            )?;
        } else {
            let mut rendered = self.ui.render_frame(width, height);
            let dirty = self.ui.dirty_components();
            if !dirty.is_empty() {
                rendered.push_str(&format!("\ninvalidated: {}", dirty.join(", ")));
            }
            self.print_text(&rendered, json_output)?;
        }
        self.ui.clear_dirty();
        Ok(())
    }

    pub(super) fn switch_to_thread(
        &mut self,
        value: Value,
        json_output: bool,
        verb: &str,
    ) -> Result<(), String> {
        self.require_finished_plan()?;
        let thread_id = value["thread"]["id"]
            .as_str()
            .ok_or_else(|| "thread response returned no thread id".to_string())?
            .to_string();
        if value["thread"]["project"]["cwd"]
            .as_str()
            .is_some_and(|p| !same_project_cwd(p, &self.cwd))
        {
            return Err(
                "That conversation belongs to a different project. Open its directory first."
                    .into(),
            );
        }
        self.ui_loop_log_path = shell_ui_loop_log_path_for_root(
            &self.projects.storage(Path::new(&self.cwd)),
            &thread_id,
        );
        self.ui_loop_last_snapshot = None;
        self.last_prompt = None;
        self.last_prompt_had_images = false;
        self.suggestion = None;
        self.todo_state = TodoState::default();
        self.clear_turn_progress_watchdog();
        self.status_notice = None;
        self.thread_id = thread_id.clone();
        self.thread_title = value["thread"]["title"].as_str().map(str::to_owned);
        self.cursor = 0;
        self.pending_approval = None;
        self.pending_question = None;
        self.active_turn_id = None;
        self.active_turn_model_provider = None;
        self.current_goal = None;
        self.tool_calls.clear();
        self.background_summary = None;
        self.follow_up_queue.clear();
        self.steering_queue.clear();
        self.steered_turns.clear();
        self.ui.clear();
        self.load_thread_state()?;
        if json_output {
            self.print_value("thread", value, json_output)
        } else {
            let mut rendered = format!("{verb} thread {thread_id}");
            if let Some(summary) = self.latest_handoff_summary()? {
                rendered.push_str(&format!("\nlatest handoff: {summary}"));
            }
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn thread_events(&mut self) -> Result<Vec<Event>, String> {
        let mut events = Vec::new();
        let mut after = 0;
        loop {
            let mut page = self.rpc.request(
                "events/list",
                json!({ "threadId": self.thread_id, "after": after, "limit": 5000 }),
            )?;
            let batch: Vec<Event> = serde_json::from_value(page["events"].take())
                .map_err(|error| format!("decode events/list: {error}"))?;
            let Some(last) = batch.last() else {
                break;
            };
            if last.id <= after {
                return Err("events/list did not advance the cursor".to_string());
            }
            after = last.id;
            let done = batch.len() < 5000;
            events.extend(batch);
            if done {
                break;
            }
        }
        Ok(events)
    }

    pub(super) fn load_thread_state(&mut self) -> Result<(), String> {
        self.current_goal = None;
        self.plan = Default::default();
        self.usage_state = NativeUsageState::default();
        self.usage_fetch = None;
        self.memory_status = None;
        self.restored_turn_model = None;
        for event in self.thread_events()? {
            self.plan.observe(&event);
            self.cursor = self.cursor.max(event.id);
            match &event.kind {
                EventKind::ProviderTranscriptSnapshot { snapshot } => {
                    // Show the turn being resumed without importing its endpoint into future turns.
                    let name = snapshot.model_provider.kind.id();
                    self.restored_turn_model = Some(ActiveModel {
                        provider: name.into(),
                        id: snapshot.model_provider.model.clone(),
                        effort: Some(
                            snapshot
                                .model_provider
                                .reasoning_effort
                                .as_deref()
                                .and_then(normalize_thinking_level)
                                .unwrap_or(ThinkingLevel::Off)
                                .label()
                                .into(),
                        ),
                        fast: snapshot.model_provider.fast_mode,
                    });
                }
                EventKind::ToolCallStarted { call } => {
                    self.tool_calls.insert(call.id.clone(), call.clone());
                }
                EventKind::ThreadGoalUpdated { goal } => {
                    self.current_goal = Some(goal.clone());
                }
                EventKind::ThreadGoalCleared { .. } => {
                    self.current_goal = None;
                }
                EventKind::MemoryStatusChanged { status } => {
                    self.memory_status = Some(status.clone());
                }
                EventKind::TodosUpdated { state } => self.todo_state = state.clone(),
                EventKind::SuggestionOffered { suggestion } if suggestion.confidence >= 0.70 => {
                    self.suggestion = Some(suggestion.clone());
                }
                EventKind::ApprovalRequested { request } => {
                    self.pending_approval = Some(PendingApproval {
                        turn_id: event.turn_id.clone().unwrap_or_default(),
                        request_id: request.id.clone(),
                        tool_call_id: request.tool_call.as_ref().map(tool_call_id),
                        tool_call: request.tool_call.clone(),
                    });
                }
                EventKind::ApprovalResolved { decision } => {
                    if self
                        .pending_approval
                        .as_ref()
                        .is_some_and(|pending| pending.request_id == decision.request_id)
                    {
                        self.pending_approval = None;
                    }
                }
                EventKind::AskUserRequested { request } => {
                    self.pending_question = Some(PendingQuestion {
                        turn_id: event.turn_id.clone().unwrap_or_default(),
                        request: request.clone(),
                        answers: Vec::new(),
                        requested_at: Instant::now(),
                        deadline_at: ask_user_deadline_at(request),
                    });
                }
                EventKind::AskUserResolved { response } => {
                    if self
                        .pending_question
                        .as_ref()
                        .is_some_and(|pending| pending.request.id == response.request_id)
                    {
                        self.pending_question = None;
                    }
                }
                EventKind::TurnCompleted { .. }
                | EventKind::TurnAborted { .. }
                | EventKind::TurnInterrupted { .. } => {
                    self.restored_turn_model = None;
                    if let Some(turn_id) = event.turn_id.as_ref() {
                        self.steered_turns.remove(turn_id);
                    }
                    if self.pending_approval.as_ref().is_some_and(|pending| {
                        Some(pending.turn_id.as_str()) == event.turn_id.as_deref()
                    }) {
                        self.pending_approval = None;
                    }
                    if self.pending_question.as_ref().is_some_and(|pending| {
                        Some(pending.turn_id.as_str()) == event.turn_id.as_deref()
                    }) {
                        self.pending_question = None;
                    }
                }
                _ => {}
            }
            if let Some(line) = self.render_event_line(&event) {
                self.ui
                    .push_event_transcript(&event, line, &self.tool_calls);
            }
        }
        self.sync_ui_docks();
        Ok(())
    }

    pub(super) fn latest_handoff_summary(&mut self) -> Result<Option<String>, String> {
        let mut latest = None;
        for event in self.thread_events()? {
            if let EventKind::HandoffCompacted { summary, details } = event.kind {
                let mut line = summary;
                if let Some(details) = details {
                    line.push_str(&format!(
                        " ({} remaining, {} completed outcomes)",
                        details.remaining_todos.len(),
                        details.completed_outcomes.len()
                    ));
                }
                latest = Some(line);
            }
        }
        Ok(latest)
    }

    pub(super) fn handle_effort_command(
        &mut self,
        provider: &mut ProviderConfig,
        effort: &str,
        json_output: bool,
    ) -> Result<(), String> {
        self.require_catalog_ready()?;
        let requested = effort.trim();
        if requested.is_empty() {
            if json_output {
                return self.print_value("effort", effort_status_json(provider), json_output);
            }
            return self.print_text(&format_effort_status(provider), json_output);
        }

        let level = if requested.eq_ignore_ascii_case("auto") {
            recommended_effort_level_for_provider(provider)
        } else {
            normalize_thinking_level(requested).ok_or_else(|| {
                "Unknown effort. Use off, minimal, low, medium, high, xhigh, max, persistent, or auto.".to_string()
            })?
        };
        let level = compatible_effort(provider, level);
        let allowed = allowed_effort_levels_for_provider(provider);
        if !allowed.contains(&level) {
            let allowed_text = allowed
                .iter()
                .map(|level| level.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return self.print_text(
                &format!(
                    "{} does not support {} effort. Choose from {}.",
                    effort_model_name(provider),
                    level.as_str(),
                    allowed_text
                ),
                json_output,
            );
        }

        let automatic = requested.eq_ignore_ascii_case("auto");
        if automatic {
            save_automatic_effort(&self.role_profile_path, level)?;
        } else {
            save_reasoning_effort_setting(&self.role_profile_path, level)?;
        }
        set_provider_effort_level(provider, level);
        if let ProviderConfig::OpenAiCompatible(config) = provider {
            config.modes.automatic_effort = automatic;
        }
        self.effort_explicit = !automatic;
        if json_output {
            return self.print_value("effort", effort_status_json(provider), json_output);
        }
        self.print_text(
            &format!(
                "Effort set to {} for {}.",
                effort_level_label_for_provider(provider, level),
                pretty_effort_name(provider)
            ),
            json_output,
        )
    }

    pub(super) fn sync_permission_review_settings(&mut self) -> Result<(), String> {
        self.rpc.request(
            "permissions/settings/update",
            json!({
                "threadId": self.thread_id,
                "settings": self.permission_review_settings,
            }),
        )?;
        Ok(())
    }

    pub(super) fn sync_ask_user_settings(&mut self) -> Result<(), String> {
        self.rpc.request(
            "ask-user/settings/update",
            json!({
                "threadId": self.thread_id,
                "settings": self.ask_user_settings,
            }),
        )?;
        Ok(())
    }

    pub(super) fn handle_ask_user_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match ask_user_command_route(args)? {
            AskUserCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "askUser",
                        json!({ "settings": self.ask_user_settings }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!(
                        "ask_user: question timeout {}",
                        format_ask_user_timeout_label(self.ask_user_settings.timeout_ms)
                    ),
                    json_output,
                )
            }
            AskUserCommandRoute::SetTimeoutMs(timeout_ms) => {
                self.ask_user_settings.timeout_ms = timeout_ms;
                save_ask_user_settings(&self.role_profile_path, &self.ask_user_settings)?;
                self.sync_ask_user_settings()?;
                if json_output {
                    return self.print_value(
                        "askUser",
                        json!({ "settings": self.ask_user_settings }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!(
                        "ask_user: question timeout set to {}",
                        format_ask_user_timeout_label(timeout_ms)
                    ),
                    json_output,
                )
            }
        }
    }

    pub(super) fn handle_follow_up_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match follow_up_command_route(args)? {
            FollowUpCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "followUp",
                        json!({
                            "mode": self.follow_up_mode.as_str(),
                            "queued": self.follow_up_queue.len(),
                        }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_follow_up_status(self.follow_up_mode, self.follow_up_queue.len()),
                    json_output,
                )
            }
            FollowUpCommandRoute::SetMode(mode) => {
                self.follow_up_mode = mode;
                save_follow_up_mode_setting(&self.role_profile_path, mode)?;
                if json_output {
                    return self.print_value(
                        "followUp",
                        json!({
                            "mode": self.follow_up_mode.as_str(),
                            "queued": self.follow_up_queue.len(),
                        }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("follow-up: mode set to {}", mode.as_str()),
                    json_output,
                )
            }
            FollowUpCommandRoute::Queue(prompt) => self.queue_follow_up(&prompt, json_output),
        }
    }

    pub(super) fn handle_steer_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match steer_command_route(args)? {
            SteerCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "steer",
                        json!({
                            "mode": self.steering_mode.as_str(),
                            "queued": self.steering_queue.len(),
                        }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_steering_status(self.steering_mode, self.steering_queue.len()),
                    json_output,
                )
            }
            SteerCommandRoute::SetMode(mode) => {
                self.steering_mode = mode;
                save_steering_mode_setting(&self.role_profile_path, mode)?;
                if json_output {
                    return self.print_value(
                        "steer",
                        json!({
                            "mode": self.steering_mode.as_str(),
                            "queued": self.steering_queue.len(),
                        }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("steer: mode set to {}", mode.as_str()),
                    json_output,
                )
            }
            SteerCommandRoute::Send(input) => self.steer_active_turn(&input, json_output),
        }
    }

    pub(super) fn handle_startup_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match startup_command_route(args)? {
            StartupCommandRoute::Replay => {
                if !self.uses_ratatui || json_output {
                    return Err("Open the interactive OPPi terminal to replay the logo.".into());
                }
                if self.theme == "plain" || self.plan.active() {
                    return Err("Replay is available outside Plan mode with a color theme.".into());
                }
                if self.has_pending_pause() || self.is_turn_running() {
                    return Err("Wait for the current task before replaying the logo.".into());
                }
                self.intro_requested = true;
                return Ok(());
            }
            StartupCommandRoute::Status => {}
            StartupCommandRoute::SetQuietStartup(enabled) => {
                save_quiet_startup_setting(&self.role_profile_path, enabled)?;
                self.quiet_startup = enabled;
            }
            StartupCommandRoute::SetAnimation(enabled) => {
                save_startup_animation(&self.role_profile_path, enabled)?;
                self.startup_animation = enabled;
            }
        }
        if json_output {
            return self.print_value(
                "startup",
                json!({ "quietStartup": self.quiet_startup,"animation":self.startup_animation }),
                json_output,
            );
        }
        self.print_text(
            &format_startup_status(self.quiet_startup, self.startup_animation),
            json_output,
        )
    }

    pub(super) fn handle_autocomplete_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match autocomplete_command_route(args)? {
            AutocompleteCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "autocomplete",
                        json!({ "autocompleteMaxVisible": self.autocomplete_max_visible }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_autocomplete_status(self.autocomplete_max_visible),
                    json_output,
                )
            }
            AutocompleteCommandRoute::SetMaxVisible(max_visible) => {
                self.autocomplete_max_visible = max_visible;
                save_autocomplete_max_visible_setting(&self.role_profile_path, max_visible)?;
                if json_output {
                    return self.print_value(
                        "autocomplete",
                        json!({ "autocompleteMaxVisible": self.autocomplete_max_visible }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("autocomplete: visible items set to {max_visible}"),
                    json_output,
                )
            }
        }
    }

    pub(super) fn handle_cursor_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match cursor_command_route(args)? {
            CursorCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "cursor",
                        json!({ "showHardwareCursor": self.show_hardware_cursor }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_cursor_status(self.show_hardware_cursor),
                    json_output,
                )
            }
            CursorCommandRoute::SetHardwareCursor(enabled) => {
                self.show_hardware_cursor = enabled;
                save_show_hardware_cursor_setting(&self.role_profile_path, enabled)?;
                if json_output {
                    return self.print_value(
                        "cursor",
                        json!({ "showHardwareCursor": self.show_hardware_cursor }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("cursor: hardware {}", enabled_label(enabled)),
                    json_output,
                )
            }
        }
    }

    pub(super) fn handle_editor_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match editor_command_route(args)? {
            EditorCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "editor",
                        json!({
                            "editorPaddingX": self.editor_padding_x,
                            "doubleEscapeAction": self.double_escape_action.as_str(),
                        }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_editor_status(self.editor_padding_x, self.double_escape_action),
                    json_output,
                )
            }
            EditorCommandRoute::SetPaddingX(padding_x) => {
                self.editor_padding_x = padding_x;
                save_editor_padding_x_setting(&self.role_profile_path, padding_x)?;
                if json_output {
                    return self.print_value(
                        "editor",
                        json!({ "editorPaddingX": self.editor_padding_x }),
                        json_output,
                    );
                }
                self.print_text(&format!("editor: padding {padding_x}"), json_output)
            }
            EditorCommandRoute::SetDoubleEscapeAction(action) => {
                self.double_escape_action = action;
                save_double_escape_action_setting(&self.role_profile_path, action)?;
                if json_output {
                    return self.print_value(
                        "editor",
                        json!({ "doubleEscapeAction": self.double_escape_action.as_str() }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("editor: double-escape {}", action.as_str()),
                    json_output,
                )
            }
        }
    }

    pub(super) fn handle_terminal_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match terminal_command_route(args)? {
            TerminalCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "terminal",
                        json!({
                            "showTerminalProgress": self.show_terminal_progress,
                            "clearOnShrink": self.terminal_clear_on_shrink,
                        }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_terminal_status(
                        self.show_terminal_progress,
                        self.terminal_clear_on_shrink,
                    ),
                    json_output,
                )
            }
            TerminalCommandRoute::SetProgress(enabled) => {
                self.show_terminal_progress = enabled;
                save_show_terminal_progress_setting(&self.role_profile_path, enabled)?;
                if json_output {
                    return self.print_value(
                        "terminal",
                        json!({ "showTerminalProgress": self.show_terminal_progress }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("terminal: progress {}", enabled_label(enabled)),
                    json_output,
                )
            }
            TerminalCommandRoute::SetClearOnShrink(enabled) => {
                self.terminal_clear_on_shrink = enabled;
                save_terminal_clear_on_shrink_setting(&self.role_profile_path, enabled)?;
                if json_output {
                    return self.print_value(
                        "terminal",
                        json!({ "clearOnShrink": self.terminal_clear_on_shrink }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("terminal: clear-on-shrink {}", enabled_label(enabled)),
                    json_output,
                )
            }
        }
    }

    pub(super) fn handle_footer_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match footer_command_route(args)? {
            FooterCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "footer",
                        json!({ "settings": footer_settings_json(&self.footer_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_footer_settings_status(&self.footer_settings),
                    json_output,
                )
            }
            FooterCommandRoute::SetBool(setting, shown) => {
                setting.apply(&mut self.footer_settings, shown);
                save_footer_settings(&self.role_profile_path, &self.footer_settings)?;
                self.sync_ui_docks();
                if json_output {
                    return self.print_value(
                        "footer",
                        json!({ "settings": footer_settings_json(&self.footer_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!(
                        "footer: {} {}",
                        setting.label(),
                        footer_visibility_label(shown)
                    ),
                    json_output,
                )
            }
            FooterCommandRoute::SetUsageDisplay(display) => {
                self.footer_settings.usage_display = display;
                save_footer_settings(&self.role_profile_path, &self.footer_settings)?;
                self.sync_ui_docks();
                if json_output {
                    return self.print_value(
                        "footer",
                        json!({ "settings": footer_settings_json(&self.footer_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("footer: usage display {}", display.label()),
                    json_output,
                )
            }
        }
    }

    pub(super) fn handle_images_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match image_settings_command_route(args)? {
            ImageSettingsCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "images",
                        json!({ "settings": image_settings_json(&self.image_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_image_settings_status(&self.image_settings),
                    json_output,
                )
            }
            ImageSettingsCommandRoute::Capabilities => {
                let capabilities = image_preview_capabilities_from_env(&self.image_settings);
                if json_output {
                    return self.print_value(
                        "images",
                        json!({
                            "settings": image_settings_json(&self.image_settings),
                            "capabilities": capabilities,
                        }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_image_preview_capabilities(&capabilities),
                    json_output,
                )
            }
            ImageSettingsCommandRoute::SetShowImages(shown) => {
                self.image_settings.show_images = shown;
                save_image_settings(&self.role_profile_path, &self.image_settings)?;
                if json_output {
                    return self.print_value(
                        "images",
                        json!({ "settings": image_settings_json(&self.image_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("images: previews {}", image_visibility_label(shown)),
                    json_output,
                )
            }
            ImageSettingsCommandRoute::SetImageWidthCells(width) => {
                self.image_settings.image_width_cells = width;
                save_image_settings(&self.role_profile_path, &self.image_settings)?;
                if json_output {
                    return self.print_value(
                        "images",
                        json!({ "settings": image_settings_json(&self.image_settings) }),
                        json_output,
                    );
                }
                self.print_text(&format!("images: width {width} cells"), json_output)
            }
            ImageSettingsCommandRoute::SetAutoResizeImages(enabled) => {
                self.image_settings.auto_resize_images = enabled;
                save_image_settings(&self.role_profile_path, &self.image_settings)?;
                if json_output {
                    return self.print_value(
                        "images",
                        json!({ "settings": image_settings_json(&self.image_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("images: auto-resize {}", enabled_label(enabled)),
                    json_output,
                )
            }
            ImageSettingsCommandRoute::SetBlockImages(blocked) => {
                self.image_settings.block_images = blocked;
                save_image_settings(&self.role_profile_path, &self.image_settings)?;
                if json_output {
                    return self.print_value(
                        "images",
                        json!({ "settings": image_settings_json(&self.image_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!(
                        "images: provider image sending {}",
                        image_block_label(blocked)
                    ),
                    json_output,
                )
            }
            ImageSettingsCommandRoute::SetPreviewProtocol(protocol) => {
                self.image_settings.preview_protocol = protocol;
                save_image_settings(&self.role_profile_path, &self.image_settings)?;
                if json_output {
                    return self.print_value(
                        "images",
                        json!({ "settings": image_settings_json(&self.image_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("images: preview protocol {}", protocol.as_str()),
                    json_output,
                )
            }
        }
    }

    pub(super) fn handle_compaction_command(
        &mut self,
        provider: &ProviderConfig,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match compaction_command_route(args)? {
            CompactionCommandRoute::Status => {
                let telemetry = self.compaction_trigger_telemetry_for_provider(provider);
                if json_output {
                    return self.print_value(
                        "compaction",
                        json!({
                            "settings": oppi_compact_settings_json(&self.compact_settings),
                            "telemetry": compaction_trigger_telemetry_json(&telemetry),
                        }),
                        json_output,
                    );
                }
                self.print_text(
                    &format_oppi_compact_settings_status(&self.compact_settings, Some(&telemetry)),
                    json_output,
                )
            }
            CompactionCommandRoute::CompactNow => self.handle_memory_compact(&[], json_output),
            CompactionCommandRoute::SetIdleEnabled(enabled) => {
                self.compact_settings.idle_enabled = enabled;
                save_oppi_compact_settings(&self.role_profile_path, &self.compact_settings)?;
                self.sync_ui_docks();
                if json_output {
                    return self.print_value(
                        "compaction",
                        json!({ "settings": oppi_compact_settings_json(&self.compact_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("compaction: idle {}", compaction_enabled_label(enabled)),
                    json_output,
                )
            }
            CompactionCommandRoute::SetIdleMinutes(minutes) => {
                self.compact_settings.idle_minutes = minutes;
                save_oppi_compact_settings(&self.role_profile_path, &self.compact_settings)?;
                self.sync_ui_docks();
                if json_output {
                    return self.print_value(
                        "compaction",
                        json!({ "settings": oppi_compact_settings_json(&self.compact_settings) }),
                        json_output,
                    );
                }
                self.print_text(&format!("compaction: idle time {}m", minutes), json_output)
            }
            CompactionCommandRoute::SetIdleThresholdPercent(percent) => {
                self.compact_settings.idle_threshold_percent = percent;
                save_oppi_compact_settings(&self.role_profile_path, &self.compact_settings)?;
                self.sync_ui_docks();
                if json_output {
                    return self.print_value(
                        "compaction",
                        json!({ "settings": oppi_compact_settings_json(&self.compact_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("compaction: idle threshold {}%", percent),
                    json_output,
                )
            }
            CompactionCommandRoute::SetSmartThresholdPercent(percent) => {
                self.compact_settings.smart_threshold_percent = percent;
                save_oppi_compact_settings(&self.role_profile_path, &self.compact_settings)?;
                self.sync_ui_docks();
                if json_output {
                    return self.print_value(
                        "compaction",
                        json!({ "settings": oppi_compact_settings_json(&self.compact_settings) }),
                        json_output,
                    );
                }
                self.print_text(
                    &format!("compaction: smart threshold {}%", percent),
                    json_output,
                )
            }
        }
    }

    pub(super) fn handle_permissions_command(
        &mut self,
        args: &str,
        json_output: bool,
    ) -> Result<(), String> {
        match permissions_command_route(args)? {
            PermissionCommandRoute::Status => {}
            PermissionCommandRoute::History => {
                let value = self.rpc.request(
                    "permissions/history",
                    json!({
                        "threadId": self.thread_id,
                        "limit": 20,
                    }),
                )?;
                if json_output {
                    return self.print_value("permissions", value, json_output);
                }
                return self.print_text(&format_permission_review_history(&value), json_output);
            }
            PermissionCommandRoute::ReviewContext => {
                let value = self.rpc.request(
                    "permissions/context",
                    json!({
                        "threadId": self.thread_id,
                    }),
                )?;
                if json_output {
                    return self.print_value("permissions", value, json_output);
                }
                return self.print_text(&format_permission_review_context(&value), json_output);
            }
            PermissionCommandRoute::ClearSession => {
                let value = self.rpc.request(
                    "permissions/clear-session",
                    json!({ "threadId": self.thread_id }),
                )?;
                if json_output {
                    return self.print_value("permissions", value, json_output);
                }
                return self.print_text(
                    value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("permission review session state cleared"),
                    json_output,
                );
            }
            PermissionCommandRoute::SetReviewTimeoutMs(timeout_ms) => {
                self.permission_review_settings.timeout_ms = timeout_ms;
                save_permission_review_settings(
                    &self.role_profile_path,
                    &self.permission_review_settings,
                )?;
                self.sync_permission_review_settings()?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({ "settings": self.permission_review_settings }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: reviewer timeout set to {}s",
                        timeout_ms / 1_000
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::SetReviewerModel(reviewer_model) => {
                self.permission_review_settings.reviewer_model = reviewer_model;
                save_permission_review_settings(
                    &self.role_profile_path,
                    &self.permission_review_settings,
                )?;
                self.sync_permission_review_settings()?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({ "settings": self.permission_review_settings }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: reviewer model set to {}",
                        self.permission_review_settings
                            .reviewer_model
                            .as_deref()
                            .unwrap_or("auto")
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::ValidateSandbox => {
                let validation = permission_sandbox_validation_value(
                    self.permission_mode,
                    &self.cwd,
                    &self.permission_sandbox_settings,
                );
                if json_output {
                    return self.print_value("permissions", validation, json_output);
                }
                return self.print_text(
                    &format_permission_sandbox_validation(&validation),
                    json_output,
                );
            }
            PermissionCommandRoute::SetProtectedPatterns(protected_patterns) => {
                self.permission_sandbox_settings.protected_patterns = protected_patterns;
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: protected patterns set to {}",
                        format_protected_patterns_label(
                            &self.permission_sandbox_settings.protected_patterns
                        )
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::SetSandboxInternet(allowed) => {
                self.permission_sandbox_settings.allow_internet = allowed;
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: sandbox internet {}",
                        if allowed { "allowed" } else { "blocked" }
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::SetSandboxSsh(allowed) => {
                self.permission_sandbox_settings.allow_ssh = allowed;
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: sandbox ssh {}",
                        if allowed { "allowed" } else { "blocked" }
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::SetSandboxRootsHere => {
                apply_permission_sandbox_root_preset(
                    &mut self.permission_sandbox_settings,
                    PermissionSandboxRootPreset::Here,
                    &self.cwd,
                );
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: sandbox roots set to current workspace {}",
                        self.cwd
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::SetSandboxRootsDefault => {
                apply_permission_sandbox_root_preset(
                    &mut self.permission_sandbox_settings,
                    PermissionSandboxRootPreset::Default,
                    &self.cwd,
                );
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    "permissions: sandbox roots reset to default fallback behavior",
                    json_output,
                );
            }
            PermissionCommandRoute::SetSandboxProjectRoots(roots) => {
                self.permission_sandbox_settings.project_roots = roots;
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: sandbox project roots set to {}",
                        format_sandbox_roots_label(
                            &self.permission_sandbox_settings.project_roots,
                            "default"
                        )
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::SetSandboxReadableRoots(roots) => {
                self.permission_sandbox_settings.readable_roots = roots;
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: sandbox readable roots set to {}",
                        format_sandbox_roots_label(
                            &self.permission_sandbox_settings.readable_roots,
                            "project roots"
                        )
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::SetSandboxWritableRoots(roots) => {
                self.permission_sandbox_settings.writable_roots = roots;
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format!(
                        "permissions: sandbox writable roots set to {}",
                        format_sandbox_roots_label(
                            &self.permission_sandbox_settings.writable_roots,
                            "project roots"
                        )
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::EditSandboxRoots { kind, edit, roots } => {
                let (label, fallback) = permission_sandbox_root_list_labels(kind);
                let changed = apply_permission_sandbox_root_list_edit(
                    permission_sandbox_root_list_mut(&mut self.permission_sandbox_settings, kind),
                    edit,
                    &roots,
                );
                save_permission_sandbox_settings(
                    &self.role_profile_path,
                    &self.permission_sandbox_settings,
                )?;
                if json_output {
                    return self.print_value(
                        "permissions",
                        json!({
                            "changed": changed,
                            "sandboxSettings": permission_sandbox_settings_json(
                                &self.permission_sandbox_settings
                            )
                        }),
                        json_output,
                    );
                }
                let roots_label = format_sandbox_roots_label(
                    permission_sandbox_root_list_mut(&mut self.permission_sandbox_settings, kind),
                    fallback,
                );
                return self.print_text(
                    &format!(
                        "permissions: sandbox {label} roots {} {}; now {}",
                        match edit {
                            PermissionSandboxRootListEdit::Add => "added",
                            PermissionSandboxRootListEdit::Remove => "removed",
                        },
                        format_sandbox_roots_label(&roots, "nothing"),
                        roots_label
                    ),
                    json_output,
                );
            }
            PermissionCommandRoute::SetMode(mode) => {
                save_permission_mode_setting(&self.role_profile_path, mode)?;
                self.permission_mode = mode;
                self.permission_mode_source = "session/settings".to_string();
                if self.inline_setting {
                    return Ok(());
                }
            }
        }
        let sandbox = self.rpc.request("sandbox/status", json!({}))?;
        if json_output {
            self.print_value(
                "permissions",
                json!({
                    "mode": self.permission_mode,
                    "source": self.permission_mode_source.as_str(),
                    "policy": sandbox_policy_json_with_settings(
                        self.permission_mode,
                        &self.cwd,
                        &self.permission_sandbox_settings,
                    ),
                    "reviewSettings": self.permission_review_settings,
                    "sandboxSettings": permission_sandbox_settings_json(
                        &self.permission_sandbox_settings
                    ),
                    "sandbox": sandbox,
                }),
                json_output,
            )?;
        } else {
            let rendered = format!(
                "permissions: {} (source: {})\npolicy: filesystem={}, network={}\nreviewer: timeout={}s, model={}\nsandbox flags: internet={}, ssh={}\nsandbox roots: project={}, read={}, write={}\nprotected patterns: {}\nsandbox: {}",
                self.permission_mode.as_str(),
                self.permission_mode_source,
                filesystem_policy_for_mode(self.permission_mode),
                network_policy_label_for_settings(
                    self.permission_mode,
                    &self.permission_sandbox_settings
                ),
                self.permission_review_settings.timeout_ms / 1_000,
                self.permission_review_settings
                    .reviewer_model
                    .as_deref()
                    .unwrap_or("auto"),
                format_sandbox_flag_label(self.permission_sandbox_settings.allow_internet),
                format_sandbox_flag_label(self.permission_sandbox_settings.allow_ssh),
                format_sandbox_roots_label(
                    &self.permission_sandbox_settings.project_roots,
                    "default"
                ),
                format_sandbox_roots_label(
                    &self.permission_sandbox_settings.readable_roots,
                    "project roots"
                ),
                format_sandbox_roots_label(
                    &self.permission_sandbox_settings.writable_roots,
                    "project roots"
                ),
                format_protected_patterns_label(
                    &self.permission_sandbox_settings.protected_patterns
                ),
                sandbox
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("status unavailable")
            );
            self.print_text(&rendered, json_output)?;
        }
        Ok(())
    }

    pub(super) fn mcp_list_value(&mut self) -> Result<Value, String> {
        self.rpc
            .request("mcp/list", json!({ "threadId": self.thread_id }))
    }

    pub(super) fn update_mcp_summary(&mut self, value: &Value) {
        self.mcp_summary = Some(format_mcp_status_summary(value));
        self.sync_ui_docks();
    }

    pub(super) fn handle_mcp_action(
        &mut self,
        action: &str,
        server_id: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let method = match action {
            "connect" => "mcp/connect",
            "test" => "mcp/test",
            "reload" => "mcp/reload",
            "auth" => "mcp/auth",
            _ => return self.print_text(mcp_command_usage(), json_output),
        };
        let value = self.rpc.request(
            method,
            json!({
                "threadId": self.thread_id,
                "serverId": server_id,
            }),
        )?;
        if json_output {
            return self.print_value("mcp", value, json_output);
        }
        let listed = self.mcp_list_value()?;
        self.update_mcp_summary(&listed);
        let mut rendered = format_mcp_action_result(action, server_id, &value);
        let status = format_mcp_status_list(&listed);
        if !status.trim().is_empty() {
            rendered.push('\n');
            rendered.push_str(&status);
        }
        self.print_text(&rendered, json_output)
    }

    pub(super) fn handle_mcp_resources(
        &mut self,
        server_id: &str,
        cursor: Option<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        let value = self.rpc.request(
            "mcp/resources/list",
            mcp_list_request_params_json(&self.thread_id, server_id, cursor),
        )?;
        if json_output {
            self.print_value("mcp-resources", value, json_output)
        } else {
            self.print_text(&format_mcp_resources_list(&value), json_output)
        }
    }

    pub(super) fn handle_mcp_resource_templates(
        &mut self,
        server_id: &str,
        cursor: Option<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        let value = self.rpc.request(
            "mcp/resources/templates/list",
            mcp_list_request_params_json(&self.thread_id, server_id, cursor),
        )?;
        if json_output {
            self.print_value("mcp-resource-templates", value, json_output)
        } else {
            self.print_text(&format_mcp_resource_templates_list(&value), json_output)
        }
    }

    pub(super) fn handle_mcp_prompts(
        &mut self,
        server_id: &str,
        cursor: Option<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        let value = self.rpc.request(
            "mcp/prompts/list",
            mcp_list_request_params_json(&self.thread_id, server_id, cursor),
        )?;
        if json_output {
            self.print_value("mcp-prompts", value, json_output)
        } else {
            self.print_text(&format_mcp_prompts_list(&value), json_output)
        }
    }

    pub(super) fn handle_mcp_prompt_get(
        &mut self,
        server_id: &str,
        name: &str,
        rest: &[&str],
        json_output: bool,
    ) -> Result<(), String> {
        let arguments = parse_mcp_prompt_arguments(rest)?;
        let value = self.rpc.request(
            "mcp/prompts/get",
            json!({
                "threadId": self.thread_id,
                "serverId": server_id,
                "name": name,
                "arguments": arguments,
            }),
        )?;
        if json_output {
            self.print_value("mcp-prompt", value, json_output)
        } else {
            self.print_text(&format_mcp_prompt_get_result(&value), json_output)
        }
    }

    pub(super) fn handle_mcp_resource_read(
        &mut self,
        server_id: &str,
        uri: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let value = self.rpc.request(
            "mcp/resources/read",
            json!({
                "threadId": self.thread_id,
                "serverId": server_id,
                "uri": uri,
            }),
        )?;
        if json_output {
            self.print_value("mcp-resource", value, json_output)
        } else {
            self.print_text(&format_mcp_resource_read_result(&value), json_output)
        }
    }

    pub(super) fn handle_mcp_resource_subscription(
        &mut self,
        action: &str,
        server_id: &str,
        uri: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let method = match action {
            "subscribe" => "mcp/resources/subscribe",
            "unsubscribe" => "mcp/resources/unsubscribe",
            _ => return self.print_text(mcp_command_usage(), json_output),
        };
        let value = self.rpc.request(
            method,
            json!({
                "threadId": self.thread_id,
                "serverId": server_id,
                "uri": uri,
            }),
        )?;
        if json_output {
            self.print_value("mcp-resource-subscription", value, json_output)
        } else {
            self.print_text(
                &format_mcp_resource_subscription_result(action, &value),
                json_output,
            )
        }
    }

    pub(super) fn handle_plugin_mcp_trust(
        &mut self,
        plugin_id: &str,
        server_id: &str,
        enabled: bool,
        trusted: bool,
        json_output: bool,
    ) -> Result<(), String> {
        let value = self.rpc.request(
            "plugin/mcp/trust",
            json!({
                "threadId": self.thread_id,
                "pluginId": plugin_id,
                "serverId": server_id,
                "enabled": enabled,
                "trusted": trusted,
            }),
        )?;
        if json_output {
            return self.print_value("mcp", value, json_output);
        }
        self.update_mcp_summary(&value);
        let action = if enabled && trusted {
            "trust-plugin"
        } else {
            "disable-plugin"
        };
        let mut rendered = format!("mcp {action} {plugin_id}/{server_id}: ok");
        let status = format_mcp_status_list(&value);
        if !status.trim().is_empty() {
            rendered.push('\n');
            rendered.push_str(&status);
        }
        self.print_text(&rendered, json_output)
    }

    pub(super) fn handle_mcp_command(
        &mut self,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] | ["list"] | ["status"] => {
                let value = self.mcp_list_value()?;
                self.update_mcp_summary(&value);
                if json_output {
                    self.print_value("mcp", value, json_output)
                } else {
                    self.print_text(&format_mcp_status_list(&value), json_output)
                }
            }
            [action @ ("connect" | "test" | "reload" | "auth"), server_id] => {
                self.handle_mcp_action(action, server_id, json_output)
            }
            ["trust", id] => {
                let listed = self.mcp_list_value()?;
                let item = listed["items"]
                    .as_array()
                    .and_then(|items| items.iter().find(|s| s["id"] == *id))
                    .ok_or("Unknown MCP server. Use /mcp list.")?;
                let source = match item["source"].as_str() {
                    Some("project") => "the project .mcp.json",
                    Some("user") => "OPPI_HOME/mcp.json",
                    Some("cli") => "the file listed in OPPI_MCP_CONFIG",
                    Some("plugin") => {
                        return Err("Use /mcp trust-plugin <plugin-id> <server-id>.".into());
                    }
                    _ => return Err("This server is controlled by the runtime.".into()),
                };
                let transport = &item["transport"];
                let risk = match transport["kind"].as_str() {
                    Some("stdio") => {
                        let program = transport["command"]
                            .as_str()
                            .and_then(|path| Path::new(path).file_name()?.to_str())
                            .unwrap_or("command");
                        format!(
                            "The command {program} runs with your permissions and can read local files. Check each environment reference."
                        )
                    }
                    Some("streamableHttp") => {
                        let origin = transport["endpoint"]
                            .as_str()
                            .and_then(|s| {
                                ureq::get(s)
                                    .request_url()
                                    .ok()
                                    .map(|u| format!("{}://{}", u.scheme(), u.host()))
                            })
                            .ok_or("Invalid HTTP endpoint.")?;
                        let key = transport["authRef"]
                            .as_str()
                            .and_then(|s| s.strip_prefix("env:"))
                            .filter(|v| {
                                !v.is_empty()
                                    && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                            })
                            .ok_or("Use an env:VARIABLE authRef.")?;
                        format!(
                            "{origin} will receive the token from {key}, requests and tool arguments."
                        )
                    }
                    _ => return Err("This server has no supported transport.".into()),
                };
                self.print_text(&format!("Review {id} in {source}, including all arguments and credentials. {risk}\nTo trust this configuration for this thread until restart, run /mcp trust {id} --yes. Then use /mcp connect {id}."),json_output)
            }
            ["trust", id, "--yes"] | ["disable", id] => {
                let trust = args[0] == "trust";
                if trust && (self.permission_mode == PermissionMode::ReadOnly || self.plan.active())
                {
                    return Err("MCP trust changes are blocked in read-only and plan modes.".into());
                }
                let method = if trust { "mcp/trust" } else { "mcp/disable" };
                let value = self
                    .rpc
                    .request(method, json!({"threadId":self.thread_id,"serverId":id}))?;
                self.update_mcp_summary(&value);
                let message = if trust {
                    format!("Trusted {id} for this thread until restart. Use /mcp connect {id}.")
                } else {
                    format!("Disabled {id} and cleared its session trust.")
                };
                self.print_text(&message, json_output)
            }
            [
                cmd @ ("resources" | "templates" | "prompts"),
                server_id,
                rest @ ..,
            ] => {
                let cursor = parse_mcp_list_cursor_arg(cmd, rest)?;
                match *cmd {
                    "resources" => {
                        self.handle_mcp_resources(server_id, cursor.as_deref(), json_output)
                    }
                    "templates" => self.handle_mcp_resource_templates(
                        server_id,
                        cursor.as_deref(),
                        json_output,
                    ),
                    _ => self.handle_mcp_prompts(server_id, cursor.as_deref(), json_output),
                }
            }
            ["prompt", server_id, name, rest @ ..] => {
                self.handle_mcp_prompt_get(server_id, name, rest, json_output)
            }
            ["read", server_id, uri @ ..] if !uri.is_empty() => {
                let uri = uri.join(" ");
                self.handle_mcp_resource_read(server_id, &uri, json_output)
            }
            [action @ ("subscribe" | "unsubscribe"), server_id, uri @ ..] if !uri.is_empty() => {
                let uri = uri.join(" ");
                self.handle_mcp_resource_subscription(action, server_id, &uri, json_output)
            }
            ["trust-plugin", plugin_id, server_id] => {
                self.handle_plugin_mcp_trust(plugin_id, server_id, true, true, json_output)
            }
            ["disable-plugin", plugin_id, server_id] => {
                self.handle_plugin_mcp_trust(plugin_id, server_id, false, false, json_output)
            }
            ["help"] | ["--help"] | ["-h"] => self.print_text(mcp_command_usage(), json_output),
            _ => self.print_text(mcp_command_usage(), json_output),
        }
    }

    pub(super) fn handle_memory_command(
        &mut self,
        provider: &ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] | ["status"] => {
                let value = self
                    .rpc
                    .request("memory/status", json!({"threadId":self.thread_id}))?;
                if json_output {
                    self.print_value(
                        "memory",
                        json!({ "runtime": value, "settings": memory_settings_json(&self.memory_settings) }),
                        json_output,
                    )
                } else {
                    let rendered = format!(
                        "{}\n{}",
                        format_memory_status_summary(&value),
                        format_memory_settings_status(&self.memory_settings)
                    );
                    self.print_text(&rendered, json_output)
                }
            }
            ["list"] | ["memories"] => self.handle_memory_list(false, false, json_output),
            ["list", "pinned"] | ["memories", "pinned"] => {
                self.handle_memory_list(false, true, json_output)
            }
            ["list", "all"] | ["memories", "all"] => {
                self.handle_memory_list(true, false, json_output)
            }
            ["jobs"] | ["queue"] => self.handle_memory_jobs(false, json_output),
            ["jobs", "all"] | ["queue", "all"] => self.handle_memory_jobs(true, json_output),
            ["jobs", "cancel", id] | ["queue", "cancel", id] => {
                self.handle_memory_job_cancel(id, json_output)
            }
            ["forget", id, "--yes"] | ["delete", id, "--yes"] => {
                self.handle_memory_forget(id, json_output)
            }
            ["forget", id] | ["delete", id] => self.print_text(
                &format!(
                    "Forgetting a memory requires explicit confirmation: /memory forget {id} --yes"
                ),
                json_output,
            ),
            ["pin", id, "--yes"] => self.handle_memory_pin(id, true, json_output),
            ["unpin", id, "--yes"] => self.handle_memory_pin(id, false, json_output),
            ["pin", id] => self.print_text(
                &format!("Pinning a memory requires explicit confirmation: /memory pin {id} --yes"),
                json_output,
            ),
            ["unpin", id] => self.print_text(
                &format!(
                    "Unpinning a memory requires explicit confirmation: /memory unpin {id} --yes"
                ),
                json_output,
            ),
            ["dashboard"] => self.handle_memory_dashboard(json_output),
            ["settings"] => self.handle_memory_control("settings", false, json_output),
            ["maintain"]
            | ["maintenance"]
            | ["maintenance", "dry-run"]
            | ["maintain", "dry-run"] => {
                self.handle_memory_control("maintenance", false, json_output)
            }
            ["maintenance", "apply"] | ["maintain", "apply"] => {
                self.handle_memory_control("maintenance", true, json_output)
            }
            ["compaction", rest @ ..] | ["compact-settings", rest @ ..] => {
                self.handle_compaction_command(provider, &rest.join(" "), json_output)
            }
            ["compact", rest @ ..] => self.handle_memory_compact(rest, json_output),
            _ => self.apply_memory_setting(&args.join(" "), json_output),
        }
    }

    /// The command line and both terminal renderers use the same validated settings routes.
    /// Only publish preferences after the file is saved, so failed edits leave the UI intact.
    fn apply_memory_setting(&mut self, args: &str, json_output: bool) -> Result<(), String> {
        use MemorySettingsCommandRoute::*;
        let route = memory_settings_command_route(args)?;
        let mut next = self.memory_settings.clone();
        let enabled_update = if let SetEnabled(on) = route {
            Some(on)
        } else {
            None
        };
        let mut runtime = None;
        let mut reset_timer = false;
        let label = match route {
            Status => return self.print_text(memory_settings_usage(), json_output),
            InstallHoppi(false) => {
                return self.print_text(
                    &format!(
                        "Install {} with npm? Run /memory install-hoppi --yes to approve.",
                        hoppi_package_spec()
                    ),
                    json_output,
                );
            }
            InstallHoppi(true) => {
                let message = install_hoppi_package()?;
                return self.print_text(&message, json_output);
            }
            RunSync(direction) => return self.handle_memory_sync(direction, json_output),
            SetEnabled(on) => {
                next.enabled = on;
                reset_timer = true;
                format!("project memory {}", enabled_label(on))
            }
            SetStartupRecall(on) => {
                next.startup_recall = on;
                format!("startup recall {}", enabled_label(on))
            }
            SetTaskStartRecall(on) => {
                next.task_start_recall = on;
                format!("task-start recall {}", enabled_label(on))
            }
            SetTurnSummaries(on) => {
                next.turn_summaries = on;
                format!("turn summaries {}", enabled_label(on))
            }
            SetIdleConsolidation(on) => {
                next.idle_consolidation = on;
                format!("idle consolidation {}", enabled_label(on))
            }
            SetAgentModel(value) => {
                next.agent_model = value.into();
                format!("agent model {value}")
            }
            SetDeepModel(value) => {
                next.deep_model = value.into();
                format!("deep model {value}")
            }
            SetHoppiInstallOffer(value) => {
                next.hoppi_install_offer = value.into();
                format!("install offer {value}")
            }
            SetSyncEnabled(on) => {
                next.sync_enabled = on;
                reset_timer = true;
                format!("sync {}", enabled_label(on))
            }
            SetSyncRepoPath(value) => {
                next.sync_repo_path = value;
                "sync folder updated".into()
            }
            SetSyncRepoUrl(value) => {
                next.sync_repo_url = value;
                "sync remote updated".into()
            }
            SetSyncPullOnStartup(on) => {
                next.sync_pull_on_startup = on;
                format!("startup pull {}", enabled_label(on))
            }
            SetSyncPushOnExit(on) => {
                next.sync_push_on_exit = on;
                format!("exit push {}", enabled_label(on))
            }
            SetSyncBackground(value) => {
                next.sync_background = value.into();
                reset_timer = true;
                format!("background sync {value}")
            }
            SetSyncEncryption {
                encryption,
                passphrase_source,
            } => {
                next.sync_encryption = encryption.into();
                next.sync_passphrase_source = passphrase_source.into();
                format!("sync encryption {encryption}")
            }
            SetSyncPassphraseEnv(value) => {
                next.sync_encryption = "passphrase".into();
                next.sync_passphrase_source = "env".into();
                next.sync_passphrase_env = value;
                "sync passphrase variable updated".into()
            }
            SetSyncPassphraseFile(value) => {
                if value.is_some() {
                    next.sync_encryption = "passphrase".into();
                    next.sync_passphrase_source = "file".into();
                }
                next.sync_passphrase_file = value;
                "sync passphrase file updated".into()
            }
            SetSyncConflictMode(value) => {
                next.sync_conflict_mode = value.into();
                format!("sync conflicts {value}")
            }
        };
        save_memory_settings(&self.role_profile_path, &next)?;
        self.memory_settings = next;
        if reset_timer {
            self.reset_hoppi_background_sync_timer();
        }
        if let Some(enabled) = enabled_update {
            runtime = Some(self.sync_memory_enabled(enabled)?);
        }
        if json_output {
            let mut result = json!({ "settings": memory_settings_json(&self.memory_settings) });
            if let Some(value) = runtime {
                result["runtime"] = value;
            }
            self.print_value("memory", result, true)
        } else {
            self.print_text(&format!("memory: {label}"), false)
        }
    }

    pub(super) fn sync_memory_enabled(&mut self, enabled: bool) -> Result<Value, String> {
        let status = MemoryStatus {
            enabled,
            backend: if enabled { "client" } else { "none" }.into(),
            scope: "project".into(),
            ..MemoryStatus::default()
        };
        let result = self
            .rpc
            .request(
                "memory/set",
                json!({
                    "threadId": self.thread_id, "status": status
                }),
            )
            .map_err(|error| format!("Preference saved. Runtime update failed — {error}"))?;
        self.memory_status = Some(status);
        self.memory_settings.enabled = enabled;
        self.reset_hoppi_background_sync_timer();
        Ok(result)
    }

    pub(super) fn handle_memory_compact(
        &mut self,
        rest: &[&str],
        json_output: bool,
    ) -> Result<(), String> {
        let summary = memory_compact_summary_arg(rest);
        let value = self.rpc.request(
            "memory/compact",
            json!({ "threadId": self.thread_id, "summary": summary }),
        )?;
        self.print_value("memoryCompact", value, json_output)
    }

    pub(super) fn handle_memory_dashboard(&mut self, json_output: bool) -> Result<(), String> {
        let params =
            memory_backend_dashboard_params_from_settings(&self.memory_settings, &self.thread_id)?;
        let value = self.request_memory_backend_normalized("memory/backend/dashboard", params)?;
        if json_output {
            self.print_value("memoryDashboard", value, json_output)
        } else if workspace::hindsight::selected() && self.terminal_ui_active {
            let url = value["url"]
                .as_str()
                .ok_or("Hindsight did not return a local dashboard URL.")?;
            match open_hoppi_visualizer(url) {
                Ok(()) => self.print_text(
                    "Opened Hoppi. Keep this OPPi session running while you use the map.",
                    false,
                ),
                Err(message) => self.print_text(
                    &format!(
                        "{message} Open this local link privately while OPPi is running.\n{url}"
                    ),
                    false,
                ),
            }
        } else {
            let rendered = format_memory_dashboard(&value);
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn handle_memory_list(
        &mut self,
        include_superseded: bool,
        pinned_only: bool,
        json_output: bool,
    ) -> Result<(), String> {
        let params = memory_backend_list_params_from_settings(
            &self.memory_settings,
            &self.thread_id,
            include_superseded,
            pinned_only,
            Some(50),
        )?;
        let value = self.request_memory_backend_normalized("memory/backend/list", params)?;
        if json_output {
            self.print_value("memoryList", value, json_output)
        } else {
            let rendered = format_memory_list(&value);
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn handle_memory_jobs(
        &mut self,
        include_finished: bool,
        json_output: bool,
    ) -> Result<(), String> {
        let value = self.memory_jobs_list(include_finished)?;
        if json_output {
            self.print_value("memoryJobs", value, json_output)
        } else {
            let rendered = format_memory_jobs(&value);
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn handle_memory_job_cancel(
        &mut self,
        id: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let id = id.trim();
        if id.is_empty() {
            return Err(memory_settings_usage().to_string());
        }
        let value = self.rpc.request(
            "memory/jobs/cancel",
            json!({
                "threadId": self.thread_id,
                "jobId": id,
                "reason": "user requested cancellation from native shell"
            }),
        )?;
        if json_output {
            self.print_value("memoryJobs", value, json_output)
        } else {
            let rendered = format_memory_jobs(&value);
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn handle_memory_forget(
        &mut self,
        id: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let params =
            memory_backend_forget_params_from_settings(&self.memory_settings, &self.thread_id, id)?;
        let value = self.request_memory_backend_normalized("memory/backend/forget", params)?;
        if json_output {
            self.print_value("memoryForget", value, json_output)
        } else {
            let rendered = format_memory_forget(&value);
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn handle_memory_pin(
        &mut self,
        id: &str,
        pinned: bool,
        json_output: bool,
    ) -> Result<(), String> {
        let params = memory_backend_pin_params_from_settings(
            &self.memory_settings,
            &self.thread_id,
            id,
            pinned,
        )?;
        let value = self.request_memory_backend_normalized("memory/backend/pin", params)?;
        if json_output {
            self.print_value("memoryPin", value, json_output)
        } else {
            let rendered = format_memory_pin(&value);
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn run_hoppi_sync_with_job_reporting(
        &mut self,
        direction: HoppiSyncDirection,
        reason: &str,
    ) -> Result<HoppiSyncRunResult, String> {
        let invocation =
            hoppi_sync_display_invocation_from_settings(&self.memory_settings, direction, reason)?;
        let params = memory_backend_sync_params_from_settings(
            &self.memory_settings,
            &self.thread_id,
            direction,
            reason,
        )?;
        let value = self.request_memory_backend_normalized("memory/backend/sync", params)?;
        let result = hoppi_sync_result_from_value(&value);
        Ok(HoppiSyncRunResult { invocation, result })
    }

    pub(super) fn handle_memory_sync(
        &mut self,
        direction: HoppiSyncDirection,
        json_output: bool,
    ) -> Result<(), String> {
        let run = self.run_hoppi_sync_with_job_reporting(direction, "manual")?;
        if json_output {
            return self.print_value(
                "memorySync",
                json!({
                    "summary": format_hoppi_sync_report(direction, &run.result),
                    "direction": direction.as_str(),
                    "repoPath": format_path_for_display(&run.invocation.repo_path),
                    "remote": sync_remote_display(run.invocation.remote.as_deref()),
                    "result": hoppi_sync_result_json(&run.result),
                }),
                json_output,
            );
        }
        self.print_text(
            &format_hoppi_sync_report(direction, &run.result),
            json_output,
        )
    }

    pub(super) fn handle_memory_maintenance(
        &mut self,
        dry_run: bool,
        json_output: bool,
    ) -> Result<(), String> {
        let params = memory_backend_consolidate_params_from_settings(
            &self.memory_settings,
            &self.thread_id,
            dry_run,
        )?;
        let value = self.request_memory_backend_normalized("memory/backend/consolidate", params)?;
        if json_output {
            self.print_value("memoryConsolidate", value, json_output)
        } else {
            let rendered = format_memory_consolidate(&value);
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn request_memory_backend_normalized(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let value = self.rpc.request(method, params)?;
        let normalized = memory_backend_normalized_value(value, method)?;
        self.memory_failure = None;
        self.record_memory_status_from_value(&normalized);
        Ok(normalized)
    }

    pub(super) fn record_memory_status_from_value(&mut self, value: &Value) {
        if let Some(status) = value
            .get("status")
            .cloned()
            .and_then(|status| serde_json::from_value::<MemoryStatus>(status).ok())
        {
            self.memory_status = Some(status);
            self.sync_ui_docks();
        }
    }

    pub(super) fn record_memory_job_update(&mut self, params: Value) {
        if let Ok(value) = self.rpc.request("memory/jobs/update", params)
            && let Some(status) = value
                .get("status")
                .cloned()
                .and_then(|status| serde_json::from_value::<MemoryStatus>(status).ok())
        {
            self.memory_status = Some(status);
            self.sync_ui_docks();
        }
    }

    pub(super) fn mark_hoppi_memory_dirty(&mut self) {
        self.hoppi_dirty_version = self.hoppi_dirty_version.saturating_add(1);
        self.hoppi_dirty_at = Some(Instant::now());
    }

    pub(super) fn mark_hoppi_memory_consolidated(&mut self) {
        self.hoppi_consolidated_version = self.hoppi_dirty_version;
    }

    pub(super) fn maybe_drain_memory_jobs(&mut self, json_output: bool) -> Result<(), String> {
        match self.wait_for_memory_jobs_idle(HOPPI_MEMORY_DRAIN_TIMEOUT) {
            Ok(None) => Ok(()),
            Ok(Some(message)) => self.print_text(&message, json_output),
            Err(error) => self.print_text(&format!("memory: drain skipped: {error}"), json_output),
        }
    }

    pub(super) fn wait_for_memory_jobs_idle(
        &mut self,
        timeout: Duration,
    ) -> Result<Option<String>, String> {
        let started = Instant::now();
        let mut last = self.memory_jobs_list(false)?;
        loop {
            if memory_jobs_active_count(&last) == 0 {
                return Ok(None);
            }
            if started.elapsed() >= timeout {
                return Ok(Some(format_memory_drain_timeout(&last, timeout)));
            }
            std::thread::sleep(HOPPI_MEMORY_DRAIN_POLL);
            last = self.memory_jobs_list(false)?;
        }
    }

    pub(super) fn memory_jobs_list(&mut self, include_finished: bool) -> Result<Value, String> {
        self.rpc.request(
            "memory/jobs/list",
            json!({
                "threadId": self.thread_id,
                "includeFinished": include_finished,
                "limit": 50
            }),
        )
    }

    pub(super) fn handle_memory_control(
        &mut self,
        action: &str,
        apply: bool,
        json_output: bool,
    ) -> Result<(), String> {
        let value = self.rpc.request(
            "memory/control",
            json!({ "threadId": self.thread_id, "action": action, "apply": apply }),
        )?;
        if json_output {
            self.print_value("memoryControl", value, json_output)
        } else {
            let rendered = format_memory_control(&value);
            self.print_text(&rendered, json_output)
        }
    }

    pub(super) fn handle_skills_command(
        &mut self,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        let route = skills_command_route(&args.join(" "))?;
        match route {
            SkillsCommandRoute::Status => {
                if json_output {
                    return self.print_value(
                        "skills",
                        json!({ "enableSkillCommands": self.enable_skill_commands }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format_skills_status(self.enable_skill_commands),
                    json_output,
                );
            }
            SkillsCommandRoute::SetCommands(enabled) => {
                self.enable_skill_commands = enabled;
                save_skill_commands_setting(&self.role_profile_path, enabled)?;
                if enabled && self.skill_command_cache.is_empty() {
                    self.refresh_skill_command_cache();
                }
                if json_output {
                    return self.print_value(
                        "skills",
                        json!({ "enableSkillCommands": self.enable_skill_commands }),
                        json_output,
                    );
                }
                return self.print_text(
                    &format_skills_status(self.enable_skill_commands),
                    json_output,
                );
            }
            SkillsCommandRoute::List => {}
        }
        let value = self
            .rpc
            .request("skills/list", json!({ "threadId": self.thread_id }))?;
        let result: RuntimeListResult<ResolvedSkill> = serde_json::from_value(value.clone())
            .map_err(|error| format!("decode skills/list result: {error}"))?;
        self.skill_command_cache = result.items.clone();
        if json_output {
            let mut value = value;
            value["enableSkillCommands"] = json!(self.enable_skill_commands);
            return self.print_value("skills", value, json_output);
        }
        if result.items.is_empty() {
            return self.print_text("no skills discovered", json_output);
        }
        let mut rendered = format!(
            "skills (active definitions; project > user > built-in):\n{}",
            format_skills_status(self.enable_skill_commands)
        );
        for item in result.items {
            let name = item.active.name;
            let source = skill_source_label(item.active.source);
            let description = item.active.description;
            let shadowed = item.shadowed.len();
            rendered.push_str(&format!("\n- {name} [{source}]: {description}"));
            if shadowed > 0 {
                rendered.push_str(&format!(
                    "\n  shadows {shadowed} lower-priority definition(s)"
                ));
            }
        }
        self.print_text(&rendered, json_output)
    }

    pub(super) fn handle_prompt_templates_command(
        &mut self,
        json_output: bool,
    ) -> Result<(), String> {
        let value = self.rpc.request(
            "prompt-template/list",
            json!({ "threadId": self.thread_id }),
        )?;
        if json_output {
            return self.print_value("prompts", value, json_output);
        }
        self.print_text(&format_prompt_templates(&value), json_output)
    }

    pub(super) fn handle_graphify_command(
        &mut self,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] | ["status"] => {
                let status = graphify_status(&self.cwd);
                if json_output {
                    self.print_value("graphify", graphify_status_json(&status), json_output)
                } else {
                    self.print_text(&format_graphify_status(&status), json_output)
                }
            }
            ["install" | "setup"] => self.print_text(graphify_install_guidance(), json_output),
            ["commands" | "help"] => self.print_text(graphify_command_guidance(), json_output),
            _ => self.print_text("usage: /graphify [status|install|commands]", json_output),
        }
    }

    pub(super) fn handle_agents_command(
        &mut self,
        provider: &ProviderConfig,
        args: Vec<&str>,
        json_output: bool,
    ) -> Result<(), String> {
        let agent_dir = default_agent_dir();
        let route = parse_agents_route_parts(&args, Path::new(&self.cwd), &agent_dir)?;
        match route {
            AgentsRoute::List => {
                let value = self
                    .rpc
                    .request("agents/list", json!({ "threadId": self.thread_id }))?;
                if !json_output {
                    self.print_text(
                        &format!(
                            "agent dispatch profile: {}",
                            self.role_execution_profile("subagent", provider)
                        ),
                        json_output,
                    )?;
                }
                if json_output {
                    self.print_value("agents", value, json_output)
                } else {
                    let rendered = format_agents_list(&value)?;
                    self.print_text(&rendered, json_output)
                }
            }
            AgentsRoute::Show { name } => {
                let value = self.rpc.request(
                    "agents/show",
                    json!({ "threadId": self.thread_id, "name": name }),
                )?;
                if json_output {
                    self.print_value("agent", value, json_output)
                } else {
                    let resolved: ResolvedAgent = serde_json::from_value(value)
                        .map_err(|error| format!("decode agents/show: {error}"))?;
                    self.print_text(&format_agent_show(&resolved), json_output)
                }
            }
            AgentsRoute::Create {
                source,
                name,
                description,
            } => {
                let value = self.rpc.request(
                    "agents/create",
                    json!({
                        "threadId": self.thread_id,
                        "source": source,
                        "definition": {
                            "name": name,
                            "description": description,
                            "instructions": STARTER_AGENT_INSTRUCTIONS,
                        }
                    }),
                )?;
                if json_output {
                    self.print_value("agentCreate", value, json_output)
                } else {
                    let created: AgentDefinition = serde_json::from_value(value)
                        .map_err(|error| format!("decode agents/create: {error}"))?;
                    let path = created
                        .path
                        .as_deref()
                        .map(|path| format!(" at {path}"))
                        .unwrap_or_default();
                    self.print_text(
                        &format!("created agent {}{}", created.name, path),
                        json_output,
                    )
                }
            }
            AgentsRoute::Edit { name } => {
                let value = self.rpc.request(
                    "agents/show",
                    json!({ "threadId": self.thread_id, "name": name }),
                )?;
                let resolved: ResolvedAgent = serde_json::from_value(value)
                    .map_err(|error| format!("decode agents/show: {error}"))?;
                let agent = resolved.active;
                if agent.read_only || !agent_source_is_writable(agent.source) {
                    return self.print_text(
                        &format!("agent is read-only [{}]", agent_source_label(agent.source)),
                        json_output,
                    );
                }
                let Some(path) = agent.path.as_deref().filter(|path| !path.trim().is_empty())
                else {
                    return self.print_text("agent has no editable path", json_output);
                };
                if let Some(editor) = configured_agent_editor() {
                    launch_agent_editor(&editor, Path::new(path))?;
                    self.print_text(
                        &format!("opened agent {} in {}", agent.name, editor),
                        json_output,
                    )
                } else {
                    let markdown = oppi_agents::format_agent_markdown(&agent);
                    self.print_text(&format!("agent path: {path}\n\n{markdown}"), json_output)
                }
            }
            AgentsRoute::Delete { name, confirmed } => {
                if !confirmed {
                    return self.print_text(
                        &format!(
                            "Refusing to delete without confirmation. Run `/agents delete {name} --yes`."
                        ),
                        json_output,
                    );
                }
                let value = self.rpc.request(
                    "agents/show",
                    json!({ "threadId": self.thread_id, "name": name }),
                )?;
                let resolved: ResolvedAgent = serde_json::from_value(value)
                    .map_err(|error| format!("decode agents/show: {error}"))?;
                let source = resolved
                    .active
                    .source
                    .ok_or_else(|| format!("agent {} has no source", resolved.active.name))?;
                let value = self.rpc.request(
                    "agents/delete",
                    json!({
                        "threadId": self.thread_id,
                        "source": source,
                        "name": resolved.active.name,
                    }),
                )?;
                if json_output {
                    self.print_value("agentDelete", value, json_output)
                } else {
                    self.print_text(&format!("deleted agent {name}"), json_output)
                }
            }
            AgentsRoute::Dispatch { name, task } => {
                let role = "subagent";
                let promoted = complex_subagent_task(&task);
                let effective_provider =
                    self.provider_for_role_with_complexity(provider, Some(role), promoted);
                let model = current_provider_model(&effective_provider).map(str::to_string);
                let effort = match effective_provider {
                    ProviderConfig::OpenAiCompatible(config) => config.reasoning_effort,
                    ProviderConfig::Mock | ProviderConfig::Disconnected => None,
                };
                if !json_output {
                    let source = if self.role_models.contains_key(role) {
                        "profile"
                    } else if promoted {
                        "promoted"
                    } else if default_model_for_role(provider, role, false).is_some() {
                        "default"
                    } else {
                        "inherit"
                    };
                    self.print_text(
                        &format!(
                            "agent dispatch profile: role={role} model={} ({source}) effort={}",
                            model
                                .as_deref()
                                .map(display_model_id)
                                .unwrap_or("provider default"),
                            effort.as_deref().unwrap_or("off")
                        ),
                        json_output,
                    )?;
                }
                let value = self.rpc.request(
                    "agents/dispatch",
                    json!({
                        "threadId": self.thread_id,
                        "agentName": name,
                        "task": task,
                        "background": false,
                        "role": role,
                        "model": model,
                        "effort": effort,
                    }),
                )?;
                self.print_value("agentDispatch", value, json_output)
            }
            AgentsRoute::Poll { run_id } => {
                let value = self.rpc.request(
                    "agents/poll",
                    json!({ "threadId": self.thread_id, "runId": run_id }),
                )?;
                if json_output {
                    self.print_value("agentPoll", value, json_output)
                } else {
                    let result: AgentRunPollResult = serde_json::from_value(value)
                        .map_err(|error| format!("decode agents/poll: {error}"))?;
                    self.print_text(&format_agent_poll_result(&result), json_output)
                }
            }
            AgentsRoute::Block { run_id, reason } => {
                let value = self.rpc.request(
                    "agents/block",
                    json!({ "threadId": self.thread_id, "runId": run_id, "reason": reason }),
                )?;
                self.print_value("agentBlock", value, json_output)
            }
            AgentsRoute::Complete { run_id, output } => {
                let value = self.rpc.request(
                    "agents/complete",
                    json!({ "threadId": self.thread_id, "runId": run_id, "output": output }),
                )?;
                self.print_value("agentComplete", value, json_output)
            }
            AgentsRoute::Import(route) => {
                let raw = fs::read_to_string(&route.path).map_err(|error| {
                    format!("read agent markdown {}: {error}", route.path.display())
                })?;
                let agent = parse_agent_markdown(&raw, route.source)?;
                let value = self.rpc.request(
                    "agents/register",
                    json!({ "threadId": self.thread_id, "agent": agent }),
                )?;
                if json_output {
                    self.print_value(
                        "agentImport",
                        json!({ "path": route.path.display().to_string(), "source": route.source, "result": value }),
                        json_output,
                    )
                } else {
                    self.print_text(
                        &format!("imported agent markdown from {}", route.path.display()),
                        json_output,
                    )
                }
            }
            AgentsRoute::Export(route) => {
                let value = self
                    .rpc
                    .request("agents/list", json!({ "threadId": self.thread_id }))?;
                let agent = active_agent_from_list(value, &route.agent_name)?;
                let markdown = format_agent_markdown(&agent);
                if let Some(parent) = route.path.parent() {
                    fs::create_dir_all(parent).map_err(|error| {
                        format!("create agent markdown dir {}: {error}", parent.display())
                    })?;
                }
                fs::write(&route.path, markdown).map_err(|error| {
                    format!("write agent markdown {}: {error}", route.path.display())
                })?;
                if json_output {
                    self.print_value(
                        "agentExport",
                        json!({ "agent": route.agent_name, "path": route.path.display().to_string() }),
                        json_output,
                    )
                } else {
                    self.print_text(
                        &format!(
                            "exported agent {} to {}",
                            route.agent_name,
                            route.path.display()
                        ),
                        json_output,
                    )
                }
            }
        }
    }

    pub(super) fn handle_prompt_variant_command(
        &mut self,
        variant: &str,
        json_output: bool,
    ) -> Result<(), String> {
        if !variant.is_empty() {
            let normalized = normalize_prompt_variant(variant)
                .ok_or_else(|| "usage: /prompt-variant [off|a|b|caveman]".to_string())?;
            save_prompt_variant_setting(&self.role_profile_path, &normalized)?;
            self.prompt_variant = normalized;
        }
        self.print_text(
            &format!("prompt variant: {}", self.prompt_variant),
            json_output,
        )
    }

    pub(super) fn handle_theme_command(
        &mut self,
        theme: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let trimmed = theme.trim();
        if trimmed == "preview" || trimmed.starts_with("preview ") {
            let preview = trimmed.strip_prefix("preview").unwrap_or_default();
            return self.handle_theme_preview_command(preview.trim(), json_output);
        }
        if theme.trim().is_empty() {
            let list = self
                .rpc
                .request("theme/list", json!({ "threadId": self.thread_id }))?;
            let rendered =
                format_theme_status(&self.theme, self.loaded_theme.as_ref(), Some(&list));
            return self.print_text(&rendered, json_output);
        }
        if !theme.is_empty() {
            let selection = if theme_preview_index_arg(trimmed) {
                let list = self
                    .rpc
                    .request("theme/list", json!({ "threadId": self.thread_id }))?;
                theme_preview_index_selection(Some(&list), trimmed).ok_or_else(|| {
                    format!("theme index {trimmed} is out of range; run /theme preview")
                })?
            } else {
                trimmed.to_string()
            };
            if theme.trim().eq_ignore_ascii_case("reload") {
                if let Some(loaded) = load_theme_file()? {
                    self.apply_theme_selection(&loaded)?;
                }
            } else {
                if let Some(built_in) = normalize_theme_name(&selection) {
                    save_native_theme(&self.role_profile_path, &built_in)?;
                }
                self.apply_theme_selection(&selection)?;
            }
        }
        self.print_text(
            &format_theme_status(&self.theme, self.loaded_theme.as_ref(), None),
            json_output,
        )
    }

    pub(super) fn handle_theme_preview_command(
        &mut self,
        theme: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let theme = theme.trim();
        if theme.is_empty() {
            let list = self
                .rpc
                .request("theme/list", json!({ "threadId": self.thread_id }))?;
            return self.print_text(
                &format_theme_preview_index(&self.theme, Some(&list)),
                json_output,
            );
        }
        let theme = if theme_preview_index_arg(theme) {
            let list = self
                .rpc
                .request("theme/list", json!({ "threadId": self.thread_id }))?;
            theme_preview_index_selection(Some(&list), theme)
                .ok_or_else(|| format!("theme index {theme} is out of range; run /theme preview"))?
        } else {
            theme.to_string()
        };
        if let Some(normalized) = normalize_theme_name(&theme) {
            return self.print_text(
                &format_theme_preview_detail(&normalized, "builtIn", theme_tokens(&normalized)),
                json_output,
            );
        }
        let value = self.rpc.request(
            "theme/load",
            theme_load_params_json(&self.thread_id, &theme),
        )?;
        let loaded = loaded_shell_theme_from_load_result(&value, &theme)?;
        self.print_text(
            &format_theme_preview_detail(&loaded.name, &loaded.source, loaded.line_tokens),
            json_output,
        )
    }

    pub(super) fn apply_theme_selection(&mut self, theme: &str) -> Result<(), String> {
        if let Some(normalized) = normalize_theme_name(theme) {
            self.theme = normalized;
            self.loaded_theme = None;
            return Ok(());
        }
        let value = self
            .rpc
            .request("theme/load", theme_load_params_json(&self.thread_id, theme))?;
        let loaded = loaded_shell_theme_from_load_result(&value, theme)?;
        self.theme = loaded.name.clone();
        self.loaded_theme = Some(loaded);
        Ok(())
    }

    pub(super) fn prepare_and_run_command(
        &mut self,
        command: &str,
        args: &str,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        let role = role_for_command(command);
        let role_model = self.effective_model_for_role(role, provider);
        let role_effort = self.effective_effort_for_role(role, provider);
        let mut params = command_prepare_params_json(
            &self.thread_id,
            command,
            args,
            role,
            role_model,
            role_effort,
            prompt_variant_append(&self.prompt_variant),
        );
        if command == "/init"
            && let Some(existing) = project_instructions(&self.cwd)?
        {
            params["context"]["existingAgentsMd"] = json!(existing);
        }
        let prepared = self.rpc.request("command/prepare", params)?;
        let input = prepared["input"]
            .as_str()
            .ok_or_else(|| "command/prepare returned no input".to_string())?;
        let profile = command_profile(
            prepared["systemPromptProfile"].as_str(),
            &self.prompt_variant,
        );
        self.submit_command_turn(input, provider, json_output, role, profile.as_deref())
    }

    fn submit_command_turn(
        &mut self,
        prompt: &str,
        provider: &ProviderConfig,
        json_output: bool,
        role: &str,
        profile: Option<&str>,
    ) -> Result<(), String> {
        self.start_turn_for_role_with_system_append(
            prompt,
            provider,
            json_output,
            Some(role),
            profile.map(|text| ("OPPi command", text)),
        )?;
        if !self.terminal_ui_active {
            self.poll_until_turn_boundary(json_output)?;
        }
        Ok(())
    }

    pub(super) fn resolve_background_task_id(
        &mut self,
        requested: Option<&str>,
        running_only: bool,
    ) -> Result<String, String> {
        if let Some(task_id) = requested
            && !is_background_latest_alias(task_id)
        {
            return Ok(task_id.to_string());
        }
        let value = self.rpc.request("background/list", json!({}))?;
        select_background_task_id(&value, running_only).ok_or_else(|| {
            if running_only {
                "no running background task; pass an explicit task id or run /background list".to_string()
            } else {
                "no background tasks; background shell tasks are process-local and reset when the server restarts".to_string()
            }
        })
    }

    pub(super) fn print_background_read(
        &mut self,
        task_id: &str,
        max_bytes: usize,
        json: bool,
    ) -> Result<(), String> {
        let value = self.rpc.request(
            "background/read",
            json!({ "taskId": task_id, "maxBytes": max_bytes }),
        )?;
        self.background_summary = Some(background_summary_from_read(&value));
        self.sync_ui_docks();
        if json {
            self.print_value("backgroundRead", value, json)
        } else {
            let rendered = format_background_read(&value);
            self.print_text(&rendered, json)
        }
    }

    pub(super) fn print_background_kill(
        &mut self,
        task_id: &str,
        json: bool,
    ) -> Result<(), String> {
        let value = self
            .rpc
            .request("background/kill", json!({ "taskId": task_id }))?;
        self.background_summary = Some(background_summary_from_kill(&value));
        self.sync_ui_docks();
        if json {
            self.print_value("backgroundKill", value, json)
        } else {
            let rendered = format_background_kill(&value);
            self.print_text(&rendered, json)
        }
    }

    pub(super) fn handle_background_command(
        &mut self,
        args: Vec<&str>,
        json: bool,
    ) -> Result<(), String> {
        match args.as_slice() {
            [] | ["list"] => {
                let value = self.rpc.request("background/list", json!({}))?;
                self.background_summary = Some(background_summary_from_list(&value));
                self.sync_ui_docks();
                if json {
                    self.print_value("background", value, json)
                } else {
                    let rendered = format_background_list(&value);
                    self.print_text(&rendered, json)
                }
            }
            ["read"] => {
                let task_id = self.resolve_background_task_id(None, false)?;
                self.print_background_read(&task_id, 30_000, json)
            }
            ["read", task_id] => {
                let task_id = self.resolve_background_task_id(Some(task_id), false)?;
                self.print_background_read(&task_id, 30_000, json)
            }
            ["read", task_id, max_bytes] => {
                let max_bytes = max_bytes
                    .parse::<usize>()
                    .map_err(|error| format!("invalid max bytes: {error}"))?;
                let task_id = self.resolve_background_task_id(Some(task_id), false)?;
                self.print_background_read(&task_id, max_bytes, json)
            }
            ["kill"] => {
                let task_id = self.resolve_background_task_id(None, true)?;
                self.print_background_kill(&task_id, json)
            }
            ["kill", task_id] => {
                let task_id = self.resolve_background_task_id(Some(task_id), true)?;
                self.print_background_kill(&task_id, json)
            }
            _ => self.print_text(
                "usage: /background [list|read [task-id|latest] [max-bytes]|kill [task-id|latest]]",
                json,
            ),
        }
    }

    pub(super) fn handle_btw_command(
        &mut self,
        question: &str,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        if question.is_empty() {
            return self.print_text("usage: /btw <question>", json_output);
        }
        let value = self.rpc.request(
            "side-question/ask",
            side_question_request_params(
                &self.thread_id,
                question,
                provider,
                &self.cwd,
                self.permission_mode,
                &self.permission_sandbox_settings,
                &self.prompt_variant,
            )?,
        )?;
        if json_output {
            self.print_value("sideQuestion", value, json_output)
        } else {
            let rendered = format_side_question_result(&value)?;
            self.print_text(&rendered, json_output)
        }
    }

    fn resume_uses_direct_provider(&self, provider: &ProviderConfig) -> Result<bool, String> {
        let direct =
            self.active_turn_model_provider.is_some() || self.restored_turn_model.is_some();
        if matches!(provider, ProviderConfig::Disconnected) {
            return Err(DISCONNECTED.into());
        }
        if direct && matches!(provider, ProviderConfig::Mock) {
            return Err(
                "This turn needs its original provider. Reopen without --mock to continue."
                    .to_string(),
            );
        }
        Ok(direct)
    }

    pub(super) fn resume_pending_approval(
        &mut self,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        let pending = self
            .pending_approval
            .clone()
            .ok_or_else(|| "no pending approval".to_string())?;
        let approved_tool_call_ids = pending
            .tool_call_id
            .as_ref()
            .map(|id| vec![id.clone()])
            .unwrap_or_default();
        let turn_id = pending.turn_id.clone();
        let mut params = json!({
            "threadId": self.thread_id,
            "turnId": pending.turn_id,
            "executionMode": "background",
            "approvedToolCallIds": approved_tool_call_ids,
        });
        if self.resume_uses_direct_provider(provider)? {
            params["maxContinuations"] = json!(self.active_turn_continuations());
        } else {
            params["modelSteps"] = mock_model_steps_after_approval(pending.tool_call.as_ref());
        }
        self.rpc.request("turn/resume-agentic", params)?;
        self.pending_approval = None;
        self.active_turn_id = Some(turn_id.clone());
        self.begin_turn_progress_watchdog(&turn_id, Instant::now());
        self.emit_terminal_progress(true, json_output);
        self.print_status_text(&format!("approved {}", pending.request_id), json_output)?;
        if !self.terminal_ui_active {
            self.poll_until_turn_boundary(json_output)?;
        }
        Ok(())
    }

    pub(super) fn deny_pending_approval(&mut self, json_output: bool) -> Result<(), String> {
        let pending = self
            .pending_approval
            .as_ref()
            .ok_or_else(|| "no pending approval".to_string())?;
        self.rpc.request(
            "turn/interrupt",
            json!({
                "threadId": self.thread_id,
                "turnId": pending.turn_id,
                "reason": format!("approval denied: {}", pending.request_id),
            }),
        )?;
        let message = format!("denied {}", pending.request_id);
        self.pending_approval = None;
        if !self.terminal_ui_active {
            self.poll_turn_events(json_output)?;
        }
        self.print_status_text(&message, json_output)?;
        Ok(())
    }

    pub(super) fn answer_pending_question(
        &mut self,
        answer: &str,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        self.answer_pending_question_with_wait(
            answer,
            provider,
            json_output,
            !self.terminal_ui_active,
        )
    }

    pub(super) fn answer_pending_question_nonblocking(
        &mut self,
        answer: &str,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        self.answer_pending_question_with_wait(answer, provider, json_output, false)
    }

    fn answer_pending_question_with_wait(
        &mut self,
        answer: &str,
        provider: &ProviderConfig,
        json_output: bool,
        wait_for_boundary: bool,
    ) -> Result<(), String> {
        if answer.is_empty() {
            return Err("usage: /answer <text-or-option-id>".to_string());
        }
        let mut pending = self
            .pending_question
            .clone()
            .ok_or_else(|| "no pending ask_user question".to_string())?;
        let current = pending
            .current()
            .ok_or_else(|| "no unanswered question".to_string())?;
        let answer = ask_user_input_answer(current, answer)?;
        pending.answers.push(answer);
        if pending.current().is_some() {
            let prompt = pending.prompt();
            self.pending_question = Some(pending);
            self.sync_ui_docks();
            return self.print_text(&prompt, json_output);
        }
        self.resume_pending_question(pending, false, provider, json_output)?;
        self.print_status_text("answered pending question", json_output)?;
        if wait_for_boundary {
            let _ = self.poll_until_turn_boundary(json_output)?;
        }
        Ok(())
    }

    pub(super) fn resume_pending_question(
        &mut self,
        pending: PendingQuestion,
        timed_out: bool,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        let turn_id = pending.turn_id.clone();
        let mut params = json!({
            "threadId": self.thread_id,
            "turnId": pending.turn_id,
            "executionMode": "background",
            "askUserResponse": {
                "requestId": pending.request.id,
                "answers": pending.answers,
                "timedOut": timed_out,
            },
        });
        if self.resume_uses_direct_provider(provider)? {
            params["maxContinuations"] = json!(self.active_turn_continuations());
        } else {
            params["modelSteps"] = mock_model_steps_after_answer();
        }
        self.rpc.request("turn/resume-agentic", params)?;
        self.pending_question = None;
        self.active_turn_id = Some(turn_id.clone());
        self.begin_turn_progress_watchdog(&turn_id, Instant::now());
        self.emit_terminal_progress(true, json_output);
        Ok(())
    }

    pub(super) fn maybe_timeout_pending_question(
        &mut self,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<bool, String> {
        let expired = self
            .pending_question
            .as_ref()
            .and_then(|pending| pending.deadline_at)
            .is_some_and(|deadline| Instant::now() >= deadline);
        if !expired {
            return Ok(false);
        }
        let mut pending = self
            .pending_question
            .clone()
            .ok_or_else(|| "no pending ask_user question".to_string())?;
        let remaining = ask_user_timeout_answers(&pending.request)
            .into_iter()
            .skip(pending.answers.len());
        pending.answers.extend(remaining);
        self.resume_pending_question(pending, true, provider, json_output)?;
        self.print_status_text(
            "question timed out · used defaults for the remaining answers",
            json_output,
        )?;
        if !self.terminal_ui_active {
            self.poll_until_turn_boundary(json_output)?;
        }
        Ok(true)
    }

    fn begin_turn_progress_watchdog(&mut self, _turn_id: &str, now: Instant) {
        self.active_turn_last_event_at = Some(now);
        self.active_turn_last_notice_at = None;
        self.turn_no_progress_summary = None;
    }

    fn observe_turn_progress(&mut self, now: Instant) {
        if self.active_turn_id.is_some() {
            self.active_turn_last_event_at = Some(now);
        }
        self.active_turn_last_notice_at = None;
        self.turn_no_progress_summary = None;
    }

    fn clear_turn_progress_watchdog(&mut self) {
        self.active_turn_last_event_at = None;
        self.active_turn_last_notice_at = None;
        self.turn_no_progress_summary = None;
    }

    pub(super) fn shell_ui_loop_mode(&self) -> &'static str {
        if self.has_pending_pause() {
            "waiting"
        } else if self.is_turn_running() {
            "running"
        } else if self.plan.active() {
            "plan"
        } else if !self.follow_up_queue.is_empty() || !self.steering_queue.is_empty() {
            "queued"
        } else {
            "idle"
        }
    }

    pub(super) fn observe_ui_loop_state(&mut self, surface: &str, state: &str, mode: &str) {
        let dirty_components = self.ui.dirty_components();
        let snapshot = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            shell_ui_loop_log_label(surface),
            shell_ui_loop_log_label(state),
            shell_ui_loop_log_label(mode),
            self.active_turn_id.is_some(),
            self.pending_question.is_some(),
            self.pending_approval.is_some(),
            self.cursor,
            dirty_components.join(",")
        );
        if self.ui_loop_last_snapshot.as_deref() == Some(snapshot.as_str()) {
            return;
        }
        self.ui_loop_last_snapshot = Some(snapshot);
        let turn_id = self.mutable_turn_id();
        let entry = shell_ui_loop_log_entry(
            &self.thread_id,
            turn_id.as_deref(),
            surface,
            state,
            mode,
            self.cursor,
            self.active_turn_id.is_some(),
            self.pending_question.is_some(),
            self.pending_approval.is_some(),
            &dirty_components,
        );
        let _ = append_shell_ui_loop_log_entry(&self.ui_loop_log_path, &entry);
    }

    fn maybe_notice_turn_no_progress(
        &mut self,
        output: EventOutputMode,
        now: Instant,
    ) -> Result<(), String> {
        let Some(turn_id) = self.active_turn_id.clone() else {
            self.clear_turn_progress_watchdog();
            return Ok(());
        };
        let last_event_at = *self.active_turn_last_event_at.get_or_insert(now);
        if !turn_no_progress_notice_due(last_event_at, now, self.active_turn_last_notice_at) {
            return Ok(());
        }
        let elapsed = now.duration_since(last_event_at);
        let summary = format_turn_no_progress_summary(&turn_id, elapsed);
        self.active_turn_last_notice_at = Some(now);
        self.turn_no_progress_summary = Some(summary.clone());
        self.sync_ui_docks();
        if matches!(output, EventOutputMode::Text) && !self.terminal_ui_active {
            println!("{summary}");
        }
        Ok(())
    }

    pub(super) fn poll_turn_events(
        &mut self,
        json_output: bool,
    ) -> Result<Option<TurnOutcome>, String> {
        self.poll_turn_events_with_output(if json_output {
            EventOutputMode::Json
        } else {
            EventOutputMode::Text
        })
    }

    pub(super) fn poll_turn_events_silent(&mut self) -> Result<Option<TurnOutcome>, String> {
        self.poll_native_usage();
        self.poll_turn_events_with_output(EventOutputMode::Silent)
    }

    pub(super) fn poll_turn_events_with_output(
        &mut self,
        output: EventOutputMode,
    ) -> Result<Option<TurnOutcome>, String> {
        let listed = self.rpc.request(
            "events/list",
            json!({
                "threadId": self.thread_id,
                "after": self.cursor,
                "limit": 1000
            }),
        )?;
        let events = listed["events"]
            .as_array()
            .ok_or_else(|| "events/list returned invalid events".to_string())?;
        let now = Instant::now();
        if events.is_empty() {
            self.maybe_notice_turn_no_progress(output, now)?;
            return Ok(None);
        }
        let mut outcome = None;
        let mut observed_turn_progress = false;
        for raw in events {
            let event: Event = serde_json::from_value(raw.clone())
                .map_err(|error| format!("decode event: {error}"))?;
            if event_counts_as_turn_progress(&event) {
                observed_turn_progress = true;
            }
            self.cursor = self.cursor.max(event.id);
            self.plan.observe(&event);
            let rendered = self.render_event_line(&event);
            match output {
                EventOutputMode::Json => println!(
                    "{}",
                    serde_json::to_string(&event).map_err(|error| error.to_string())?
                ),
                EventOutputMode::Text => {
                    if let Some(line) = &rendered {
                        println!("{line}");
                    }
                }
                EventOutputMode::Silent => {}
            }
            if let Some(line) = rendered {
                self.ui
                    .push_event_transcript(&event, line, &self.tool_calls);
            }
            match &event.kind {
                EventKind::ItemDelta { delta, .. } => self.ui.streaming_text.push_str(delta),
                EventKind::ItemCompleted { .. }
                | EventKind::TurnCompleted { .. }
                | EventKind::TurnInterrupted { .. }
                | EventKind::TurnAborted { .. } => self.ui.streaming_text.clear(),
                _ => {}
            }
            match &event.kind {
                EventKind::TurnStarted { turn } => {
                    self.active_turn_id = Some(turn.id.clone());
                    self.begin_turn_progress_watchdog(&turn.id, Instant::now());
                    self.emit_terminal_progress(true, matches!(output, EventOutputMode::Json));
                }
                EventKind::TurnCompleted { turn_id } => {
                    if self.plan.active() {
                        let hint = workspace::plan_hint(&self.plan.stage);
                        if matches!(output, EventOutputMode::Text) {
                            self.print_text(hint, false)?;
                        }
                    } else {
                        self.maybe_remember_hoppi_turn(turn_id);
                    }
                    self.steered_turns.remove(turn_id);
                    self.active_turn_id = None;
                    self.active_turn_model_provider = None;
                    self.restored_turn_model = None;
                    self.clear_turn_progress_watchdog();
                    self.emit_terminal_progress(false, matches!(output, EventOutputMode::Json));
                    outcome = Some(TurnOutcome::Completed);
                }
                EventKind::TurnAborted { reason } => {
                    if let Some(turn_id) = event.turn_id.as_ref() {
                        self.steered_turns.remove(turn_id);
                    }
                    self.pending_question = None;
                    self.pending_approval = None;
                    self.active_turn_id = None;
                    self.active_turn_model_provider = None;
                    self.restored_turn_model = None;
                    self.clear_turn_progress_watchdog();
                    self.emit_terminal_progress(false, matches!(output, EventOutputMode::Json));
                    outcome = Some(TurnOutcome::Aborted(reason.clone()));
                }
                EventKind::TurnInterrupted { reason } => {
                    if let Some(turn_id) = event.turn_id.as_ref() {
                        self.steered_turns.remove(turn_id);
                    }
                    self.pending_question = None;
                    self.pending_approval = None;
                    self.active_turn_id = None;
                    self.active_turn_model_provider = None;
                    self.restored_turn_model = None;
                    self.clear_turn_progress_watchdog();
                    self.emit_terminal_progress(false, matches!(output, EventOutputMode::Json));
                    outcome = Some(TurnOutcome::Interrupted(reason.clone()));
                }
                EventKind::ApprovalRequested { request } => {
                    self.pending_approval = Some(PendingApproval {
                        turn_id: event.turn_id.clone().unwrap_or_default(),
                        request_id: request.id.clone(),
                        tool_call_id: request.tool_call.as_ref().map(tool_call_id),
                        tool_call: request.tool_call.clone(),
                    });
                    self.active_turn_id = None;
                    self.clear_turn_progress_watchdog();
                    self.emit_terminal_progress(false, matches!(output, EventOutputMode::Json));
                    outcome = Some(TurnOutcome::Paused);
                }
                EventKind::AskUserRequested { request } => {
                    self.pending_question = Some(PendingQuestion {
                        turn_id: event.turn_id.clone().unwrap_or_default(),
                        request: request.clone(),
                        answers: Vec::new(),
                        requested_at: Instant::now(),
                        deadline_at: ask_user_deadline_at(request),
                    });
                    self.active_turn_id = None;
                    self.clear_turn_progress_watchdog();
                    self.emit_terminal_progress(false, matches!(output, EventOutputMode::Json));
                    outcome = Some(TurnOutcome::Paused);
                }
                EventKind::ToolCallStarted { call } => {
                    self.tool_calls.insert(call.id.clone(), call.clone());
                }
                EventKind::ThreadGoalUpdated { goal } => {
                    self.current_goal = Some(goal.clone());
                }
                EventKind::ThreadGoalCleared { .. } => {
                    self.current_goal = None;
                }
                EventKind::TodosUpdated { state } => {
                    self.todo_state = state.clone();
                }
                EventKind::MemoryStatusChanged { status } => {
                    self.memory_status = Some(status.clone());
                }
                EventKind::MemoryJobUpdated { job }
                    if job.stage.as_deref() == Some("turn-distillation") =>
                {
                    if job.status == oppi_protocol::MemoryJobStatus::Succeeded
                        && job.record_count > 0
                    {
                        self.mark_hoppi_memory_dirty();
                    } else if job.status == oppi_protocol::MemoryJobStatus::Failed
                        && self.terminal_ui_active
                    {
                        self.status_notice = Some((
                            "Memory summary failed · /memory jobs".to_string(),
                            Instant::now(),
                        ));
                    }
                }
                EventKind::SuggestionOffered { suggestion } => {
                    if suggestion.confidence >= 0.70 {
                        self.suggestion = Some(suggestion.clone());
                    }
                }
                _ => {}
            }
        }
        self.sync_ui_docks();
        if observed_turn_progress {
            self.observe_turn_progress(now);
        } else {
            self.maybe_notice_turn_no_progress(output, now)?;
        }
        Ok(outcome)
    }

    fn persistent_turn(&self) -> bool {
        self.active_turn_model_provider
            .as_ref()
            .is_some_and(OpenAiCompatibleConfig::persistent)
            || self
                .restored_turn_model
                .as_ref()
                .is_some_and(|model| model.effort.as_deref() == Some("Persistent"))
    }

    fn active_turn_continuations(&self) -> u32 {
        if self.persistent_turn() { 256 } else { 8 }
    }

    pub(super) fn poll_until_turn_boundary(
        &mut self,
        json_output: bool,
    ) -> Result<TurnOutcome, String> {
        let started = Instant::now();
        loop {
            if let Some(outcome) = self.poll_turn_events(json_output)? {
                return Ok(outcome);
            }
            let timeout = if self.persistent_turn() {
                Duration::from_secs(86_400)
            } else {
                TURN_TIMEOUT
            };
            if started.elapsed() > timeout {
                return Err("timed out waiting for turn event boundary".to_string());
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    pub(super) fn has_pending_pause(&self) -> bool {
        self.pending_approval.is_some() || self.pending_question.is_some()
    }

    pub(super) fn is_turn_running(&self) -> bool {
        self.active_turn_id.is_some()
    }

    pub(super) fn mutable_turn_id(&self) -> Option<String> {
        self.active_turn_id
            .clone()
            .or_else(|| {
                self.pending_approval
                    .as_ref()
                    .map(|pending| pending.turn_id.clone())
            })
            .or_else(|| {
                self.pending_question
                    .as_ref()
                    .map(|pending| pending.turn_id.clone())
            })
    }

    pub(super) fn steer_active_turn(
        &mut self,
        input: &str,
        json_output: bool,
    ) -> Result<(), String> {
        if input.trim().is_empty() {
            return Err(steer_usage().to_string());
        }
        let turn_id = self
            .mutable_turn_id()
            .ok_or_else(|| "no active or paused turn to steer".to_string())?;
        if self.has_pending_pause()
            || (self.steering_mode == SteeringMode::OneAtATime
                && self.steered_turns.contains(&turn_id))
        {
            return self.queue_steering(input, json_output);
        }
        let value = match self.rpc.request(
            "turn/steer",
            json!({ "threadId": self.thread_id, "turnId": turn_id, "input": input }),
        ) {
            Ok(value) => value,
            Err(error) if error.contains("runtime_busy") => {
                return self.queue_steering(input, json_output);
            }
            Err(error) => return Err(error),
        };
        self.steered_turns.insert(turn_id);
        if json_output {
            self.print_value("steer", value, json_output)
        } else {
            self.print_status_text("steering input sent to active turn", json_output)
        }
    }

    pub(super) fn interrupt_active_turn(&mut self, json_output: bool) -> Result<(), String> {
        let Some(turn_id) = self.mutable_turn_id() else {
            return self.print_text("no active turn to interrupt", json_output);
        };
        let value = self.rpc.request(
            "turn/interrupt",
            json!({
                "threadId": self.thread_id,
                "turnId": turn_id,
                "reason": "user interrupt from native shell",
            }),
        )?;
        let terminal_event = interrupt_result_has_terminal_event(&value, &turn_id);
        if terminal_event {
            self.active_turn_id = None;
            self.active_turn_model_provider = None;
            self.restored_turn_model = None;
            self.pending_approval = None;
            self.pending_question = None;
            self.clear_turn_progress_watchdog();
            self.emit_terminal_progress(false, json_output);
        }
        self.sync_ui_docks();
        if json_output {
            self.print_value("interrupt", value, json_output)
        } else if terminal_event {
            self.print_status_text("interrupt requested", json_output)
        } else {
            self.print_status_text("interrupt requested; waiting for turn to stop", json_output)
        }
    }

    pub(super) fn restore_latest_follow_up(&mut self) -> Option<String> {
        let restored = self
            .steering_queue
            .pop_back()
            .or_else(|| self.follow_up_queue.pop_back());
        self.sync_ui_docks();
        restored
    }

    pub(super) fn queue_steering(&mut self, prompt: &str, json_output: bool) -> Result<(), String> {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Ok(());
        }
        self.steering_queue.push_back(prompt.to_string());
        self.sync_ui_docks();
        self.print_status_text(
            &format!("queued steering #{}", self.steering_queue.len()),
            json_output,
        )
    }

    pub(super) fn queue_follow_up(
        &mut self,
        prompt: &str,
        json_output: bool,
    ) -> Result<(), String> {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Ok(());
        }
        self.follow_up_queue.push_back(prompt.to_string());
        self.sync_ui_docks();
        self.print_status_text(
            &format!("queued follow-up #{}", self.follow_up_queue.len()),
            json_output,
        )
    }

    pub(super) fn start_next_queued_steering(
        &mut self,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<bool, String> {
        if self.is_turn_running() || self.has_pending_pause() {
            return Ok(false);
        }
        let prompts = take_steering_batch(&mut self.steering_queue, self.steering_mode);
        if prompts.is_empty() {
            self.sync_ui_docks();
            return Ok(false);
        };
        let prompt = format_steering_batch_prompt(&prompts);
        self.sync_ui_docks();
        self.print_status_text(&format_steering_run_message(&prompts), json_output)?;
        self.start_turn_for_role(&prompt, provider, json_output, Some("executor"))?;
        Ok(true)
    }

    pub(super) fn start_next_queued_follow_up(
        &mut self,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<bool, String> {
        if self.is_turn_running() || self.has_pending_pause() {
            return Ok(false);
        }
        let prompts = take_follow_up_batch(&mut self.follow_up_queue, self.follow_up_mode);
        if prompts.is_empty() {
            self.sync_ui_docks();
            return Ok(false);
        };
        let prompt = format_follow_up_batch_prompt(&prompts);
        self.sync_ui_docks();
        self.print_status_text(&format_follow_up_run_message(&prompts), json_output)?;
        self.start_turn_for_role(&prompt, provider, json_output, Some("executor"))?;
        Ok(true)
    }

    pub(super) fn start_next_queued_or_goal_continuation(
        &mut self,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        if self.sign_in.is_some() || self.loading_catalog() {
            return Ok(());
        }
        let queued = self
            .start_next_queued_steering(provider, json_output)
            .and_then(|started| {
                if started {
                    Ok(true)
                } else {
                    self.start_next_queued_follow_up(provider, json_output)
                }
            });
        match queued {
            Ok(true) => return Ok(()),
            // A rejected account setting on a queued first prompt must leave the
            // editor available so the user can correct it.
            Err(error) if self.terminal_ui_active => {
                return self.print_text(
                    &format!("Queued task could not start. {error}"),
                    json_output,
                );
            }
            Err(error) => return Err(error),
            Ok(false) => {}
        }
        self.start_goal_continuation_turn(provider, json_output)
            .map(|_| ())
    }

    pub(super) fn drain_follow_ups(
        &mut self,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        while !self.has_pending_pause() {
            let prompts = take_steering_batch(&mut self.steering_queue, self.steering_mode);
            if prompts.is_empty() {
                break;
            };
            let prompt = format_steering_batch_prompt(&prompts);
            self.sync_ui_docks();
            self.print_status_text(&format_steering_run_message(&prompts), json_output)?;
            let outcome =
                self.run_turn_for_role(&prompt, provider, json_output, Some("executor"))?;
            if !matches!(outcome, TurnOutcome::Completed) {
                break;
            }
        }
        while !self.has_pending_pause() {
            let prompts = take_follow_up_batch(&mut self.follow_up_queue, self.follow_up_mode);
            if prompts.is_empty() {
                break;
            };
            let prompt = format_follow_up_batch_prompt(&prompts);
            self.sync_ui_docks();
            self.print_status_text(&format_follow_up_run_message(&prompts), json_output)?;
            let outcome =
                self.run_turn_for_role(&prompt, provider, json_output, Some("executor"))?;
            if !matches!(outcome, TurnOutcome::Completed) {
                break;
            }
        }
        while !self.has_pending_pause()
            && !self.is_turn_running()
            && self.steering_queue.is_empty()
            && self.follow_up_queue.is_empty()
        {
            let Some((prompt, continuation)) = self.claim_goal_continuation_prompt(json_output)?
            else {
                break;
            };
            self.print_text(&format!("continuing goal #{continuation}"), json_output)?;
            let outcome = self.run_turn_for_role_with_system_append(
                GOAL_CONTINUATION_INPUT,
                provider,
                json_output,
                Some("executor"),
                Some(&prompt),
            )?;
            if !matches!(outcome, TurnOutcome::Completed) {
                break;
            }
        }
        while !self.has_pending_pause()
            && !self.is_turn_running()
            && self.follow_up_queue.is_empty()
        {
            let Some((prompt, continuation)) = self.claim_goal_continuation_prompt(json_output)?
            else {
                break;
            };
            self.print_text(&format!("continuing goal #{continuation}"), json_output)?;
            let outcome = self.run_turn_for_role_with_system_append(
                GOAL_CONTINUATION_INPUT,
                provider,
                json_output,
                Some("executor"),
                Some(&prompt),
            )?;
            if !matches!(outcome, TurnOutcome::Completed) {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn start_goal_continuation_turn(
        &mut self,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<bool, String> {
        let Some((prompt, continuation)) = self.claim_goal_continuation_prompt(json_output)? else {
            return Ok(false);
        };
        self.print_text(&format!("continuing goal #{continuation}"), json_output)?;
        self.start_turn_for_role_with_system_append(
            GOAL_CONTINUATION_INPUT,
            provider,
            json_output,
            Some("executor"),
            Some((GOAL_CONTINUATION_SYSTEM_HEADING, &prompt)),
        )?;
        Ok(true)
    }

    pub(super) fn claim_goal_continuation_prompt(
        &mut self,
        json_output: bool,
    ) -> Result<Option<(String, u32)>, String> {
        if self.plan.active()
            || self.is_turn_running()
            || self.has_pending_pause()
            || !self.steering_queue.is_empty()
            || !self.follow_up_queue.is_empty()
            || !self
                .current_goal
                .as_ref()
                .is_some_and(|goal| goal.status == ThreadGoalStatus::Active)
        {
            return Ok(None);
        }
        let value = self.rpc.request(
            "thread/goal/continuation",
            json!({
                "threadId": self.thread_id,
                "maxContinuations": GOAL_CONTINUATION_CAP,
            }),
        )?;
        self.apply_goal_response(&value)?;
        if let Some(reason) = value.get("blockedReason").and_then(Value::as_str) {
            self.print_text(&format!("goal continuation stopped: {reason}"), json_output)?;
            return Ok(None);
        }
        let Some(prompt) = value.get("prompt").and_then(Value::as_str) else {
            return Ok(None);
        };
        let continuation = value
            .get("continuation")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;
        Ok(Some((prompt.to_string(), continuation)))
    }

    pub(super) fn sync_ui_docks(&mut self) {
        let active = active_todos(&self.todo_state);
        let approval = self.pending_approval.as_ref().map(|pending| {
            format!(
                "{} pending{} — /approve or /deny",
                pending.request_id,
                pending
                    .tool_call_id
                    .as_ref()
                    .map(|id| format!(" for {id}"))
                    .unwrap_or_default()
            )
        });
        let question = self
            .pending_question
            .as_ref()
            .map(|pending| format!("{} — /answer <text-or-option-id>", pending.prompt()));
        let suggestion = self
            .suggestion
            .as_ref()
            .map(|suggestion| suggestion.message.clone());
        let active_todo_count = active.len();
        let goal = self.goal_status_label();
        let usage = self.usage_state.session_footer_label();
        let weekly = self.usage_state.weekly_footer_label();
        let context = self.usage_state.context_footer_label();
        let memory = self.memory_footer_label();
        let model = self
            .selected_model
            .as_deref()
            .map(display_model_id)
            .unwrap_or("none");
        let footer = format_footer_status_line(FooterStatusParts {
            settings: &self.footer_settings,
            cwd: &self.cwd,
            model,
            permission: self.permission_mode.as_str(),
            usage: &usage,
            weekly: weekly.as_deref(),
            context: &context,
            memory: &memory,
            todos: active_todo_count,
            queued: self.follow_up_queue.len() + self.steering_queue.len(),
            goal: &goal,
            variant: &self.prompt_variant,
            theme: &self.theme,
            thread: &self.thread_id,
        });
        if self
            .status_notice
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(5))
        {
            self.status_notice = None;
        }
        let background = merge_turn_background_summary(
            self.background_summary
                .as_deref()
                .or_else(|| self.status_notice.as_ref().map(|(text, _)| text.as_str())),
            self.turn_no_progress_summary.as_deref(),
        );
        self.ui.update_docks(DockState {
            todos: active,
            approval,
            question,
            background,
            suggestion,
            footer,
        });
    }

    pub(super) fn goal_status_label(&self) -> String {
        format_goal_status_label(self.current_goal.as_ref())
    }

    pub(super) fn goal_header_label(&self) -> Option<String> {
        if let Some(steering) = self.steering_queue.front() {
            return Some(steering.clone());
        }
        if let Some(follow_up) = self.follow_up_queue.front() {
            return Some(follow_up.clone());
        }
        self.current_goal.as_ref().and_then(|goal| {
            (!matches!(goal.status, ThreadGoalStatus::Complete)).then(|| goal.objective.clone())
        })
    }

    pub(super) fn render_docks(&mut self) {
        self.sync_ui_docks();
        let rendered = self.ui.render_docks(terminal_width());
        if !rendered.trim().is_empty() {
            println!("{rendered}");
        }
        self.ui.clear_dirty();
    }

    fn report_memory_warning(&mut self, message: String) {
        if self.memory_failure.is_none() {
            if self.terminal_ui_active {
                self.ui.push_transcript(format!("Memory · {message}"));
            } else {
                eprintln!("OPPi memory: {message}");
            }
        }
        self.memory_failure = Some(Instant::now());
    }

    pub(super) fn prepare_hoppi_recall_for_prompt(
        &mut self,
        prompt: &str,
    ) -> Option<HoppiRecallCommandResult> {
        if self.hindsight_job.as_ref().is_some_and(|job| job.changing)
            || !workspace::hindsight::active(&self.memory_settings)
            || self
                .memory_failure
                .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
        {
            return None;
        }
        let params = memory_backend_recall_params_from_settings(
            &self.memory_settings,
            &self.thread_id,
            prompt,
        )
        .ok()?;
        let value = match self.request_memory_backend_normalized("memory/backend/recall", params) {
            Ok(value) => value,
            Err(error) => {
                self.report_memory_warning(error);
                return None;
            }
        };
        let recalled = serde_json::from_value::<MemoryRecallResult>(value).ok()?;
        if let Some(reason) = recalled
            .omitted_reason
            .as_deref()
            .filter(|s| s.starts_with("Related search unavailable"))
        {
            if self.terminal_ui_active {
                self.ui.push_transcript(format!("Memory · {reason}"));
            } else {
                eprintln!("OPPi memory: {reason}");
            }
        }
        Some(HoppiRecallCommandResult {
            context_markdown: recalled.context_markdown,
            context_bytes: recalled.context_bytes,
            memory_count: recalled.status.memory_count.max(recalled.total_count),
            pinned_count: Some(recalled.status.pinned_count),
            store_path: recalled.status.store_path,
            records: recalled.items,
            omitted_reason: recalled.omitted_reason,
            truncated: recalled.truncated,
        })
    }

    pub(super) fn maybe_remember_hoppi_turn(&mut self, turn_id: &str) {
        let hindsight = workspace::hindsight::selected();
        let cooling_down = self
            .memory_failure
            .is_some_and(|t| t.elapsed() < Duration::from_secs(30));
        if !workspace::hindsight::active(&self.memory_settings)
            || if hindsight {
                self.hindsight_job.as_ref().is_some_and(|job| job.changing)
                    || cooling_down
                    || !self.memory_settings.hindsight_capture
            } else {
                !self.memory_settings.turn_summaries
            }
        {
            return;
        }
        let Ok(events) = self.thread_events() else {
            return;
        };
        if hindsight {
            if let Err(message) = workspace::hindsight::capture(self, &events, turn_id) {
                self.report_memory_warning(message);
            }
            return;
        }
        if self.maybe_distill_hoppi_turn(&events, turn_id) {
            return;
        }
        let Some(summary) = build_hoppi_turn_summary_from_events(
            &events,
            &self.thread_id,
            turn_id,
            self.last_prompt.as_deref(),
            &hoppi_turn_summary_timestamp(),
        ) else {
            return;
        };
        let params = memory_backend_turn_remember_params_from_settings(
            &self.memory_settings,
            &summary,
            &self.thread_id,
            turn_id,
        );
        if let Ok(params) = params
            && let Ok(value) =
                self.request_memory_backend_normalized("memory/backend/remember", params)
            && let Ok(remembered) = serde_json::from_value::<MemoryRememberResult>(value)
            && remembered.backend_applied
        {
            self.mark_hoppi_memory_dirty();
        }
    }

    pub(super) fn maybe_distill_hoppi_turn(&mut self, events: &[Event], turn_id: &str) -> bool {
        let mut params = {
            let Some(provider) = self.active_turn_model_provider.as_ref() else {
                return false;
            };
            match memory_distill_turn_params_from_events(
                &self.memory_settings,
                events,
                Path::new(&self.cwd),
                &self.thread_id,
                turn_id,
                self.last_prompt.as_deref(),
                provider,
            ) {
                Ok(params) => params,
                Err(_) => return false,
            }
        };
        if self.terminal_ui_active {
            params["executionMode"] = json!("background");
        }
        let Ok(value) = self.rpc.request("memory/distill-turn", params) else {
            if self.terminal_ui_active {
                self.status_notice = Some((
                    "Memory summary skipped · /memory jobs".to_string(),
                    Instant::now(),
                ));
            }
            return true;
        };
        self.record_memory_status_from_value(&value);
        let remembered = value
            .get("remembered")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let recurring_saved = value
            .get("recurringSavedCount")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if remembered || recurring_saved > 0 {
            self.mark_hoppi_memory_dirty();
        }
        true
    }

    pub(super) fn maybe_remember_hoppi_exit_recap(&mut self) {
        let _ = self.maybe_remember_hoppi_session_recap(HoppiSessionRecapReason::Exit);
    }

    pub(super) fn maybe_remember_hoppi_clear_recap(&mut self) -> bool {
        self.maybe_remember_hoppi_session_recap(HoppiSessionRecapReason::Clear)
    }

    pub(super) fn maybe_remember_hoppi_session_recap(
        &mut self,
        reason: HoppiSessionRecapReason,
    ) -> bool {
        if workspace::hindsight::selected() || !workspace::hindsight::active(&self.memory_settings)
        {
            return false;
        }
        let Ok(events) = self.thread_events() else {
            return false;
        };
        let Some(recap) = build_hoppi_session_recap_from_events(
            &events,
            &self.thread_id,
            &hoppi_turn_summary_timestamp(),
        ) else {
            return false;
        };
        let params = memory_backend_session_recap_params_from_settings(
            &self.memory_settings,
            &recap,
            &self.thread_id,
            reason,
        );
        if let Ok(params) = params
            && let Ok(value) =
                self.request_memory_backend_normalized("memory/backend/remember", params)
            && let Ok(remembered) = serde_json::from_value::<MemoryRememberResult>(value)
            && remembered.backend_applied
        {
            self.mark_hoppi_memory_dirty();
            return true;
        }
        false
    }

    pub(super) fn record_hoppi_memory_status(&mut self, enabled: bool, memory_count: u64) {
        let status = MemoryStatus {
            enabled,
            initialized: enabled,
            backend: "hoppi".to_string(),
            scope: "project".to_string(),
            memory_count,
            ..MemoryStatus::default()
        };
        self.memory_status = Some(status.clone());
        let _ = self.rpc.request(
            "memory/set",
            json!({
                "threadId": self.thread_id,
                "status": status,
            }),
        );
        self.sync_ui_docks();
    }

    pub(super) fn record_hoppi_dashboard_status(&mut self, result: &HoppiDashboardCommandResult) {
        let status = MemoryStatus {
            enabled: true,
            initialized: true,
            backend: "hoppi".to_string(),
            scope: "project".to_string(),
            store_path: result.store_path.clone(),
            memory_count: result.memory_count,
            pinned_count: result.pinned_count,
            dashboard_url: Some(result.url.clone()),
            ..MemoryStatus::default()
        };
        self.memory_status = Some(status.clone());
        let _ = self.rpc.request(
            "memory/set",
            json!({
                "threadId": self.thread_id,
                "status": status,
            }),
        );
        self.sync_ui_docks();
    }

    pub(super) fn record_hoppi_list_records(&mut self, result: &HoppiListCommandResult) {
        let status = MemoryStatus {
            enabled: true,
            initialized: true,
            backend: "hoppi".to_string(),
            scope: "project".to_string(),
            store_path: result.store_path.clone(),
            memory_count: result.memory_count.max(result.records.len() as u64),
            pinned_count: result.pinned_count.max(
                result
                    .records
                    .iter()
                    .filter(|record| record.pinned || record.starred)
                    .count() as u64,
            ),
            ..MemoryStatus::default()
        };
        self.memory_status = Some(status.clone());
        let _ = self.rpc.request(
            "memory/records/set",
            json!({
                "threadId": self.thread_id,
                "source": "hoppi-list",
                "status": status,
                "records": result.records,
            }),
        );
        self.sync_ui_docks();
    }

    pub(super) fn reset_hoppi_background_sync_timer(&mut self) {
        self.next_hoppi_background_sync_at =
            hoppi_next_background_sync_at(&self.memory_settings, Instant::now());
    }

    pub(super) fn is_idle_for_hoppi_background_sync(&self) -> bool {
        !self.is_turn_running() && !self.has_pending_pause() && self.follow_up_queue.is_empty()
    }

    pub(super) fn is_idle_for_compaction_offer(&self) -> bool {
        !self.is_turn_running() && !self.has_pending_pause() && self.follow_up_queue.is_empty()
    }

    pub(super) fn refresh_compaction_idle_timer(&mut self) {
        if self.is_idle_for_compaction_offer() {
            if self.compaction_idle_since.is_none() {
                self.compaction_idle_since = Some(Instant::now());
            }
        } else {
            self.compaction_idle_since = None;
        }
    }

    pub(super) fn maybe_offer_compaction(
        &mut self,
        provider: &ProviderConfig,
        json_output: bool,
    ) -> Result<(), String> {
        self.refresh_compaction_idle_timer();
        if !self.is_idle_for_compaction_offer() {
            return Ok(());
        }
        let idle_elapsed = self.compaction_idle_since.map(|started| started.elapsed());
        let telemetry = self.compaction_trigger_telemetry_for_provider(provider);
        let Some(offer) = compaction_offer_plan(&self.compact_settings, &telemetry, idle_elapsed)
        else {
            return Ok(());
        };
        if self.last_compaction_offer_key.as_deref() == Some(offer.key.as_str()) {
            return Ok(());
        }
        self.last_compaction_offer_key = Some(offer.key);
        self.print_text(&offer.message, json_output)
    }

    pub(super) fn maybe_run_hoppi_background_sync(
        &mut self,
        json_output: bool,
    ) -> Result<(), String> {
        if workspace::hindsight::selected() {
            return Ok(());
        }
        let now = Instant::now();
        if self.next_hoppi_background_sync_at.is_none() {
            self.reset_hoppi_background_sync_timer();
        }
        if !hoppi_background_sync_due(
            &self.memory_settings,
            self.next_hoppi_background_sync_at,
            self.is_idle_for_hoppi_background_sync(),
            now,
        ) {
            return Ok(());
        }

        self.next_hoppi_background_sync_at =
            hoppi_next_background_sync_at(&self.memory_settings, now);
        match self.run_hoppi_sync_with_job_reporting(HoppiSyncDirection::Both, "idle") {
            Ok(run) => self.print_text(
                &format!(
                    "memory: background sync {}",
                    format_hoppi_sync_report(HoppiSyncDirection::Both, &run.result)
                ),
                json_output,
            ),
            Err(error) => self.print_text(
                &format!("memory: background sync skipped: {error}"),
                json_output,
            ),
        }
    }

    pub(super) fn maybe_run_hoppi_idle_consolidation(
        &mut self,
        json_output: bool,
    ) -> Result<(), String> {
        if workspace::hindsight::selected() {
            return Ok(());
        }
        let now = Instant::now();
        if self.hoppi_idle_consolidating
            || self.hoppi_idle_consolidation_attempted_version == self.hoppi_dirty_version
            || !hoppi_idle_consolidation_due(
                &self.memory_settings,
                self.hoppi_dirty_version,
                self.hoppi_consolidated_version,
                self.hoppi_dirty_at,
                self.is_idle_for_hoppi_background_sync(),
                now,
            )
        {
            return Ok(());
        }

        self.hoppi_idle_consolidation_attempted_version = self.hoppi_dirty_version;
        self.hoppi_idle_consolidating = true;
        let params = memory_backend_idle_consolidate_params_from_settings(
            &self.memory_settings,
            &self.thread_id,
        );
        let result = match params.and_then(|params| {
            self.request_memory_backend_normalized("memory/backend/consolidate", params)
        }) {
            Ok(value) => match serde_json::from_value::<MemoryConsolidateResult>(value.clone()) {
                Ok(consolidated) => {
                    if !consolidated.dry_run && consolidated.backend_applied {
                        self.mark_hoppi_memory_consolidated();
                    }
                    if json_output {
                        self.print_value("memoryConsolidate", json!(consolidated), json_output)
                    } else {
                        self.print_text(
                            &format!(
                                "memory: idle consolidation\n{}",
                                format_memory_consolidate(&json!(consolidated))
                            ),
                            json_output,
                        )
                    }
                }
                Err(error) => Err(format!("decode memory/backend/consolidate: {error}")),
            },
            Err(error) => self.print_text(
                &format!("memory: idle consolidation skipped: {error}"),
                json_output,
            ),
        };
        self.hoppi_idle_consolidating = false;
        result
    }

    pub(super) fn print_exit_requested(&mut self, json_output: bool) -> Result<(), String> {
        let resume_command = self.projects.resume_command(&self.cwd, &self.thread_id);
        if self.terminal_ui_active && !json_output {
            self.ui.push_transcript(EXIT_COMMAND_ECHO_TEXT.to_string());
            self.ui.push_transcript(EXIT_REQUESTED_TEXT.to_string());
            self.ui.push_transcript(resume_command);
            self.sync_ui_docks();
            return Ok(());
        }
        self.print_text(
            &format!("{EXIT_REQUESTED_TEXT}\n{resume_command}"),
            json_output,
        )
    }

    pub(super) fn print_text(&mut self, text: &str, json_output: bool) -> Result<(), String> {
        if self.terminal_ui_active && !json_output {
            if self.inline_setting {
                return Ok(());
            }
            self.ui.push_transcript(text.to_string());
            self.sync_ui_docks();
            return Ok(());
        }
        if json_output {
            println!("{}", json!({ "shell": text }));
        } else {
            println!("{text}");
        }
        Ok(())
    }

    pub(super) fn print_status_text(
        &mut self,
        text: &str,
        json_output: bool,
    ) -> Result<(), String> {
        if self.terminal_ui_active && !json_output {
            if let Some(notice) = routine_status_notice(text) {
                self.status_notice = Some((notice, Instant::now()));
                self.sync_ui_docks();
            }
            return Ok(());
        }
        self.print_text(text, json_output)
    }

    pub(super) fn print_value(
        &mut self,
        label: &str,
        value: Value,
        json_output: bool,
    ) -> Result<(), String> {
        if json_output {
            println!("{}", json!({ label: value }));
        } else {
            let rendered = format!(
                "{label}: {}",
                serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?
            );
            if self.terminal_ui_active {
                self.ui.push_transcript(rendered);
                self.sync_ui_docks();
            } else {
                println!("{rendered}");
            }
        }
        Ok(())
    }

    pub(super) fn shutdown(&mut self) {
        if let Some(mut process) = self.hoppi_dashboard_process.take() {
            let _ = process.child.kill();
            let _ = process.child.wait();
        }
        if let Some(mut child) = self.meridian_child.take() {
            let _ = child.kill();
        }
        let _ = self.rpc.request("server/shutdown", json!({}));
    }
}

pub(super) fn initialize_rpc_client(rpc: &mut RpcClient) -> Result<(), String> {
    let init = rpc.request(
        "initialize",
        json!({
            "clientName": "oppi-shell",
            "clientVersion": env!("CARGO_PKG_VERSION"),
            "protocolVersion": oppi_protocol::OPPI_PROTOCOL_VERSION,
            "clientCapabilities": ["threads", "turns", "events", "background-turns"]
        }),
    )?;
    validate_initialize_response(&init)
}

pub(super) fn list_sessions_command(server_path: PathBuf, json_output: bool) -> Result<(), String> {
    let mut rpc = RpcClient::spawn(server_path)?;
    initialize_rpc_client(&mut rpc)?;
    let cwd = env::current_dir().map_err(|error| format!("read cwd: {error}"))?;
    let cwd = cwd.display().to_string();
    let value = rpc.request("thread/list", json!({}))?;
    let result: RuntimeListResult<Thread> =
        serde_json::from_value(value).map_err(|error| format!("decode thread/list: {error}"))?;
    if json_output {
        let items: Vec<Thread> = result
            .items
            .into_iter()
            .filter(|thread| same_project_cwd(&thread.project.cwd, &cwd))
            .collect();
        println!(
            "{}",
            json!({
                "resume": {
                    "projectCwd": cwd,
                    "items": items,
                }
            })
        );
    } else {
        println!(
            "{}",
            format_resume_session_list(&result.items, "", &cwd, &BTreeSet::new())
        );
    }
    let _ = rpc.request("server/shutdown", json!({}));
    Ok(())
}

pub(super) fn tool_call_id(call: &ToolCall) -> String {
    call.id.clone()
}

pub(super) fn validate_initialize_response(init: &Value) -> Result<(), String> {
    if init["protocolCompatible"] == json!(false) {
        return Err(format!(
            "oppi-server protocol is incompatible: server={} min={}",
            init["protocolVersion"], init["minProtocolVersion"]
        ));
    }
    if init
        .get("protocolVersion")
        .and_then(Value::as_str)
        .is_none()
    {
        return Err("initialize response missing protocolVersion".to_string());
    }
    Ok(())
}

pub(super) fn permission_mode_from_env() -> Option<PermissionMode> {
    env::var("OPPI_RUNTIME_WORKER_PERMISSION_MODE")
        .ok()
        .as_deref()
        .and_then(parse_permission_mode)
}
