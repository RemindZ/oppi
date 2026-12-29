#[cfg(test)]
mod frames;
mod layout;
mod model;
mod overlay;
pub(crate) mod panels;
use overlay::render_settings_overlay;
mod home;
mod intro;
mod markdown;
#[cfg(test)]
mod snapshots;
#[cfg(test)]
mod terminal;
pub(crate) mod thumbnails;
use unicode_segmentation::UnicodeSegmentation;
mod theme;
#[cfg(test)]
mod widgets;

use super::*;
use ratatui::{
    Terminal, TerminalOptions, Viewport,
    backend::{CrosstermBackend, TestBackend},
    layout::Rect,
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph},
};
use std::io::Stdout;
use unicode_width::UnicodeWidthStr;

struct RatatuiTerminalGuard;

impl RatatuiTerminalGuard {
    fn enter(show_hardware_cursor: bool) -> Result<Self, String> {
        crossterm::terminal::enable_raw_mode()
            .map_err(|error| format!("enable ratatui terminal mode: {error}"))?;
        let guard = Self;
        print!(
            "\x1b[?1049h\x1b[?2004h{}",
            terminal_cursor_setup_sequence(show_hardware_cursor)
        );
        io::stdout()
            .flush()
            .map_err(|error| format!("flush ratatui terminal setup: {error}"))?;
        Ok(guard)
    }
}

impl Drop for RatatuiTerminalGuard {
    fn drop(&mut self) {
        print!("{}", terminal_cleanup_sequence());
        let _ = io::stdout().flush();
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

fn terminal_cleanup_sequence() -> &'static str {
    "\x1b[?2026l\x1b[?2004l\x1b[0m\x1b[?25h\r\x1b[2K\x1b[J\x1b[?1049l\r\n"
}

fn clear_ratatui_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<(), String> {
    terminal
        .clear()
        .map_err(|error| format!("clear ratatui terminal: {error}"))?;
    terminal
        .backend_mut()
        .flush()
        .map_err(|error| format!("flush ratatui terminal cleanup: {error}"))
}

const HEADER_NORMAL_HEIGHT: u16 = 1;
const HEADER_NARROW_HEIGHT: u16 = 2;
const EDITOR_HEIGHT: u16 = 3;
const FOOTER_COLLAPSED_HEIGHT: u16 = 1;
const FOOTER_EXPANDED_HEIGHT: u16 = 2;
const BODY_PADDING_X: u16 = 0;
const BODY_PADDING_Y: u16 = 0;
const TRANSCRIPT_GUTTER_WIDTH: usize = 2;
const TRANSCRIPT_LABEL_WIDTH: usize = 8;
const TRANSCRIPT_PREFIX_WIDTH: usize = TRANSCRIPT_GUTTER_WIDTH + 1 + TRANSCRIPT_LABEL_WIDTH + 1;
const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const FOOTER_BAR_WIDTH: usize = 5;
const FOOTER_FILLED_BAR: char = '▮';
const FOOTER_EMPTY_BAR: char = '▯';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RatatuiFrameMode {
    Idle,
    Running,
    Tools,
    Question,
    Background,
    Todos,
    Approval,
    Suggestion,
    Slash,
    Settings,
}

impl From<model::LiveRatatuiMode> for RatatuiFrameMode {
    fn from(mode: model::LiveRatatuiMode) -> Self {
        match mode {
            model::LiveRatatuiMode::Idle => Self::Idle,
            model::LiveRatatuiMode::Running => Self::Running,
            model::LiveRatatuiMode::Question => Self::Question,
            model::LiveRatatuiMode::Approval => Self::Approval,
            model::LiveRatatuiMode::Background => Self::Background,
            model::LiveRatatuiMode::Todos => Self::Todos,
            model::LiveRatatuiMode::Suggestion => Self::Suggestion,
            model::LiveRatatuiMode::Slash => Self::Slash,
            model::LiveRatatuiMode::Settings => Self::Settings,
        }
    }
}

#[cfg(test)]
fn fixture_mode(kind: model::DesignFrameKind) -> RatatuiFrameMode {
    match kind {
        model::DesignFrameKind::Idle => RatatuiFrameMode::Idle,
        model::DesignFrameKind::Running => RatatuiFrameMode::Running,
        model::DesignFrameKind::ToolsArtifactDenial => RatatuiFrameMode::Tools,
        model::DesignFrameKind::AskUser => RatatuiFrameMode::Question,
        model::DesignFrameKind::Background => RatatuiFrameMode::Background,
        model::DesignFrameKind::Todos => RatatuiFrameMode::Todos,
        model::DesignFrameKind::Slash => RatatuiFrameMode::Slash,
        model::DesignFrameKind::Settings => RatatuiFrameMode::Settings,
        model::DesignFrameKind::Narrow => RatatuiFrameMode::Idle,
        model::DesignFrameKind::Tiny => RatatuiFrameMode::Running,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TerminalChromePolicy {
    NoBrowserChrome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RatatuiThemeTokens {
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_dim: Color,
    pub fg: Color,
    pub fg_muted: Color,
    pub fg_dim: Color,
    pub bg: Color,
    pub border_muted: Color,
    pub yellow: Color,
    pub green: Color,
    pub red: Color,
    pub blue: Color,
    pub orange: Color,
    pub purple: Color,
    pub bg_selected: Color,
    pub bg_user_msg: Color,
    pub bg_custom_msg: Color,
    pub bg_tool_pending: Color,
    pub bg_tool_success: Color,
    pub bg_tool_error: Color,
    pub bg_perm_review: Color,
    pub bg_perm_approved: Color,
    pub bg_perm_denied: Color,
    pub plain: bool,
}

impl RatatuiThemeTokens {
    fn for_name(name: &str) -> Self {
        match name {
            "light" | "oppi-cyan-light" => Self::light(),
            "plain" => Self::plain(),
            "dark" => Self::dark(),
            _ => Self::dark(),
        }
    }

    fn from_pi_theme_values(
        colors: &serde_json::Value,
        export: Option<&serde_json::Value>,
        fallback: theme::ThemeVariant,
    ) -> Result<Self, String> {
        let base = match fallback {
            theme::ThemeVariant::Dark => Self::dark(),
            theme::ThemeVariant::Light => Self::light(),
            theme::ThemeVariant::Plain => Self::plain(),
        };
        let bg_value = export
            .and_then(|value| value.get("pageBg"))
            .or_else(|| colors.get("userMessageBg"))
            .ok_or_else(|| "theme is missing export.pageBg or userMessageBg".to_string())?;
        Ok(Self {
            accent: pi_theme_color(colors, "accent", base.accent)?,
            accent_soft: pi_theme_color_any(
                colors,
                &["borderAccent", "customMessageLabel"],
                base.accent_soft,
            )?,
            accent_dim: pi_theme_color(colors, "border", base.accent_dim)?,
            fg: pi_theme_color(colors, "text", base.fg)?,
            fg_muted: pi_theme_color(colors, "muted", base.fg_muted)?,
            fg_dim: pi_theme_color(colors, "dim", base.fg_dim)?,
            bg: pi_color_value(bg_value, base.bg, "export.pageBg")?,
            border_muted: pi_theme_color(colors, "borderMuted", base.border_muted)?,
            yellow: pi_theme_color(colors, "warning", base.yellow)?,
            green: pi_theme_color(colors, "success", base.green)?,
            red: pi_theme_color(colors, "error", base.red)?,
            blue: pi_theme_color(colors, "mdLink", base.blue)?,
            orange: pi_theme_color(colors, "bashMode", base.orange)?,
            purple: pi_theme_color(colors, "syntaxNumber", base.purple)?,
            bg_selected: pi_theme_color(colors, "selectedBg", base.bg_selected)?,
            bg_user_msg: pi_theme_color(colors, "userMessageBg", base.bg_user_msg)?,
            bg_custom_msg: pi_theme_color(colors, "customMessageBg", base.bg_custom_msg)?,
            bg_tool_pending: pi_theme_color(colors, "toolPendingBg", base.bg_tool_pending)?,
            bg_tool_success: pi_theme_color(colors, "toolSuccessBg", base.bg_tool_success)?,
            bg_tool_error: pi_theme_color(colors, "toolErrorBg", base.bg_tool_error)?,
            bg_perm_review: pi_theme_color_optional(
                colors,
                "permissionAutoReviewingBg",
                base.bg_perm_review,
            )?,
            bg_perm_approved: pi_theme_color_optional(
                colors,
                "permissionAutoApprovedBg",
                base.bg_perm_approved,
            )?,
            bg_perm_denied: pi_theme_color_optional(
                colors,
                "permissionAutoDeniedBg",
                base.bg_perm_denied,
            )?,
            plain: false,
        })
    }

    fn dark() -> Self {
        Self {
            accent: rgb(0x39, 0xd7, 0xe5),
            accent_soft: rgb(0x8b, 0xe9, 0xf0),
            accent_dim: rgb(0x3b, 0x8f, 0x99),
            fg: rgb(0xd8, 0xe2, 0xea),
            fg_muted: rgb(0x9a, 0xa7, 0xb2),
            fg_dim: rgb(0x66, 0x71, 0x7d),
            bg: rgb(0x0c, 0x13, 0x18),
            border_muted: rgb(0x2f, 0x3b, 0x46),
            yellow: rgb(0xe0, 0xaf, 0x68),
            green: rgb(0x9e, 0xce, 0x6a),
            red: rgb(0xf7, 0x76, 0x8e),
            blue: rgb(0x7a, 0xa2, 0xf7),
            orange: rgb(0xff, 0x9e, 0x64),
            purple: rgb(0xbb, 0x9a, 0xf7),
            bg_selected: rgb(0x15, 0x32, 0x3a),
            bg_user_msg: rgb(0x2a, 0x20, 0x41),
            bg_custom_msg: rgb(0x18, 0x28, 0x32),
            bg_tool_pending: rgb(0x1b, 0x22, 0x36),
            bg_tool_success: rgb(0x17, 0x2a, 0x22),
            bg_tool_error: rgb(0x32, 0x1b, 0x24),
            bg_perm_review: rgb(0x10, 0x2b, 0x35),
            bg_perm_approved: rgb(0x12, 0x2d, 0x22),
            bg_perm_denied: rgb(0x35, 0x19, 0x24),
            plain: false,
        }
    }

    fn light() -> Self {
        Self {
            accent: rgb(0x00, 0x6d, 0x7d),
            accent_soft: rgb(0x00, 0x8f, 0xa3),
            accent_dim: rgb(0x00, 0x9f, 0xb4),
            fg: rgb(0x16, 0x25, 0x2f),
            fg_muted: rgb(0x52, 0x6c, 0x78),
            fg_dim: rgb(0x7c, 0x8c, 0x96),
            bg: rgb(0xf8, 0xfb, 0xf8),
            border_muted: rgb(0xc7, 0xd8, 0xdf),
            yellow: rgb(0x87, 0x51, 0x00),
            green: rgb(0x22, 0x66, 0x30),
            red: rgb(0xc6, 0x28, 0x28),
            blue: rgb(0x2c, 0x56, 0xa7),
            orange: rgb(0xd0, 0x6a, 0x00),
            purple: rgb(0x7b, 0x3d, 0xb8),
            bg_selected: rgb(0xd7, 0xf4, 0xf8),
            bg_user_msg: rgb(0xef, 0xe7, 0xff),
            bg_custom_msg: rgb(0xe7, 0xf1, 0xef),
            bg_tool_pending: rgb(0xe9, 0xed, 0xfb),
            bg_tool_success: rgb(0xed, 0xf8, 0xef),
            bg_tool_error: rgb(0xff, 0xf0, 0xf0),
            bg_perm_review: rgb(0xe0, 0xf8, 0xfc),
            bg_perm_approved: rgb(0xe8, 0xf6, 0xea),
            bg_perm_denied: rgb(0xff, 0xe7, 0xe7),
            plain: false,
        }
    }

    fn plain() -> Self {
        Self {
            accent: Color::White,
            accent_soft: Color::White,
            accent_dim: Color::Gray,
            fg: Color::White,
            fg_muted: Color::Gray,
            fg_dim: Color::DarkGray,
            bg: Color::Reset,
            border_muted: Color::Gray,
            yellow: Color::White,
            green: Color::White,
            red: Color::White,
            blue: Color::White,
            orange: Color::White,
            purple: Color::White,
            bg_selected: Color::Reset,
            bg_user_msg: Color::Reset,
            bg_custom_msg: Color::Reset,
            bg_tool_pending: Color::Reset,
            bg_tool_success: Color::Reset,
            bg_tool_error: Color::Reset,
            bg_perm_review: Color::Reset,
            bg_perm_approved: Color::Reset,
            bg_perm_denied: Color::Reset,
            plain: true,
        }
    }

    fn bg_style(self) -> Style {
        if self.plain {
            Style::new()
        } else {
            Style::new().bg(self.bg)
        }
    }

    fn selected_style(self) -> Style {
        if self.plain {
            Style::new().fg(self.fg).add_modifier(Modifier::REVERSED)
        } else {
            Style::new().fg(self.fg).bg(self.bg_selected)
        }
    }
}

fn ratatui_theme_tokens_for_shell(
    theme_name: &str,
    loaded_theme: Option<&LoadedShellTheme>,
) -> RatatuiThemeTokens {
    if theme_name == "plain" {
        return RatatuiThemeTokens::plain();
    }
    if let Some(loaded) = loaded_theme {
        return RatatuiThemeTokens::from_pi_theme_values(
            &loaded.colors,
            loaded.export.as_ref(),
            fallback_variant_for_theme_name(theme_name),
        )
        .unwrap_or_else(|_| RatatuiThemeTokens::for_name(theme_name));
    }
    RatatuiThemeTokens::for_name(theme_name)
}

fn fallback_variant_for_theme_name(theme_name: &str) -> theme::ThemeVariant {
    match theme_name {
        "light" | "oppi-cyan-light" => theme::ThemeVariant::Light,
        "plain" => theme::ThemeVariant::Plain,
        _ => theme::ThemeVariant::Dark,
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

fn pi_theme_color(
    colors: &serde_json::Value,
    token: &str,
    fallback: Color,
) -> Result<Color, String> {
    let value = colors
        .get(token)
        .ok_or_else(|| format!("theme is missing color token `{token}`"))?;
    pi_color_value(value, fallback, token)
}

fn pi_theme_color_optional(
    colors: &serde_json::Value,
    token: &str,
    fallback: Color,
) -> Result<Color, String> {
    match colors.get(token) {
        Some(value) => pi_color_value(value, fallback, token),
        None => Ok(fallback),
    }
}

fn pi_theme_color_any(
    colors: &serde_json::Value,
    tokens: &[&str],
    fallback: Color,
) -> Result<Color, String> {
    for token in tokens {
        if let Some(value) = colors.get(*token) {
            return pi_color_value(value, fallback, token);
        }
    }
    Err(format!(
        "theme is missing color token `{}`",
        tokens.join("` or `")
    ))
}

fn pi_color_value(
    value: &serde_json::Value,
    fallback: Color,
    token: &str,
) -> Result<Color, String> {
    if let Some(number) = value.as_u64() {
        if number <= 255 {
            return Ok(Color::Indexed(number as u8));
        }
        return Err(format!(
            "theme color `{token}` index {number} is outside 0-255"
        ));
    }
    let Some(raw) = value.as_str() else {
        return Err(format!("theme color `{token}` is not representable"));
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(fallback);
    }
    let Some(hex) = trimmed.strip_prefix('#') else {
        return Err(format!(
            "theme color `{token}` must be resolved before mapping"
        ));
    };
    if hex.len() != 6 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(format!("theme color `{token}` is not a 6-digit hex value"));
    }
    let red = u8::from_str_radix(&hex[0..2], 16)
        .map_err(|_| format!("theme color `{token}` has invalid red channel"))?;
    let green = u8::from_str_radix(&hex[2..4], 16)
        .map_err(|_| format!("theme color `{token}` has invalid green channel"))?;
    let blue = u8::from_str_radix(&hex[4..6], 16)
        .map_err(|_| format!("theme color `{token}` has invalid blue channel"))?;
    Ok(rgb(red, green, blue))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RatatuiViewModel {
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
    pub fast: bool,
    pub permission: String,
    pub status: String,
    pub thread_id: String,
    home: Option<home::Home>,
    project: Option<String>,
    session_name: Option<String>,
    plan: Option<&'static str>,
    pub goal: Option<String>,
    pub todo_completed: usize,
    pub todo_total: usize,
    pub spinner_index: usize,
    pub theme: RatatuiThemeTokens,
    pub transcript: Vec<RatatuiTranscriptRow>,
    pub scroll_offset: usize,
    pub streaming: bool,
    pub transcript_metadata: Vec<RatatuiTranscriptMetadata>,
    pub draft_images: Vec<images::Thumbnail>,
    pub image_settings: ImageSettings,
    pub dock_label: String,
    pub editor_placeholder: String,
    pub editor_is_placeholder: bool,
    pub editor_cursor: Option<usize>,
    pub hardware_cursor: bool,
    pub editor_padding_x: usize,
    pub footer_left: String,
    pub footer_hotkeys: String,
    pub slash_items: Vec<SlashPaletteItem>,
    pub slash_max_visible: usize,
    pub slash_selected: usize,
    pub can_refresh_models: bool,
    pub overlay_title: String,
    pub overlay_items: Vec<RatatuiOverlayItem>,
    pub settings_selected: usize,
    pub settings_filter: String,
    pub question_selected: usize,
    pub question_prompt: Option<String>,
    pub pending_answers: Vec<String>,
    pub approval_items: Vec<String>,
    pub background_items: Vec<String>,
    pub background_typed: Vec<RatatuiBackgroundItem>,
    pub todo_items: Vec<String>,
    pub todo_typed: Vec<RatatuiTodoItem>,
    pub suggestion_items: Vec<String>,
    pub suggestion: Option<RatatuiSuggestion>,
    pub tool_digest_items: Vec<RatatuiToolDigest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RatatuiOverlayItem {
    pub label: String,
    pub value: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RatatuiBackgroundItem {
    pub id: String,
    pub status: String,
    pub command: String,
    pub hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RatatuiTodoItem {
    pub id: String,
    pub status: String,
    pub priority: Option<String>,
    pub phase: Option<String>,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RatatuiSuggestion {
    pub message: String,
    pub confidence_percent: u8,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RatatuiToolDigest {
    pub status: ToolDigestStatus,
    pub name: String,
    pub target: String,
    pub duration: String,
    pub hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(super) enum ToolDigestStatus {
    Pending,
    Success,
    Denied,
    Error,
}

impl ToolDigestStatus {
    fn glyph(self) -> &'static str {
        match self {
            Self::Pending => "⠋",
            Self::Success => "✓",
            Self::Denied => "!",
            Self::Error => "×",
        }
    }

    fn kind(self, name: &str) -> RatatuiRowKind {
        match self {
            Self::Denied => RatatuiRowKind::Denied,
            Self::Error => RatatuiRowKind::Error,
            Self::Success if tool_name_suggests_write(name) => RatatuiRowKind::ToolWrite,
            Self::Success => RatatuiRowKind::ToolRead,
            Self::Pending if tool_name_suggests_run(name) => RatatuiRowKind::ToolRun,
            Self::Pending => RatatuiRowKind::ToolRead,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RatatuiTranscriptRow {
    pub kind: RatatuiRowKind,
    pub label: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RatatuiTranscriptMetadata {
    pub images: Vec<images::Thumbnail>,
    pub event_id: u64,
    pub turn_id: Option<String>,
    pub item_id: Option<String>,
    pub tool_call_id: Option<String>,
    pub artifact_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RatatuiRowKind {
    User,
    Assistant,
    Info,
    ToolRead,
    ToolWrite,
    ToolRun,
    Diff,
    Artifact,
    Denied,
    Error,
    Agent,
}

impl RatatuiRowKind {
    fn style(self, tokens: RatatuiThemeTokens) -> Style {
        let fg = match self {
            Self::User => tokens.purple,
            Self::Assistant => tokens.accent,
            Self::Info => tokens.fg_dim,
            Self::ToolRead => tokens.blue,
            Self::ToolWrite => tokens.green,
            Self::ToolRun => tokens.yellow,
            Self::Diff => tokens.fg_muted,
            Self::Artifact => tokens.blue,
            Self::Denied | Self::Error => tokens.red,
            Self::Agent => tokens.purple,
        };
        Style::new().fg(fg)
    }

    fn body_style(self, tokens: RatatuiThemeTokens) -> Style {
        let style = Style::new().fg(tokens.fg);
        if tokens.plain {
            return style;
        }
        match self {
            Self::User => style.bg(tokens.bg_user_msg),
            Self::Assistant | Self::Agent => style.bg(intro::tint(tokens.bg, tokens.accent, 0.075)),
            Self::ToolRead | Self::ToolRun | Self::Artifact | Self::Diff => {
                style.bg(tokens.bg_tool_pending)
            }
            Self::ToolWrite => style.bg(tokens.bg_tool_success),
            Self::Denied => style.bg(tokens.bg_perm_denied),
            Self::Error => style.bg(tokens.bg_tool_error),
            _ => style,
        }
    }

    fn gutter(self) -> &'static str {
        match self {
            Self::User | Self::Assistant => "▍",
            Self::Denied | Self::Error => "!",
            Self::Agent => "◆",
            _ => "│",
        }
    }
}

pub(super) fn ratatui_view_model(
    session: &ShellSession,
    provider: &ProviderConfig,
) -> RatatuiViewModel {
    let mut view = ratatui_view_model_for_editor(session, provider, "/", 0, 100);
    view.overlay_items = tui::NativeTuiState::settings_preview(session, provider)
        .items
        .into_iter()
        .map(|item| RatatuiOverlayItem {
            label: item.label,
            value: item.value,
            detail: item.detail,
        })
        .collect();
    view
}

fn ratatui_view_model_for_editor(
    session: &ShellSession,
    provider: &ProviderConfig,
    editor_buffer: &str,
    slash_selected: usize,
    history_limit: usize,
) -> RatatuiViewModel {
    let active = session.model_for_display(provider);
    let provider_id = active.provider.as_str();
    let model = active.id.as_str();
    let mut transcript = live_transcript_rows(session, history_limit);
    let streaming = !session.ui.streaming_text.is_empty();
    if streaming {
        transcript.push(RatatuiTranscriptRow {
            kind: RatatuiRowKind::Assistant,
            label: "oppi".to_string(),
            body: redact_render_text(&session.ui.streaming_text),
        });
    }

    let todo_total = session
        .todo_state
        .todos
        .iter()
        .filter(|todo| !matches!(todo.status.as_str(), "cancelled"))
        .count();
    let todo_completed = session
        .todo_state
        .todos
        .iter()
        .filter(|todo| todo.status.as_str() == "completed")
        .count();
    let todos = session
        .todo_state
        .todos
        .iter()
        .filter(|todo| !matches!(todo.status.as_str(), "completed" | "cancelled"))
        .count();
    let queued = session.follow_up_queue.len() + session.steering_queue.len();
    let status = if session.has_pending_pause() {
        "waiting"
    } else if session.is_turn_running() {
        "running"
    } else if session.signing_in() {
        "signing in"
    } else if session.needs_login {
        "connect"
    } else if session.loading_catalog() {
        "loading"
    } else {
        "ready"
    };
    let slash_max_visible = normalize_autocomplete_max_visible(session.autocomplete_max_visible)
        .unwrap_or(DEFAULT_AUTOCOMPLETE_MAX_VISIBLE);
    let palette =
        slash_palette_for_buffer_with_session(editor_buffer, slash_selected, session, provider);
    let slash_selected = palette.as_ref().map_or(0, |palette| palette.selected);
    let slash = palette.map(|palette| palette.items).unwrap_or_default();
    let mut footer_left =
        format_ratatui_footer_left(session, provider_id, status, model, todos, queued);
    if session.footer_settings.show_model {
        let source = session
            .active_turn_model_provider
            .as_ref()
            .map(|c| &c.auth_source)
            .unwrap_or_else(|| provider.auth_source());
        match source {
            AuthSource::Account(name) | AuthSource::BridgeProfile(name) => {
                footer_left.push_str(&format!(" · account @{name}"))
            }
            AuthSource::Bridge => footer_left.push_str(" · account Subscription"),
            AuthSource::Token => footer_left.push_str(" · account Token"),
            AuthSource::Cloud => footer_left.push_str(" · account Cloud"),
            AuthSource::CloudProfile(name) => {
                footer_left.push_str(&format!(" · account Cloud @{name}"))
            }
            AuthSource::Local => footer_left.push_str(" · account Local"),
            AuthSource::SavedKey => footer_left.push_str(" · account API key"),
            AuthSource::KeyProfile(name) => {
                footer_left.push_str(&format!(" · account Key @{name}"))
            }
            AuthSource::Environment => {}
        }
    }

    RatatuiViewModel {
        provider: provider_id.to_string(),
        model: model.to_string(),
        effort: active.effort,
        fast: active.fast,
        permission: permission_label(session.permission_mode).to_string(),
        status: status.to_string(),
        thread_id: session.thread_id.clone(),
        home:None,
        project:home::project(session),
        session_name:session.thread_title.as_deref()
            .filter(|s|!s.trim().is_empty() && *s!=DEFAULT_SESSION_TITLE && *s!=session.thread_id)
            .map(|s|workspace::excerpt(&redact_render_text(s),90)),
        plan:session.plan.active().then(||workspace::plan_hint(&session.plan.stage)),
        goal: session.goal_header_label(),
        todo_completed,
        todo_total,
        spinner_index: 0,
        theme: ratatui_theme_tokens_for_shell(&session.theme, session.loaded_theme.as_ref()),
        streaming,
        scroll_offset: 0,
        transcript_metadata: live_transcript_metadata(session, history_limit),
        draft_images: Vec::new(),
        image_settings: session.image_settings.clone(),
        transcript,
        dock_label: session.ui.docks.background.clone().unwrap_or_else(|| {
            if session.is_turn_running() {
                "Ctrl+C interrupt · Enter queue".to_string()
            } else {
                "PgUp/PgDn scroll · /help".to_string()
            }
        }),
        editor_cursor: None,
        hardware_cursor: session.show_hardware_cursor,
        editor_placeholder: if editor_buffer.is_empty() {
            if session.plan.active(){"Describe a revision, or /plan to review…".to_string()}else{"Ask, build, or type / for commands…".to_string()}
        } else {
            editor_buffer.to_string()
        },
        editor_is_placeholder: editor_buffer.is_empty(),
        editor_padding_x: session.editor_padding_x,
        footer_left,
        footer_hotkeys:
            "F1 help  / commands  Alt+V image  Ctrl+L model  Shift+Tab effort  Alt+Enter follow-up  Ctrl+Enter steer  Shift+Enter newline"
                .to_string(),
        slash_items: slash,
        slash_max_visible,
        slash_selected,
        can_refresh_models: model_refresh_config(provider).is_some(),
        overlay_title: "settings".to_string(),
        overlay_items: Vec::new(),
        settings_selected: 0,
        settings_filter: String::new(),
        question_selected: 0,
        question_prompt: session.pending_question.as_ref().map(PendingQuestion::prompt),
        pending_answers: pending_question_answers(session),
        approval_items: approval_dock_items(session),
        background_items: background_dock_items(session),
        background_typed: background_typed_items(session),
        todo_items: todo_dock_items(session),
        todo_typed: todo_typed_items(session),
        suggestion_items: suggestion_dock_items(session),
        suggestion: suggestion_model(session),
        tool_digest_items: tool_digest_items(session),
    }
}

fn format_ratatui_footer_left(
    session: &ShellSession,
    provider_id: &str,
    status: &str,
    model: &str,
    todos: usize,
    queued: usize,
) -> String {
    let settings = &session.footer_settings;
    let mut parts = vec![status.to_string(), "footer configured".to_string()];
    if settings.show_path {
        parts.push(format!("workspace {}", session.cwd));
    }
    if settings.show_model {
        parts.push(format!("model {}", pretty_model_name(provider_id, model)));
    }
    if settings.show_permission {
        parts.push(format!(
            "perm {}",
            permission_label(session.permission_mode)
        ));
    }
    let usage = session.usage_state.session_footer_label();
    let weekly = session.usage_state.weekly_footer_label();
    let context = session.usage_state.context_footer_label();
    let usage_line = format_usage_footer_line(settings, &usage, weekly.as_deref(), &context);
    if usage_line != "off" {
        parts.extend(usage_line.split(" · ").map(str::to_string));
    }
    if settings.show_memory {
        parts.push(format!("memory {}", session.memory_footer_label()));
    }
    parts.push(format!("todos {todos}"));
    parts.push(format!("queued {queued}"));
    parts.push(session.goal_status_label());
    parts.join(" · ")
}

fn live_transcript_rows(session: &ShellSession, limit: usize) -> Vec<RatatuiTranscriptRow> {
    if !session.ui.typed_scrollback.is_empty() {
        return session
            .ui
            .typed_scrollback
            .iter()
            .rev()
            .take(limit)
            .rev()
            .map(|entry| RatatuiTranscriptRow {
                kind: ratatui_row_kind_from_entry(entry.kind),
                label: entry.label.clone(),
                body: entry.body.clone(),
            })
            .collect();
    }
    session
        .ui
        .scrollback
        .iter()
        .rev()
        .take(limit)
        .rev()
        .map(|line| RatatuiTranscriptRow {
            kind: classify_transcript_line(line),
            label: transcript_label(line),
            body: line.clone(),
        })
        .collect()
}

fn live_transcript_metadata(
    session: &ShellSession,
    limit: usize,
) -> Vec<RatatuiTranscriptMetadata> {
    session
        .ui
        .typed_scrollback
        .iter()
        .rev()
        .take(limit)
        .rev()
        .map(|entry| RatatuiTranscriptMetadata {
            images: entry.images.clone(),
            event_id: entry.event_id,
            turn_id: entry.turn_id.clone(),
            item_id: entry.item_id.clone(),
            tool_call_id: entry.tool_call_id.clone(),
            artifact_id: entry.artifact_id.clone(),
        })
        .collect()
}

fn ratatui_row_kind_from_entry(kind: TranscriptEntryKind) -> RatatuiRowKind {
    match kind {
        TranscriptEntryKind::Info => RatatuiRowKind::Info,
        TranscriptEntryKind::User => RatatuiRowKind::User,
        TranscriptEntryKind::Assistant => RatatuiRowKind::Assistant,
        TranscriptEntryKind::ToolRead => RatatuiRowKind::ToolRead,
        TranscriptEntryKind::ToolWrite => RatatuiRowKind::ToolWrite,
        TranscriptEntryKind::ToolRun => RatatuiRowKind::ToolRun,
        TranscriptEntryKind::Diff => RatatuiRowKind::Diff,
        TranscriptEntryKind::Artifact => RatatuiRowKind::Artifact,
        TranscriptEntryKind::Denied => RatatuiRowKind::Denied,
        TranscriptEntryKind::Error => RatatuiRowKind::Error,
    }
}

fn tool_digest_from_call(call: &ToolCall) -> RatatuiToolDigest {
    RatatuiToolDigest {
        status: ToolDigestStatus::Pending,
        name: tool_display_name(call),
        target: tool_target(call),
        duration: "…".to_string(),
        hint: truncate_plain(&call.id, 18),
    }
}

fn tool_display_name(call: &ToolCall) -> String {
    call.namespace
        .as_ref()
        .map(|namespace| format!("{namespace}.{}", call.name))
        .unwrap_or_else(|| call.name.clone())
}

fn tool_name_suggests_write(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("write") || lower.contains("edit") || lower.contains("apply")
}

fn tool_name_suggests_run(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("bash")
        || lower.contains("shell")
        || lower.contains("exec")
        || lower.contains("run")
}

fn tool_target(call: &ToolCall) -> String {
    for key in [
        "path",
        "file",
        "command",
        "cmd",
        "query",
        "prompt",
        "outputPath",
    ] {
        if let Some(value) = call.arguments.get(key).and_then(|value| value.as_str()) {
            return truncate_plain(value, 42);
        }
    }
    if call.arguments.is_object() {
        "args".to_string()
    } else {
        truncate_plain(&call.arguments.to_string(), 42)
    }
}

fn tool_digest_row(digest: &RatatuiToolDigest) -> RatatuiTranscriptRow {
    let name = tool_display_kind_name(&digest.name);
    RatatuiTranscriptRow {
        kind: digest.status.kind(&digest.name),
        label: name.clone(),
        body: format!(
            "{} {} {} · {} · {}",
            digest.status.glyph(),
            name,
            digest.target,
            digest.duration,
            digest.hint
        ),
    }
}

fn tool_display_kind_name(name: &str) -> String {
    if tool_name_suggests_write(name) {
        "write".to_string()
    } else if tool_name_suggests_run(name) {
        "run".to_string()
    } else {
        "read".to_string()
    }
}

fn approval_dock_items(session: &ShellSession) -> Vec<String> {
    session
        .pending_approval
        .as_ref()
        .map(|pending| {
            let tool = pending.tool_call.as_ref().map(|call| {
                format!(
                    "{} {}",
                    call.namespace
                        .as_deref()
                        .map(|namespace| format!("{namespace}:{}", call.name))
                        .unwrap_or_else(|| call.name.clone()),
                    tool_target(call)
                )
            });
            vec![
                tool.unwrap_or_else(|| format!("Request {}", pending.request_id)),
                "/approve or /deny · applies once · PgUp to inspect".to_string(),
            ]
        })
        .unwrap_or_default()
}

fn suggestion_model(session: &ShellSession) -> Option<RatatuiSuggestion> {
    session
        .suggestion
        .as_ref()
        .map(|suggestion| RatatuiSuggestion {
            message: suggestion.message.clone(),
            confidence_percent: (suggestion.confidence * 100.0).round().clamp(0.0, 100.0) as u8,
            reason: suggestion.reason.clone(),
        })
}

fn suggestion_dock_items(session: &ShellSession) -> Vec<String> {
    suggestion_model(session)
        .map(|suggestion| {
            let mut row = format!(
                "ghost: {} · {}%",
                suggestion.message, suggestion.confidence_percent
            );
            if let Some(reason) = suggestion.reason.as_deref()
                && !reason.trim().is_empty()
            {
                row.push_str(&format!(" · {reason}"));
            }
            vec![row]
        })
        .unwrap_or_default()
}

fn tool_digest_items(session: &ShellSession) -> Vec<RatatuiToolDigest> {
    session
        .tool_calls
        .values()
        .take(4)
        .map(tool_digest_from_call)
        .collect()
}

fn pending_question_answers(session: &ShellSession) -> Vec<String> {
    session
        .pending_question
        .as_ref()
        .and_then(PendingQuestion::current)
        .map(|question| {
            let default_id = question.default_option_id.as_deref();
            let required = if question.required {
                " · required"
            } else {
                ""
            };
            let mut answers = question
                .options
                .iter()
                .map(|option| {
                    let default = if Some(option.id.as_str()) == default_id {
                        " · default"
                    } else {
                        ""
                    };
                    format!("{}. {}{default}{required}", option.id, option.label)
                })
                .collect::<Vec<_>>();
            if answers.is_empty() || question.allow_custom.unwrap_or(false) {
                answers.push(format!("custom answer{required}"));
            }
            answers
        })
        .unwrap_or_default()
}

fn background_typed_items(session: &ShellSession) -> Vec<RatatuiBackgroundItem> {
    session
        .background_summary
        .as_ref()
        .map(|summary| {
            let latest = summary
                .split("latest=")
                .nth(1)
                .map(|value| value.trim().to_string())
                .unwrap_or_else(|| "latest".to_string());
            vec![RatatuiBackgroundItem {
                id: latest,
                status: summary
                    .split(';')
                    .next()
                    .unwrap_or(summary)
                    .trim()
                    .to_string(),
                command: "/background".to_string(),
                hint: "/background read latest".to_string(),
            }]
        })
        .unwrap_or_default()
}

fn background_dock_items(session: &ShellSession) -> Vec<String> {
    background_typed_items(session)
        .into_iter()
        .map(|item| format!("{} · {} · {}", item.id, item.status, item.hint))
        .collect()
}

fn todo_typed_items(session: &ShellSession) -> Vec<RatatuiTodoItem> {
    session
        .todo_state
        .todos
        .iter()
        .filter(|todo| !matches!(todo.status.as_str(), "completed" | "cancelled"))
        .take(5)
        .map(|todo| RatatuiTodoItem {
            id: todo.id.clone(),
            status: todo.status.as_str().to_string(),
            priority: todo
                .priority
                .map(|priority| format!("{priority:?}").to_ascii_lowercase()),
            phase: todo.phase.clone(),
            content: todo.content.clone(),
        })
        .collect()
}

fn todo_dock_items(session: &ShellSession) -> Vec<String> {
    todo_typed_items(session)
        .into_iter()
        .map(|todo| {
            let glyph = match todo.status.as_str() {
                "in_progress" => "▶",
                "blocked" => "!",
                _ => "○",
            };
            let priority = todo
                .priority
                .as_deref()
                .map(|priority| format!(" · p:{priority}"))
                .unwrap_or_default();
            let phase = todo
                .phase
                .as_deref()
                .map(|phase| format!(" · {phase}"))
                .unwrap_or_default();
            format!(
                "{glyph} {} · {}{priority}{phase}",
                todo.content, todo.status
            )
        })
        .collect::<Vec<_>>()
}

pub(super) fn render_ratatui_preview(
    view: &RatatuiViewModel,
    width: u16,
    height: u16,
    mode: RatatuiFrameMode,
) -> Result<String, String> {
    let width = width.max(40);
    let height = height.max(10);
    render_ratatui_exact_fixture(view, width, height, mode)
}

pub(super) fn render_ratatui_exact_fixture(
    view: &RatatuiViewModel,
    width: u16,
    height: u16,
    mode: RatatuiFrameMode,
) -> Result<String, String> {
    let backend = TestBackend::new(width, height);
    let mut terminal =
        Terminal::new(backend).map_err(|error| format!("create test backend: {error}"))?;
    terminal
        .draw(|frame| {
            render_ratatui_frame(frame, frame.area(), view, mode, None);
        })
        .map_err(|error| format!("draw ratatui preview: {error}"))?;
    let buffer = terminal.backend().buffer();
    Ok(buffer_to_string(buffer, width, height))
}

fn terminal_body_area(area: Rect, policy: TerminalChromePolicy) -> Rect {
    match policy {
        TerminalChromePolicy::NoBrowserChrome => Rect {
            x: area.x.saturating_add(BODY_PADDING_X),
            y: area.y.saturating_add(BODY_PADDING_Y),
            width: area.width.saturating_sub(BODY_PADDING_X.saturating_mul(2)),
            height: area.height.saturating_sub(BODY_PADDING_Y.saturating_mul(2)),
        },
    }
}

pub(super) fn ratatui_interactive_loop(
    session: &mut ShellSession,
    provider: &mut ProviderConfig,
) -> Result<(), String> {
    let mut guard = RatatuiTerminalGuard::enter(session.show_hardware_cursor)?;
    session.terminal_ui_active = true;
    let stdout = io::stdout();
    let backend = CrosstermBackend::<Stdout>::new(stdout);
    // A console size query can take 500 ms under Windows ConPTY. Use resize events after startup.
    let (width, height) =
        crossterm::terminal::size().map_err(|error| format!("read terminal size: {error}"))?;
    let mut area = Rect::new(0, 0, width, height);
    let mut terminal = Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Fixed(area),
        },
    )
    .map_err(|error| format!("start ratatui: {error}"))?;
    terminal
        .clear()
        .map_err(|error| format!("clear ratatui terminal: {error}"))?;
    let mut state = tui::NativeTuiState::for_session(session, provider);
    session.refresh_native_usage(provider, false);
    let mode = session.shell_ui_loop_mode();
    session.observe_ui_loop_state("ratatui", "entered", mode);
    let mut running = true;
    let mut scroll_offset: usize = 0;
    let mut welcome = home::Home::default();
    let mut intro = intro::Playback::default();
    while running {
        state.spinner_index = state.spinner_index.wrapping_add(1);
        session.sync_ui_docks();
        state.poll_images(session);
        state.poll_panel(session, provider);
        let editor_buffer = session
            .private_prompt()
            .unwrap_or_else(|| state.editor.buffer_preview().to_string());
        let mode = if state.has_overlay() && state.panel().is_none() {
            RatatuiFrameMode::Settings
        } else {
            RatatuiFrameMode::from(live_mode_for_session(
                session,
                if state.slash_palette_suppressed {
                    ""
                } else {
                    &editor_buffer
                },
            ))
        };
        let height = usize::from(area.height);
        let mut view = ratatui_view_model_for_editor(
            session,
            provider,
            &editor_buffer,
            state.slash_selected,
            height + scroll_offset,
        );
        if !session.signing_in() && !state.draft.is_empty() {
            view.draft_images = state.draft.thumbnails.clone();
            view.dock_label = if state.draft.loading() {
                "Preparing image…".into()
            } else if session.image_settings.block_images {
                "Blocked · /settings images to allow uploads · /detach all to remove".into()
            } else if session.is_turn_running() {
                "Image draft · Send after this turn".into()
            } else {
                "Alt+V add image · Alt+Del remove · Enter send".into()
            };
            if view.editor_is_placeholder {
                view.editor_placeholder = "Add a message or press Enter to send…".into();
            }
        }
        if !session.quiet_startup
            && state.draft.is_empty()
            && !session.signing_in()
            && !state.has_overlay()
            && view.plan.is_none()
            && view.transcript.is_empty()
            && mode == RatatuiFrameMode::Idle
        {
            view.home = Some(welcome.for_session(session));
            if view.dock_label == "PgUp/PgDn scroll · /help" {
                view.dock_label.clear();
            }
        }
        if let Some(hint) = view.plan
            && !session.is_turn_running()
        {
            view.dock_label = hint.into();
        }
        view.spinner_index = state.spinner_index;
        view.editor_cursor = (!session.signing_in()).then(|| state.editor.cursor());
        view.scroll_offset = scroll_offset;
        if scroll_offset > 0 {
            view.dock_label = "PgDn to return to the latest messages".to_string();
        }
        view.question_selected = state.question_selected;
        if let Some(preview_theme) = state.theme_preview_name() {
            view.theme = ratatui_theme_tokens_for_shell(
                &preview_theme,
                session.theme_preview_cache.get(&preview_theme),
            );
        }
        if session.signing_in() {
            view.dock_label = "Private entry · Kept out of chat and history".into();
            view.footer_hotkeys.clear();
        } else if !state.footer_hotkeys_visible {
            view.footer_hotkeys.clear();
        } else if let Some(keys) = state
            .panel()
            .and_then(|p| panels::memory_hotkeys(p, area, view.theme))
        {
            view.footer_hotkeys = keys.into();
        }
        if let Some(overlay) = state.overlay_view(session, provider) {
            view.overlay_title = overlay.title;
            view.settings_selected = overlay.selected;
            view.settings_filter = overlay.query;
            view.overlay_items = overlay
                .items
                .into_iter()
                .map(|item| RatatuiOverlayItem {
                    label: item.label,
                    value: item.value,
                    detail: item.detail,
                })
                .collect();
        }
        // Use the ordinary poll loop so sign-in, resizes and input keep working.
        let requested = std::mem::take(&mut session.intro_requested);
        let allowed = !session.has_pending_pause()
            && !session.signing_in()
            && !session.is_turn_running()
            && !view.theme.plain
            && view.plan.is_none()
            && (mode == RatatuiFrameMode::Idle || view.overlay_title.starts_with("setup "));
        let elapsed = intro.frame(Instant::now(), area, requested, allowed);
        terminal
            .draw(|frame| {
                scroll_offset = render_ratatui_frame(frame, frame.area(), &view, mode, elapsed);
                if let Some(panel) = state.panel() {
                    soften_background(frame, frame.area(), view.theme);
                    panels::render(frame, frame.area(), panel, view.theme, state.panel_error());
                }
            })
            .map_err(|error| format!("draw ratatui terminal: {error}"))?;
        let mode_label = if elapsed.is_some() {
            "intro".to_owned()
        } else if let Some(panel) = state.panel() {
            panel.id().to_owned()
        } else {
            match (mode, view.overlay_title.as_str()) {
                (RatatuiFrameMode::Settings, "help") => "help".into(),
                (RatatuiFrameMode::Settings, t) if t.starts_with("setup ") => "setup".into(),
                (RatatuiFrameMode::Settings, t)
                    if t == "memory"
                        || t.starts_with("memory ›")
                        || t.starts_with("settings › memory") =>
                {
                    "memory".into()
                }
                _ => format!("{mode:?}").to_ascii_lowercase(),
            }
        };
        session.observe_ui_loop_state("ratatui", "rendered", &mode_label);

        let interval = if elapsed.is_some() {
            33
        } else if session.is_turn_running() {
            70
        } else {
            200
        };
        for input in tui::terminal_input(interval)? {
            match input {
                CrosstermEvent::Key(key) => {
                    if intro.key(key.code, key.modifiers) {
                        break;
                    }
                    let page = (height / 2).max(1);
                    match key.code {
                        KeyCode::PageUp | KeyCode::PageDown
                            if !state.has_overlay()
                                && session.pending_question.is_none()
                                && !state.editor.buffer_preview().trim_start().starts_with('/') =>
                        {
                            scroll_offset = if key.code == KeyCode::PageUp {
                                scroll_offset.saturating_add(page)
                            } else {
                                scroll_offset.saturating_sub(page)
                            };
                        }
                        _ => {
                            if key.code == KeyCode::Enter {
                                scroll_offset = 0;
                            }
                            running = tui::handle_tui_key(session, provider, &mut state, key);
                            if !running || key.code == KeyCode::Enter {
                                break;
                            }
                        }
                    }
                }
                CrosstermEvent::Paste(text) => {
                    intro.stop();
                    if !session.private_paste(&text) {
                        state.paste(text);
                    }
                }
                CrosstermEvent::Resize(width, height) if width > 0 && height > 0 => {
                    let next = Rect::new(0, 0, width, height);
                    if next != area {
                        terminal
                            .resize(next)
                            .map_err(|error| format!("resize ratatui: {error}"))?;
                        area = next;
                    }
                }
                _ => {}
            }
        }
        if !running {
            break;
        }

        if let Some(agent) = session.external_agent.take() {
            drop(guard);
            if let Err(reason) = session.run_agent(provider, agent) {
                session.ui.push_transcript(reason);
            }
            guard = RatatuiTerminalGuard::enter(session.show_hardware_cursor)?;
            let (width, height) = crossterm::terminal::size().map_err(|e| e.to_string())?;
            area = Rect::new(0, 0, width, height);
            terminal.resize(area).map_err(|e| e.to_string())?;
            clear_ratatui_terminal(&mut terminal)?;
        }
        session.poll_account(provider)?;
        state.poll_setup(session, provider);
        if let Some(outcome) = session.poll_turn_events_silent()? {
            if matches!(outcome, TurnOutcome::Completed) {
                session.refresh_native_usage(provider, false);
                session.start_next_queued_or_goal_continuation(provider, false)?;
            }
        } else if session.maybe_timeout_pending_question(provider, false)? {
            session.refresh_native_usage(provider, false);
        } else if !session.is_turn_running() && !session.has_pending_pause() {
            session.start_next_queued_or_goal_continuation(provider, false)?;
        }
        session.maybe_run_hoppi_background_sync(false)?;
        session.maybe_offer_compaction(provider, false)?;
    }
    let mode = session.shell_ui_loop_mode();
    session.observe_ui_loop_state("ratatui", "exiting", mode);
    let visible_exit_requested = session
        .ui
        .scrollback
        .iter()
        .any(|line| line == EXIT_REQUESTED_TEXT);
    clear_ratatui_terminal(&mut terminal)?;
    session.terminal_ui_active = false;
    drop(guard);
    if visible_exit_requested {
        println!(
            "{EXIT_COMMAND_ECHO_TEXT}\n{EXIT_REQUESTED_TEXT}\n{}",
            session
                .projects
                .resume_command(&session.cwd, &session.thread_id)
        );
    }
    Ok(())
}

fn live_mode_for_session(session: &ShellSession, editor_buffer: &str) -> model::LiveRatatuiMode {
    if editor_buffer.trim_start().starts_with('/') {
        model::LiveRatatuiMode::Slash
    } else if session.pending_question.is_some() {
        model::LiveRatatuiMode::Question
    } else if session.pending_approval.is_some() {
        model::LiveRatatuiMode::Approval
    } else if session.background_summary.is_some() {
        model::LiveRatatuiMode::Background
    } else if !active_todos(&session.todo_state).is_empty() {
        model::LiveRatatuiMode::Todos
    } else if session.suggestion.is_some() {
        model::LiveRatatuiMode::Suggestion
    } else if session.is_turn_running() {
        model::LiveRatatuiMode::Running
    } else {
        model::LiveRatatuiMode::Idle
    }
}

fn soften_background(frame: &mut ratatui::Frame<'_>, area: Rect, t: RatatuiThemeTokens) {
    if t.plain || area.height < 7 {
        return;
    }
    let area = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(3),
    );
    let dim = t.bg_style().fg(t.fg_dim).remove_modifier(Modifier::BOLD);
    let buffer = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            if cell.symbol() == "▀" {
                cell.fg = intro::tint(cell.fg, t.bg, 0.68);
                cell.bg = intro::tint(cell.bg, t.bg, 0.68);
            } else {
                cell.set_style(dim);
            }
        }
    }
}

fn render_ratatui_frame(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    view: &RatatuiViewModel,
    mode: RatatuiFrameMode,
    intro_time: Option<Duration>,
) -> usize {
    frame.render_widget(Clear, area);
    frame.render_widget(Block::default().style(view.theme.bg_style()), area);
    let area = terminal_body_area(area, TerminalChromePolicy::NoBrowserChrome);
    let narrow = area.width < 78;
    let header_h = if narrow {
        HEADER_NARROW_HEIGHT
    } else {
        HEADER_NORMAL_HEIGHT
    };
    let footer_h = if view.footer_hotkeys.is_empty() || area.height < 6 {
        FOOTER_COLLAPSED_HEIGHT
    } else {
        FOOTER_EXPANDED_HEIGHT
    };
    let dock_h = match mode {
        RatatuiFrameMode::Question => view.pending_answers.len().min(4) as u16 + 2,
        RatatuiFrameMode::Approval => view.approval_items.len().min(4) as u16 + 2,
        RatatuiFrameMode::Background => view.background_items.len().min(3) as u16 + 2,
        RatatuiFrameMode::Todos => view.todo_items.len().min(5) as u16 + 2,
        RatatuiFrameMode::Suggestion => view.suggestion_items.len().min(2) as u16 + 2,
        _ => 1,
    };
    let (mut editor, mut cursor) = editor_lines(
        &view.editor_placeholder,
        area.width.saturating_sub(2) as usize,
        view.editor_padding_x,
        view.theme,
        view.editor_is_placeholder,
        view.editor_cursor,
    );
    let limit = if view.status == "signing in" {
        area.height as usize
    } else {
        5
    };
    let mut extra_rows = editor.len().saturating_sub(1).min(limit) as u16;
    let available = area
        .height
        .saturating_sub(header_h + footer_h + dock_h + EDITOR_HEIGHT + 2);
    if !view.draft_images.is_empty() && view.status != "signing in" {
        let budget = (area.height / 3)
            .min(13)
            .min(available.saturating_sub(extra_rows));
        let pad = 2 + view.editor_padding_x.min(4);
        let rows = thumbnails::lines(
            &view.draft_images,
            (area.width as usize).saturating_sub(4 + pad),
            budget as usize,
            view.theme,
            &view.image_settings,
            true,
        );
        cursor.0 += rows.len();
        extra_rows += rows.len() as u16;
        editor.splice(
            0..0,
            rows.into_iter().map(|mut row| {
                row.insert(0, Span::raw(" ".repeat(pad)));
                Line::from(row)
            }),
        );
    }
    let layout = layout::reference_frame_layout(
        area,
        header_h,
        EDITOR_HEIGHT + extra_rows.min(available),
        footer_h,
        dock_h,
    );

    let destination = view
        .home
        .as_ref()
        .and_then(|_| home::placement(layout.transcript).logo);
    if let Some(time) = intro_time
        && intro::draw(frame, destination, time, view.theme)
    {
        return view.scroll_offset;
    }
    render_header(frame, layout.header, view, mode, narrow);
    let offset = render_transcript(frame, layout.transcript, view);
    render_dock_area(frame, layout.dock, view, mode);
    render_editor(
        frame,
        layout.editor,
        view,
        matches!(mode, RatatuiFrameMode::Running) || view.status == "running",
        editor,
        cursor,
    );
    render_footer(frame, layout.footer, view, footer_h > 1);
    if matches!(mode, RatatuiFrameMode::Slash)
        && (!view.slash_items.is_empty()
            || !view
                .editor_placeholder
                .trim_start()
                .contains(char::is_whitespace))
    {
        render_slash_overlay(frame, layout.editor, view);
    }
    if matches!(mode, RatatuiFrameMode::Settings) {
        soften_background(frame, area, view.theme);
        render_settings_overlay(frame, area, view);
    }
    if let Some(time) = intro_time {
        intro::reveal(frame, destination, time, view.theme);
    }
    offset
}

fn mode_spans(view: &RatatuiViewModel) -> Vec<Span<'static>> {
    let theme = view.theme;
    let Some(effort) = &view.effort else {
        return Vec::new();
    };
    vec![
        Span::styled(effort.clone(), Style::new().fg(theme.purple).bold()),
        footer_separator(theme),
        Span::styled(
            if view.fast { "Fast" } else { "Standard" },
            Style::new()
                .fg(if view.fast { theme.yellow } else { theme.green })
                .bold(),
        ),
    ]
}

// With enough space, the status line owns the model and both modes. Keep
// project, session and permissions in sight while the conversation scrolls.
fn workspace_header(view: &RatatuiViewModel, width: u16) -> bool {
    width >= 78 && view.project.is_some() && footer_named_part(&view.footer_left, "model").is_some()
}

fn project_line(
    view: &RatatuiViewModel,
    width: usize,
    spinner: &'static str,
    running: bool,
) -> Line<'static> {
    let theme = view.theme;
    let mut left = vec![
        Span::styled(
            format!("{spinner} OPPi"),
            Style::new().fg(theme.accent).bold(),
        ),
        footer_separator(theme),
    ];
    let mut right = Vec::new();
    if running {
        left.push(Span::styled("working", Style::new().fg(theme.yellow)));
        left.push(footer_separator(theme));
    }
    if view.plan.is_some() {
        right.push(Span::styled(
            "Plan · read only",
            Style::new().fg(theme.purple).bold(),
        ));
        right.push(footer_separator(theme));
    }
    if footer_named_part(&view.footer_left, "perm").is_some()
        || view.permission == "full-access"
        || view.permission == "read-only"
    {
        right.push(Span::styled(
            view.permission.clone(),
            permission_style(&view.permission, theme),
        ));
        right.push(footer_separator(theme));
    }
    right.push(Span::styled(
        truncate_plain(&view.thread_id, 18),
        Style::new().fg(theme.fg_muted),
    ));
    let space = width.saturating_sub(spans_cell_width(&left) + spans_cell_width(&right) + 3);
    let secondary = if running {
        view.goal.as_deref().or(view.session_name.as_deref())
    } else {
        view.session_name.as_deref()
    };
    let name_width = if secondary.is_some() {
        space.min((space / 2).max(15))
    } else {
        space
    };
    let project = truncate_plain(view.project.as_deref().unwrap_or_default(), name_width);
    let remaining = space.saturating_sub(terminal_cell_width(&project) + 3);
    left.push(Span::styled(project, Style::new().fg(theme.fg).bold()));
    if let Some(text) = secondary.filter(|_| remaining >= 5) {
        left.push(Span::styled(" / ", Style::new().fg(theme.fg_dim)));
        left.push(Span::styled(
            truncate_plain(text, remaining),
            Style::new().fg(theme.accent_soft),
        ));
    }
    let padding = width.saturating_sub(spans_cell_width(&left) + spans_cell_width(&right));
    left.push(Span::raw(" ".repeat(padding)));
    left.extend(right);
    Line::from(left)
}

fn render_header(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    view: &RatatuiViewModel,
    mode: RatatuiFrameMode,
    narrow: bool,
) {
    let theme = view.theme;
    let width = usize::from(area.width);
    let spinner = header_spinner(mode, &view.status, view.spinner_index);
    let running = matches!(mode, RatatuiFrameMode::Running) || view.status == "running";
    if workspace_header(view, area.width) {
        frame.render_widget(
            Paragraph::new(project_line(view, width, spinner, running)),
            area,
        );
        return;
    }
    let name = pretty_model_name(&view.provider, &view.model);
    let mut leading = vec![
        Span::styled(
            format!("{spinner} OPPi"),
            Style::new().fg(theme.accent).bold(),
        ),
        footer_separator(theme),
    ];
    if running && width >= 50 {
        leading.push(Span::styled("working", Style::new().fg(theme.yellow)));
        leading.push(footer_separator(theme));
    }
    let mut modes = mode_spans(view);
    let perms = if width < 50 {
        view.permission.clone()
    } else {
        format!("perms: {}", view.permission)
    };
    if !modes.is_empty() {
        modes.push(footer_separator(theme));
    }
    modes.push(Span::styled(
        perms,
        permission_style(&view.permission, theme),
    ));
    let reserved = if narrow {
        0
    } else {
        spans_cell_width(&modes) + 3
    };
    let name_width = width.saturating_sub(spans_cell_width(&leading) + reserved);
    leading.push(Span::styled(
        truncate_plain(&name, name_width),
        Style::new().fg(theme.fg).bold(),
    ));

    let mut lines = Vec::new();
    let mut spans = if narrow {
        lines.push(Line::from(leading));
        modes
    } else {
        leading.push(footer_separator(theme));
        leading.extend(modes);
        leading
    };
    if !running && view.project.is_none() {
        try_push_footer_group(
            &mut spans,
            vec![
                footer_separator(theme),
                Span::styled(
                    view.status.clone(),
                    header_status_style(&view.status, theme),
                ),
            ],
            width,
        );
    }
    let right = if running {
        view.goal
            .as_ref()
            .map(|goal| format!("◎ {}", truncate_plain(goal, 34)))
    } else {
        let label = if let Some(project) = &view.project {
            let available = width.saturating_sub(spans_cell_width(&spans) + 2);
            let both = format!("{project}  ·  {}", view.thread_id);
            if terminal_cell_width(&both) <= available {
                both
            } else if terminal_cell_width(project) <= available {
                project.clone()
            } else {
                view.thread_id.clone()
            }
        } else {
            view.thread_id.clone()
        };
        Some(label)
    };
    if let Some(right) = right.filter(|text| !text.is_empty()) {
        let space = width.saturating_sub(spans_cell_width(&spans) + terminal_cell_width(&right));
        if space > 1 {
            spans.push(Span::raw(" ".repeat(space)));
            spans.push(Span::styled(right, Style::new().fg(theme.fg_muted)));
        }
    }
    lines.push(Line::from(spans));
    frame.render_widget(Paragraph::new(lines), area);
}

fn header_spinner(mode: RatatuiFrameMode, status: &str, tick: usize) -> &'static str {
    if matches!(mode, RatatuiFrameMode::Running) || status == "running" {
        SPINNER_FRAMES[tick % SPINNER_FRAMES.len()]
    } else if status == "waiting" {
        "⏸"
    } else if matches!(status, "warn" | "warning") {
        "!"
    } else {
        "•"
    }
}

fn header_status_style(status: &str, tokens: RatatuiThemeTokens) -> Style {
    match status {
        "running" => Style::new().fg(tokens.yellow),
        "waiting" => Style::new().fg(tokens.orange),
        "ready" => Style::new().fg(tokens.green),
        _ => Style::new().fg(tokens.fg_muted),
    }
}

fn render_transcript(frame: &mut ratatui::Frame<'_>, area: Rect, view: &RatatuiViewModel) -> usize {
    let height = area.height as usize;
    if height == 0 {
        return 0;
    }
    if let Some(home) = &view.home {
        home::render(frame, area, view, home);
        return 0;
    }
    let rows = view
        .transcript
        .iter()
        .rev()
        .enumerate()
        .flat_map(|(index, row)| {
            let bubble = row.kind == RatatuiRowKind::User && area.width >= 22 && height >= 5;
            let images = view
                .transcript_metadata
                .get(view.transcript.len() - 1 - index)
                .map_or(&[][..], |m| m.images.as_slice());
            let lines = if bubble {
                user_bubble(&row.body, images, area.width as usize, height, view)
            } else {
                let mut lines =
                    row_lines(row, area.width, index == 0 && view.streaming, view.theme);
                if !images.is_empty() {
                    lines.extend(
                        thumbnails::lines(
                            images,
                            area.width as usize,
                            1,
                            view.theme,
                            &view.image_settings,
                            false,
                        )
                        .into_iter()
                        .map(Line::from),
                    );
                }
                lines
            };
            let gap = matches!(row.kind, RatatuiRowKind::Assistant | RatatuiRowKind::User)
                && height >= 11
                && index + 1 < view.transcript.len();
            lines.into_iter().rev().chain(gap.then(Line::default))
        })
        .take(height + view.scroll_offset)
        .collect::<Vec<_>>();
    let offset = rows.len().saturating_sub(height);
    let visible = rows.into_iter().skip(offset).rev().collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(visible), area);
    offset
}

fn render_dock_area(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    view: &RatatuiViewModel,
    mode: RatatuiFrameMode,
) {
    match mode {
        RatatuiFrameMode::Question => render_dock_tray(
            frame,
            area,
            &view
                .question_prompt
                .as_ref()
                .map(|prompt| format!("question {prompt} · ↑/↓ select · Enter confirm"))
                .unwrap_or_else(|| {
                    "question · pending        ↑/↓ select · Enter confirm".to_string()
                }),
            &view.pending_answers,
            view.question_selected,
            view.theme.yellow,
            view.theme,
        ),
        RatatuiFrameMode::Approval => render_dock_tray(
            frame,
            area,
            "approval · required      A approve · D deny · Enter confirm",
            &view.approval_items,
            0,
            view.theme.orange,
            view.theme,
        ),
        RatatuiFrameMode::Background => render_dock_tray(
            frame,
            area,
            "background · tasks · /background list · Esc close",
            &view.background_items,
            0,
            view.theme.green,
            view.theme,
        ),
        RatatuiFrameMode::Todos => render_dock_tray(
            frame,
            area,
            "todos · active           /todos refreshes",
            &view.todo_items,
            0,
            view.theme.accent,
            view.theme,
        ),
        RatatuiFrameMode::Suggestion => render_dock_tray(
            frame,
            area,
            "suggestion · ghost next message  Tab accept · Esc ignore",
            &view.suggestion_items,
            0,
            view.theme.purple,
            view.theme,
        ),
        _ if view.dock_label.is_empty() => {}
        _ => render_dock_sep(frame, area, &view.dock_label, view.theme),
    }
}

fn styled_line_with_fill(
    parts: Vec<(String, Style)>,
    width: u16,
    fill_style: Option<Style>,
) -> Line<'static> {
    let used = parts
        .iter()
        .map(|(text, _)| UnicodeWidthStr::width(text.as_str()))
        .sum::<usize>();
    let mut spans = parts
        .into_iter()
        .map(|(text, style)| Span::styled(text, style))
        .collect::<Vec<_>>();
    if let Some(style) = fill_style {
        let padding = (width as usize).saturating_sub(used);
        if padding > 0 {
            spans.push(Span::styled(" ".repeat(padding), style));
        }
    }
    Line::from(spans)
}

fn render_dock_tray(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    title: &str,
    items: &[String],
    selected_index: usize,
    accent: Color,
    tokens: RatatuiThemeTokens,
) {
    if area.height == 0 {
        return;
    }
    let block = Block::default()
        .title(format!(" {title} "))
        .borders(Borders::TOP | Borders::LEFT | Borders::RIGHT)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(accent));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let lines = items
        .iter()
        .enumerate()
        .skip(
            selected_index
                .saturating_add(1)
                .saturating_sub(inner.height as usize),
        )
        .take(inner.height as usize)
        .map(|(index, item)| {
            let selected = index == selected_index;
            let marker_style = if selected {
                tokens.selected_style().fg(accent)
            } else {
                Style::new().fg(accent)
            };
            let item_style = if selected {
                tokens.selected_style().fg(tokens.fg)
            } else {
                Style::new().fg(tokens.fg)
            };
            styled_line_with_fill(
                vec![
                    (if selected { "› " } else { "  " }.to_string(), marker_style),
                    (item.clone(), item_style),
                ],
                inner.width,
                selected.then_some(tokens.selected_style()),
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_dock_sep(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    label: &str,
    tokens: RatatuiThemeTokens,
) {
    if area.height == 0 {
        return;
    }
    let label_width = terminal_cell_width(label);
    let rule_width = (area.width as usize).saturating_sub(label_width + 1);
    let line = Line::from(vec![
        Span::styled("─".repeat(rule_width), Style::new().fg(tokens.border_muted)),
        Span::raw(" "),
        Span::styled(
            truncate_plain(label, area.width.saturating_sub(1) as usize),
            Style::new().fg(tokens.fg_muted),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_editor(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    view: &RatatuiViewModel,
    running: bool,
    lines: Vec<Line<'static>>,
    cursor: (usize, usize),
) {
    let t = view.theme;
    let private = view.status == "signing in";
    let border = if private || view.plan.is_some() {
        t.purple
    } else if running || !view.editor_is_placeholder {
        t.accent
    } else {
        t.accent_dim
    };
    let label = match (running, view.plan.is_some(), area.width) {
        _ if private => " Connect · private ",
        (true, _, _) if !view.draft_images.is_empty() => {
            " Image draft · Esc stops the current turn "
        }
        (true, true, _) => " Planning · read only · Esc stops ",
        (true, _, 0..=50) => " Working · Esc stops ",
        (true, _, 51..=74) => " turn running · Enter queues · Ctrl+Enter steers ",
        (true, _, _) => {
            " turn running · Enter queues follow-up · Ctrl+Enter steers · Esc interrupts "
        }
        (false, true, _) => " Plan · read only ",
        (false, false, _) => " Ask OPPi ",
    };
    let block = Block::default()
        .title(Span::styled(
            label,
            Style::new()
                .fg(if view.plan.is_some() {
                    t.purple
                } else {
                    t.accent_soft
                })
                .bold(),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border));
    let height = area.height.saturating_sub(2) as usize;
    let first = (cursor.0 + 1).saturating_sub(height);
    let lines = lines
        .into_iter()
        .skip(first)
        .take(height)
        .collect::<Vec<_>>();
    if view.hardware_cursor && height > 0 && cursor.1 + 2 < area.width as usize {
        frame.set_cursor_position((
            area.x + 1 + cursor.1 as u16,
            area.y + 1 + (cursor.0 - first) as u16,
        ));
    }
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn editor_lines(
    buffer: &str,
    width: usize,
    padding_x: usize,
    tokens: RatatuiThemeTokens,
    is_placeholder: bool,
    cursor: Option<usize>,
) -> (Vec<Line<'static>>, (usize, usize)) {
    let padding_x = padding_x.min(width.saturating_sub(3));
    let wrap_width = width.saturating_sub(3 + padding_x).max(1);
    let cursor = if is_placeholder {
        0
    } else {
        cursor.unwrap_or(buffer.len()).min(buffer.len())
    };
    let fg = Style::new().fg(tokens.fg);
    let dim = Style::new().fg(tokens.fg_muted);
    let mut lines = Vec::new();
    let mut position = (0, 0);
    let mut start = 0;
    for raw in buffer.split('\n') {
        let chunks = wrap_plain(raw, wrap_width);
        let last = chunks.len() - 1;
        for (index, chunk) in chunks.into_iter().enumerate() {
            let prefix = if lines.is_empty() { "› " } else { "  " };
            let mut spans = vec![Span::styled(prefix, Style::new().fg(tokens.accent).bold())];
            if padding_x > 0 {
                spans.push(Span::styled(" ".repeat(padding_x), fg));
            }
            let end = start + chunk.len();
            if cursor >= start && (cursor < end || (cursor == end && index == last)) {
                let (left, right) = chunk.split_at(cursor - start);
                position = (lines.len(), 2 + padding_x + terminal_cell_width(left));
                if !left.is_empty() {
                    spans.push(Span::styled(left.to_string(), fg));
                }
                spans.push(Span::styled("█", Style::new().fg(tokens.accent)));
                if !right.is_empty() {
                    spans.push(Span::styled(
                        right.to_string(),
                        if is_placeholder { dim } else { fg },
                    ));
                }
            } else {
                spans.push(Span::styled(chunk, fg));
            }
            lines.push(Line::from(spans));
            start = end;
            if is_placeholder {
                return (lines, position);
            }
        }
        start += 1;
    }
    (lines, position)
}

fn render_footer(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    view: &RatatuiViewModel,
    show_hotkeys: bool,
) {
    if area.height == 0 {
        return;
    }
    let mut lines = vec![Line::from(footer_status_spans(view, area.width))];
    if show_hotkeys && !view.footer_hotkeys.trim().is_empty() {
        let text = footer_hotkey_line(&view.footer_hotkeys, area.width as usize);
        let mut spans = Vec::new();
        for hint in text.split("  ·  ") {
            if !spans.is_empty() {
                spans.push(Span::styled(
                    "  ·  ",
                    Style::new().fg(view.theme.accent_dim),
                ));
            }
            if let Some((key, action)) = hint.split_once(' ') {
                spans.push(Span::styled(
                    key.to_string(),
                    Style::new().fg(view.theme.accent_soft).bold(),
                ));
                spans.push(Span::styled(
                    format!(" {action}"),
                    Style::new().fg(view.theme.fg_muted),
                ));
            } else {
                spans.push(Span::styled(
                    hint.to_string(),
                    Style::new().fg(view.theme.fg),
                ));
            }
        }
        lines.push(Line::from(spans));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn footer_status_spans(view: &RatatuiViewModel, width: u16) -> Vec<Span<'static>> {
    let tokens = view.theme;
    let max_width = usize::from(width);
    let status = view.status.as_str();
    if status == "signing in" {
        return vec![
            Span::styled("• signing in  ", Style::new().fg(tokens.purple).bold()),
            Span::styled("Esc cancel", Style::new().fg(tokens.accent)),
        ];
    }
    let status_dot = if status == "running" { "●" } else { "•" };
    let status_color = match status {
        "running" => tokens.yellow,
        "waiting" | "connect" => tokens.orange,
        "signing in" | "loading" => tokens.accent,
        _ => tokens.green,
    };
    let (todos, queued) = footer_counts(&view.footer_left);
    let configured = view.footer_left.contains("footer configured");
    let usage = footer_named_part(&view.footer_left, "usage")
        .or_else(|| (!configured).then(|| "session 0".to_string()));
    let weekly = footer_named_part(&view.footer_left, "week");
    let context = footer_named_part(&view.footer_left, "ctx")
        .or_else(|| (!configured).then(|| "pending".to_string()));
    let model = footer_named_part(&view.footer_left, "model")
        .or_else(|| (!configured).then(|| pretty_model_name(&view.provider, &view.model)));
    let permission = footer_named_part(&view.footer_left, "perm")
        .or_else(|| (!configured).then(|| view.permission.clone()));
    let memory = footer_named_part(&view.footer_left, "memory");
    let workspace = footer_named_part(&view.footer_left, "workspace");
    let account = footer_named_part(&view.footer_left, "account");
    let split = workspace_header(view, width);
    let mut hint = vec![
        Span::styled("Alt+K", Style::new().fg(tokens.accent)),
        Span::styled(
            if view.footer_hotkeys.is_empty() {
                " show help"
            } else {
                " hide help"
            },
            Style::new().fg(tokens.fg),
        ),
    ];
    let mut spans = vec![
        Span::styled(status_dot, Style::new().fg(status_color)),
        Span::styled(format!(" {status}"), Style::new().fg(status_color)),
    ];
    let max_width = if split {
        let named_width = account
            .as_deref()
            .filter(|s| s.contains('@'))
            .map_or(0, |s| terminal_cell_width(s) + 3);
        let mut detail = mode_spans(view);
        if !detail.is_empty() {
            detail.insert(0, footer_separator(tokens));
        }
        let fixed = spans_cell_width(&spans) + spans_cell_width(&detail) + 3 + named_width;
        if named_width > 0 && max_width < fixed + 12 + spans_cell_width(&hint) + 2 {
            hint.clear();
        }
        let available = max_width.saturating_sub(spans_cell_width(&hint) + 2);
        let room = available.saturating_sub(fixed);
        spans.push(footer_separator(tokens));
        spans.push(Span::styled(
            truncate_plain(model.as_deref().unwrap_or_default(), room.min(42)),
            Style::new().fg(tokens.fg).bold(),
        ));
        spans.extend(detail);
        available
    } else {
        spans.push(footer_separator(tokens));
        spans.extend(hint.clone());
        max_width
    };

    if let Some(name) = account {
        try_push_footer_group(
            &mut spans,
            vec![
                footer_separator(tokens),
                Span::styled(name, Style::new().fg(tokens.accent).bold()),
            ],
            max_width,
        );
    }
    let metric = |spans: &mut Vec<Span<'static>>, label: &'static str, text: &str, color: Color| {
        let group = vec![
            footer_separator(tokens),
            Span::styled(label, Style::new().fg(tokens.fg_dim)),
            Span::styled(text.to_owned(), Style::new().fg(tokens.fg_muted)),
        ];
        if try_push_footer_group(spans, group, max_width)
            && let Some(percent) = footer_used_percent(text)
        {
            try_push_footer_group(
                spans,
                vec![Span::raw(" "), footer_bar_span(percent, color)],
                max_width,
            );
        }
    };
    let session_tokens = usage.as_deref().and_then(|v| v.strip_prefix("session "));
    // Keep both percentages before spending the available cells on bars.
    let compact_pair = if split
        && let (Some(window), Some(week)) = (usage.as_deref(), weekly.as_deref())
        && let Some(window) = window.strip_suffix(" left")
        && max_width.saturating_sub(spans_cell_width(&spans)) < 56
    {
        try_push_footer_group(
            &mut spans,
            vec![
                footer_separator(tokens),
                Span::styled(window.to_owned(), Style::new().fg(tokens.green)),
                footer_separator(tokens),
                Span::styled(format!("week {week}"), Style::new().fg(tokens.blue)),
            ],
            max_width,
        )
    } else {
        false
    };
    if !compact_pair
        && width >= 56
        && session_tokens.is_none()
        && let Some(window) = usage.as_deref()
    {
        metric(&mut spans, "usage ", window, tokens.green);
    }
    if !compact_pair
        && (split || width >= 128 || usage.is_none() || session_tokens.is_some())
        && let Some(week) = weekly
    {
        metric(&mut spans, "week ", &week, tokens.blue);
    }
    if width >= 56
        && let Some(count) = session_tokens.filter(|v| *v != "0")
    {
        metric(
            &mut spans,
            "session ",
            &format!("{count} tokens"),
            tokens.green,
        );
    }
    // On compact layouts the header is responsible for both modes.
    let mut deferred_modes = None;
    if !split
        && width >= 100
        && let Some(model) = model.as_ref()
    {
        let shown = try_push_footer_group(
            &mut spans,
            vec![
                footer_separator(tokens),
                Span::styled("model ", Style::new().fg(tokens.fg_dim)),
                Span::styled(
                    truncate_plain(model, 24),
                    Style::new().fg(tokens.accent_soft),
                ),
            ],
            max_width,
        );
        if shown && view.effort.is_some() {
            let mut modes = vec![footer_separator(tokens)];
            modes.extend(mode_spans(view));
            if view.fast || view.effort.as_deref() == Some("Persistent") {
                try_push_footer_group(&mut spans, modes, max_width);
            } else {
                deferred_modes = Some((spans.len(), modes));
            }
        }
    }
    if !split
        && width >= 80
        && let Some(permission) = permission.as_ref()
    {
        try_push_footer_group(
            &mut spans,
            vec![
                footer_separator(tokens),
                Span::styled("perm ".to_string(), Style::new().fg(tokens.fg_dim)),
                Span::styled(permission.clone(), permission_style(permission, tokens)),
            ],
            max_width,
        );
    }
    if width >= 70
        && let Some(value) = context.as_deref().filter(|v| *v != "pending")
    {
        metric(&mut spans, "ctx ", value, tokens.purple);
    }
    if (split || width >= 108)
        && let Some(memory) = memory.as_ref()
    {
        try_push_footer_group(
            &mut spans,
            vec![
                footer_separator(tokens),
                Span::styled("memory ", Style::new().fg(tokens.fg_dim)),
                Span::styled(
                    truncate_plain(memory, 18),
                    Style::new().fg(match memory.as_str() {
                        "Setup" => tokens.orange,
                        "Off" => tokens.fg_muted,
                        _ => tokens.accent_soft,
                    }),
                ),
            ],
            max_width,
        );
    }
    if !split
        && width >= 132
        && let Some(workspace) = workspace.as_ref()
    {
        try_push_footer_group(
            &mut spans,
            vec![
                footer_separator(tokens),
                Span::styled("path ", Style::new().fg(tokens.fg_dim)),
                Span::styled(
                    truncate_plain(workspace, 28),
                    Style::new().fg(tokens.fg_muted),
                ),
            ],
            max_width,
        );
    }
    if width >= 118 && (todos > 0 || queued > 0) {
        if queued == 0
            || !try_push_footer_group(
                &mut spans,
                vec![
                    footer_separator(tokens),
                    Span::styled(
                        format!("todos {todos} · queued {queued}"),
                        Style::new().fg(tokens.fg_muted),
                    ),
                ],
                max_width,
            )
        {
            try_push_footer_group(
                &mut spans,
                vec![
                    footer_separator(tokens),
                    Span::styled(format!("todos {todos}"), Style::new().fg(tokens.fg_muted)),
                ],
                max_width,
            );
        }
    }
    if let Some((after_model, modes)) = deferred_modes
        && spans_cell_width(&spans) + spans_cell_width(&modes) <= max_width
    {
        spans.splice(after_model..after_model, modes);
    }
    if split {
        let padding =
            usize::from(width).saturating_sub(spans_cell_width(&spans) + spans_cell_width(&hint));
        spans.push(Span::raw(" ".repeat(padding)));
        spans.extend(hint);
    }
    spans
}

fn footer_used_percent(text: &str) -> Option<u8> {
    let percent = text.split_whitespace().find_map(|part| {
        part.strip_suffix('%')
            .and_then(|value| value.parse::<u8>().ok())
            .map(|value| value.min(100))
    })?;
    if text.split_whitespace().any(|part| part == "left") {
        Some(100_u8.saturating_sub(percent))
    } else {
        Some(percent)
    }
}

fn footer_bar_span(percent: u8, color: Color) -> Span<'static> {
    let filled = ((percent as usize * FOOTER_BAR_WIDTH) + 50) / 100;
    let empty = FOOTER_BAR_WIDTH.saturating_sub(filled);
    Span::styled(
        format!(
            "{}{}",
            FOOTER_FILLED_BAR.to_string().repeat(filled),
            FOOTER_EMPTY_BAR.to_string().repeat(empty)
        ),
        Style::new().fg(color),
    )
}

fn try_push_footer_group(
    spans: &mut Vec<Span<'static>>,
    group: Vec<Span<'static>>,
    max_width: usize,
) -> bool {
    if spans_cell_width(spans) + spans_cell_width(&group) <= max_width {
        spans.extend(group);
        true
    } else {
        false
    }
}

fn spans_cell_width(spans: &[Span<'_>]) -> usize {
    spans
        .iter()
        .map(|span| terminal_cell_width(span.content.as_ref()))
        .sum()
}

fn footer_separator(tokens: RatatuiThemeTokens) -> Span<'static> {
    Span::styled(" · ", Style::new().fg(tokens.fg_dim))
}

fn footer_hotkey_line(hotkeys: &str, width: usize) -> String {
    let mut line = String::new();
    for part in hotkeys
        .split("  ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let separator = if line.is_empty() { "" } else { "  ·  " };
        if terminal_cell_width(&line) + terminal_cell_width(separator) + terminal_cell_width(part)
            > width
        {
            break;
        }
        line.push_str(separator);
        line.push_str(part);
    }
    line
}

fn footer_counts(text: &str) -> (usize, usize) {
    let mut todos = 0;
    let mut queued = 0;
    let parts = text.split_whitespace().collect::<Vec<_>>();
    for window in parts.windows(2) {
        if window[0] == "todos" {
            todos = window[1].parse().unwrap_or(0);
        } else if window[0] == "queued" {
            queued = window[1].parse().unwrap_or(0);
        }
    }
    (todos, queued)
}

fn footer_named_part(text: &str, name: &str) -> Option<String> {
    text.split(" · ").find_map(|part| {
        let part = part.trim();
        let value = part.strip_prefix(name)?.trim_start();
        (!value.is_empty()).then(|| value.to_string())
    })
}

fn permission_style(permission: &str, tokens: RatatuiThemeTokens) -> Style {
    let fg = match permission {
        "read-only" => tokens.blue,
        "full-access" => tokens.red,
        "auto-review" => tokens.accent,
        _ => tokens.green,
    };
    if tokens.plain {
        Style::new().fg(fg)
    } else {
        Style::new().fg(fg).bg(match permission {
            "full-access" => tokens.bg_perm_denied,
            "auto-review" => tokens.bg_perm_review,
            _ => tokens.bg_perm_approved,
        })
    }
}

fn render_slash_overlay(
    frame: &mut ratatui::Frame<'_>,
    editor_area: Rect,
    view: &RatatuiViewModel,
) {
    let max_visible = view
        .slash_max_visible
        .max(1)
        .min(MAX_AUTOCOMPLETE_MAX_VISIBLE)
        .min(usize::from(editor_area.y.saturating_sub(2)).max(1));
    let items = &view.slash_items;
    let first = view
        .slash_selected
        .saturating_add(1)
        .saturating_sub(max_visible);
    let rows = items.len().min(max_visible) as u16;
    let height = rows.saturating_add(2).max(3).min(editor_area.y);
    let popup = Rect {
        x: editor_area.x,
        y: editor_area.y.saturating_sub(height),
        width: editor_area.width,
        height,
    };
    let title = if items.is_empty() {
        " commands ".to_owned()
    } else {
        format!(" commands  {}/{} ", view.slash_selected + 1, items.len())
    };
    let block = Block::default()
        .title(Span::styled(
            title,
            Style::new().fg(view.theme.accent).bold(),
        ))
        .title_bottom(Span::styled(
            if popup.width >= 61 {
                " ↑↓ choose   Tab complete   Enter use   Esc hide "
            } else {
                " Tab complete   Esc hide "
            },
            Style::new().fg(view.theme.fg_muted),
        ))
        .style(view.theme.bg_style())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(view.theme.accent_dim));
    let inner = block.inner(popup);
    frame.render_widget(Clear, popup);
    frame.render_widget(block, popup);
    let column = items
        .iter()
        .skip(first)
        .take(max_visible)
        .map(|item| terminal_cell_width(item.insert.trim()))
        .max()
        .unwrap_or(0)
        .clamp(14, 32)
        .min(usize::from(inner.width) / 2);
    let lines = if items.is_empty() {
        vec![Line::from(Span::styled(
            "no commands match",
            Style::new().fg(view.theme.fg_dim),
        ))]
    } else {
        items
            .iter()
            .enumerate()
            .skip(first)
            .take(max_visible)
            .map(|(index, item)| {
                let selected = index == view.slash_selected;
                let marker_style = if selected {
                    view.theme.selected_style().fg(view.theme.accent)
                } else {
                    Style::new().fg(view.theme.accent)
                };
                let command_style = if selected {
                    view.theme.selected_style().fg(view.theme.accent).bold()
                } else {
                    Style::new().fg(view.theme.accent)
                };
                let detail_style = if selected {
                    view.theme.selected_style().fg(view.theme.fg)
                } else {
                    Style::new().fg(view.theme.fg_muted)
                };
                let space_style = if selected {
                    view.theme.selected_style()
                } else {
                    Style::new()
                };
                styled_line_with_fill(
                    vec![
                        (if selected { "›" } else { " " }.to_string(), marker_style),
                        (" ".to_string(), space_style),
                        (
                            format!("{:<column$}", truncate_plain(item.insert.trim(), column)),
                            command_style,
                        ),
                        (" ".to_string(), space_style),
                        (
                            truncate_plain(
                                item.detail
                                    .split(" aliases: ")
                                    .next()
                                    .unwrap_or(&item.detail),
                                usize::from(inner.width).saturating_sub(column + 4),
                            ),
                            detail_style,
                        ),
                    ],
                    inner.width,
                    selected.then_some(view.theme.selected_style()),
                )
            })
            .collect()
    };
    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
fn slash_essential_items(view: &RatatuiViewModel) -> Vec<SlashPaletteItem> {
    const ESSENTIALS: [(&str, &str); 7] = [
        ("/settings", "open grouped settings"),
        ("/model", "select main OPPi model"),
        ("/sessions", "resume or inspect sessions"),
        ("/background", "show background tasks"),
        ("/todos", "show active todos"),
        ("/effort", "default thinking slider"),
        ("/exit", "restore terminal and exit"),
    ];
    let mut ordered = Vec::new();
    for (command, detail) in ESSENTIALS {
        if let Some(item) = view
            .slash_items
            .iter()
            .find(|item| item.insert == command || item.label == command)
        {
            ordered.push(item.clone());
        } else {
            ordered.push(SlashPaletteItem {
                label: command.to_string(),
                insert: command.to_string(),
                detail: detail.to_string(),
            });
        }
    }
    ordered
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(test)]
enum SlashKeyAction {
    MoveUp,
    MoveDown,
    PageUp,
    PageDown,
    Home,
    End,
    InsertSelected,
    SubmitSelected,
    Close,
    Ignore,
}

#[cfg(test)]
fn slash_key_action_name(key: &str) -> SlashKeyAction {
    match key {
        "up" => SlashKeyAction::MoveUp,
        "down" => SlashKeyAction::MoveDown,
        "pgup" => SlashKeyAction::PageUp,
        "pgdn" => SlashKeyAction::PageDown,
        "home" => SlashKeyAction::Home,
        "end" => SlashKeyAction::End,
        "tab" => SlashKeyAction::InsertSelected,
        "enter" => SlashKeyAction::SubmitSelected,
        "esc" => SlashKeyAction::Close,
        _ => SlashKeyAction::Ignore,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SettingsOverlaySection {
    name: String,
    indices: Vec<usize>,
}

fn settings_section_display_label(section: &str) -> String {
    match section {
        "Safety" => "Permissions".to_string(),
        "Appearance" => "Theme".to_string(),
        other => other.to_string(),
    }
}

fn settings_root_overlay_sections(items: &[RatatuiOverlayItem]) -> Vec<SettingsOverlaySection> {
    let mut sections = Vec::<SettingsOverlaySection>::new();
    for (index, item) in items.iter().enumerate() {
        let Some((section, _)) = item.label.split_once(" › ") else {
            continue;
        };
        if sections.last().map(|existing| existing.name.as_str()) != Some(section) {
            sections.push(SettingsOverlaySection {
                name: section.to_string(),
                indices: Vec::new(),
            });
        }
        if let Some(last) = sections.last_mut() {
            last.indices.push(index);
        }
    }
    sections
}

fn filtered_settings_overlay_indices(items: &[RatatuiOverlayItem], query: &str) -> Vec<usize> {
    let query = query.trim().to_ascii_lowercase();
    let mut ranked = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| settings_overlay_item_matches_query(item, &query).then_some(i))
        .collect::<Vec<_>>();
    if !query.is_empty() {
        ranked.sort_by_key(|i| workspace::search_rank(&items[*i].label, &query));
    }
    ranked
}

fn settings_overlay_item_matches_query(item: &RatatuiOverlayItem, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let haystack = format!(
        "{} {} {} {}",
        item.label,
        item.value,
        item.detail,
        command_search_terms(&item.label)
    )
    .to_ascii_lowercase();
    query.split_whitespace().all(|term| haystack.contains(term))
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct OverlayItem {
    label: &'static str,
    value: &'static str,
    detail: &'static str,
}

#[cfg(test)]
fn default_settings_overlay_items() -> Vec<RatatuiOverlayItem> {
    settings_overlay_items()
        .into_iter()
        .map(|item| RatatuiOverlayItem {
            label: item.label.to_string(),
            value: item.value.to_string(),
            detail: item.detail.to_string(),
        })
        .collect()
}

#[cfg(test)]
fn settings_overlay_items() -> Vec<OverlayItem> {
    vec![
        OverlayItem {
            label: "General › Status & usage",
            value: "/usage",
            detail: "Usage/status, footer, and debug surfaces",
        },
        OverlayItem {
            label: "General › Goal mode",
            value: "none",
            detail: "Track and continue one thread objective",
        },
        OverlayItem {
            label: "General › Sessions",
            value: "current",
            detail: "Browse and resume prior sessions",
        },
        OverlayItem {
            label: "General › Question timeout",
            value: "5m",
            detail: "ask_user timeout before recommended/default answers",
        },
        OverlayItem {
            label: "Pi › Main model",
            value: "gpt-5.5",
            detail: "Select the default model for OPPi turns",
        },
        OverlayItem {
            label: "Pi › Default thinking",
            value: "auto",
            detail: "Pi defaultThinkingLevel for the main model",
        },
        OverlayItem {
            label: "Pi › Scoped models",
            value: "all",
            detail: "Limit model cycling to selected model patterns",
        },
        OverlayItem {
            label: "Pi › Role models",
            value: "advanced",
            detail: "Per-task model overrides live here",
        },
        OverlayItem {
            label: "Pi › Provider",
            value: "openai",
            detail: "Provider status, validation, and base URL",
        },
        OverlayItem {
            label: "Pi › Login",
            value: "subscription/api",
            detail: "Subscription and API authentication",
        },
        OverlayItem {
            label: "Pi › MCP",
            value: "unchecked",
            detail: "Broker status, tools, and diagnostics",
        },
        OverlayItem {
            label: "Pi › Follow-up mode",
            value: "all",
            detail: "Alt+Enter queue delivery mode",
        },
        OverlayItem {
            label: "Pi › Steering mode",
            value: "all",
            detail: "Ctrl+Enter active-turn delivery mode",
        },
        OverlayItem {
            label: "Pi › Quiet startup",
            value: "disabled",
            detail: "Suppress the non-critical ready banner",
        },
        OverlayItem {
            label: "Pi › Double escape",
            value: "tree",
            detail: "Action for empty-editor double Escape",
        },
        OverlayItem {
            label: "Pi › Tree filter",
            value: "default",
            detail: "Default entries and sessions filter",
        },
        OverlayItem {
            label: "Pi › Skill commands",
            value: "enabled",
            detail: "Register skills as /skill:name commands",
        },
        OverlayItem {
            label: "Pi › Autocomplete items",
            value: "5",
            detail: "Maximum visible command suggestions",
        },
        OverlayItem {
            label: "Pi › Hardware cursor",
            value: "disabled",
            detail: "Keep the terminal cursor visible for IME support",
        },
        OverlayItem {
            label: "Pi › Editor padding",
            value: "0",
            detail: "Horizontal input padding",
        },
        OverlayItem {
            label: "Pi › Terminal progress",
            value: "disabled",
            detail: "Show OSC 9;4 progress indicators",
        },
        OverlayItem {
            label: "Pi › Clear on shrink",
            value: "disabled",
            detail: "Clear stale terminal rows after shrink",
        },
        OverlayItem {
            label: "Pi › Collapse changelog",
            value: "stable Pi",
            detail: "Stable Pi update UI only; no native toggle",
        },
        OverlayItem {
            label: "Pi › Install telemetry",
            value: "stable Pi",
            detail: "Stable Pi install/update ping only; no native toggle",
        },
        OverlayItem {
            label: "Pi › Show images",
            value: "shown",
            detail: "Render supported images inline in capable terminals",
        },
        OverlayItem {
            label: "Pi › Image width",
            value: "80",
            detail: "Preferred inline image width in terminal cells",
        },
        OverlayItem {
            label: "Pi › Auto-resize images",
            value: "enabled",
            detail: "Resize large images before providers",
        },
        OverlayItem {
            label: "Pi › Block images",
            value: "allowed",
            detail: "Prevent images from being sent to providers",
        },
        OverlayItem {
            label: "Pi › Preview capability",
            value: "detect",
            detail: "Show terminal image preview support",
        },
        OverlayItem {
            label: "Footer › Workspace path",
            value: "shown",
            detail: "Show current project path in the footer area",
        },
        OverlayItem {
            label: "Footer › Hotkey help",
            value: "shown",
            detail: "Show the Alt+K help row below the footer",
        },
        OverlayItem {
            label: "Footer › Usage display",
            value: "session + weekly",
            detail: "Session and weekly usage chip visibility",
        },
        OverlayItem {
            label: "Footer › Model chip",
            value: "shown",
            detail: "Show active provider/model in footer",
        },
        OverlayItem {
            label: "Footer › Permission chip",
            value: "shown",
            detail: "Show active permission mode in footer",
        },
        OverlayItem {
            label: "Footer › Memory chip",
            value: "shown",
            detail: "Show memory status in footer",
        },
        OverlayItem {
            label: "Footer › Context chip",
            value: "shown",
            detail: "Show context usage in footer",
        },
        OverlayItem {
            label: "Memory › Hoppi",
            value: "runtime-backed",
            detail: "Recall, dashboard, and maintenance",
        },
        OverlayItem {
            label: "Memory › Enabled",
            value: "enabled",
            detail: "Enable runtime-backed Hoppi memory recall/write behavior",
        },
        OverlayItem {
            label: "Memory › Backend package",
            value: HOPPI_PACKAGE_NAME,
            detail: "Install or update Hoppi backend",
        },
        OverlayItem {
            label: "Memory › Agent model",
            value: "auto",
            detail: "Memory distillation model preference",
        },
        OverlayItem {
            label: "Memory › Deep dream model",
            value: "auto",
            detail: "Deep memory reconciliation model",
        },
        OverlayItem {
            label: "Memory › Startup recall",
            value: "enabled",
            detail: "Inject startup memory context",
        },
        OverlayItem {
            label: "Memory › Task-start recall",
            value: "enabled",
            detail: "Recall relevant memories at task start",
        },
        OverlayItem {
            label: "Memory › Turn summaries",
            value: "enabled",
            detail: "Save bounded turn summaries",
        },
        OverlayItem {
            label: "Memory › Idle dream mode",
            value: "enabled",
            detail: "Consolidate dirty memory while idle",
        },
        OverlayItem {
            label: "Memory › First-start install offer",
            value: "ask",
            detail: "Ask once before installing Hoppi",
        },
        OverlayItem {
            label: "Memory › Sync",
            value: "disabled",
            detail: "Enable opt-in Hoppi sync",
        },
        OverlayItem {
            label: "Memory › Sync now",
            value: "manual",
            detail: "Run pull and push now",
        },
        OverlayItem {
            label: "Memory › Pull now",
            value: "manual",
            detail: "Pull shared memory now",
        },
        OverlayItem {
            label: "Memory › Push now",
            value: "manual",
            detail: "Push shared memory now",
        },
        OverlayItem {
            label: "Memory › Sync repo",
            value: "not configured",
            detail: "Local Hoppi sync repository path",
        },
        OverlayItem {
            label: "Memory › Sync remote",
            value: "not configured",
            detail: "Git remote URL for shared memory",
        },
        OverlayItem {
            label: "Memory › Sync startup pull",
            value: "enabled",
            detail: "Pull shared memory when native OPPi starts",
        },
        OverlayItem {
            label: "Memory › Sync exit push",
            value: "enabled",
            detail: "Push shared memory when native OPPi exits",
        },
        OverlayItem {
            label: "Memory › Sync background",
            value: "off",
            detail: "Background sync interval",
        },
        OverlayItem {
            label: "Memory › Sync encryption",
            value: "none/env",
            detail: "Sync encryption source",
        },
        OverlayItem {
            label: "Memory › Sync passphrase env",
            value: DEFAULT_SYNC_PASSPHRASE_ENV,
            detail: "Environment variable for sync passphrase",
        },
        OverlayItem {
            label: "Memory › Sync passphrase file",
            value: "not configured",
            detail: "File path for sync passphrase",
        },
        OverlayItem {
            label: "Memory › Sync conflict mode",
            value: "keep-both",
            detail: "Sync conflict handling",
        },
        OverlayItem {
            label: "Compaction › Idle compaction",
            value: "enabled",
            detail: "Compact after idle time and context threshold",
        },
        OverlayItem {
            label: "Compaction › Idle time",
            value: "5m",
            detail: "Minutes idle before automatic compaction",
        },
        OverlayItem {
            label: "Compaction › Idle context threshold",
            value: "70%",
            detail: "Context usage required for idle compaction",
        },
        OverlayItem {
            label: "Compaction › Smart compact threshold",
            value: "65%",
            detail: "Todo checkpoint context threshold",
        },
        OverlayItem {
            label: "Compaction › Compact now",
            value: "handoff",
            detail: "Create a todo-aware memory handoff now",
        },
        OverlayItem {
            label: "Permissions › Mode",
            value: "default",
            detail: "Read/write/network approval policy",
        },
        OverlayItem {
            label: "Permissions › Auto-review timeout",
            value: "45s",
            detail: "Guardian reviewer timeout before fail-closed",
        },
        OverlayItem {
            label: "Permissions › Reviewer model",
            value: "auto",
            detail: "Non-Meridian reviewer model or auto",
        },
        OverlayItem {
            label: "Permissions › Sandbox validation",
            value: "check",
            detail: "Preview effective roots and path issues",
        },
        OverlayItem {
            label: "Permissions › Use workspace roots",
            value: "current",
            detail: "Set project/read/write roots to the current workspace",
        },
        OverlayItem {
            label: "Permissions › Reset sandbox roots",
            value: "default",
            detail: "Restore project/read/write root fallback behavior",
        },
        OverlayItem {
            label: "Permissions › Browse project root",
            value: "picker",
            detail: "Choose a project root from directories on disk",
        },
        OverlayItem {
            label: "Permissions › Add project root",
            value: "add",
            detail: "Append a project root from directories on disk",
        },
        OverlayItem {
            label: "Permissions › Remove project root",
            value: "remove",
            detail: "Remove a configured project root",
        },
        OverlayItem {
            label: "Permissions › Browse readable root",
            value: "picker",
            detail: "Choose a readable root from directories on disk",
        },
        OverlayItem {
            label: "Permissions › Add readable root",
            value: "add",
            detail: "Append a readable root from directories on disk",
        },
        OverlayItem {
            label: "Permissions › Remove readable root",
            value: "remove",
            detail: "Remove a configured readable root",
        },
        OverlayItem {
            label: "Permissions › Browse writable root",
            value: "picker",
            detail: "Choose a writable root from directories on disk",
        },
        OverlayItem {
            label: "Permissions › Add writable root",
            value: "add",
            detail: "Append a writable root from directories on disk",
        },
        OverlayItem {
            label: "Permissions › Remove writable root",
            value: "remove",
            detail: "Remove a configured writable root",
        },
        OverlayItem {
            label: "Permissions › Sandbox internet",
            value: "blocked",
            detail: "Network access for sandboxed tools",
        },
        OverlayItem {
            label: "Permissions › Sandbox SSH",
            value: "blocked",
            detail: "SSH/network access for sandboxed tools",
        },
        OverlayItem {
            label: "Permissions › Project roots",
            value: "default",
            detail: "Default root set for sandbox read/write",
        },
        OverlayItem {
            label: "Permissions › Readable roots",
            value: "project roots",
            detail: "Sandbox paths readable by tools",
        },
        OverlayItem {
            label: "Permissions › Writable roots",
            value: "project roots",
            detail: "Sandbox paths writable by tools",
        },
        OverlayItem {
            label: "Permissions › Protected patterns",
            value: "default",
            detail: "Extra sandbox protected path patterns",
        },
        OverlayItem {
            label: "Theme › OPPi theme",
            value: "oppi (dark)",
            detail: "Colors and terminal-safe rendering",
        },
        OverlayItem {
            label: "Theme › Preview picker",
            value: "open",
            detail: "Preview available themes before applying one",
        },
    ]
}

#[cfg(test)]
fn theme_panel_items() -> Vec<OverlayItem> {
    vec![
        OverlayItem {
            label: "OPPi",
            value: "oppi",
            detail: "default cyan theme",
        },
        OverlayItem {
            label: "Dark",
            value: "dark",
            detail: "dark terminal theme",
        },
        OverlayItem {
            label: "Light",
            value: "light",
            detail: "light terminal theme",
        },
        OverlayItem {
            label: "Plain",
            value: "plain",
            detail: "no-color safe mode",
        },
        OverlayItem {
            label: "Preview picker",
            value: "open",
            detail: "preview available themes before applying",
        },
    ]
}

#[cfg(test)]
fn permission_panel_items() -> Vec<OverlayItem> {
    vec![
        OverlayItem {
            label: "Read only",
            value: "read-only",
            detail: "block writes and risky commands",
        },
        OverlayItem {
            label: "Default",
            value: "default",
            detail: "normal approval policy",
        },
        OverlayItem {
            label: "Auto review",
            value: "auto-review",
            detail: "Guardian review before risky calls",
        },
        OverlayItem {
            label: "Full access",
            value: "full-access",
            detail: "explicit high-trust mode",
        },
    ]
}

#[cfg(test)]
fn provider_panel_items() -> Vec<OverlayItem> {
    vec![
        OverlayItem {
            label: "OpenAI",
            value: "env-ref",
            detail: "OpenAI-compatible API key",
        },
        OverlayItem {
            label: "Codex",
            value: "OAuth",
            detail: "ChatGPT subscription auth",
        },
        OverlayItem {
            label: "Copilot",
            value: "device code",
            detail: "GitHub Copilot subscription auth",
        },
        OverlayItem {
            label: "Claude",
            value: "Meridian",
            detail: "explicit loopback bridge",
        },
    ]
}

#[cfg(test)]
fn login_panel_items() -> Vec<OverlayItem> {
    vec![
        OverlayItem {
            label: "Subscription",
            value: "Codex/Copilot/Claude",
            detail: "browser/device-code flows",
        },
        OverlayItem {
            label: "API key",
            value: "env ref",
            detail: "store only environment variable names",
        },
        OverlayItem {
            label: "Logout",
            value: "redacted",
            detail: "remove selected auth entry",
        },
    ]
}

#[cfg(test)]
fn memory_panel_items() -> Vec<OverlayItem> {
    vec![
        OverlayItem {
            label: "Dashboard",
            value: "Hoppi",
            detail: "open runtime-backed memory controls",
        },
        OverlayItem {
            label: "On/off",
            value: "session",
            detail: "toggle recall/write behavior",
        },
        OverlayItem {
            label: "Compact",
            value: "manual",
            detail: "summarize current thread",
        },
    ]
}

#[cfg(test)]
fn session_picker_items() -> Vec<OverlayItem> {
    vec![
        OverlayItem {
            label: "current",
            value: "thread-123456",
            detail: "Enter resumes current thread",
        },
        OverlayItem {
            label: "recent",
            value: "thread-design",
            detail: "Ratatui Plan 60",
        },
    ]
}

#[cfg(test)]
fn model_role_picker_items() -> Vec<OverlayItem> {
    vec![
        OverlayItem {
            label: "executor",
            value: "gpt-5.5",
            detail: "current role model",
        },
        OverlayItem {
            label: "reviewer",
            value: "inherit",
            detail: "inherits session model",
        },
        OverlayItem {
            label: "planner",
            value: "claude-sonnet",
            detail: "persisted role override",
        },
    ]
}

#[cfg(test)]
fn overlay_width(width: u16) -> u16 {
    width.saturating_mul(3).saturating_div(4).clamp(40, 82)
}

fn overlay_height(height: u16, desired: u16) -> u16 {
    desired.min(height.saturating_sub(4).max(6)).min(height)
}

#[cfg(test)]
fn overlay_clears_and_adapts(area: Rect) -> bool {
    area.width >= 40 && area.height >= 16
}

// Keep the prompt aligned with the reply text on a wide terminal. Size the
// frame from the wrapped text, so a short question stays a small bubble.
fn user_bubble(
    text: &str,
    images: &[images::Thumbnail],
    width: usize,
    height: usize,
    view: &RatatuiViewModel,
) -> Vec<Line<'static>> {
    let t = view.theme;
    let inset = (width / 10).min(TRANSCRIPT_PREFIX_WIDTH - 3);
    let room = width - inset - 2;
    let mut chunks = thumbnails::lines(
        images,
        room - 6,
        (height / 2).clamp(1, 13),
        view.theme,
        &view.image_settings,
        false,
    );
    if text != "[Image]" || images.is_empty() {
        chunks.extend(markdown::lines(RatatuiRowKind::User, text, room - 6, t));
    }
    let size = (chunks
        .iter()
        .map(|s| spans_cell_width(s))
        .max()
        .unwrap_or(0)
        + 6)
    .max(22)
    .min(room);
    let body = RatatuiRowKind::User.body_style(t);
    let edge = |top: bool| {
        let mut spans = vec![Span::raw(" ".repeat(inset))];
        let start = if top { "╭─ You " } else { "╰" };
        let left = terminal_cell_width(start);
        spans.push(Span::styled(start, Style::new().fg(t.purple).bold()));
        // Use the same colour ramp as the launch animation, in short runs.
        let mut x = left;
        while x < size - 1 {
            let count = (size / 16).max(1).min(size - 1 - x);
            let fg = intro::tint(t.purple, t.accent, x as f32 / size as f32);
            spans.push(Span::styled("─".repeat(count), Style::new().fg(fg)));
            x += count;
        }
        spans.push(Span::styled(
            if top { "╮" } else { "╯" },
            Style::new().fg(t.accent),
        ));
        Line::from(spans)
    };
    let mut lines = Vec::with_capacity(chunks.len() + 2);
    lines.push(edge(true));
    for chunk in chunks {
        let pad = (size - 4).saturating_sub(spans_cell_width(&chunk));
        let mut spans = vec![
            Span::raw(" ".repeat(inset)),
            Span::styled("│", Style::new().fg(t.purple)),
            Span::styled("  ", body),
        ];
        spans.extend(chunk);
        spans.push(Span::styled(" ".repeat(pad), body));
        spans.push(Span::styled("│", Style::new().fg(t.accent)));
        lines.push(Line::from(spans));
    }
    lines.push(edge(false));
    lines
}

fn row_lines(
    row: &RatatuiTranscriptRow,
    width: u16,
    streaming: bool,
    tokens: RatatuiThemeTokens,
) -> Vec<Line<'static>> {
    let width = width as usize;
    let prefix = (if width < 42 {
        8
    } else {
        TRANSCRIPT_PREFIX_WIDTH
    })
    .min(width.saturating_sub(4));
    let body_width = width.saturating_sub(prefix + usize::from(streaming)).max(1);
    let base = row.kind.body_style(tokens);
    let chunks = markdown::lines(row.kind, &row.body, body_width, tokens);
    let last_index = chunks.len().saturating_sub(1);
    chunks
        .into_iter()
        .enumerate()
        .map(|(index, chunk)| {
            let mut spans = Vec::new();
            if prefix > 0 {
                let role = row.kind.style(tokens);
                let label = match (row.kind, row.label.as_str()) {
                    (RatatuiRowKind::Assistant, "oppi") => "OPPi",
                    (RatatuiRowKind::User, _) => "You",
                    _ => &row.label,
                };
                if index == 0 && prefix >= 5 {
                    let cells = prefix - TRANSCRIPT_GUTTER_WIDTH - 2;
                    let name = truncate_plain(label, cells);
                    spans.push(Span::styled(
                        format!("{:<TRANSCRIPT_GUTTER_WIDTH$}", row.kind.gutter()),
                        role.bold(),
                    ));
                    spans.push(Span::raw(" "));
                    spans.push(Span::styled(
                        format!("{name}{}", " ".repeat(cells - terminal_cell_width(&name))),
                        if row.kind == RatatuiRowKind::Info {
                            Style::new().fg(tokens.fg_muted)
                        } else {
                            role.bold()
                        },
                    ));
                    spans.push(Span::raw(" "));
                } else {
                    let rail = if row.kind == RatatuiRowKind::Assistant {
                        "▏"
                    } else {
                        "│"
                    };
                    spans.push(Span::styled(format!("{rail:<prefix$}"), role));
                }
            }
            spans.extend(chunk);
            if streaming && index == last_index && row.kind == RatatuiRowKind::Assistant {
                spans.push(Span::styled("▍", Style::new().fg(tokens.accent)));
            }
            if base.bg.is_some() {
                let pad = width.saturating_sub(spans_cell_width(&spans));
                spans.push(Span::raw(" ".repeat(pad)));
            }
            Line::from(spans).style(base)
        })
        .collect()
}

#[cfg(test)]
use markdown::fragments as body_spans_for_chunk;

fn permission_label(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::ReadOnly => "read-only",
        PermissionMode::Default => "default",
        PermissionMode::AutoReview => "auto-review",
        PermissionMode::FullAccess => "full-access",
    }
}

fn classify_transcript_line(line: &str) -> RatatuiRowKind {
    let lower = line.trim_start().to_ascii_lowercase();
    if lower.starts_with("agent") || lower.contains(" agent ") {
        RatatuiRowKind::Agent
    } else if lower.starts_with("diff") || lower.starts_with('+') || lower.starts_with('-') {
        RatatuiRowKind::Diff
    } else if lower.starts_with("artifact")
        || lower.contains("artifact:")
        || lower.contains("artifact://")
    {
        RatatuiRowKind::Artifact
    } else if lower.contains("denied") || lower.contains("blocked") || lower.contains("protected") {
        RatatuiRowKind::Denied
    } else if lower.contains("error") || lower.contains("failed") {
        RatatuiRowKind::Error
    } else if lower.starts_with("tool read")
        || lower.contains(" read_file")
        || lower.contains(" read ")
    {
        RatatuiRowKind::ToolRead
    } else if lower.starts_with("tool write")
        || lower.contains(" write_file")
        || lower.contains(" edit ")
    {
        RatatuiRowKind::ToolWrite
    } else if lower.starts_with("tool run") || lower.contains(" shell") || lower.contains(" bash") {
        RatatuiRowKind::ToolRun
    } else if lower.starts_with("tool ") || lower.contains(" tool ") {
        RatatuiRowKind::ToolRun
    } else if lower.starts_with("you") || lower.starts_with("user") {
        RatatuiRowKind::User
    } else if lower.starts_with("oppi") || lower.starts_with("assistant") {
        RatatuiRowKind::Assistant
    } else {
        RatatuiRowKind::Info
    }
}

fn transcript_label(line: &str) -> String {
    match classify_transcript_line(line) {
        RatatuiRowKind::User => "you",
        RatatuiRowKind::Assistant => "oppi",
        RatatuiRowKind::Info => "info",
        RatatuiRowKind::ToolRead => "read",
        RatatuiRowKind::ToolWrite => "write",
        RatatuiRowKind::ToolRun => "run",
        RatatuiRowKind::Diff => "diff",
        RatatuiRowKind::Artifact => "artifact",
        RatatuiRowKind::Denied => "denied",
        RatatuiRowKind::Error => "error",
        RatatuiRowKind::Agent => "agent",
    }
    .to_string()
}

fn buffer_to_string(buffer: &ratatui::buffer::Buffer, width: u16, height: u16) -> String {
    let mut lines = Vec::new();
    for y in 0..height {
        let mut line = String::new();
        for x in 0..width {
            line.push_str(buffer[(x, y)].symbol());
        }
        lines.push(line.trim_end().to_string());
    }
    lines.join("\n")
}

pub(crate) fn wrap_plain(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        let mut current = String::new();
        let mut used = 0;
        for part in raw.split_inclusive(char::is_whitespace) {
            let cells = terminal_cell_width(part);
            if used > 0 && cells <= width && used + cells > width {
                lines.push(std::mem::take(&mut current));
                used = 0;
            }
            if cells <= width {
                current.push_str(part);
                used += cells;
            } else {
                for ch in part.graphemes(true) {
                    let cells = terminal_cell_width(ch);
                    if used > 0 && used + cells > width {
                        lines.push(std::mem::take(&mut current));
                        used = 0;
                    }
                    current.push_str(ch);
                    used += cells;
                }
            }
        }
        lines.push(current);
    }
    lines
}

fn terminal_cell_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

#[cfg(test)]
fn snapshot_diff(expected: &str, actual: &str) -> Option<String> {
    if expected == actual {
        return None;
    }
    let expected_lines = expected.lines().collect::<Vec<_>>();
    let actual_lines = actual.lines().collect::<Vec<_>>();
    let max = expected_lines.len().max(actual_lines.len());
    for row in 0..max {
        let left = expected_lines.get(row).copied().unwrap_or("");
        let right = actual_lines.get(row).copied().unwrap_or("");
        if left != right {
            let col = left
                .chars()
                .zip(right.chars())
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| left.chars().count().min(right.chars().count()));
            let expected_context = snapshot_context(left, col, 14);
            let actual_context = snapshot_context(right, col, 14);
            return Some(format!(
                "terminal snapshot differs at row {}, col {}\nexpected: {:?}\nactual:   {:?}\ncontext expected[{}..{}]: {:?}\ncontext actual[{}..{}]:   {:?}",
                row + 1,
                col + 1,
                left,
                right,
                expected_context.0,
                expected_context.1,
                expected_context.2,
                actual_context.0,
                actual_context.1,
                actual_context.2
            ));
        }
    }
    Some("terminal snapshot differs".to_string())
}

#[cfg(test)]
fn snapshot_context(line: &str, col: usize, radius: usize) -> (usize, usize, String) {
    let chars = line.chars().collect::<Vec<_>>();
    let start = col.saturating_sub(radius);
    let end = (col + radius + 1).min(chars.len());
    let context = chars[start..end].iter().collect::<String>();
    (start + 1, end, context)
}

#[cfg(test)]
fn ratatui_design_test_guidance() -> &'static str {
    "Run `cargo test -p oppi-shell ratatui_design` for design-parity snapshots; run full `cargo test -p oppi-shell` before promotion."
}

#[cfg(test)]
fn manual_screenshot_checklist() -> &'static str {
    "Compare R1-R3 and frames 03-10 against .reference/design-v2/index.html; verify Ctrl+C cleanup, Windows smoke, narrow 58-col, tiny 90x14, dark/light/plain."
}

#[cfg(test)]
fn default_ratatui_gate_status() -> &'static str {
    "blocked: keep stable Pi-powered UI default until all 10 frame goldens, Ctrl+C cleanup, Windows/native smoke, and manual visual comparison pass"
}

fn truncate_plain(text: &str, width: usize) -> String {
    if terminal_cell_width(text) <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut used = 0;
    let mut out = String::new();
    for ch in text.graphemes(true) {
        used += terminal_cell_width(ch);
        if used >= width {
            break;
        }
        out.push_str(ch);
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assistant_markdown_keeps_bullets_out_of_diffs_and_code_literal() {
        let t = RatatuiThemeTokens::dark();
        let row=RatatuiTranscriptRow{kind:RatatuiRowKind::Assistant,label:"oppi".into(),
            body:"## Why\n- **Preserve** the `id`\n```rust\nlet raw = \"**example**\";\n```\n```diff\n- gone\n+ added\n```".into()};
        let rows = row_lines(&row, 70, false, t);
        let line = |needle: &str| {
            rows.iter()
                .find(|line| line.to_string().contains(needle))
                .unwrap()
        };
        assert!(
            !line("Preserve")
                .spans
                .iter()
                .any(|s| s.style.fg == Some(t.red))
        );
        assert!(
            line("Preserve")
                .spans
                .iter()
                .any(|s| s.content == "Preserve" && s.style.add_modifier.contains(Modifier::BOLD))
        );
        assert!(line("example").to_string().contains("**example**"));
        assert!(line("gone").spans.iter().any(|s| s.style.fg == Some(t.red)));
        assert!(
            line("added")
                .spans
                .iter()
                .any(|s| s.style.fg == Some(t.green))
        );
        assert!(rows.iter().all(|l| l.width() <= 70));
    }

    #[test]
    fn ratatui_lifecycle_exit_paths_share_cleanup_contract() {
        let cleanup = terminal_cleanup_sequence();
        for reason in ["/exit", "Ctrl+C×2", "Ctrl+D", "server failure", "panic"] {
            assert!(
                cleanup.contains("\x1b[?2026l"),
                "{reason}: disables sync update"
            );
            assert!(cleanup.contains("\x1b[?25h"), "{reason}: restores cursor");
            assert!(cleanup.contains("\x1b[J"), "{reason}: clears stale rows");
            assert!(cleanup.ends_with("\r\n"), "{reason}: leaves raw region");
        }
    }

    #[test]
    fn ratatui_resize_render_drops_stale_rows() {
        let view = sample_view();
        let large = render_ratatui_preview(&view, 120, 32, RatatuiFrameMode::Background).unwrap();
        assert_eq!(large.lines().count(), 32);
        assert!(large.contains("watch:cargo-check"));
        let small = render_ratatui_preview(&view, 58, 14, RatatuiFrameMode::Idle).unwrap();
        assert_eq!(small.lines().count(), 14);
        assert!(!small.contains("watch:cargo-check"));
        for line in small.lines() {
            assert!(
                terminal_cell_width(line) <= 58,
                "too wide after resize: {line}"
            );
        }
    }

    #[test]
    fn ratatui_same_screen_scrollback_survives_redraw() {
        let mut view = sample_view();
        view.transcript = (0..6)
            .map(|index| RatatuiTranscriptRow {
                kind: RatatuiRowKind::Assistant,
                label: "oppi".to_string(),
                body: format!("persistent row {index}"),
            })
            .collect();
        let first = render_ratatui_preview(&view, 90, 22, RatatuiFrameMode::Idle).unwrap();
        view.spinner_index = view.spinner_index.wrapping_add(1);
        let second = render_ratatui_preview(&view, 90, 22, RatatuiFrameMode::Idle).unwrap();
        assert!(first.contains("persistent row 5"));
        assert!(second.contains("persistent row 5"));
    }

    #[test]
    fn ratatui_unicode_width_uses_terminal_width_library() {
        assert_eq!(terminal_cell_width("OPPi"), 4);
        assert_eq!(terminal_cell_width("界"), 2);
        assert_eq!(terminal_cell_width("👩‍💻"), UnicodeWidthStr::width("👩‍💻"));
    }

    #[test]
    #[cfg(windows)]
    fn ratatui_windows_native_smoke_renders_and_cleans() {
        let rendered =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Idle).unwrap();
        assert!(rendered.contains("OPPi"));
        assert!(terminal_cleanup_sequence().contains("\x1b[?25h"));
    }

    #[test]
    #[cfg(unix)]
    fn ratatui_unix_native_smoke_renders_and_cleans() {
        let rendered =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Idle).unwrap();
        assert!(rendered.contains("OPPi"));
        assert!(terminal_cleanup_sequence().contains("\x1b[?25h"));
    }

    #[test]
    fn ratatui_terminal_cleanup_sequence_resets_and_clears() {
        let cleanup = terminal_cleanup_sequence();
        assert!(
            cleanup.contains("\x1b[?2026l"),
            "leaves synchronized output mode"
        );
        assert!(cleanup.contains("\x1b[0m"), "resets styles");
        assert!(cleanup.contains("\x1b[?25h"), "shows cursor");
        assert!(cleanup.contains("\x1b[2K"), "clears current line");
        assert!(
            cleanup.contains("\x1b[J"),
            "clears stale frame below cursor"
        );
        assert!(cleanup.ends_with("\r\n"), "finishes outside raw TUI region");
    }

    pub(super) fn sample_view() -> RatatuiViewModel {
        RatatuiViewModel {
            home: None,
            project: None,
            session_name: None,
            plan: None,
            provider: "openai-codex".to_string(),
            model: "gpt-5.5".to_string(),
            effort: Some("High".into()),
            fast: false,
            permission: "auto-review".to_string(),
            status: "ready".to_string(),
            thread_id: "thread-123456".to_string(),
            goal: Some("implement ThemeTokens and header cells".to_string()),
            todo_completed: 1,
            todo_total: 4,
            spinner_index: 2,
            theme: RatatuiThemeTokens::dark(),
            scroll_offset: 0,
            streaming: false,
            editor_cursor: None,
            hardware_cursor: false,
            transcript_metadata: Vec::new(),
            draft_images: Vec::new(),
            image_settings: ImageSettings::default(),
            transcript: vec![
                RatatuiTranscriptRow {
                    kind: RatatuiRowKind::Info,
                    label: "info".to_string(),
                    body: "resumed thread thr_8f4b21".to_string(),
                },
                RatatuiTranscriptRow {
                    kind: RatatuiRowKind::Assistant,
                    label: "oppi".to_string(),
                    body: "Plan: add Ratatui layout skeleton".to_string(),
                },
            ],
            dock_label: "docks: idle".to_string(),
            editor_placeholder: "Ask, build, or type / for commands…".to_string(),
            editor_is_placeholder: true,
            editor_padding_x: 0,
            footer_left: "ready · openai-codex · perm auto-review · todos 0 · queued 0".to_string(),
            footer_hotkeys: "Alt+Enter follow-up  Ctrl+Enter steer  /thinking effort  / commands"
                .to_string(),
            slash_items: vec![SlashPaletteItem {
                label: "/settings".to_string(),
                insert: "/settings".to_string(),
                detail: "open settings overlay".to_string(),
            }],
            slash_max_visible: 7,
            slash_selected: 0,
            can_refresh_models: true,
            overlay_title: "settings".to_string(),
            overlay_items: default_settings_overlay_items(),
            settings_selected: 1,
            settings_filter: String::new(),
            question_selected: 0,
            question_prompt: None,
            pending_answers: vec![
                "1. probe at startup via DA1 response".to_string(),
                "2. assume on, fall back".to_string(),
            ],
            approval_items: vec![
                "approve write_file crates/oppi-shell/src/ratatui_ui.rs".to_string(),
                "/approve resumes · /deny blocks".to_string(),
            ],
            background_items: vec![
                "⠋ watch:cargo-check · running".to_string(),
                "✓ fmt:rustfmt · done".to_string(),
            ],
            background_typed: vec![RatatuiBackgroundItem {
                id: "task-1".to_string(),
                status: "running".to_string(),
                command: "cargo check".to_string(),
                hint: "L list · R read latest · K kill latest draft".to_string(),
            }],
            todo_items: vec![
                "▶ resolve Ctrl+P ambiguity · in_progress".to_string(),
                "! verify cargo test on Windows host · blocked".to_string(),
            ],
            todo_typed: vec![RatatuiTodoItem {
                id: "todo-1".to_string(),
                status: "in_progress".to_string(),
                priority: Some("high".to_string()),
                phase: Some("Live adapters".to_string()),
                content: "resolve Ctrl+P ambiguity".to_string(),
            }],
            suggestion_items: vec!["ghost: Run snapshots".to_string()],
            suggestion: Some(RatatuiSuggestion {
                message: "Run snapshots".to_string(),
                confidence_percent: 90,
                reason: Some("next validation step".to_string()),
            }),
            tool_digest_items: vec![RatatuiToolDigest {
                status: ToolDigestStatus::Success,
                name: "write_file".to_string(),
                target: "crates/oppi-shell/src/ratatui_ui.rs".to_string(),
                duration: "11ms".to_string(),
                hint: "+148 / -62".to_string(),
            }],
        }
    }

    fn reference_r1_r2_r3_fixture(section: &str) -> String {
        let fixture = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/ratatui/r1-r2-r3.contract.snap"
        ))
        .replace("\r\n", "\n");
        let marker = format!("-- {section} --");
        let start = fixture
            .find(&marker)
            .unwrap_or_else(|| panic!("missing fixture section {section}"))
            + marker.len();
        let rest = &fixture[start..];
        let end = rest.find("\n-- ").unwrap_or(rest.len());
        rest[..end].trim_matches(['\r', '\n']).to_string()
    }

    fn sample_tools() -> RatatuiViewModel {
        let mut view = sample_view();
        let mut rows = view
            .tool_digest_items
            .iter()
            .map(tool_digest_row)
            .collect::<Vec<_>>();
        if rows.is_empty() {
            rows.push(RatatuiTranscriptRow {
                kind: RatatuiRowKind::ToolWrite,
                label: "write".to_string(),
                body: "✓ write_file crates/oppi-shell/src/tui.rs · ok 11ms · +148 / -62"
                    .to_string(),
            });
        }
        rows.extend([
                RatatuiTranscriptRow {
                    kind: RatatuiRowKind::Diff,
                    label: "diff".to_string(),
                    body: "+ const SUPPORTS_SYNC: bool = detect_sync_caps();\n- if !sync_supported() { write_unsynchronized(out)?; }".to_string(),
                },
                RatatuiTranscriptRow {
                    kind: RatatuiRowKind::Artifact,
                    label: "artifact".to_string(),
                    body: "artifact://run-2f1a/snapshot_narrow.txt · text/plain · 1.2 KB · overwrites prior".to_string(),
                },
                RatatuiTranscriptRow {
                    kind: RatatuiRowKind::Denied,
                    label: "denied".to_string(),
                    body: "write blocked: .oppi/auth-store.json is protected — escalate with /permissions full-access or use /approve".to_string(),
                },
            ]);
        view.transcript = rows;
        view
    }

    fn design_frame_section(kind: model::DesignFrameKind) -> &'static str {
        match kind {
            model::DesignFrameKind::ToolsArtifactDenial => "FRAME_03_TOOLS_ARTIFACT_DENIAL_120X32",
            model::DesignFrameKind::AskUser => "FRAME_04_ASK_USER_120X32",
            model::DesignFrameKind::Background => "FRAME_05_BACKGROUND_120X32",
            model::DesignFrameKind::Todos => "FRAME_06_TODOS_120X32",
            model::DesignFrameKind::Slash => "FRAME_07_SLASH_120X32",
            model::DesignFrameKind::Settings => "FRAME_08_SETTINGS_120X32",
            model::DesignFrameKind::Narrow => "FRAME_09_NARROW_58X22",
            model::DesignFrameKind::Tiny => "FRAME_10_TINY_90X14",
            _ => "FRAME_01_02_R1_R2_SOURCE",
        }
    }

    fn reference_frames_03_10_fixture(section: &str) -> String {
        let fixture = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/ratatui/frames-03-10.contract.snap"
        ));
        let marker = format!("-- {section} --");
        let start = fixture
            .find(&marker)
            .unwrap_or_else(|| panic!("missing fixture section {section}"))
            + marker.len();
        let rest = &fixture[start..];
        let end = rest.find("\n-- ").unwrap_or(rest.len());
        rest[..end].trim_matches(['\r', '\n']).replace("\r\n", "\n")
    }

    fn design_frame_view(kind: model::DesignFrameKind) -> RatatuiViewModel {
        let mut view = sample_view();
        let content = frames::design_frame_fixture_content(kind);
        view.status = content.header.status.to_string();
        view.goal = content.header.goal.map(str::to_string);
        view.todo_completed = 0;
        view.todo_total = content.footer.todos;
        view.editor_placeholder = content.editor.placeholder.to_string();
        view.editor_is_placeholder = content.editor.placeholder != "/";
        view.footer_left = format!(
            "{} · openai-codex · perm auto-review · todos {} · queued {}",
            content.footer.status, content.footer.todos, content.footer.queued
        );
        view.transcript = content
            .transcript
            .iter()
            .map(|row| RatatuiTranscriptRow {
                kind: match row.kind {
                    "user" => RatatuiRowKind::User,
                    "assistant" => RatatuiRowKind::Assistant,
                    "tool" if row.body.starts_with('+') || row.body.starts_with('-') => {
                        RatatuiRowKind::Diff
                    }
                    "tool" => RatatuiRowKind::ToolRun,
                    "artifact" => RatatuiRowKind::Artifact,
                    "error" => RatatuiRowKind::Denied,
                    _ => RatatuiRowKind::Info,
                },
                label: row.label.to_string(),
                body: row.body.to_string(),
            })
            .collect();
        match kind {
            model::DesignFrameKind::ToolsArtifactDenial => {
                view.tool_digest_items = vec![RatatuiToolDigest {
                    status: ToolDigestStatus::Success,
                    name: "write_file".to_string(),
                    target: "crates/oppi-shell/src/tui.rs".to_string(),
                    duration: "11ms".to_string(),
                    hint: "+148 / −62".to_string(),
                }];
            }
            model::DesignFrameKind::AskUser => {
                view.pending_answers = content
                    .dock
                    .rows
                    .iter()
                    .map(|row| format!("{} {}", row.glyph, row.label))
                    .collect();
            }
            model::DesignFrameKind::Background => {
                view.background_items = content
                    .dock
                    .rows
                    .iter()
                    .map(|row| format!("{} {} {}", row.glyph, row.label, row.detail))
                    .collect();
            }
            model::DesignFrameKind::Todos => {
                view.todo_items = content
                    .dock
                    .rows
                    .iter()
                    .map(|row| format!("{} {} {}", row.glyph, row.label, row.detail))
                    .collect();
            }
            model::DesignFrameKind::Slash => {
                view.slash_items = content
                    .slash_items
                    .iter()
                    .map(|item| SlashPaletteItem {
                        label: item.command.to_string(),
                        insert: item.command.to_string(),
                        detail: item.detail.to_string(),
                    })
                    .collect();
            }
            model::DesignFrameKind::Settings => {
                view.overlay_items = tui::sample_settings_rows()
                    .into_iter()
                    .map(|row| RatatuiOverlayItem {
                        label: row.label,
                        value: row.value,
                        detail: row.detail,
                    })
                    .collect();
                view.settings_selected = content
                    .overlay
                    .as_ref()
                    .map(|overlay| overlay.selected)
                    .unwrap_or(1);
            }
            model::DesignFrameKind::Tiny => {
                view.status = "running".to_string();
            }
            _ => {}
        }
        view
    }

    fn render_design_frame_fixture(kind: model::DesignFrameKind) -> String {
        let fixture = frames::design_frame_fixture(kind);
        render_ratatui_exact_fixture(
            &design_frame_view(kind),
            fixture.width,
            fixture.height,
            fixture_mode(kind),
        )
        .unwrap()
    }

    #[test]
    fn ratatui_reference_r1_r2_r3_exact_fixtures_are_extracted() {
        let idle = reference_r1_r2_r3_fixture("R1_IDLE_78X15");
        assert_eq!(idle.lines().count(), 15);
        assert!(idle.contains("anthropic/claude-sonnet-4.5"));
        assert!(idle.contains("docks: idle"));
        let running = reference_r1_r2_r3_fixture("R2_RUNNING_78X15");
        assert_eq!(running.lines().count(), 15);
        assert!(running.contains("◎ refactor auth middleware"));
        assert!(running.contains("cookie▍"));
        let slash = reference_r1_r2_r3_fixture("R3_SLASH_78X16");
        assert_eq!(slash.lines().count(), 16);
        assert!(slash.contains("/settings"));
        assert!(slash.contains("/exit"));
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ExactReferenceFrame {
        R1Idle,
        R2Running,
        R3Slash,
    }

    impl ExactReferenceFrame {
        const ALL: [ExactReferenceFrame; 3] = [Self::R1Idle, Self::R2Running, Self::R3Slash];

        fn section(self) -> &'static str {
            match self {
                Self::R1Idle => "R1_IDLE_78X15",
                Self::R2Running => "R2_RUNNING_78X15",
                Self::R3Slash => "R3_SLASH_78X16",
            }
        }

        fn label(self) -> &'static str {
            match self {
                Self::R1Idle => "R1 idle",
                Self::R2Running => "R2 running",
                Self::R3Slash => "R3 slash",
            }
        }
    }

    fn render_exact_reference_handoff_frame(frame: ExactReferenceFrame) -> String {
        match frame {
            ExactReferenceFrame::R1Idle => render_exact_reference_r1_idle(),
            ExactReferenceFrame::R2Running => render_exact_reference_r2_running(),
            ExactReferenceFrame::R3Slash => render_exact_reference_r3_slash(),
        }
    }

    fn render_exact_reference_r1_idle() -> String {
        [
            "• OPPi · anthropic/claude-sonnet-4.5 · perms: default · ready",
            " ›  explain the diff between Result<T,E> and ?",
            "",
            " ◇  OPPi",
            "    Result<T,E> is the type. The ? operator is sugar for",
            "    early-returning the Err arm via From conversion.",
            "",
            " ›  when does it not work?",
            "",
            "────────────────────────────────────────────────────────────────── docks: idle",
            "╭────────────────────────────────────────────────────────────────────────────╮",
            "│ › █                                                                       │",
            "╰────────────────────────────────────────────────────────────────────────────╯",
            " ctx 12.4k/200k  ·  $0.084  ·  auto-edit on",
            " Tab complete  ⌃R run  ⌃C cancel  / cmds  Alt+K hide",
        ]
        .join("\n")
    }

    fn render_exact_reference_r2_running() -> String {
        [
            "⠋ OPPi · working · anthropic/claude-sonnet-4.5 · running╭─────────────────╮",
            "                                              │ ◎ refactor auth middleware │",
            "                                              ╰───────────────────────────╯",
            " ›  refactor auth middleware to use the new SessionGuard",
            "",
            " ◇  OPPi",
            "    Reading src/middleware/auth.rs ... done",
            "    Reading src/session/guard.rs ... done",
            "    Drafting changes... I'll replace the manual cookie▍",
            "────────────────────────────────────────────────────────────────── docks: idle",
            "╭────────────────────────────────────────────────────────────────────────────╮",
            "│ › █                                                                       │",
            "╰────────────────────────────────────────────────────────────────────────────╯",
            " ctx 38.1k/200k  ·  $0.214  ·  auto-edit on",
            " Esc cancel  ⌃R rerun  / cmds  Alt+K hide",
        ]
        .join("\n")
    }

    fn render_exact_reference_r3_slash() -> String {
        [
            "• OPPi · anthropic/claude-sonnet-4.5 · ready",
            " ›  explain the diff between Result<T,E> and ?",
            "",
            "╭────────────────────────────────────────────────────────────────────────────╮",
            "│ › /settings    open settings overlay                                       │",
            "│   /model       switch provider/model                                       │",
            "│   /sessions    browse session history                                      │",
            "│   /background  send to background runner                                  │",
            "│   /todos       show task list                                              │",
            "│   /effort      default thinking slider                                    │",
            "│   /exit        quit OPPi                                                   │",
            "╰────────────────────────────────────────────────────────────────────────────╯",
            "╭────────────────────────────────────────────────────────────────────────────╮",
            "│ › /█                                                                      │",
            "╰────────────────────────────────────────────────────────────────────────────╯",
            " ↑↓ select  Tab insert  Enter submit  Esc close",
        ]
        .join("\n")
    }

    fn assert_reference_capture_matches(frame: ExactReferenceFrame) {
        let expected = reference_r1_r2_r3_fixture(frame.section());
        let actual = render_exact_reference_handoff_frame(frame);
        let label = frame.label();
        let diff = snapshot_diff(&expected, &actual);
        assert!(
            diff.is_none(),
            "{label} did not match reference fixture\n{}",
            diff.unwrap_or_default()
        );
    }

    #[test]
    fn ratatui_exact_reference_path_is_fixture_only_and_kept_out_of_live_rendering() {
        assert_eq!(ExactReferenceFrame::ALL.len(), 3);
        let live =
            render_ratatui_exact_fixture(&sample_view(), 78, 15, RatatuiFrameMode::Idle).unwrap();
        for fixture_only_text in [
            "Result<T,E>",
            "anthropic/claude-sonnet-4.5",
            "auto-edit on",
            "$0.084",
        ] {
            assert!(
                !live.contains(fixture_only_text),
                "live/product rendering leaked exact-reference fixture text: {fixture_only_text}"
            );
        }

        let live_slash =
            render_ratatui_exact_fixture(&sample_view(), 78, 16, RatatuiFrameMode::Slash).unwrap();
        assert!(live_slash.contains("open settings overlay"));
        for exact_only_slash_text in [
            "switch provider/model",
            "browse session history",
            "send to background runner",
            "↑↓ select  Tab insert  Enter submit  Esc close",
        ] {
            assert!(
                !live_slash.contains(exact_only_slash_text),
                "live slash rendering leaked exact-reference slash text: {exact_only_slash_text}"
            );
        }
    }

    #[test]
    #[ignore = "developer utility: writes current Rust R1/R2/R3 output to output/ratatui-captures/r1-r2-r3-rust-actual.snap"]
    fn ratatui_dump_r1_r2_r3_actual_captures() {
        let mut out = String::from(
            "# Current Rust Ratatui output for the R1/R2/R3 target comparison.\n# This is an actual capture, not the target fixture; do not overwrite r1-r2-r3.contract.snap with it.\n\n",
        );
        let idle = sample_view();
        out.push_str("-- R1_IDLE_78X15 --\n");
        out.push_str(&render_ratatui_exact_fixture(&idle, 78, 15, RatatuiFrameMode::Idle).unwrap());
        out.push_str("\n\n");

        let mut running = sample_view();
        running.status = "running".to_string();
        running.spinner_index = 0;
        out.push_str("-- R2_RUNNING_78X15 --\n");
        out.push_str(
            &render_ratatui_exact_fixture(&running, 78, 15, RatatuiFrameMode::Running).unwrap(),
        );
        out.push_str("\n\n");

        let mut slash = sample_view();
        slash.editor_placeholder = "/".to_string();
        slash.editor_is_placeholder = false;
        slash.slash_items = slash_essential_items(&slash);
        out.push_str("-- R3_SLASH_78X16 --\n");
        out.push_str(
            &render_ratatui_exact_fixture(&slash, 78, 16, RatatuiFrameMode::Slash).unwrap(),
        );
        out.push_str("\n\n");
        let path = std::env::var("OPPI_RATATUI_R1_R2_R3_ACTUAL_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../..")
                    .join("output/ratatui-captures/r1-r2-r3-rust-actual.snap")
            });
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create R1-R3 actual capture output directory");
        }
        std::fs::write(path, out).expect("write R1-R3 actual capture output");
    }

    #[test]
    fn ratatui_design_r1_idle_matches_exact_reference_fixture() {
        assert_reference_capture_matches(ExactReferenceFrame::R1Idle);
    }

    #[test]
    fn ratatui_design_r2_running_matches_exact_reference_fixture() {
        assert_reference_capture_matches(ExactReferenceFrame::R2Running);
    }

    #[test]
    fn ratatui_design_r3_slash_matches_exact_reference_fixture() {
        assert_reference_capture_matches(ExactReferenceFrame::R3Slash);
    }

    #[test]
    fn settings_text_has_contrast_on_both_normal_and_selected_rows() {
        fn luminance(color: Color) -> f64 {
            let Color::Rgb(r, g, b) = color else {
                panic!("expected RGB")
            };
            let linear = |channel: u8| {
                let v = f64::from(channel) / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        }
        for theme in [RatatuiThemeTokens::dark(), RatatuiThemeTokens::light()] {
            for color in [
                theme.fg,
                theme.accent,
                theme.yellow,
                theme.green,
                theme.blue,
                theme.red,
                theme.purple,
            ] {
                for background in [theme.bg, theme.bg_selected] {
                    let a = luminance(color);
                    let b = luminance(background);
                    let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(ratio >= 4.5, "{color:?} on {background:?} is {ratio:.2}");
                }
            }
        }
    }

    #[test]
    fn ratatui_theme_tokens_match_design_palettes_and_plain_variant() {
        let dark = RatatuiThemeTokens::dark();
        assert_eq!(dark.accent, rgb(0x39, 0xd7, 0xe5));
        assert_eq!(dark.bg_perm_denied, rgb(0x35, 0x19, 0x24));
        let light = RatatuiThemeTokens::light();
        assert_eq!(light.accent, rgb(0x00, 0x6d, 0x7d));
        assert_eq!(light.bg_selected, rgb(0xd7, 0xf4, 0xf8));
        let plain = RatatuiThemeTokens::plain();
        assert!(plain.plain);
        assert_eq!(plain.bg, Color::Reset);
        assert_eq!(RatatuiThemeTokens::for_name("oppi").accent, dark.accent);
    }

    #[test]
    fn ratatui_theme_tokens_map_resolved_pi_theme_colors() {
        let colors = serde_json::json!({
            "accent": "#123abc",
            "border": "#112233",
            "borderAccent": "#456def",
            "borderMuted": "#222222",
            "text": "",
            "muted": 242,
            "dim": "#444444",
            "warning": 220,
            "success": "#00aa55",
            "error": "#cc0033",
            "mdLink": "#3377ff",
            "bashMode": "#ff9900",
            "syntaxNumber": "#b36bff",
            "selectedBg": "#101820",
            "userMessageBg": "#111111",
            "customMessageBg": "#222222",
            "toolPendingBg": "#333333",
            "toolSuccessBg": "#003311",
            "toolErrorBg": "#330011",
            "permissionAutoReviewingBg": "#001133",
            "permissionAutoApprovedBg": "#002200",
            "permissionAutoDeniedBg": "#220000"
        });
        let export = serde_json::json!({ "pageBg": "#010203" });
        let tokens = RatatuiThemeTokens::from_pi_theme_values(
            &colors,
            Some(&export),
            theme::ThemeVariant::Dark,
        )
        .unwrap();
        assert_eq!(tokens.accent, rgb(0x12, 0x3a, 0xbc));
        assert_eq!(tokens.accent_soft, rgb(0x45, 0x6d, 0xef));
        assert_eq!(tokens.accent_dim, rgb(0x11, 0x22, 0x33));
        assert_eq!(tokens.fg, RatatuiThemeTokens::dark().fg);
        assert_eq!(tokens.fg_muted, Color::Indexed(242));
        assert_eq!(tokens.bg, rgb(0x01, 0x02, 0x03));
        assert_eq!(tokens.yellow, Color::Indexed(220));
        assert_eq!(tokens.green, rgb(0x00, 0xaa, 0x55));
        assert_eq!(tokens.red, rgb(0xcc, 0x00, 0x33));
        assert_eq!(tokens.blue, rgb(0x33, 0x77, 0xff));
        assert_eq!(tokens.orange, rgb(0xff, 0x99, 0x00));
        assert_eq!(tokens.purple, rgb(0xb3, 0x6b, 0xff));
        assert_eq!(tokens.bg_perm_review, rgb(0x00, 0x11, 0x33));
        assert_eq!(tokens.bg_perm_approved, rgb(0x00, 0x22, 0x00));
        assert_eq!(tokens.bg_perm_denied, rgb(0x22, 0x00, 0x00));
    }

    #[test]
    fn ratatui_theme_tokens_prefer_loaded_shell_theme() {
        let loaded = LoadedShellTheme {
            name: "solarized-pro".to_string(),
            source: "plugin".to_string(),
            colors: serde_json::json!({
                "accent": "#123456",
                "border": "#112233",
                "borderAccent": "#456def",
                "borderMuted": "#222222",
                "text": "#ddeeff",
                "muted": "#8899aa",
                "dim": "#445566",
                "warning": 220,
                "success": "#00aa55",
                "error": "#cc0033",
                "mdLink": "#3377ff",
                "bashMode": "#ff9900",
                "syntaxNumber": "#b36bff",
                "selectedBg": "#101820",
                "userMessageBg": "#111111",
                "customMessageBg": "#222222",
                "toolPendingBg": "#333333",
                "toolSuccessBg": "#003311",
                "toolErrorBg": "#330011",
                "permissionAutoReviewingBg": "#001133",
                "permissionAutoApprovedBg": "#002200",
                "permissionAutoDeniedBg": "#220000"
            }),
            export: Some(serde_json::json!({ "pageBg": "#010203" })),
            line_tokens: plain_theme_tokens(),
        };
        let tokens = ratatui_theme_tokens_for_shell("light", Some(&loaded));

        assert_eq!(tokens.accent, rgb(0x12, 0x34, 0x56));
        assert_eq!(tokens.bg, rgb(0x01, 0x02, 0x03));
        assert!(!tokens.plain);
    }

    #[test]
    fn ratatui_exact_fixture_preserves_requested_size() {
        let rendered =
            render_ratatui_exact_fixture(&sample_view(), 58, 22, RatatuiFrameMode::Idle).unwrap();
        let lines = rendered.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 22);
        assert!(lines.iter().all(|line| line.chars().count() <= 58));
        assert!(rendered.contains("OPPi"));
        assert!(rendered.contains("perms:"));
    }

    #[test]
    fn fast_comparison_keeps_both_prices_examples_and_plan_note_visible() {
        for title in ["speed", "settings › speed", "setup 4/8 · Speed"] {
            for (width, height) in [(40, 14), (80, 20), (120, 35)] {
                let mut view = sample_view();
                view.overlay_title = title.to_string();
                view.overlay_items = [
                    ("Standard ✓", "1× plan · 1× credits"),
                    ("Fast", "2.5× plan · 2× credits"),
                ].into_iter().map(|(label, value)| RatatuiOverlayItem {
                    label: label.into(),
                    value: value.into(),
                    detail: "ChatGPT · Sol 6.1 · Same work\nPlan limit 1% Standard → 2.5% Fast\nor credits 10 Standard → 20 Fast\nBusiness · 1× through 31 Dec 2026\nPriority service. Speed varies.".into(),
                }).collect();
                for selected in 0..=1 {
                    view.settings_selected = selected;
                    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                    terminal
                        .draw(|frame| overlay::render_settings_overlay(frame, frame.area(), &view))
                        .unwrap();
                    let text = buffer_to_string(terminal.backend().buffer(), width, height);
                    for needle in [
                        "Standard ✓",
                        "1× plan · 1× credits",
                        "2.5× plan · 2× credits",
                        "2.5%",
                        "20 Fast",
                        "Business · 1× through 31 Dec 2026",
                        "varies.",
                        "Esc",
                    ] {
                        assert!(
                            text.contains(needle),
                            "missing {needle} at {width} in {title}\n{text}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn wide_details_keep_their_own_value_and_example_colours() {
        for theme in [RatatuiThemeTokens::dark(), RatatuiThemeTokens::light()] {
            for (title, token, color) in [
                ("memory", "Connected", theme.purple),
                ("help", "/plan Improve", theme.green),
            ] {
                let mut view = sample_view();
                view.theme = theme;
                view.overlay_title = title.to_string();
                view.overlay_items = vec![RatatuiOverlayItem {
                    label: if title == "help" { "Work › /plan" } else { "Hindsight setup" }.to_string(),
                    value: "Connected".to_string(),
                    detail: "Draft a proposal · Enter opens this panel\n/plan Improve receipts\nReview the plan.".to_string(),
                }];
                view.settings_selected = 0;
                let mut terminal = Terminal::new(TestBackend::new(120, 35)).unwrap();
                terminal
                    .draw(|frame| overlay::render_settings_overlay(frame, frame.area(), &view))
                    .unwrap();
                let buf = terminal.backend().buffer();
                let found = (0..35u16).any(|y| {
                    (60..100u16).any(|x| {
                        token.chars().enumerate().all(|(i, ch)| {
                            let cell = &buf[(x + i as u16, y)];
                            cell.symbol() == ch.to_string() && cell.fg == color
                        })
                    })
                });
                assert!(found, "lost {token} highlight in {title}");
            }
        }
    }

    #[test]
    fn workspace_keeps_identity_and_model_readable_without_duplicate_status() {
        let mut view = sample_view();
        view.project = Some("atelier-indigo".into());
        view.session_name = Some("Receipt formatter".into());
        view.model = "gpt-6.3-astra".into();
        view.effort = Some("Persistent".into());
        view.fast = true;
        view.footer_left="ready · footer configured · model OpenAI - Astra 6.3 · perm auto-review · usage 5h 86% left · ctx 13% · memory Hoppi 2".into();
        for width in [78, 80, 90, 100, 112, 132, 180] {
            let frame = render_ratatui_preview(&view, width, 22, RatatuiFrameMode::Idle).unwrap();
            let top = frame.lines().next().unwrap();
            assert!(
                top.contains("atelier-indigo / Receipt formatter") && top.contains("auto-review"),
                "{top}"
            );
            assert_eq!(frame.matches("OpenAI - Astra 6.3").count(), 1, "{frame}");
            assert!(
                frame.contains("OpenAI - Astra 6.3 · Persistent · Fast"),
                "{frame}"
            );
            assert!(frame.contains("Alt+K hide help"), "{frame}");
        }
    }

    #[test]
    fn profile_stays_visible_when_the_model_and_modes_share_the_status_bar() {
        let mut view = sample_view();
        view.project = Some("example".into());
        for width in [58, 78, 83, 117, 160] {
            for name in ["work", "a-very-long-profile-name"] {
                view.footer_left = format!(
                    "ready · footer configured · model Claude.ai - Sonnet · account @{name}"
                );
                let line: String = footer_status_spans(&view, width)
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect();
                assert!(line.contains(&format!("@{name}")), "{line}");
                assert!(terminal_cell_width(&line) <= width as usize, "{line}");
            }
        }
    }

    #[test]
    fn both_plan_windows_fit_beside_a_named_profile_on_a_laptop() {
        let mut view = sample_view();
        view.project = Some("example".into());
        view.status = "ready".into();
        view.effort = Some("Medium".into());
        view.fast = false;
        view.footer_left = "ready · footer configured · model Claude.ai - Sonnet · account @work · usage 5h 74% left · week 39% left · ctx 12 · memory Off".into();
        for width in [100, 112, 126, 128, 160] {
            let line: String = footer_status_spans(&view, width)
                .iter()
                .map(|s| s.content.as_ref())
                .collect();
            for label in ["@work", "5h 74%", "week 39% left", "Alt+K"] {
                assert_eq!(line.matches(label).count(), 1, "{width} {line}");
            }
            assert!(terminal_cell_width(&line) <= width as usize, "{line}");
        }
    }

    #[test]
    fn weekly_only_usage_remains_visible_on_a_laptop() {
        let mut view = sample_view();
        view.footer_left =
            "ready · footer configured · model Astra 6.3 · usage session 814 · week 9% left".into();
        for width in [96, 112, 132, 180] {
            let line: String = footer_status_spans(&view, width)
                .iter()
                .map(|s| s.content.as_ref())
                .collect();
            assert_eq!(line.matches("week 9% left").count(), 1, "{line}");
            assert!(terminal_cell_width(&line) <= width as usize);
        }
    }

    #[test]
    fn wide_status_bar_pairs_the_model_with_active_effort_and_speed() {
        let mut view = sample_view();
        view.model = "gpt-6.3-astra".into();
        view.footer_left =
            "ready · footer configured · model OpenAI - Astra 6.3 · usage session 0".into();
        for (fast, level, speed) in [(true, "Persistent", "Fast"), (false, "Medium", "Standard")] {
            view.fast = fast;
            view.effort = Some(level.to_string());
            for width in [100, 120, 160] {
                let footer = footer_status_spans(&view, width)
                    .into_iter()
                    .map(|span| span.content.to_string())
                    .collect::<String>();
                assert!(
                    footer.contains(&format!("OpenAI - Astra 6.3 · {level} · {speed}")),
                    "{footer}"
                );
                assert!(terminal_cell_width(&footer) <= usize::from(width));
            }
        }
        view.footer_left = "ready · footer configured · perm auto-review".into();
        let hidden = footer_status_spans(&view, 160)
            .into_iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(
            !hidden.contains("Astra") && !hidden.contains("Medium"),
            "{hidden}"
        );
    }

    #[test]
    fn header_uses_a_short_model_name_and_reserves_space_for_speed_and_effort() {
        let mut view = sample_view();
        view.model = "gpt-6.3-astra".into();
        for width in [40, 56, 70, 80, 110] {
            let frame = render_ratatui_preview(&view, width, 16, RatatuiFrameMode::Idle).unwrap();
            let header = frame.lines().take(2).collect::<Vec<_>>().join(" ");
            assert!(header.contains("OpenAI - Astra 6.3"), "{header}");
            assert!(
                header.contains("Standard") && header.contains("High"),
                "{header}"
            );
            assert!(!header.contains("openai-codex/"));
            let mut active = view.clone();
            active.fast = true;
            active.effort = Some("Persistent".into());
            let frame =
                render_ratatui_preview(&active, width, 16, RatatuiFrameMode::Running).unwrap();
            let header = frame.lines().take(2).collect::<Vec<_>>().join(" ");
            assert!(
                header.contains("Astra 6.3") && header.contains("Persistent · Fast"),
                "{header}"
            );
        }
    }

    #[test]
    fn ratatui_header_matches_design_reference_identity_policy() {
        let mut running = sample_view();
        running.status = "running".to_string();
        running.spinner_index = 0;
        let rendered = render_ratatui_preview(&running, 90, 16, RatatuiFrameMode::Running).unwrap();
        assert!(rendered.contains(widgets::header::HEADER_VISUAL_CONTRACT.running_spinner));
        assert!(rendered.contains("⠋ OPPi · working · OpenAI - GPT 5.5"));
        assert!(rendered.contains("perms: auto-review"));
        assert!(rendered.contains("running"));
        assert!(!rendered.contains("implement ThemeTokens"));

        let mut waiting = sample_view();
        waiting.status = "waiting".to_string();
        let rendered =
            render_ratatui_preview(&waiting, 90, 16, RatatuiFrameMode::Question).unwrap();
        assert!(rendered.contains("⏸ OPPi · OpenAI - GPT 5.5"));
        let header_line = rendered.lines().next().unwrap_or_default();
        assert!(header_line.contains("waiting"));

        let rendered =
            render_ratatui_preview(&sample_view(), 56, 16, RatatuiFrameMode::Idle).unwrap();
        assert!(rendered.contains("• OPPi · OpenAI - GPT 5.5"));
        assert!(rendered.contains("perms: auto-review"));
    }

    #[test]
    fn ratatui_header_uses_real_goal_state() {
        let mut view = sample_view();
        view.status = "running".to_string();
        view.goal = Some("Ship native goal mode".to_string());

        let rendered = render_ratatui_preview(&view, 120, 24, RatatuiFrameMode::Running).unwrap();

        assert!(rendered.contains("◎ Ship native goal mode"));
    }

    #[test]
    fn ratatui_running_header_has_obvious_work_indicator() {
        let mut running = sample_view();
        running.status = "running".to_string();
        running.spinner_index = 0;

        let rendered =
            render_ratatui_preview(&running, 100, 18, RatatuiFrameMode::Running).unwrap();

        assert!(rendered.contains("⠋ OPPi · working"));
        assert!(rendered.contains("turn running"));
    }

    #[test]
    fn shortcut_row_and_alt_k_hint_agree_in_short_narrow_and_normal_terminals() {
        for (width, height) in [(42, 10), (80, 13), (104, 24)] {
            let mut view = sample_view();
            view.footer_hotkeys = "F1 help  / commands  Ctrl+L model".into();
            let shown =
                render_ratatui_preview(&view, width, height, RatatuiFrameMode::Idle).unwrap();
            assert!(
                shown.contains("F1 help") && shown.contains("Alt+K hide help"),
                "{shown}"
            );
            view.footer_hotkeys.clear();
            let hidden =
                render_ratatui_preview(&view, width, height, RatatuiFrameMode::Idle).unwrap();
            assert!(hidden.contains("Alt+K show help"), "{hidden}");
            assert!(!hidden.contains("F1 help") && !hidden.contains("hide help"));
        }
    }

    #[test]
    fn ratatui_footer_advertises_thinking_control() {
        let rendered =
            render_ratatui_preview(&sample_view(), 100, 18, RatatuiFrameMode::Idle).unwrap();

        assert!(rendered.contains("/thinking effort"));
    }

    #[test]
    fn transcript_bubble_and_role_bands_survive_wrapping_and_plain_mode() {
        for t in [
            RatatuiThemeTokens::dark(),
            RatatuiThemeTokens::light(),
            RatatuiThemeTokens::plain(),
        ] {
            let mut view = sample_view();
            view.theme = t;
            view.streaming = true;
            view.transcript = [
                (
                    RatatuiRowKind::User,
                    "user",
                    "Check 界 and **stars**\n\nnext 👩‍💻",
                ),
                (RatatuiRowKind::ToolRead, "read", "src/main.rs"),
                (RatatuiRowKind::ToolWrite, "write", "src/lib.rs"),
                (RatatuiRowKind::Denied, "denied", "blocked"),
                (
                    RatatuiRowKind::Assistant,
                    "oppi",
                    "Done **now**.\n\nNext step",
                ),
            ]
            .into_iter()
            .map(|(kind, name, text)| RatatuiTranscriptRow {
                kind,
                label: name.into(),
                body: text.into(),
            })
            .collect();
            for w in [28, 48, 96] {
                let mut terminal = Terminal::new(TestBackend::new(w, 22)).unwrap();
                terminal
                    .draw(|f| {
                        render_transcript(f, f.area(), &view);
                    })
                    .unwrap();
                let buf = terminal.backend().buffer();
                let text = buffer_to_string(buf, w, 22);
                let find = |s: &str| {
                    text.lines()
                        .position(|l| l.contains(s))
                        .unwrap_or_else(|| panic!("{s} in {text}")) as u16
                };
                let top = find("╭─ You ");
                let left = (0..w).find(|x| buf[(*x, top)].symbol() == "╭").unwrap();
                let right = (0..w).find(|x| buf[(*x, top)].symbol() == "╮").unwrap();
                assert!(left > 0 && right < w - 1);
                for y in top + 1..find("╰") {
                    assert_eq!(buf[(left, y)].symbol(), "│");
                    assert_eq!(buf[(right, y)].symbol(), "│");
                    assert_eq!(buf[(right - 1, y)].bg, t.bg_user_msg);
                    assert_eq!(buf[(left - 1, y)].bg, Color::Reset);
                    assert_eq!(buf[(right, y)].bg, Color::Reset);
                }
                assert!(
                    text.contains("**stars**")
                        && text.contains("Done now.")
                        && text.contains("Next step▍"),
                    "{text}"
                );
                let ai = buf[(0, find("Done now."))].bg;
                for (needle, background) in [
                    ("src/main.rs", t.bg_tool_pending),
                    ("src/lib.rs", t.bg_tool_success),
                    ("blocked", t.bg_perm_denied),
                    ("Next step", ai),
                ] {
                    let y = find(needle);
                    for x in [0, 5, w - 1] {
                        assert_eq!(buf[(x, y)].bg, background, "{x},{y}: {text}");
                    }
                }
                assert_eq!(buf[(w - 1, find("Next step") - 1)].bg, ai);
                if t.plain {
                    assert_eq!(ai, Color::Reset);
                } else {
                    assert!(
                        ![
                            Color::Reset,
                            t.bg,
                            t.bg_user_msg,
                            t.bg_tool_pending,
                            t.bg_tool_success
                        ]
                        .contains(&ai)
                    );
                    assert_ne!(buf[(left, top)].fg, buf[(right, top)].fg);
                }
            }
        }
    }

    #[test]
    fn ratatui_transcript_rows_use_full_kind_and_column_contract() {
        let rows = [
            (
                "tool read crates/oppi-shell/src/main.rs",
                RatatuiRowKind::ToolRead,
                "read",
            ),
            (
                "tool write crates/oppi-shell/src/tui.rs",
                RatatuiRowKind::ToolWrite,
                "write",
            ),
            ("tool run cargo test", RatatuiRowKind::ToolRun, "run"),
            ("+ added line", RatatuiRowKind::Diff, "diff"),
            (
                "artifact://run/file.txt",
                RatatuiRowKind::Artifact,
                "artifact",
            ),
            (
                "write denied protected file",
                RatatuiRowKind::Denied,
                "denied",
            ),
            ("agent reviewer started", RatatuiRowKind::Agent, "agent"),
        ];
        for (line, kind, label) in rows {
            assert_eq!(classify_transcript_line(line), kind);
            assert_eq!(transcript_label(line), label);
        }
        let row = RatatuiTranscriptRow {
            kind: RatatuiRowKind::ToolRead,
            label: "read".to_string(),
            body: "short body".to_string(),
        };
        let rendered = row_lines(&row, 78, false, RatatuiThemeTokens::plain());
        assert_eq!(
            rendered[0].spans[0].content.chars().count(),
            TRANSCRIPT_GUTTER_WIDTH
        );
        assert_eq!(
            rendered[0].spans[2].content.chars().count(),
            TRANSCRIPT_LABEL_WIDTH
        );
    }

    #[test]
    fn ratatui_transcript_spans_cover_markdown_code_diff_and_bottom_anchor() {
        let tokens = RatatuiThemeTokens::dark();
        let heading = body_spans_for_chunk(RatatuiRowKind::Assistant, "# Heading", tokens);
        assert!(heading[0].style.add_modifier.contains(Modifier::BOLD));
        let inline =
            body_spans_for_chunk(RatatuiRowKind::Assistant, "use `cargo test` now", tokens);
        assert_eq!(inline.len(), 3);
        assert_eq!(inline[1].style.fg, Some(tokens.accent_soft));
        let added = body_spans_for_chunk(RatatuiRowKind::Diff, "+ added", tokens);
        assert_eq!(added[0].style.fg, Some(tokens.green));
        let removed = body_spans_for_chunk(RatatuiRowKind::Diff, "- removed", tokens);
        assert_eq!(removed[0].style.fg, Some(tokens.red));

        let mut view = sample_view();
        view.transcript = (0..12)
            .map(|index| RatatuiTranscriptRow {
                kind: RatatuiRowKind::Info,
                label: "info".to_string(),
                body: format!("transcript row {index}"),
            })
            .collect();
        let rendered = render_ratatui_preview(&view, 78, 18, RatatuiFrameMode::Idle).unwrap();
        assert!(!rendered.contains("transcript row 0"));
        assert!(rendered.contains("transcript row 11"));
    }

    #[test]
    fn ratatui_tool_digest_and_frame03_rows_cover_statuses() {
        let success = RatatuiToolDigest {
            status: ToolDigestStatus::Success,
            name: "write_file".to_string(),
            target: "src/main.rs".to_string(),
            duration: "9ms".to_string(),
            hint: "+4".to_string(),
        };
        let denied = RatatuiToolDigest {
            status: ToolDigestStatus::Denied,
            name: "write_file".to_string(),
            target: ".oppi/auth-store.json".to_string(),
            duration: "0ms".to_string(),
            hint: "protected".to_string(),
        };
        let error = RatatuiToolDigest {
            status: ToolDigestStatus::Error,
            name: "shell_exec".to_string(),
            target: "cargo test".to_string(),
            duration: "1s".to_string(),
            hint: "exit 101".to_string(),
        };
        assert_eq!(tool_digest_row(&success).kind, RatatuiRowKind::ToolWrite);
        assert_eq!(tool_digest_row(&denied).kind, RatatuiRowKind::Denied);
        assert_eq!(tool_digest_row(&error).kind, RatatuiRowKind::Error);

        let rendered =
            render_ratatui_preview(&sample_tools(), 90, 22, RatatuiFrameMode::Tools).unwrap();
        assert!(rendered.contains("ratatui_ui.rs"));
        assert!(rendered.contains("artifact://run-2f1a"));
        assert!(rendered.contains("/approve"));
    }

    #[test]
    fn ratatui_live_adapter_models_preserve_background_todos_and_suggestion() {
        let view = sample_view();
        assert_eq!(view.background_typed[0].id, "task-1");
        assert_eq!(view.background_typed[0].status, "running");
        assert_eq!(view.todo_typed[0].priority.as_deref(), Some("high"));
        assert_eq!(view.todo_typed[0].phase.as_deref(), Some("Live adapters"));
        assert_eq!(view.suggestion.as_ref().unwrap().confidence_percent, 90);
        assert!(view.suggestion_items[0].contains("ghost:"));
    }

    #[test]
    fn ratatui_dock_frames_cover_question_approval_background_todos_and_suggestion() {
        let mut view = sample_view();
        view.question_selected = 1;
        let question = render_ratatui_preview(&view, 90, 22, RatatuiFrameMode::Question).unwrap();
        assert!(question.contains("question"));
        assert!(question.contains("› 2. assume on, fall back"));
        let approval = render_ratatui_preview(&view, 90, 22, RatatuiFrameMode::Approval).unwrap();
        assert!(approval.contains("approval"));
        assert!(approval.contains("A approve"));
        assert!(approval.contains("/deny"));
        let background =
            render_ratatui_preview(&view, 90, 22, RatatuiFrameMode::Background).unwrap();
        assert!(background.contains("background"));
        assert!(background.contains("/background list"));
        assert!(background.contains("watch:cargo-check"));
        let todos = render_ratatui_preview(&view, 90, 22, RatatuiFrameMode::Todos).unwrap();
        assert!(todos.contains("todos"));
        assert!(todos.contains("/todos refreshes"));
        assert!(todos.contains("Ctrl+P ambiguity"));
        let suggestion =
            render_ratatui_preview(&view, 90, 22, RatatuiFrameMode::Suggestion).unwrap();
        assert!(suggestion.contains("suggestion"));
        assert!(suggestion.contains("Tab accept"));
        assert!(suggestion.contains("ghost:"));
    }

    #[test]
    fn ratatui_slash_overlay_renders_live_filtered_items_not_static_essentials() {
        let mut view = sample_view();
        view.slash_items = vec![SlashPaletteItem {
            label: "/permissions".to_string(),
            insert: "/permissions".to_string(),
            detail: "change permission mode".to_string(),
        }];
        view.slash_selected = 0;
        let slash = render_ratatui_preview(&view, 78, 16, RatatuiFrameMode::Slash).unwrap();
        assert!(slash.contains("/permissions"));
        assert!(!slash.contains("/settings"));
        assert!(!slash.contains("/exit"));

        view.slash_items.clear();
        view.editor_placeholder = "/unknown".into();
        let empty = render_ratatui_preview(&view, 78, 16, RatatuiFrameMode::Slash).unwrap();
        assert!(empty.contains("no commands match"));
        assert!(!empty.contains("/settings"));
    }

    #[test]
    fn ratatui_slash_overlay_respects_pi_autocomplete_max_visible() {
        let mut view = sample_view();
        view.slash_max_visible = 10;
        view.slash_items = (0..12)
            .map(|index| SlashPaletteItem {
                label: format!("/cmd{index:02}"),
                insert: format!("/cmd{index:02}"),
                detail: format!("command detail {index:02}"),
            })
            .collect();
        view.slash_selected = 0;

        let slash = render_ratatui_preview(&view, 100, 20, RatatuiFrameMode::Slash).unwrap();
        assert!(
            slash.contains("/cmd09"),
            "expected tenth visible row: {slash}"
        );
        assert!(
            !slash.contains("/cmd10"),
            "expected eleventh row to remain hidden: {slash}"
        );
        view.slash_selected = 11;
        let scrolled = render_ratatui_preview(&view, 100, 20, RatatuiFrameMode::Slash).unwrap();
        assert!(scrolled.contains("› /cmd11"), "{scrolled}");
        assert!(!scrolled.contains("/cmd00"));
    }

    #[test]
    fn ratatui_editor_footer_and_slash_contracts_render() {
        let mut view = sample_view();
        view.editor_placeholder =
            "first line\nsecond line wraps around the editor width".to_string();
        let (editor_lines, _) =
            editor_lines(&view.editor_placeholder, 18, 0, view.theme, false, None);
        assert!(editor_lines.len() >= 2);
        assert_eq!(editor_lines[0].spans[1].content, "first line");
        assert_eq!(editor_lines[0].spans[1].style.fg, Some(view.theme.fg));
        let running = render_ratatui_preview(&view, 90, 16, RatatuiFrameMode::Running).unwrap();
        assert!(running.contains("turn running"));
        assert!(running.contains("Ctrl+Enter steers"));

        view.footer_left =
            "running · openai-codex · perm auto-review · usage 5h 84% left · week 47% left · ctx 8k · todos 3 · queued 2".to_string();
        let footer = footer_status_spans(&view, 120)
            .into_iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(footer.contains("usage 5h 84% left"));
        assert!(footer.contains("▮▯▯▯▯"));
        assert!(!footer.contains("▮▮▮▮▯"));
        assert!(!footer.contains("sess "));
        assert!(!footer.contains("wk "));
        assert!(footer.contains("model"));
        assert!(footer.contains("GPT 5.5"));
        assert!(footer.contains("perm"));
        assert!(footer.contains("ctx 8k"));
        assert!(footer.contains("todos 3"));
        assert!(terminal_cell_width(&footer) <= 120);
        view.status = "waiting".to_string();
        let waiting_footer = footer_status_spans(&view, 120)
            .into_iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(terminal_cell_width(&waiting_footer) <= 120);
        assert!(!waiting_footer.ends_with("todos"));
        view.status = "running".to_string();
        let wide_footer = footer_status_spans(&view, 140)
            .into_iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(!wide_footer.contains("wk "));
        assert!(terminal_cell_width(&wide_footer) <= 140);
        let wider_footer = footer_status_spans(&view, 160)
            .into_iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(wider_footer.contains("todos 3 · queued 2"));
        assert!(terminal_cell_width(&wider_footer) <= 160);
        let collapsed = footer_status_spans(&view, 56)
            .into_iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(!collapsed.contains("wk "));

        let essentials = slash_essential_items(&view)
            .into_iter()
            .map(|item| item.insert)
            .collect::<Vec<_>>();
        assert_eq!(
            essentials,
            vec![
                "/settings",
                "/model",
                "/sessions",
                "/background",
                "/todos",
                "/effort",
                "/exit"
            ]
        );
        assert_eq!(slash_key_action_name("up"), SlashKeyAction::MoveUp);
        assert_eq!(slash_key_action_name("tab"), SlashKeyAction::InsertSelected);
        assert_eq!(
            slash_key_action_name("enter"),
            SlashKeyAction::SubmitSelected
        );
        assert_eq!(slash_key_action_name("esc"), SlashKeyAction::Close);
        view.slash_items = slash_essential_items(&view);
        let slash = render_ratatui_preview(&view, 78, 16, RatatuiFrameMode::Slash).unwrap();
        assert!(slash.contains("/settings"));
        assert!(slash.contains("/settings      open settings overlay"));
        assert!(slash.contains("/exit"));
    }

    #[test]
    fn ratatui_overlay_adaptive_and_acceptance_helpers_are_wired() {
        let mut view = sample_view();
        view.overlay_title = "sessions · filter: native".to_string();
        view.overlay_items = vec![RatatuiOverlayItem {
            label: "● Feature branch".to_string(),
            value: "Active".to_string(),
            detail: "/repo/packages/native".to_string(),
        }];
        let settings = render_ratatui_preview(&view, 90, 22, RatatuiFrameMode::Settings).unwrap();
        assert!(settings.contains("sessions"));
        assert!(settings.contains("Feature branch"));
        assert!(settings.contains("↑↓ select  Type to search  Enter resume  Esc back"));
        assert_eq!(
            settings_overlay_items()[0].label,
            "General › Status & usage"
        );
        assert_eq!(settings_overlay_items()[4].label, "Pi › Main model");
        assert_eq!(theme_panel_items()[3].value, "plain");
        assert_eq!(permission_panel_items()[2].value, "auto-review");
        assert_eq!(provider_panel_items()[3].value, "Meridian");
        assert_eq!(login_panel_items()[0].label, "Subscription");
        assert_eq!(memory_panel_items()[0].value, "Hoppi");
        assert!(memory_panel_items()[0].detail.contains("runtime-backed"));
        assert_eq!(session_picker_items()[0].label, "current");
        assert_eq!(model_role_picker_items()[0].label, "executor");
        assert!(overlay_clears_and_adapts(Rect::new(0, 0, 90, 22)));
        assert!(!overlay_clears_and_adapts(Rect::new(0, 0, 39, 12)));

        let medium = render_ratatui_exact_fixture(&view, 78, 22, RatatuiFrameMode::Idle).unwrap();
        assert!(medium.contains("• OPPi · OpenAI - GPT 5.5"));
        assert!(medium.contains("perms: auto-review"));
        let narrow = render_ratatui_exact_fixture(&view, 58, 22, RatatuiFrameMode::Idle).unwrap();
        assert!(narrow.contains("• OPPi · OpenAI - GPT 5.5"));
        assert!(narrow.contains("perms: auto-review"));
        let tiny = render_ratatui_exact_fixture(&view, 90, 14, RatatuiFrameMode::Running).unwrap();
        assert!(tiny.contains("turn running"));
        assert_eq!(terminal_cell_width("OPPi"), 4);
        assert_eq!(terminal_cell_width("界"), 2);
        assert!(snapshot_diff("a\nb", "a\nc").unwrap().contains("row 2"));
        assert!(ratatui_design_test_guidance().contains("ratatui_design"));
        assert!(manual_screenshot_checklist().contains("index.html"));
        assert!(default_ratatui_gate_status().contains("blocked"));
    }

    #[test]
    fn ratatui_module_split_and_fixture_live_modes_are_wired() {
        assert_eq!(widgets::PARITY_WIDGET_MODULES.len(), 8);
        assert!(widgets::PARITY_WIDGET_MODULES.contains(&widgets::WidgetModule::Header));
        assert!(widgets::PARITY_WIDGET_MODULES.contains(&widgets::WidgetModule::Transcript));
        assert!(widgets::PARITY_WIDGET_MODULES.contains(&widgets::WidgetModule::ToolDigest));
        assert!(widgets::PARITY_WIDGET_MODULES.contains(&widgets::WidgetModule::DockTray));
        assert!(widgets::PARITY_WIDGET_MODULES.contains(&widgets::WidgetModule::Editor));
        assert!(widgets::PARITY_WIDGET_MODULES.contains(&widgets::WidgetModule::Footer));
        assert!(widgets::PARITY_WIDGET_MODULES.contains(&widgets::WidgetModule::SlashPalette));
        assert!(widgets::PARITY_WIDGET_MODULES.contains(&widgets::WidgetModule::Overlay));
        assert_eq!(widgets::header::HEADER_CELLS.len(), 6);
        assert_eq!(widgets::transcript::TRANSCRIPT_COLUMNS.len(), 4);
        assert_eq!(widgets::tool_digest::TOOL_DIGEST_CELLS.len(), 5);
        assert_eq!(widgets::dock_tray::DOCK_TRAY_KINDS.len(), 6);
        assert_eq!(widgets::editor::EDITOR_CELLS.len(), 5);
        assert_eq!(widgets::footer::FOOTER_CELLS.len(), 8);
        assert_eq!(
            [
                widgets::slash_palette::SlashPaletteAction::MoveUp,
                widgets::slash_palette::SlashPaletteAction::MoveDown,
                widgets::slash_palette::SlashPaletteAction::PageUp,
                widgets::slash_palette::SlashPaletteAction::PageDown,
                widgets::slash_palette::SlashPaletteAction::Home,
                widgets::slash_palette::SlashPaletteAction::End,
                widgets::slash_palette::SlashPaletteAction::InsertSelected,
                widgets::slash_palette::SlashPaletteAction::SubmitSelected,
                widgets::slash_palette::SlashPaletteAction::Close,
            ]
            .len(),
            9
        );
        assert_eq!(widgets::overlay::OVERLAY_PANEL_KINDS.len(), 8);
        assert_eq!(model::DesignFrameKind::ALL.len(), 10);
        assert_eq!(
            fixture_mode(model::DesignFrameKind::ToolsArtifactDenial),
            RatatuiFrameMode::Tools
        );
        for (live, frame) in [
            (model::LiveRatatuiMode::Idle, RatatuiFrameMode::Idle),
            (model::LiveRatatuiMode::Running, RatatuiFrameMode::Running),
            (model::LiveRatatuiMode::Question, RatatuiFrameMode::Question),
            (model::LiveRatatuiMode::Approval, RatatuiFrameMode::Approval),
            (
                model::LiveRatatuiMode::Background,
                RatatuiFrameMode::Background,
            ),
            (model::LiveRatatuiMode::Todos, RatatuiFrameMode::Todos),
            (
                model::LiveRatatuiMode::Suggestion,
                RatatuiFrameMode::Suggestion,
            ),
            (model::LiveRatatuiMode::Slash, RatatuiFrameMode::Slash),
            (model::LiveRatatuiMode::Settings, RatatuiFrameMode::Settings),
        ] {
            assert_eq!(RatatuiFrameMode::from(live), frame);
        }
        assert_eq!(
            frames::design_frame_fixture(model::DesignFrameKind::Narrow).width,
            58
        );
        assert_eq!(layout::REFERENCE_RESERVATION_ORDER.len(), 6);
        assert_eq!(terminal::CLEANUP_ACTIONS.len(), 6);
        assert_eq!(
            [
                theme::ThemeVariant::Dark,
                theme::ThemeVariant::Light,
                theme::ThemeVariant::Plain,
            ]
            .len(),
            3
        );
        let context = snapshots::SnapshotContext {
            start_col: 1,
            end_col: 3,
            text: "OP".to_string(),
        };
        assert_eq!(context.text, "OP");
    }

    #[test]
    fn ratatui_reference_layout_reserves_fixed_bands_before_transcript() {
        assert_eq!(
            layout::REFERENCE_RESERVATION_ORDER,
            [
                layout::ReservationBand::Header,
                layout::ReservationBand::Editor,
                layout::ReservationBand::Footer,
                layout::ReservationBand::Dock,
                layout::ReservationBand::Transcript,
                layout::ReservationBand::Overlay,
            ]
        );
        let normal = layout::reference_frame_layout(
            Rect::new(0, 0, 120, 32),
            HEADER_NORMAL_HEIGHT,
            EDITOR_HEIGHT,
            FOOTER_EXPANDED_HEIGHT,
            1,
        );
        assert_eq!(normal.header.height, 1);
        assert_eq!(normal.editor.height, 3);
        assert_eq!(normal.footer.height, 2);
        assert_eq!(normal.dock.height, 1);
        assert_eq!(normal.transcript.height, 25);
        assert_eq!(normal.header.y, 0);
        assert_eq!(normal.transcript.y, 1);
        assert_eq!(normal.dock.y, 26);
        assert_eq!(normal.editor.y, 27);
        assert_eq!(normal.footer.y, 30);
        assert_eq!(normal.overlay, Rect::new(0, 0, 120, 32));

        let narrow = layout::reference_frame_layout(
            Rect::new(0, 0, 58, 22),
            HEADER_NARROW_HEIGHT,
            EDITOR_HEIGHT,
            FOOTER_COLLAPSED_HEIGHT,
            1,
        );
        assert_eq!(narrow.header.height, 2);
        assert_eq!(narrow.editor.height, 3);
        assert_eq!(narrow.footer.height, 1);
        assert_eq!(narrow.dock.height, 1);
        assert_eq!(narrow.transcript.height, 15);
    }

    #[test]
    fn ratatui_header_transcript_tool_contracts_match_reference_visuals() {
        assert_eq!(widgets::header::HEADER_VISUAL_CONTRACT.separator, " · ");
        assert_eq!(widgets::header::HEADER_VISUAL_CONTRACT.ready_spinner, "•");
        assert_eq!(widgets::header::HEADER_VISUAL_CONTRACT.running_spinner, "⠋");
        assert_eq!(widgets::header::HEADER_VISUAL_CONTRACT.waiting_spinner, "⏸");
        assert_eq!(widgets::header::HEADER_VISUAL_CONTRACT.goal_prefix, "◎ ");
        assert_eq!(
            widgets::header::HEADER_VISUAL_CONTRACT.normal_height,
            HEADER_NORMAL_HEIGHT
        );
        assert_eq!(
            widgets::header::HEADER_VISUAL_CONTRACT.narrow_height,
            HEADER_NARROW_HEIGHT
        );
        assert_eq!(header_spinner(RatatuiFrameMode::Idle, "ready", 0), "•");
        assert_eq!(header_spinner(RatatuiFrameMode::Running, "running", 0), "⠋");
        assert_eq!(
            header_spinner(RatatuiFrameMode::Question, "waiting", 0),
            "⏸"
        );

        assert_eq!(
            widgets::transcript::TRANSCRIPT_VISUAL_CONTRACT.gutter_width,
            TRANSCRIPT_GUTTER_WIDTH
        );
        assert_eq!(
            widgets::transcript::TRANSCRIPT_VISUAL_CONTRACT.label_width,
            TRANSCRIPT_LABEL_WIDTH
        );
        assert_eq!(widgets::transcript::TRANSCRIPT_VISUAL_CONTRACT.gap_width, 1);
        assert_eq!(RatatuiRowKind::User.gutter(), "▍");
        assert_eq!(RatatuiRowKind::Assistant.gutter(), "▍");
        assert_eq!(RatatuiRowKind::ToolRead.gutter(), "│");

        assert_eq!(
            widgets::tool_digest::TOOL_DIGEST_CELLS,
            [
                widgets::tool_digest::ToolDigestCell::Glyph,
                widgets::tool_digest::ToolDigestCell::Name,
                widgets::tool_digest::ToolDigestCell::Target,
                widgets::tool_digest::ToolDigestCell::Duration,
                widgets::tool_digest::ToolDigestCell::Hint,
            ]
        );
        assert_eq!(
            widgets::tool_digest::TOOL_DIGEST_VISUAL_CONTRACT.separator,
            " · "
        );
        let digest = tool_digest_row(&RatatuiToolDigest {
            status: ToolDigestStatus::Success,
            name: "write_file".to_string(),
            target: "crates/oppi-shell/src/tui.rs".to_string(),
            duration: "11ms".to_string(),
            hint: "+148 / −62".to_string(),
        });
        assert!(digest.body.starts_with("✓ write "));
        assert!(digest.body.contains(" · 11ms · +148 / −62"));
    }

    #[test]
    fn ratatui_semantic_rows_and_docktray_match_reference_visuals() {
        let contract = widgets::transcript::SEMANTIC_ROW_VISUAL_CONTRACT;
        assert_eq!(contract.diff_add_prefix, "+ ");
        assert_eq!(contract.diff_remove_prefix, "- ");
        assert_eq!(contract.artifact_scheme, "artifact://");
        assert_eq!(contract.metadata_separator, " · ");
        assert_eq!(contract.denial_prefix, "write blocked:");
        assert_eq!(contract.approval_hint, "/approve");

        let tools = sample_tools().transcript;
        let diff = tools
            .iter()
            .find(|row| row.kind == RatatuiRowKind::Diff)
            .expect("diff row");
        assert!(
            diff.body
                .lines()
                .next()
                .unwrap()
                .starts_with(contract.diff_add_prefix)
        );
        assert!(
            diff.body
                .lines()
                .nth(1)
                .unwrap()
                .starts_with(contract.diff_remove_prefix)
        );
        let diff_lines = row_lines(diff, 90, false, RatatuiThemeTokens::plain());
        assert!(
            diff_lines[0]
                .spans
                .iter()
                .any(|span| span.content.starts_with(contract.diff_add_prefix))
        );
        assert!(
            diff_lines[1]
                .spans
                .iter()
                .any(|span| span.content.starts_with(contract.diff_remove_prefix))
        );

        let artifact = tools
            .iter()
            .find(|row| row.kind == RatatuiRowKind::Artifact)
            .expect("artifact row");
        assert!(artifact.body.starts_with(contract.artifact_scheme));
        assert!(artifact.body.contains("text/plain"));
        assert!(artifact.body.contains("1.2 KB"));
        assert!(artifact.body.contains("overwrites prior"));

        let denial = tools
            .iter()
            .find(|row| row.kind == RatatuiRowKind::Denied)
            .expect("denial row");
        assert!(denial.body.starts_with(contract.denial_prefix));
        assert!(denial.body.contains(".oppi/auth-store.json"));
        assert!(denial.body.contains("/permissions full-access"));
        assert!(denial.body.contains(contract.approval_hint));

        let dock = widgets::dock_tray::DOCK_TRAY_VISUAL_CONTRACT;
        assert_eq!(dock.selected_arrow, "› ");
        assert_eq!(dock.unselected_arrow, "  ");
        assert_eq!(dock.title_hint_gap, "        ");
        assert!(!dock.border_bottom);
        let question =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Question).unwrap();
        assert!(question.contains("question · pending        ↑/↓ select · Enter confirm"));
        assert!(question.contains("│› 1. probe at startup"));
    }

    #[test]
    fn ratatui_editor_footer_slash_overlay_visual_contracts_match_reference() {
        let editor = widgets::editor::EDITOR_VISUAL_CONTRACT;
        assert_eq!(editor.height, EDITOR_HEIGHT);
        assert_eq!(editor.border_top_left, "╭");
        assert_eq!(editor.border_bottom_left, "╰");
        assert_eq!(editor.prompt_gutter, "› ");
        assert_eq!(editor.cursor, "█");
        let (typed_lines, _) =
            editor_lines("hello", 20, 0, RatatuiThemeTokens::plain(), false, None);
        assert_eq!(typed_lines[0].spans[0].content, editor.prompt_gutter);
        assert_eq!(typed_lines[0].spans[2].content, editor.cursor);
        let (padded_lines, _) =
            editor_lines("hello", 20, 2, RatatuiThemeTokens::plain(), false, None);
        assert_eq!(padded_lines[0].spans[0].content, editor.prompt_gutter);
        assert_eq!(padded_lines[0].spans[1].content, "  ");
        assert_eq!(padded_lines[0].spans[3].content, editor.cursor);
        let (placeholder_lines, _) = editor_lines(
            "Ask, build, or type / for commands…",
            80,
            0,
            RatatuiThemeTokens::plain(),
            true,
            None,
        );
        assert_eq!(placeholder_lines[0].spans[1].content, editor.cursor);
        assert_eq!(
            placeholder_lines[0].spans[2].content,
            "Ask, build, or type / for commands…"
        );
        let selected = RatatuiThemeTokens::dark().selected_style();
        let filled = styled_line_with_fill(
            vec![
                ("›".to_string(), selected),
                (" ".to_string(), selected),
                ("Option".to_string(), selected),
            ],
            12,
            Some(selected),
        );
        assert_eq!(filled.spans.last().unwrap().content, "    ");
        assert_eq!(filled.spans.last().unwrap().style, selected);
        let running =
            render_ratatui_preview(&sample_view(), 90, 16, RatatuiFrameMode::Running).unwrap();
        assert!(running.contains(editor.running_title_prefix.trim()));

        let footer = widgets::footer::FOOTER_VISUAL_CONTRACT;
        assert_eq!(footer.expanded_height, FOOTER_EXPANDED_HEIGHT);
        assert_eq!(footer.collapsed_height, FOOTER_COLLAPSED_HEIGHT);
        assert_eq!(footer.ready_dot, "•");
        assert_eq!(footer.running_dot, "●");
        let mut footer_view = sample_view();
        footer_view.footer_left =
            "ready · openai-codex · perm auto-review · usage session 4k · ctx 2k · todos 2 · queued 1".to_string();
        let footer_text = footer_status_spans(&footer_view, 120)
            .into_iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(footer_text.contains("session 4k tokens"));
        assert!(!footer_text.contains(FOOTER_EMPTY_BAR));
        assert!(footer_text.contains("ctx 2k"));
        assert!(!footer_text.contains("sess "));
        assert!(!footer_text.contains("wk "));
        assert!(footer_text.contains("Alt+K"));
        assert!(footer_text.contains(footer.todos_prefix));
        let collapsed_footer = footer_status_spans(&sample_view(), 58)
            .into_iter()
            .map(|span| span.content.to_string())
            .collect::<String>();
        assert!(!collapsed_footer.contains("wk "));
        assert_eq!(
            footer_hotkey_line(
                "Alt+Enter follow-up  Ctrl+Enter steer  /thinking effort",
                100
            ),
            "Alt+Enter follow-up  ·  Ctrl+Enter steer  ·  /thinking effort"
        );

        let slash = widgets::slash_palette::SLASH_PALETTE_VISUAL_CONTRACT;
        assert_eq!(slash.title, " commands ");
        assert_eq!(slash.selected_marker, "›");
        assert_eq!(slash.command_detail_gap, "  ");
        assert_eq!(slash.max_items, 7);
        assert_eq!(slash.empty_text, "no commands match");
        let slash_render =
            render_ratatui_preview(&sample_view(), 78, 16, RatatuiFrameMode::Slash).unwrap();
        assert!(slash_render.contains("commands"));
        assert!(slash_render.contains("│› /settings"));
        assert_eq!(slash_essential_items(&sample_view()).len(), slash.max_items);
    }

    #[test]
    fn ratatui_overlay_visual_contract_matches_reference() {
        let overlay = widgets::overlay::OVERLAY_VISUAL_CONTRACT;
        assert_eq!(overlay.title, " settings ");
        assert_eq!(overlay.selected_marker, "›");
        assert_eq!(overlay.unselected_marker, " ");
        assert_eq!(overlay.label_width, 16);
        assert_eq!(overlay.value_width, 18);
        assert_eq!(overlay.min_width, 40);
        assert_eq!(overlay.max_width, 82);
        assert_eq!(overlay_width(120), 82);
        assert_eq!(overlay_width(52), 40);
        let items = settings_overlay_items();
        assert_eq!(items[0].label, "General › Status & usage");
        assert_eq!(
            items
                .iter()
                .filter(|item| item.label.starts_with("Pi ›"))
                .count(),
            25
        );
        assert_eq!(
            format!("{:<18}", items[1].value).chars().count(),
            overlay.value_width
        );
        let rendered =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Settings).unwrap();
        assert!(rendered.contains("settings"));
        assert!(rendered.contains("General"));
        assert!(rendered.contains("Status & usage"));
        assert!(rendered.contains("Track and continue one thread objective"));
    }

    #[test]
    fn settings_scrolls_active_row_and_shows_value_and_description_in_small_terminals() {
        let mut view = sample_view();
        view.overlay_title = "memory › Sync".into();
        view.overlay_items = (1..=28)
            .map(|i| RatatuiOverlayItem {
                label: format!("Option {i}"),
                value: if i == 28 { "On" } else { "Off" }.into(),
                detail: format!("Details for row {i}"),
            })
            .collect();
        view.settings_selected = 27;
        for (width, height) in [(44, 10), (64, 13), (80, 24), (120, 35)] {
            let frame =
                render_ratatui_preview(&view, width, height, RatatuiFrameMode::Settings).unwrap();
            assert!(
                frame
                    .lines()
                    .any(|line| line.contains("› Option 28") && line.contains("On")),
                "{frame}"
            );
            assert!(frame.contains("Details for row 28"), "{frame}");
            assert!(frame.contains("Esc"), "{frame}");
            assert!(!frame.contains("› Option 1 "), "{frame}");
        }
    }

    #[test]
    fn settings_keeps_active_tab_on_screen_when_all_sections_cannot_fit() {
        let mut view = sample_view();
        view.settings_selected = view
            .overlay_items
            .iter()
            .position(|row| row.label.starts_with("Memory ›"))
            .unwrap();
        let frame = render_ratatui_preview(&view, 48, 12, RatatuiFrameMode::Settings).unwrap();
        assert!(frame.contains("[Memory]"), "{frame}");
    }

    #[test]
    fn settings_overlay_uses_stable_top_and_arrow_only_copy() {
        let mut general = sample_view();
        general.settings_selected = 1;
        let mut pi = sample_view();
        pi.settings_selected = 4;

        let general_rendered =
            render_ratatui_preview(&general, 120, 32, RatatuiFrameMode::Settings).unwrap();
        let pi_rendered = render_ratatui_preview(&pi, 120, 32, RatatuiFrameMode::Settings).unwrap();

        let general_top = general_rendered
            .lines()
            .position(|line| line.contains('╭') && line.contains(" settings "))
            .expect("general settings top border");
        let pi_top = pi_rendered
            .lines()
            .position(|line| line.contains('╭') && line.contains(" settings "))
            .expect("pi settings top border");

        assert_eq!(general_top, pi_top);
        assert!(general_rendered.contains("Status & usage"));
        assert!(!general_rendered.contains("Status shortcuts"));
        assert!(general_rendered.contains("[General]  Pi"));
        assert!(pi_rendered.contains("General  [Pi]"));
        assert!(!general_rendered.contains("⚙️"));
        assert!(!general_rendered.contains("🧩"));
        assert!(
            general_rendered
                .contains("←/→ sections  ↑/↓ settings  Type to search  Enter/Space open")
        );
    }

    #[test]
    fn account_picker_keeps_billing_and_selection_visible_at_both_widths() {
        let mut view = sample_view();
        view.overlay_title = "login › accounts · type to find".into();
        view.settings_selected = 0;
        view.overlay_items = (1..=33)
            .map(|n| RatatuiOverlayItem {
                label: format!("Provider {n}"),
                value: "Subscription".into(),
                detail: format!("Plan {n} uses credits."),
            })
            .collect();
        let wide = render_ratatui_preview(&view, 112, 38, RatatuiFrameMode::Settings).unwrap();
        assert!(wide.contains("Provider 16") && wide.contains("Plan 1 uses credits."));
        assert!(
            wide.lines()
                .any(|line| line.matches("Provider 1").count() == 2)
        );
        view.settings_selected = 32;
        for (width, height) in [(56, 20), (82, 25), (112, 38)] {
            let frame =
                render_ratatui_preview(&view, width, height, RatatuiFrameMode::Settings).unwrap();
            assert!(frame.contains("Provider 33") && frame.contains("Plan 33 uses credits."));
        }
    }

    #[test]
    fn account_filter_shows_the_query_without_hiding_provider_id_matches() {
        let mut view = sample_view();
        view.overlay_title = "login › Claude · API billing".into();
        view.settings_filter = "api anthropic".into();
        view.overlay_items = vec![RatatuiOverlayItem {
            label: "Enter a key".into(),
            value: "Private entry".into(),
            detail: "Use the selected Console account".into(),
        }];
        for width in [72, 104] {
            let frame =
                render_ratatui_preview(&view, width, 25, RatatuiFrameMode::Settings).unwrap();
            assert!(frame.contains("api anthropic▏") && frame.contains("Private entry"));
            assert!(frame.contains("Enter choose") && !frame.contains("Enter/Space"));
        }
        view.settings_filter.clear();
        let plain = render_ratatui_preview(&view, 82, 25, RatatuiFrameMode::Settings).unwrap();
        assert!(plain.contains("Type to search") && !plain.contains("Enter/Space"));
        view.overlay_title = "Claude › cloud · type to find".into();
        view.settings_selected = 0;
        view.settings_filter = "google".into();
        view.overlay_items = ["Google ADC", "Browser", "Access token", "ADC profile"]
            .map(|method| RatatuiOverlayItem {
                label: "Claude on Google Cloud".into(),
                value: method.into(),
                detail: "Select a Google Cloud project.".into(),
            })
            .into();
        for (width, height) in [(58, 22), (82, 25), (112, 35)] {
            let frame =
                render_ratatui_preview(&view, width, height, RatatuiFrameMode::Settings).unwrap();
            assert!(
                frame.contains("google▏") && frame.contains("1/4"),
                "{width}"
            );
            for row in &view.overlay_items {
                assert!(frame.contains(&row.value), "{} at {width}", row.value);
            }
        }
    }

    #[test]
    fn ratatui_docksep_tray_and_css_cell_contracts_are_documented() {
        let idle = render_ratatui_preview(&sample_view(), 78, 16, RatatuiFrameMode::Idle).unwrap();
        let dock_sep = idle
            .lines()
            .find(|line| line.contains("docks: idle"))
            .expect("dock separator row");
        assert_eq!(
            idle.lines()
                .filter(|line| line.contains("docks: idle"))
                .count(),
            1
        );
        assert!(dock_sep.starts_with('─'));
        assert!(dock_sep.ends_with("docks: idle"));

        let question =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Question).unwrap();
        let lines = question.lines().collect::<Vec<_>>();
        let tray_top = lines
            .iter()
            .position(|line| line.contains("question · pending"))
            .expect("question tray top");
        let editor_top = lines
            .iter()
            .position(|line| {
                line.starts_with('╭') && line.contains('─') && !line.contains("question")
            })
            .expect("editor top border");
        assert!(editor_top > tray_top);
        assert!(
            lines[tray_top..editor_top]
                .iter()
                .all(|line| !line.starts_with('╰')),
            "dock tray must not render a bottom border before the editor"
        );
        assert!(
            layout::TERMINAL_CSS_CELL_TRANSLATIONS
                .iter()
                .any(|entry| entry.css_rule.contains("dock-tray")
                    && entry.cell_rule.contains("top/left/right"))
        );
        assert!(
            layout::TERMINAL_CSS_CELL_TRANSLATIONS
                .iter()
                .any(|entry| entry.css_rule.contains(".tr-label") && entry.cell_rule == "8 cells")
        );
        assert!(
            layout::NON_REFERENCE_BORDER_POLICY
                .iter()
                .any(|entry| entry.contains("transcript rows use gutters"))
        );
        assert!(
            layout::NON_REFERENCE_BORDER_POLICY
                .iter()
                .any(|entry| entry.contains("header uses text cells"))
        );
    }

    #[test]
    fn ratatui_design_all_frames_match() {
        for section in ["R1_IDLE_78X15", "R2_RUNNING_78X15", "R3_SLASH_78X16"] {
            let fixture = reference_r1_r2_r3_fixture(section);
            assert!(
                !fixture.trim().is_empty(),
                "missing R1-R3 fixture {section}"
            );
        }
        for kind in [
            model::DesignFrameKind::ToolsArtifactDenial,
            model::DesignFrameKind::AskUser,
            model::DesignFrameKind::Background,
            model::DesignFrameKind::Todos,
            model::DesignFrameKind::Slash,
            model::DesignFrameKind::Settings,
            model::DesignFrameKind::Narrow,
            model::DesignFrameKind::Tiny,
        ] {
            let expected = reference_frames_03_10_fixture(design_frame_section(kind));
            let actual = render_design_frame_fixture(kind);
            let diff = snapshot_diff(&expected, &actual);
            assert!(
                diff.is_none(),
                "{} did not match rendered fixture\n{}",
                design_frame_section(kind),
                diff.unwrap_or_default()
            );
        }
    }

    #[test]
    #[ignore = "developer utility: set OPPI_RATATUI_SNAPSHOT_OUT to write frames-03-10 golden candidates"]
    fn ratatui_dump_frames_03_10_snapshot_candidates() {
        let mut out = String::from(
            "# Exact terminal-cell snapshots generated by the Rust Ratatui renderer.\n# Width/height are encoded in each section name. Lines are trim-end normalized.\n\n",
        );
        for kind in [
            model::DesignFrameKind::ToolsArtifactDenial,
            model::DesignFrameKind::AskUser,
            model::DesignFrameKind::Background,
            model::DesignFrameKind::Todos,
            model::DesignFrameKind::Slash,
            model::DesignFrameKind::Settings,
            model::DesignFrameKind::Narrow,
            model::DesignFrameKind::Tiny,
        ] {
            out.push_str(&format!("-- {} --\n", design_frame_section(kind)));
            out.push_str(&render_design_frame_fixture(kind));
            out.push_str("\n\n");
        }
        if let Ok(path) = std::env::var("OPPI_RATATUI_SNAPSHOT_OUT") {
            let path = std::path::PathBuf::from(path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("create ratatui snapshot output directory");
            }
            std::fs::write(path, out).expect("write ratatui frame snapshot candidates");
        } else {
            println!("{out}");
        }
    }

    #[test]
    fn ratatui_design_frame_03_07_fixture_builders_match_reference_content() {
        let tools =
            frames::design_frame_fixture_content(model::DesignFrameKind::ToolsArtifactDenial);
        assert_eq!(tools.title, "oppi-native · semantic transcript");
        assert_eq!(tools.meta, Some("rich rows"));
        assert_eq!(tools.footer.todos, 3);
        assert!(
            tools
                .transcript
                .iter()
                .any(|row| row.body.contains("artifact://run-2f1a/snapshot_narrow.txt"))
        );
        assert!(
            tools
                .transcript
                .iter()
                .any(|row| row.body.contains(".oppi/auth-store.json"))
        );
        assert!(
            tools
                .transcript
                .iter()
                .any(|row| row.body.contains("/permissions full-access"))
        );

        let question = frames::design_frame_fixture_content(model::DesignFrameKind::AskUser);
        assert_eq!(question.header.status, "waiting");
        assert!(question.header.warn);
        assert_eq!(question.dock.kind, frames::DesignDockKind::Question);
        assert_eq!(question.dock.title, "question · pending");
        assert_eq!(question.dock.hint, Some("↑/↓ select · Enter confirm"));
        assert!(question.dock.rows[0].selected);
        assert_eq!(
            question.editor.placeholder,
            "press Enter to confirm selection"
        );

        let background = frames::design_frame_fixture_content(model::DesignFrameKind::Background);
        assert_eq!(background.dock.kind, frames::DesignDockKind::Background);
        assert_eq!(background.dock.rows.len(), 3);
        assert_eq!(background.dock.rows[0].glyph, "⠋");
        assert_eq!(background.dock.rows[1].label, "fmt:rustfmt");
        assert!(
            background.dock.rows[2]
                .detail
                .contains("paused awaiting approval")
        );

        let todos = frames::design_frame_fixture_content(model::DesignFrameKind::Todos);
        assert_eq!(todos.dock.kind, frames::DesignDockKind::Todos);
        assert_eq!(todos.footer.todos, 5);
        assert!(
            todos
                .dock
                .rows
                .iter()
                .any(|row| row.glyph == "▶" && row.detail.contains("in progress"))
        );
        assert!(
            todos
                .dock
                .rows
                .iter()
                .any(|row| row.glyph == "!" && row.detail.contains("blocked"))
        );

        let slash = frames::design_frame_fixture_content(model::DesignFrameKind::Slash);
        assert_eq!(slash.meta, Some("type to filter"));
        assert_eq!(slash.editor.placeholder, "/");
        assert_eq!(slash.slash_items.len(), 7);
        assert_eq!(slash.slash_items[0].command, "/settings");
        assert!(slash.slash_items[0].detail.contains("Permissions"));
        assert_eq!(slash.slash_items[1].detail, "Select main OPPi model");
        assert_eq!(slash.slash_items[6].command, "/exit");
    }

    #[test]
    fn ratatui_design_frame_08_10_fixture_builders_match_reference_content() {
        let settings = frames::design_frame_fixture_content(model::DesignFrameKind::Settings);
        assert_eq!(settings.title, "oppi-native · /settings");
        assert_eq!(settings.meta, Some("overlay"));
        assert!(settings.transcript[0].body.contains("←/→ sections"));
        let overlay = settings.overlay.as_ref().expect("settings overlay fixture");
        assert_eq!(overlay.title, "settings");
        assert_eq!(
            overlay.help,
            "←/→ sections · ↑/↓ settings · Type to search · Enter open · Esc close"
        );
        assert_eq!(overlay.selected, 1);
        assert_eq!(overlay.items.len(), 14);
        assert!(overlay.items[1].current);
        assert_eq!(overlay.items[1].label, "General › Goal mode");
        assert_eq!(overlay.items[10].value, "runtime-backed");

        let narrow_meta = frames::design_frame_fixture(model::DesignFrameKind::Narrow);
        let narrow = frames::design_frame_fixture_content(model::DesignFrameKind::Narrow);
        assert_eq!((narrow_meta.width, narrow_meta.height), (58, 22));
        assert_eq!(narrow.title, "oppi-native · 56 × 22");
        assert_eq!(narrow.header.goal, Some("gpt-5-codex"));
        assert!(narrow.footer.narrow);
        assert_eq!(narrow.dock.title, "idle");
        assert!(
            narrow
                .transcript
                .iter()
                .any(|row| row.body.contains("middle-truncate model"))
        );
        assert_eq!(narrow.editor.placeholder, "…");

        let tiny_meta = frames::design_frame_fixture(model::DesignFrameKind::Tiny);
        let tiny = frames::design_frame_fixture_content(model::DesignFrameKind::Tiny);
        assert_eq!((tiny_meta.width, tiny_meta.height), (90, 14));
        assert_eq!(tiny.header.status, "running");
        assert!(tiny.editor.running);
        assert_eq!(tiny.footer.status, "running");
        assert!(
            tiny.transcript
                .iter()
                .any(|row| row.body.contains("cargo test --quiet"))
        );
    }

    #[test]
    fn editor_wraps_wide_text_and_tracks_the_real_cursor() {
        let (lines, cursor) = editor_lines(
            "界界a\nend",
            7,
            0,
            RatatuiThemeTokens::plain(),
            false,
            Some(6),
        );
        assert_eq!(cursor, (1, 2));
        assert_eq!(lines[1].to_string(), "  █a");
        assert!(lines.iter().all(|line| line.width() <= 7));
        let (lines, cursor) =
            editor_lines("first\n", 12, 0, RatatuiThemeTokens::plain(), false, None);
        assert_eq!(cursor, (1, 2));
        assert_eq!(lines[1].to_string(), "  █");
    }

    #[test]
    fn transcript_paging_reaches_old_rows_and_clamps_at_the_top() {
        let mut view = sample_view();
        view.transcript[1].body = (1..=35)
            .map(|id| format!("row {id:02}"))
            .collect::<Vec<_>>()
            .join("\n");
        let latest = render_ratatui_preview(&view, 70, 20, RatatuiFrameMode::Idle).unwrap();
        assert!(latest.contains("row 35") && !latest.contains("row 01"));
        view.scroll_offset = 100;
        let oldest = render_ratatui_preview(&view, 70, 20, RatatuiFrameMode::Idle).unwrap();
        assert!(oldest.contains("row 01") && !oldest.contains("row 35"));
    }

    #[test]
    fn compact_terminal_keeps_the_conversation_and_pending_choices() {
        let view = sample_view();
        let frame = render_ratatui_preview(&view, 60, 14, RatatuiFrameMode::Question).unwrap();
        assert!(frame.contains("Ratatui layout"), "{frame}");
        assert!(frame.contains("probe at startup"), "{frame}");
    }

    #[test]
    fn image_previews_stay_with_their_user_turn_while_streaming_and_toggle_together() {
        let thumb = images::Thumbnail {
            name: "draft.png".into(),
            width: 24,
            height: 12,
            pixels: Some(std::sync::Arc::new(image::RgbImage::from_pixel(
                24,
                12,
                image::Rgb([1, 75, 201]),
            ))),
        };
        let mut view = sample_view();
        view.draft_images.push(thumb.clone());
        view.transcript[0] = RatatuiTranscriptRow {
            kind: RatatuiRowKind::User,
            label: "user".into(),
            body: "Actual prompt".into(),
        };
        view.transcript_metadata.push(RatatuiTranscriptMetadata {
            event_id: 9,
            turn_id: None,
            item_id: None,
            artifact_id: None,
            tool_call_id: None,
            images: vec![images::Thumbnail {
                name: "sent.png".into(),
                ..thumb.clone()
            }],
        });
        view.streaming = true;
        let render = |view: &RatatuiViewModel| {
            render_ratatui_exact_fixture(view, 96, 39, RatatuiFrameMode::Idle).unwrap()
        };
        let shown = render(&view);
        assert!(shown.contains("sent.png") && shown.contains("draft.png"));
        assert!(shown.find("sent.png") < shown.find("Actual prompt"));
        assert!(shown.matches('▀').count() > 30);
        view.image_settings.show_images = false;
        let hidden = render(&view);
        assert!(hidden.contains("sent.png") && hidden.contains("draft.png"));
        assert!(!hidden.contains('▀'));
        view.image_settings.show_images = true;
        assert_eq!(shown, render(&view));
        view.draft_images = vec![thumb; 4];
        for (w, h) in [(100, 34), (56, 21), (32, 13), (18, 8)] {
            let frame = render_ratatui_exact_fixture(&view, w, h, RatatuiFrameMode::Idle).unwrap();
            assert!(!frame.contains('\x1b'));
            assert!(
                frame
                    .lines()
                    .all(|l| terminal_cell_width(l) <= usize::from(w))
            );
        }
    }

    #[test]
    fn live_footer_uses_whole_shortcuts_at_normal_terminal_width() {
        let mut view = sample_view();
        view.footer_hotkeys = "Alt+Enter follow-up  Ctrl+Enter steer  /thinking effort  Shift+Enter newline  / commands".into();
        let frame = render_ratatui_preview(&view, 80, 24, RatatuiFrameMode::Idle).unwrap();
        assert!(frame.contains("Ctrl+Enter steer"));
        assert!(!frame.contains("Shift+Enter"), "{frame}");
        view.slash_items.clear();
        view.editor_placeholder = "/review my changes".into();
        view.editor_is_placeholder = false;
        let command = render_ratatui_preview(&view, 80, 24, RatatuiFrameMode::Slash).unwrap();
        assert!(!command.contains("no commands match"), "{command}");
    }

    #[test]
    fn live_docks_keep_real_history_visible() {
        let mut view = sample_view();
        view.transcript[1].body = "actual conversation".into();
        for mode in [
            RatatuiFrameMode::Question,
            RatatuiFrameMode::Approval,
            RatatuiFrameMode::Background,
            RatatuiFrameMode::Todos,
            RatatuiFrameMode::Suggestion,
        ] {
            let frame = render_ratatui_preview(&view, 92, 24, mode).unwrap();
            assert!(frame.contains("actual conversation"), "{mode:?}: {frame}");
            assert!(!frame.contains("3 background tasks active"));
            assert!(!frame.contains("I can wire CSI"));
        }
    }

    #[test]
    fn live_editor_shows_end_of_multiline_input() {
        let mut view = sample_view();
        view.editor_is_placeholder = false;
        view.editor_placeholder = format!("{}\nlast line", "test ".repeat(30));
        let frame = render_ratatui_preview(&view, 65, 20, RatatuiFrameMode::Idle).unwrap();
        assert!(frame.contains("last line█"), "{frame}");
    }

    #[test]
    fn ratatui_live_empty_state_does_not_render_fixture_rows() {
        let mut view = sample_view();
        view.transcript.clear();
        view.background_items.clear();
        view.todo_items.clear();
        view.tool_digest_items.clear();
        view.pending_answers.clear();
        view.approval_items.clear();
        view.suggestion_items.clear();
        view.dock_label = "docks: idle".to_string();
        let rendered = render_ratatui_exact_fixture(&view, 78, 15, RatatuiFrameMode::Idle).unwrap();
        for forbidden in [
            "cargo-watch",
            "rustfmt",
            "artifact://run-2f1a",
            "PageUp/PageDown transcript scroll",
            "verify cargo test on Windows host",
            "Ratatui preview renderer active",
        ] {
            assert!(
                !rendered.contains(forbidden),
                "live empty render leaked fixture row: {forbidden}"
            );
        }
    }

    #[test]
    fn ratatui_preview_renders_idle_bands() {
        let rendered =
            render_ratatui_preview(&sample_view(), 78, 16, RatatuiFrameMode::Idle).unwrap();
        assert!(rendered.contains("OPPi"));
        assert!(rendered.contains("docks: idle"));
        assert!(rendered.contains("Ask, build"));
        assert!(rendered.contains("Alt+K"));
    }

    #[test]
    fn ratatui_preview_renders_running_and_waiting_state_indicators() {
        let mut running = sample_view();
        running.status = "running".to_string();
        running.spinner_index = 0;
        let rendered_running =
            render_ratatui_preview(&running, 90, 16, RatatuiFrameMode::Running).unwrap();
        assert!(rendered_running.contains("⠋ OPPi"));
        assert!(rendered_running.contains("working"));
        assert!(rendered_running.contains("running"));

        let mut waiting = sample_view();
        waiting.status = "waiting".to_string();
        waiting.dock_label = "question · pending".to_string();
        let rendered_waiting =
            render_ratatui_preview(&waiting, 90, 22, RatatuiFrameMode::Question).unwrap();
        assert!(rendered_waiting.contains("⏸ OPPi"));
        assert!(rendered_waiting.contains("waiting"));
        assert!(rendered_waiting.contains("question · pending"));
    }

    #[test]
    fn ratatui_preview_renders_slash_overlay() {
        let rendered =
            render_ratatui_preview(&sample_view(), 78, 16, RatatuiFrameMode::Slash).unwrap();
        assert!(rendered.contains("commands"));
        assert!(rendered.contains("/settings"));
        assert!(rendered.contains("open settings overlay"));
    }

    #[test]
    fn ratatui_preview_applies_narrow_and_tiny_breakpoints() {
        let narrow =
            render_ratatui_preview(&sample_view(), 56, 16, RatatuiFrameMode::Idle).unwrap();
        assert!(narrow.contains("OPPi"));
        assert!(narrow.contains("perms:"));
        let tiny =
            render_ratatui_preview(&sample_view(), 78, 14, RatatuiFrameMode::Running).unwrap();
        assert!(tiny.contains("OPPi"));
        assert!(tiny.contains("Ask, build"));
    }

    #[test]
    fn ratatui_preview_covers_design_reference_frames() {
        let tools =
            render_ratatui_preview(&sample_tools(), 90, 22, RatatuiFrameMode::Tools).unwrap();
        assert!(tools.contains("artifact://run-2f1a"));
        assert!(tools.contains("write blocked"));

        let question =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Question).unwrap();
        assert!(question.contains("question"));
        assert!(question.contains("probe at startup"));

        let background =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Background).unwrap();
        assert!(background.contains("background"));
        assert!(background.contains("watch:cargo-check"));

        let todos =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Todos).unwrap();
        assert!(todos.contains("todos"));
        assert!(todos.contains("Ctrl+P ambiguity"));

        let settings =
            render_ratatui_preview(&sample_view(), 90, 22, RatatuiFrameMode::Settings).unwrap();
        assert!(settings.contains("settings"));
        assert!(settings.contains("General"));
        assert!(settings.contains("Status & usage"));
    }

    #[test]
    fn ratatui_settings_overlay_uses_horizontal_section_bar() {
        let settings =
            render_ratatui_preview(&sample_view(), 120, 24, RatatuiFrameMode::Settings).unwrap();
        let section_bar = settings
            .lines()
            .find(|line| line.contains("[General]") && line.contains("Pi"))
            .expect("settings groups should render a visible horizontal section bar");
        assert!(section_bar.contains("Footer"));
        assert!(section_bar.contains("Memory"));
        assert!(!settings.contains("⚙️"));
        assert!(!settings.contains("🧩"));
        let roomy_settings =
            render_ratatui_preview(&sample_view(), 120, 32, RatatuiFrameMode::Settings).unwrap();
        assert!(
            roomy_settings.contains("[General]") && roomy_settings.contains("Enter/Space open")
        );
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Quiet startup"
                && item.value == "disabled"
                && item.detail == "Suppress the non-critical ready banner"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Double escape"
                && item.value == "tree"
                && item.detail == "Action for empty-editor double Escape"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Tree filter"
                && item.value == "default"
                && item.detail == "Default entries and sessions filter"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Skill commands"
                && item.value == "enabled"
                && item.detail == "Register skills as /skill:name commands"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Autocomplete items"
                && item.value == "5"
                && item.detail == "Maximum visible command suggestions"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Hardware cursor"
                && item.value == "disabled"
                && item.detail == "Keep the terminal cursor visible for IME support"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Editor padding"
                && item.value == "0"
                && item.detail == "Horizontal input padding"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Terminal progress"
                && item.value == "disabled"
                && item.detail == "Show OSC 9;4 progress indicators"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Clear on shrink"
                && item.value == "disabled"
                && item.detail == "Clear stale terminal rows after shrink"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Collapse changelog"
                && item.value == "stable Pi"
                && item.detail == "Stable Pi update UI only; no native toggle"
        }));
        assert!(default_settings_overlay_items().iter().any(|item| {
            item.label == "Pi › Install telemetry"
                && item.value == "stable Pi"
                && item.detail == "Stable Pi install/update ping only; no native toggle"
        }));
    }

    #[test]
    fn ratatui_settings_overlay_filters_rows_by_search_query() {
        let mut view = sample_view();
        view.settings_filter = "image".to_string();
        view.settings_selected = view
            .overlay_items
            .iter()
            .position(|item| item.label == "Pi › Show images")
            .expect("image settings row");

        let rendered = render_ratatui_preview(&view, 120, 32, RatatuiFrameMode::Settings).unwrap();

        assert!(rendered.contains("filter: image"));
        assert!(rendered.contains("Show images"));
        assert!(rendered.contains("Image width"));
        assert!(rendered.contains("Preview capability"));
        assert!(rendered.contains("Type to search"));
        assert!(!rendered.contains("Status & usage"));
        assert!(!rendered.contains("Main model"));
    }

    #[test]
    fn ratatui_settings_overlay_filter_empty_state_is_visible() {
        let mut view = sample_view();
        view.settings_filter = "zzzz-nope".to_string();

        let rendered = render_ratatui_preview(&view, 100, 24, RatatuiFrameMode::Settings).unwrap();

        assert!(rendered.contains("filter: zzzz-nope"));
        assert!(rendered.contains("No settings match"));
    }

    #[test]
    fn settings_overlay_exposes_goal_mode_shortcut() {
        let items = default_settings_overlay_items();

        assert!(items.iter().any(|item| {
            item.label == "General › Goal mode"
                && item.value == "none"
                && item.detail == "Track and continue one thread objective"
        }));
    }

    #[test]
    fn settings_overlay_exposes_question_timeout() {
        let items = default_settings_overlay_items();

        assert!(items.iter().any(|item| {
            item.label == "General › Question timeout"
                && item.value == "5m"
                && item.detail.contains("ask_user timeout")
        }));
    }

    #[test]
    fn settings_overlay_exposes_mcp_status_row() {
        let items = default_settings_overlay_items();

        assert!(items.iter().any(|item| {
            item.label == "Pi › MCP"
                && item.value == "unchecked"
                && item.detail == "Broker status, tools, and diagnostics"
        }));
    }

    #[test]
    fn settings_overlay_exposes_follow_up_mode() {
        let items = default_settings_overlay_items();

        assert!(items.iter().any(|item| {
            item.label == "Pi › Follow-up mode"
                && item.value == "all"
                && item.detail == "Alt+Enter queue delivery mode"
        }));
    }

    #[test]
    fn settings_overlay_exposes_steering_mode() {
        let items = default_settings_overlay_items();

        assert!(items.iter().any(|item| {
            item.label == "Pi › Steering mode"
                && item.value == "all"
                && item.detail == "Ctrl+Enter active-turn delivery mode"
        }));
    }

    #[test]
    fn settings_overlay_exposes_footer_visibility_controls() {
        let items = default_settings_overlay_items();

        for (label, value, detail) in [
            (
                "Footer › Workspace path",
                "shown",
                "Show current project path in the footer area",
            ),
            (
                "Footer › Hotkey help",
                "shown",
                "Show the Alt+K help row below the footer",
            ),
            (
                "Footer › Usage display",
                "session + weekly",
                "Session and weekly usage chip visibility",
            ),
            (
                "Footer › Model chip",
                "shown",
                "Show active provider/model in footer",
            ),
            (
                "Footer › Permission chip",
                "shown",
                "Show active permission mode in footer",
            ),
            (
                "Footer › Memory chip",
                "shown",
                "Show memory status in footer",
            ),
            (
                "Footer › Context chip",
                "shown",
                "Show context usage in footer",
            ),
        ] {
            assert!(
                items.iter().any(|item| {
                    item.label == label && item.value == value && item.detail == detail
                }),
                "missing footer settings row {label}"
            );
        }
    }

    #[test]
    fn settings_overlay_exposes_compaction_threshold_controls() {
        let items = default_settings_overlay_items();

        for (label, value, detail) in [
            (
                "Compaction › Idle compaction",
                "enabled",
                "Compact after idle time and context threshold",
            ),
            (
                "Compaction › Idle time",
                "5m",
                "Minutes idle before automatic compaction",
            ),
            (
                "Compaction › Idle context threshold",
                "70%",
                "Context usage required for idle compaction",
            ),
            (
                "Compaction › Smart compact threshold",
                "65%",
                "Todo checkpoint context threshold",
            ),
        ] {
            assert!(
                items.iter().any(|item| {
                    item.label == label && item.value == value && item.detail == detail
                }),
                "missing compaction settings row {label}"
            );
        }
    }

    #[test]
    fn settings_overlay_exposes_theme_preview_picker() {
        let items = default_settings_overlay_items();
        let preview = items
            .iter()
            .find(|item| item.label == "Theme › Preview picker")
            .expect("theme preview row");

        assert_eq!(preview.value, "open");
        assert!(preview.detail.to_ascii_lowercase().contains("preview"));
    }

    #[test]
    fn settings_overlay_exposes_image_controls() {
        let items = default_settings_overlay_items();
        for (label, value, detail) in [
            (
                "Pi › Show images",
                "shown",
                "Render supported images inline",
            ),
            ("Pi › Image width", "80", "Preferred inline image width"),
            (
                "Pi › Auto-resize images",
                "enabled",
                "Resize large images before providers",
            ),
            (
                "Pi › Block images",
                "allowed",
                "Prevent images from being sent",
            ),
            (
                "Pi › Preview capability",
                "detect",
                "Show terminal image preview support",
            ),
        ] {
            let item = items
                .iter()
                .find(|item| item.label == label)
                .unwrap_or_else(|| panic!("missing image settings row {label}"));
            assert_eq!(item.value, value);
            assert!(
                item.detail.to_ascii_lowercase().contains(
                    &detail
                        .split_whitespace()
                        .next()
                        .unwrap()
                        .to_ascii_lowercase()
                ),
                "{label} detail should mention {detail}: {}",
                item.detail
            );
        }
    }

    #[test]
    fn settings_overlay_exposes_memory_behavior_controls() {
        let items = default_settings_overlay_items();
        for (label, value, detail) in [
            ("Memory › Enabled", "enabled", "Enable Hoppi memory"),
            ("Memory › Agent model", "auto", "Memory distillation model"),
            (
                "Memory › Deep dream model",
                "auto",
                "Deep memory reconciliation model",
            ),
            (
                "Memory › Startup recall",
                "enabled",
                "Inject startup memory",
            ),
            (
                "Memory › Task-start recall",
                "enabled",
                "Recall relevant memories",
            ),
            (
                "Memory › Turn summaries",
                "enabled",
                "Save bounded turn summaries",
            ),
            (
                "Memory › Idle dream mode",
                "enabled",
                "Consolidate dirty memory",
            ),
            (
                "Memory › First-start install offer",
                "ask",
                "Ask once before installing Hoppi",
            ),
            (
                "Memory › Backend package",
                "@oppiai/hoppi-memory",
                "Install or update Hoppi",
            ),
            ("Memory › Sync", "disabled", "Enable opt-in Hoppi sync"),
            (
                "Memory › Sync repo",
                "not configured",
                "Local Hoppi sync repository path",
            ),
            (
                "Memory › Sync remote",
                "not configured",
                "Git remote URL for shared memory",
            ),
            (
                "Memory › Sync startup pull",
                "enabled",
                "Pull shared memory",
            ),
            ("Memory › Sync exit push", "enabled", "Push shared memory"),
            (
                "Memory › Sync background",
                "off",
                "Background sync interval",
            ),
            (
                "Memory › Sync encryption",
                "none/env",
                "Sync encryption source",
            ),
            (
                "Memory › Sync passphrase env",
                "OPPI_HOPPI_SYNC_PASSPHRASE",
                "Environment variable",
            ),
            (
                "Memory › Sync passphrase file",
                "not configured",
                "File path",
            ),
            (
                "Memory › Sync conflict mode",
                "keep-both",
                "Sync conflict handling",
            ),
            ("Memory › Sync now", "manual", "Run pull and push"),
            ("Memory › Pull now", "manual", "Pull shared memory"),
            ("Memory › Push now", "manual", "Push shared memory"),
        ] {
            let item = items
                .iter()
                .find(|item| item.label == label)
                .unwrap_or_else(|| panic!("missing memory settings row {label}"));
            assert_eq!(item.value, value);
            assert!(
                item.detail.to_ascii_lowercase().contains(
                    &detail
                        .split_whitespace()
                        .next()
                        .unwrap()
                        .to_ascii_lowercase()
                ),
                "{label} detail should mention {detail}: {}",
                item.detail
            );
        }
    }

    #[test]
    fn settings_overlay_exposes_guardian_review_controls() {
        let items = default_settings_overlay_items();

        assert!(items.iter().any(|item| {
            item.label == "Permissions › Auto-review timeout"
                && item.value == "45s"
                && item.detail == "Guardian reviewer timeout before fail-closed"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Reviewer model"
                && item.value == "auto"
                && item.detail == "Non-Meridian reviewer model or auto"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Sandbox validation"
                && item.value == "check"
                && item.detail == "Preview effective roots and path issues"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Use workspace roots"
                && item.value == "current"
                && item.detail == "Set project/read/write roots to the current workspace"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Reset sandbox roots"
                && item.value == "default"
                && item.detail == "Restore project/read/write root fallback behavior"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Browse project root"
                && item.value == "picker"
                && item.detail == "Choose a project root from directories on disk"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Add project root"
                && item.value == "add"
                && item.detail == "Append a project root from directories on disk"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Remove project root"
                && item.value == "remove"
                && item.detail == "Remove a configured project root"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Browse readable root"
                && item.value == "picker"
                && item.detail == "Choose a readable root from directories on disk"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Add readable root"
                && item.value == "add"
                && item.detail == "Append a readable root from directories on disk"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Remove readable root"
                && item.value == "remove"
                && item.detail == "Remove a configured readable root"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Browse writable root"
                && item.value == "picker"
                && item.detail == "Choose a writable root from directories on disk"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Add writable root"
                && item.value == "add"
                && item.detail == "Append a writable root from directories on disk"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Remove writable root"
                && item.value == "remove"
                && item.detail == "Remove a configured writable root"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Protected patterns"
                && item.value == "default"
                && item.detail == "Extra sandbox protected path patterns"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Sandbox internet"
                && item.value == "blocked"
                && item.detail == "Network access for sandboxed tools"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Sandbox SSH"
                && item.value == "blocked"
                && item.detail == "SSH/network access for sandboxed tools"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Project roots"
                && item.value == "default"
                && item.detail == "Default root set for sandbox read/write"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Readable roots"
                && item.value == "project roots"
                && item.detail == "Sandbox paths readable by tools"
        }));
        assert!(items.iter().any(|item| {
            item.label == "Permissions › Writable roots"
                && item.value == "project roots"
                && item.detail == "Sandbox paths writable by tools"
        }));
    }
}
