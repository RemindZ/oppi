//! Render the same keyboard model in the default terminal and the retained TUI.
//! The selected value and the controls keep space even on short terminals.
use super::*;
use crate::{
    tui::panels::{Mode, Panel},
    workspace as ws,
};
mod graph;

fn graph_fits(area: Rect, theme: RatatuiThemeTokens) -> bool {
    !theme.plain && area.width >= 51 && area.height >= 14
}

pub(super) fn memory_hotkeys(
    panel: &Panel,
    area: Rect,
    theme: RatatuiThemeTokens,
) -> Option<&'static str> {
    if !matches!(panel.id(), "memory-map" | "notes") {
        return None;
    }
    Some(match panel.mode {
        Mode::Read(_) => "↑↓ scroll  Tab next note  Shift+Tab previous  C copy text  Esc return",
        Mode::Confirm { .. } => "↑↓ choose  Enter apply  Esc cancel",
        Mode::Edit { .. } => "Shift+Enter newline  Enter preview  Esc back",
        Mode::Browse if panel.visible.is_empty() => {
            "Backspace edit search  Esc clear or exit  F5 refresh"
        }
        Mode::Browse
            if graph_fits(area, theme) && panel.graph().is_some_and(|g| !g.camera.list) =>
        {
            if area.width < 108
                && panel
                    .graph()
                    .is_some_and(|g| g.links.iter().any(|e| e.kind == "temporal"))
            {
                "Shift+Tab time links  Home reset  F5 refresh  ◆ pinned"
            } else {
                "F5 refresh  ◆ pinned  ◉ near  ∘ far  Enter read, edit or pin a note"
            }
        }
        Mode::Browse => {
            "PgUp/PgDn page  Home first  End last  F5 refresh  Enter read, edit or pin a note"
        }
    })
}

pub(super) fn render(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    panel: &Panel,
    theme: RatatuiThemeTokens,
    error: Option<&str>,
) {
    let wide = matches!(
        panel.id(),
        "diff" | "find" | "memory-map" | "notes" | "skill-doctor" | "suggestions" | "plan"
    ) || matches!(panel.mode, Mode::Read(_));
    let width = area.width.min(if wide { 126 } else { 98 });
    let max_height = if area.height >= 18 {
        area.height - 4
    } else {
        area.height
    };
    let desired = match panel.mode {
        Mode::Read(_)
            if matches!(
                panel.id(),
                "restore" | "notes" | "memory-map" | "skill-doctor"
            ) =>
        {
            let count = match &panel.mode {
                Mode::Read(reader) => reader.text.lines().count(),
                _ => 0,
            };
            (count + 8).clamp(12, 26) as u16
        }
        Mode::Read(_) => max_height,
        Mode::Confirm { .. } => 12,
        Mode::Edit { .. }
            if !matches!(
                panel.id(),
                "presets" | "preset-input" | "note-edit" | "plan-form"
            ) =>
        {
            10
        }
        Mode::Edit { .. } => 16,
        Mode::Browse
            if panel
                .graph()
                .is_some_and(|graph| !graph.points.is_empty() && !graph.camera.list)
                && !theme.plain =>
        {
            max_height.min(44)
        }
        Mode::Browse if wide => {
            let base = if panel.id() == "plan" {
                16
            } else if matches!(panel.id(), "diff" | "memory-map" | "skill-doctor") {
                12
            } else {
                10
            };
            ((panel.rows.len().min(20) + base) as u16).min(32)
        }
        _ => (panel.visible.len().clamp(3, 12) + 10) as u16,
    };
    let height = max_height.min(desired);
    let popup = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    let title = truncate_plain(
        &ws::clean_text(&panel.title()),
        usize::from(width).saturating_sub(12),
    );
    let block = Block::default()
        .title(Line::from(vec![
            Span::styled(format!(" {title} "), Style::new().fg(theme.accent).bold()),
            Span::styled(count(panel), Style::new().fg(theme.fg).bold()),
        ]))
        .style(theme.bg_style())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme.accent));
    frame.render_widget(Clear, popup);
    let mut inner = block.inner(popup);
    frame.render_widget(block, popup);
    if let Some(map) = panel.graph() {
        map.available
            .set(graph_fits(area, theme) && !panel.visible.is_empty());
    }
    if matches!(panel.mode, Mode::Browse)
        && let Some(map) = panel.graph()
        && map.available.get()
        && !map.camera.list
    {
        graph::render(frame, inner, panel, map, theme, error);
        return;
    }
    if matches!(panel.mode, Mode::Read(_))
        && panel.id() == "diff"
        && inner.width >= 106
        && inner.height >= 7
    {
        let sidebar = Rect::new(inner.x, inner.y, (inner.width / 3).min(42), inner.height);
        file_list(frame, sidebar, panel, theme);
        inner.x += sidebar.width;
        inner.width -= sidebar.width;
    }
    frame.render_widget(
        Paragraph::new(lines(
            panel,
            inner.width.into(),
            inner.height.into(),
            theme,
            error,
        )),
        inner,
    );
}

fn file_list(frame: &mut ratatui::Frame<'_>, area: Rect, p: &Panel, theme: RatatuiThemeTokens) {
    let border = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::new().fg(theme.border_muted));
    let viewport = border.inner(area);
    frame.render_widget(border, area);
    let room = viewport.height.saturating_sub(2) as usize;
    let first = p
        .selected
        .saturating_sub(room / 2)
        .min(p.visible.len().saturating_sub(room));
    let base = theme.bg_style().fg(theme.fg);
    let mut list = vec![Line::styled(
        format!(" Files  {}/{}", p.selected + 1, p.visible.len()),
        base.fg(theme.accent).bold(),
    )];
    for (position, index) in p.visible.iter().enumerate().skip(first).take(room) {
        let item = &p.rows[*index];
        let active = position == p.selected;
        let style = if active {
            theme.selected_style().bold()
        } else {
            base
        };
        let (mark, color) = match item.section {
            "staged" => ("S", theme.green),
            "unstaged" => ("U", theme.yellow),
            _ => ("?", theme.blue),
        };
        let room = usize::from(viewport.width).saturating_sub(5);
        let label = if terminal_cell_width(&item.value) > room {
            let name = item.value.rsplit('/').next().unwrap_or(&item.value);
            truncate_plain(&format!("…/{name}"), room)
        } else {
            item.value.clone()
        };
        list.push(styled_line_with_fill(
            vec![
                (
                    (if active { "› " } else { "  " }).into(),
                    style.fg(theme.accent),
                ),
                (format!("{mark} "), style.fg(color)),
                (label, style),
            ],
            viewport.width,
            active.then_some(style),
        ))
    }
    list.resize(usize::from(viewport.height) - 1, Line::default());
    list.push(Line::styled(
        " Tab next   Shift+Tab previous",
        base.fg(theme.accent),
    ));
    frame.render_widget(Paragraph::new(list), viewport);
}

fn count(p: &Panel) -> String {
    if matches!(p.mode, Mode::Browse) && !p.visible.is_empty() {
        format!(" {}/{} ", p.selected + 1, p.visible.len())
    } else {
        String::new()
    }
}

pub(crate) fn plain(p: &Panel, width: usize, height: usize, error: Option<&str>) -> Vec<String> {
    let mut out = vec![truncate_plain(
        &format!(" {} {}", p.title(), count(p)),
        width,
    )];
    out.extend(
        lines(
            p,
            width,
            height.saturating_sub(1),
            RatatuiThemeTokens::plain(),
            error,
        )
        .into_iter()
        .map(|line| line.to_string()),
    );
    out
}

fn hints(p: &Panel, width: usize) -> &'static str {
    let (long, short) = match p.mode {
        Mode::Confirm { .. } => (
            "←→ select  Enter confirm  Esc cancel",
            "←→ select  Enter confirm  Esc cancel",
        ),
        Mode::Edit { .. } if p.id() == "presets" => (
            "Enter save  Shift+Enter newline  Esc cancel",
            "Enter save  Shift+Enter line  Esc back",
        ),
        Mode::Edit { .. } if p.id() == "preset-input" => (
            "Enter continue  Shift+Enter newline  Esc back  ·  Review before sending",
            "Enter next  Esc back",
        ),
        Mode::Edit { .. } if p.id() == "plan-form" => (
            "Enter start planning  Shift+Enter newline  Esc cancel",
            "Enter plan  Esc cancel",
        ),
        Mode::Edit { .. } if p.id() == "cd-form" => (
            "Enter open project  ←→ edit  Esc cancel",
            "Enter open  Esc cancel",
        ),
        Mode::Edit { .. } if p.id() != "rename" && p.id() != "export" => (
            "Enter preview  ←→ edit  Esc cancel",
            "Enter preview  Esc back",
        ),
        Mode::Read(_) if p.id() == "skill-preview" => (
            "Enter create  E edit instructions  N rename  P save preset  Esc back",
            "Enter create  E edit  N name  P preset",
        ),
        Mode::Read(_) if p.id() == "restore" && !p.title().contains("blocked") => (
            "Enter continue  ↑↓ scroll  Esc back",
            "Enter continue  Esc back",
        ),
        Mode::Read(_) if matches!(p.id(), "memory-map" | "notes") => (
            "Tab next  P pin/unpin  E edit  Del forget  B browser  C copy  Esc back",
            "P pin  E edit  Del forget  B browser",
        ),
        Mode::Read(_)
            if p.id() == "skill-doctor"
                && p.current()
                    .is_some_and(|r| r.section == "SKILLS BY CONTEXT") =>
        {
            (
                "U use skill  Tab next  C copy  Esc back",
                "U use  Tab next  Esc back",
            )
        }
        Mode::Edit { .. } => ("Enter save  ←→ edit  Esc cancel", "Enter save  Esc cancel"),
        Mode::Read(_) if p.id() == "diff" => (
            "↑↓ scroll  [ ] hunks  Tab next file  C copy  Esc back",
            "[ ] hunks  Tab file  Esc back",
        ),
        Mode::Read(_) if p.can_reuse() => (
            "↑↓ scroll  Tab next match  E reuse prompt  C copy  Esc back",
            "Tab next  E reuse  C copy  Esc back",
        ),
        Mode::Read(_) if p.searchable() && p.visible.len() > 1 => (
            "↑↓ scroll  PgUp/PgDn page  Tab next  C copy  Esc back",
            "↑↓ scroll  Tab next  C copy  Esc",
        ),
        Mode::Read(_) => (
            "↑↓ scroll  PgUp/PgDn page  Home/End jump  C copy  Esc back",
            "↑↓ scroll  C copy  Esc back",
        ),
        _ => match p.id() {
            "presets" => (
                "↑↓ select  Enter use/edit  E edit  Del clear  Tab suggestions  Esc back",
                "Enter use  E edit  Tab suggestions",
            ),
            "suggestions" => (
                "Enter preview skill  P save preset  E reuse prompt  F5 rescan  Esc back",
                "Enter skill  P preset  E reuse  Esc",
            ),
            "memory-map"
                if p.graph()
                    .is_some_and(|g| g.available.get() && g.camera.list) =>
            {
                (
                    "Type to filter  ↑↓ select  Enter open  Tab 3D map  F5 refresh  Esc back",
                    "↑↓ select  Enter open  Tab 3D  Esc back",
                )
            }
            "notes" | "memory-map" | "cd" => (
                "Type to filter  ↑↓ select  Enter open  F5 refresh  Esc clear/back",
                "Type to filter  Enter open  Esc back",
            ),
            "plan" => (
                "↑↓ select  Enter open  F5 refresh  Esc back",
                "Enter open  Esc back",
            ),
            "decision" => (
                "↑↓ select  Enter confirm  Esc cancel",
                "↑↓ select  Enter confirm  Esc",
            ),
            "rewind" => (
                "↑↓ select checkpoint  Enter preview  F5 refresh  Esc back",
                "Enter preview  Esc back",
            ),
            "skill-doctor" => (
                "←→ tabs  Type to filter  Enter inspect  F5 refresh  Esc clear/back",
                "Type to filter  Enter read  Esc back",
            ),
            "status" => (
                "←→ tabs  ↑↓ select  Enter copy field  C copy all  Esc back",
                "←→ tabs  Enter copy  C all  Esc back",
            ),
            "find" => (
                "Type to search  ↑↓ select  Enter read  Esc clear/back",
                "↑↓ select  Enter read  Esc clear/back",
            ),
            "diff" => (
                "←→ tabs  Type to filter  ↑↓ select  Enter patch  F5 refresh  Esc back",
                "←→ tabs  Enter patch  F5 refresh  Esc",
            ),
            "copy" => (
                "←→ replies  ↑↓ select  Enter copy  Esc back",
                "←→ replies  ↑↓ pick  Enter copy  Esc",
            ),
            "tasks" => (
                "←→ tabs  ↑↓ select  Enter read  F5 refresh  Esc back",
                "←→ tabs  Enter read  F5 refresh  Esc",
            ),
            "recap" => (
                "↑↓ select  Enter read  F5 refresh  Esc back",
                "Enter read  F5 refresh  Esc back",
            ),
            _ => (
                "↑↓ destination  Enter choose  Esc back",
                "↑↓ pick  Enter choose  Esc back",
            ),
        },
    };
    if terminal_cell_width(long) < width {
        long
    } else if terminal_cell_width(short) < width {
        short
    } else if width >= 19 {
        "Enter use  Esc back"
    } else {
        "↑↓  Enter  Esc"
    }
}

fn lines(
    p: &Panel,
    width: usize,
    height: usize,
    theme: RatatuiThemeTokens,
    error: Option<&str>,
) -> Vec<Line<'static>> {
    if width == 0 || height == 0 {
        return vec![];
    }
    let mut out = Vec::new();
    let mut footer = Vec::new();
    let base = theme.bg_style().fg(theme.fg);
    if height >= 3 {
        if let Some(err) = error {
            footer.extend(
                wrap_plain(&ws::excerpt(err, 500), width.saturating_sub(2))
                    .into_iter()
                    .take(if height >= 7 { 2 } else { 1 })
                    .map(|s| Line::styled(format!(" {s}"), base.fg(theme.red).bold())),
            );
        } else if !p.notice.is_empty() {
            footer.push(Line::styled(
                format!(" {}", ws::clean_text(&p.notice)),
                base.fg(theme.green).bold(),
            ));
        }
        footer.push(overlay::key_line(hints(p, width), theme));
    }
    let body = height.saturating_sub(footer.len());
    match &p.mode {
        Mode::Browse => browse(&mut out, p, width, body, theme),
        Mode::Read(text) => read(&mut out, p, text, width, body, theme),
        Mode::Edit { editor, replace } => form(&mut out, p, editor, *replace, width, body, theme),
        Mode::Confirm { next, yes } => {
            let action = if next.is_some() { "Replace" } else { "Clear" };
            out.push(Line::from(vec![
                Span::raw(" "),
                Span::styled(
                    if *yes { " Cancel " } else { "[Cancel]" },
                    if *yes {
                        base
                    } else {
                        theme.selected_style().fg(theme.accent).bold()
                    },
                ),
                Span::raw("    "),
                Span::styled(
                    if *yes {
                        format!("[{action}]")
                    } else {
                        format!(" {action} ")
                    },
                    if *yes {
                        theme.selected_style().fg(theme.red).bold()
                    } else {
                        base
                    },
                ),
            ]));
            if let Some(r) = p.current() {
                out.push(Line::styled(
                    format!(" Saved   {}", ws::excerpt(&r.value, width)),
                    base,
                ));
                if let Some(text) = next {
                    out.push(Line::styled(
                        format!(" New     {}", ws::excerpt(text, width)),
                        base.fg(theme.yellow),
                    ))
                }
            }
        }
    }
    out.resize(body, Line::default());
    out.extend(footer);
    out
}

/// A result row starts near the first hit, even when the match is deep inside a
/// message. Byte offsets in lowercased strings need not be valid source offsets.
fn hit(text: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let offset = text.to_lowercase().find(&needle.to_lowercase())?;
    if text.is_ascii() {
        return Some(offset);
    }
    let mut lower = 0;
    for (i, c) in text.char_indices() {
        lower += c.to_lowercase().map(char::len_utf8).sum::<usize>();
        if lower > offset {
            return Some(i);
        }
    }
    None
}

fn preview(text: &str, needle: &str, width: usize) -> String {
    let at = hit(text, needle).unwrap_or_default();
    let available = width.saturating_sub(terminal_cell_width(needle) + 1);
    let mut before = at;
    let mut space = available.min(width / 6).min(10);
    for (i, c) in text[..at].char_indices().rev() {
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or_default();
        if w > space {
            break;
        }
        before = i;
        space -= w;
    }
    let start = if before > 0 && terminal_cell_width(needle) < width {
        "…"
    } else {
        ""
    };
    let short = text[before..]
        .chars()
        .take(width.saturating_mul(4) + 8)
        .collect::<String>();
    truncate_plain(&format!("{start}{}", ws::excerpt(&short, width + 1)), width)
}

fn browse(
    out: &mut Vec<Line<'static>>,
    p: &Panel,
    width: usize,
    height: usize,
    theme: RatatuiThemeTokens,
) {
    let base = theme.bg_style().fg(theme.fg);
    let tabs = p.tabs();
    if tabs.len() > 1 && height >= 2 {
        let sections = tabs
            .into_iter()
            .map(|name| SettingsOverlaySection {
                name: name.into(),
                indices: vec![],
            })
            .collect::<Vec<_>>();
        out.push(overlay::section_bar(&sections, p.tab, width, theme));
    }
    if height > out.len() + 1 {
        if p.searchable() {
            let name = if p.id() == "diff" { "Files" } else { "Search" };
            let value = if p.query.is_empty() {
                "▏ Type to filter".into()
            } else {
                overlay::input_window(&format!("{}▏", p.query), width.saturating_sub(10))
            };
            out.push(Line::from(vec![
                Span::styled(format!(" {name}  "), base.fg(theme.accent).bold()),
                Span::styled(value, base),
            ]));
        } else if let Some(reply) = p.reply_label() {
            out.push(Line::styled(
                format!(" {}", ws::clean_text(&reply)),
                base.fg(theme.accent),
            ));
        }
    }
    let Some(current) = p.current() else {
        for s in wrap_plain(p.empty(), width.saturating_sub(3)) {
            out.push(Line::styled(format!(" {s}"), base.fg(theme.fg_muted)));
        }
        return;
    };
    let available = height.saturating_sub(out.len());
    let max_detail = if p.id() == "plan" {
        10
    } else if matches!(
        p.id(),
        "copy"
            | "find"
            | "recap"
            | "presets"
            | "suggestions"
            | "memory-map"
            | "notes"
            | "skill-doctor"
    ) {
        6
    } else {
        3
    };
    let detail = if available >= 4 {
        (available / 3)
            .max(available.saturating_sub(p.visible.len() + 1))
            .clamp(1, max_detail)
    } else {
        0
    };
    let visible = available
        .saturating_sub(detail + usize::from(detail > 0))
        .max(1);
    p.page_size.set(visible);
    let start = p
        .selected
        .saturating_sub(visible / 2)
        .min(p.visible.len().saturating_sub(visible));
    let listing = p.visible.iter().enumerate().skip(start).take(visible);
    let file = p.id() == "diff";
    let column = if file {
        if p.tab == 0 && width >= 62 { 20 } else { 10 }
    } else {
        listing
            .clone()
            .map(|(_, i)| terminal_cell_width(&p.rows[*i].name))
            .max()
            .unwrap_or(1)
    }
    .min(width.saturating_sub(5) / 2);
    for (pos, i) in listing {
        let item = &p.rows[*i];
        let selected = pos == p.selected;
        let style = if selected {
            theme.selected_style().bold()
        } else {
            base
        };
        let fg = if file {
            match item.name.as_str() {
                "deleted" | "conflict" => theme.red,
                "added" | "new" => theme.green,
                _ if item.section == "staged" => theme.green,
                _ => theme.yellow,
            }
        } else if item.section == "CHECK THESE" || item.name.starts_with("◆") {
            theme.yellow
        } else if (p.id() == "decision" && pos == 1) || item.section == "Cancel" {
            theme.red
        } else if item.section == "Approval" || item.name.starts_with("◉") {
            theme.green
        } else if selected {
            theme.accent
        } else {
            theme.blue
        };
        let name = if file && p.tab == 0 {
            if width >= 62 {
                format!("{:9} {}", item.section, item.name)
            } else {
                format!(
                    "{} {}",
                    match item.section {
                        "staged" => "S",
                        "unstaged" => "U",
                        _ => "?",
                    },
                    item.name
                )
            }
        } else {
            item.name.clone()
        };
        let name = truncate_plain(&ws::clean_text(&name), column);
        let value = preview(&item.value, &p.query, width.saturating_sub(column + 5));
        let padding = " ".repeat(column.saturating_sub(terminal_cell_width(&name)) + 2);
        out.push(styled_line_with_fill(
            vec![
                (
                    (if selected { "› " } else { "  " }).into(),
                    style.fg(theme.accent),
                ),
                (name, style.fg(fg)),
                (padding, style),
                (value, style),
            ],
            width as u16,
            selected.then_some(style),
        ));
    }
    if detail > 0 {
        out.resize(height.saturating_sub(detail + 1), Line::default());
        out.push(Line::styled("─".repeat(width), base.fg(theme.border_muted)));
        let room = width.saturating_sub(4);
        let body = match p.id() {
            "find" => preview(&current.value, &p.query, room * detail),
            "copy" | "recap" => ws::clean_text(
                &current
                    .value
                    .chars()
                    .take(room * detail * 3)
                    .collect::<String>(),
            )
            .replace('\t', "    "),
            "diff" => format!("{} · {}  {}", current.section, current.name, current.hint),
            "export" => current.hint.clone(),
            _ if terminal_cell_width(&current.value) > width.saturating_sub(column + 5)
                || current.value.contains('\n') =>
            {
                format!(
                    "{}\n{}",
                    ws::excerpt(&current.value, room * detail),
                    current.hint
                )
            }
            _ => current.hint.clone(),
        };
        let wrapped = wrap_plain(&ws::clean_text(&body), room);
        for line in wrapped.into_iter().take(detail) {
            out.push(Line::styled(format!("  {line}"), base));
        }
    }
}

fn form(
    out: &mut Vec<Line<'static>>,
    p: &Panel,
    editor: &LineEditor,
    replace: bool,
    width: usize,
    height: usize,
    theme: RatatuiThemeTokens,
) {
    let base = theme.bg_style().fg(theme.fg);
    if height >= 3 {
        let hint = match p.id() {
            "preset-input" => "Fill in the highlighted field · Your prompt stays editable",
            "plan-form" => "What should OPPi plan? · Read-only until approval",
            "cd-form" => "Existing folder · Relative paths start here",
            "skill-name" => "Lowercase letters, digits and hyphens",
            "skill-instructions" => "Instructions · Use {input} for the changing part",
            "note-edit" => "Project note · Review before saving",
            "presets" => "Save across projects · Use {input} and {input2} for fields",
            "rename" => "Session title · Up to 160 characters",
            _ => "New .md file inside this project",
        };
        out.push(Line::styled(
            format!(" {hint}"),
            base.fg(theme.accent).bold(),
        ));
    }
    if height >= 5
        && let Some((prompt, selected)) = p.prompt_preview()
    {
        let text = ws::clean_text(&prompt);
        let lines = wrap_plain(&text, width.saturating_sub(4));
        let room = height.saturating_sub(3).min(5);
        let start = lines
            .iter()
            .position(|v| v.contains(selected))
            .unwrap_or_default()
            .saturating_sub(room / 2)
            .min(lines.len().saturating_sub(room));
        for line in lines.into_iter().skip(start).take(room) {
            let mut pieces = vec![Span::raw("  ")];
            if let Some((before, after)) = line.split_once(selected) {
                pieces.push(Span::styled(before.to_string(), base));
                pieces.push(Span::styled(
                    selected,
                    theme.selected_style().fg(theme.accent).bold(),
                ));
                pieces.push(Span::styled(after.to_string(), base));
            } else {
                pieces.push(Span::styled(line, base));
            }
            out.push(Line::from(pieces));
        }
        out.push(Line::default());
    }
    let (left, right) = editor.buffer_preview().split_at(editor.cursor());
    let value = format!("{}▏{}", ws::clean_text(left), ws::clean_text(right)).replace('\t', "    ");
    let wrapped = wrap_plain(&value, width.saturating_sub(4));
    let cursor = wrapped.iter().position(|v| v.contains('▏')).unwrap_or(0);
    let show_hint = replace && !left.is_empty() && height >= 4;
    let room = height
        .saturating_sub(out.len() + usize::from(show_hint))
        .max(1);
    let start = cursor
        .saturating_sub(room / 2)
        .min(wrapped.len().saturating_sub(room));
    for (i, s) in wrapped.into_iter().enumerate().skip(start).take(room) {
        let style = if cursor == i {
            theme.selected_style().bold()
        } else {
            base
        };
        out.push(styled_line_with_fill(
            vec![
                (
                    (if cursor == i { "› " } else { "  " }).into(),
                    style.fg(theme.accent),
                ),
                (s, style),
            ],
            width as u16,
            Some(style),
        ))
    }
    if show_hint {
        out.push(Line::styled(
            " Type to replace, or use ← → to edit.",
            base.fg(theme.yellow),
        ))
    }
}

fn read(
    out: &mut Vec<Line<'static>>,
    p: &Panel,
    reader: &crate::tui::panels::Reading,
    width: usize,
    height: usize,
    theme: RatatuiThemeTokens,
) {
    let patch = p.id() == "diff";
    let gutter = if patch && width >= 62 { 12 } else { 0 };
    let width = width.saturating_sub(4 + gutter);
    let room = height.saturating_sub(usize::from(height >= 4)).max(1);
    let mut cached = reader.wrapped.borrow_mut();
    let mut scroll = p.scroll.get();
    if cached.as_ref().is_none_or(|(w, _)| *w != width) {
        let text = ws::clean_text(&reader.text).replace('\t', "    ");
        let lines = if patch {
            let mut rows = Vec::new();
            let index = ws::changes::PatchIndex::build(&text, |line| {
                let count = rows.len();
                rows.extend(wrap_plain(line, width));
                rows.len() - count
            });
            if let Some(i) = reader.hunk.get().and_then(|i| index.hunks.get(i)) {
                scroll = *i;
            }
            *reader.patch.borrow_mut() = Some(index);
            rows
        } else {
            wrap_plain(&text, width)
        };
        if p.seek.replace(false)
            && let Some(pos) = hit(&text, &p.query)
        {
            let mut bytes = 0;
            for (i, s) in lines.iter().enumerate() {
                bytes += s.len();
                if bytes > pos {
                    scroll = i.saturating_sub(room / 3);
                    break;
                }
                if text.as_bytes().get(bytes) == Some(&b'\n') {
                    bytes += 1
                }
            }
        }
        *cached = Some((width, lines));
    }
    let (_, lines) = cached.as_ref().expect("wrapped at this width");
    scroll = scroll.min(lines.len().saturating_sub(room));
    p.scroll.set(scroll);
    p.page_size.set(room);
    let base = theme.bg_style().fg(theme.fg);
    let indexed = reader.patch.borrow();
    let info = indexed.as_ref().filter(|info| !info.hunks.is_empty());
    let focus = reader.hunk.get().and_then(|i| info?.hunks.get(i));
    if height >= 4
        && let Some(info) = info
    {
        let here = reader
            .hunk
            .get()
            .map(|n| n + 1)
            .unwrap_or_else(|| info.hunks.partition_point(|at| *at <= scroll).max(1));
        let suffix = if width >= 42 {
            format!(
                "  ·  rows {}–{} of {}",
                scroll + 1,
                (scroll + room).min(lines.len()),
                lines.len()
            )
        } else {
            String::new()
        };
        out.push(Line::from(vec![
            Span::styled(format!(" +{} ", info.added), base.fg(theme.green).bold()),
            Span::styled(format!(" −{} ", info.removed), base.fg(theme.red).bold()),
            Span::styled(
                format!(" ·  hunk {here}/{}", info.hunks.len()),
                base.fg(theme.accent),
            ),
            Span::styled(suffix, base.fg(theme.fg_muted)),
        ]));
    } else if height >= 4 {
        let range = format!(
            " {}–{} of {}",
            scroll + 1,
            (scroll + room).min(lines.len()),
            lines.len()
        );
        out.push(Line::styled(range, base.fg(theme.accent)));
    }
    for (index, line) in lines.iter().enumerate().skip(scroll).take(room) {
        if let Some(meta) = indexed.as_ref().and_then(|v| v.lines.get(index)) {
            let selected = focus == Some(&index);
            let style = match meta.marker {
                '+' => base.fg(theme.green),
                '-' => base.fg(theme.red),
                '@' if selected => theme.selected_style().fg(theme.accent).bold(),
                '@' => base.fg(theme.accent).bold(),
                'd' => base.fg(theme.yellow),
                'f' => base.fg(theme.blue),
                _ => base,
            };
            let mut row = vec![Span::styled(if selected { "› " } else { "  " }, style)];
            if gutter != 0 && info.is_some() {
                for number in [meta.before, meta.after] {
                    let n = number.map_or_else(String::new, |v| {
                        if v > 99999 {
                            format!("…{:04}", v % 10000)
                        } else {
                            v.to_string()
                        }
                    });
                    row.push(Span::styled(format!("{n:>5} "), base.fg(theme.fg_muted)));
                }
            }
            row.push(Span::styled(line.to_owned(), style));
            out.push(Line::from(row));
            continue;
        }
        let style = if p.id() == "restore" && line.trim().starts_with("remove ") {
            base.fg(theme.red)
        } else if p.id() == "restore"
            && matches!(line.split_whitespace().next(), Some("restore" | "create"))
        {
            base.fg(theme.green)
        } else if p.id() == "skill-preview" && line.starts_with(".agents/") {
            base.fg(theme.accent_soft).bold()
        } else if p.id() == "skill-preview"
            && (line.starts_with("name:") || line.starts_with("disable-model-invocation:"))
        {
            base.fg(theme.purple)
        } else if line.starts_with("  ├─") || line.starts_with("  ╰─") {
            base.fg(theme.blue)
        } else if hit(line, &p.query).is_some() {
            theme.selected_style().fg(theme.accent).bold()
        } else {
            base
        };
        if p.id() == "plan" || (p.id() == "skill-preview" && line.starts_with("# ")) {
            let mut parts = vec![Span::raw("  ")];
            parts.extend(markdown::fragments(RatatuiRowKind::Assistant, line, theme));
            out.push(Line::from(parts));
        } else {
            out.push(Line::styled(format!("  {line}"), style))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace as ws;

    fn screen(p: &Panel, w: u16, h: u16, theme: &str, err: Option<&str>) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|frame| {
            render(
                frame,
                frame.area(),
                p,
                RatatuiThemeTokens::for_name(theme),
                err,
            )
        })
        .unwrap();
        buffer_to_string(term.backend().buffer(), w, h)
    }

    #[test]
    fn search_keeps_non_ascii_offsets_and_rendered_markers_safe() {
        assert_eq!(hit("İ Ǆ Café", "CAFÉ"), Some("İ Ǆ ".len()));
        assert!(preview("hello world", "world", 6).ends_with("world"));
    }

    #[test]
    fn diff_patch_sidebar_shares_the_filtered_file_order() {
        let mut p = Panel::find(vec![], "");
        p.setup_diff_fixture();
        p.read("@@ -1 +1 @@\n- old text\n+ new text".into());
        let wide = screen(&p, 120, 24, "dark", None);
        assert!(
            wide.contains("checkout.rs")
                && wide.contains("old.rs")
                && wide.contains("notes.md")
                && wide.contains("+ new text")
                && wide.contains("+1")
                && wide.contains("−1")
                && wide.contains("hunk")
                && wide.contains("Tab"),
            "{wide}"
        );
        let compact = screen(&p, 72, 12, "light", None);
        assert!(
            !compact.contains("checkout.rs")
                && compact.contains("old.rs")
                && compact.contains("+ new text"),
            "{compact}"
        );
    }

    #[test]
    fn search_scans_long_unicode_replies_and_opens_at_the_match() {
        let text = format!(
            "{}the matching café\n{}",
            "first\n".repeat(90),
            "last\n".repeat(90)
        );
        let mut p = Panel::find(
            vec![ws::Message {
                role: "assistant",
                text: text.clone(),
                turn: "turn-3".into(),
            }],
            "matching",
        );
        for (w, h) in [(42, 10), (80, 24), (130, 32)] {
            let view = screen(&p, w, h, "dark", None);
            assert!(view.contains("matching") && view.contains("OPPi"), "{view}");
        }
        p.read(text);
        let view = screen(&p, 80, 24, "light", None);
        assert!(view.contains("the matching café"), "{view}");
        p.scroll.set(usize::MAX);
        let view = screen(&p, 80, 24, "plain", None);
        assert!(
            view.contains("last") && !view.contains("matching café"),
            "{view}"
        );
    }

    #[test]
    fn presets_keep_the_selection_editor_and_confirmation_visible_on_small_terminals() {
        let mut p = Panel::presets(ws::Presets(BTreeMap::from([(10, "review changes".into())])));
        p.selected = 9;
        for theme in ["dark", "light", "plain"] {
            for (w, h) in [(44, 10), (80, 24), (120, 30)] {
                let view = screen(&p, w, h, theme, None);
                assert!(
                    view.contains("Slot 10")
                        && view.contains("review changes")
                        && view.contains("Enter"),
                    "{view}"
                );
            }
        }
        p.edit(format!("{}tail", "very long text\n".repeat(30)), false);
        let view = screen(&p, 48, 11, "dark", Some("Check that name"));
        assert!(
            view.contains("tail▏") && view.contains("Check that name"),
            "{view}"
        );
        p.mode = Mode::Confirm {
            next: None,
            yes: false,
        };
        let view = screen(&p, 44, 10, "light", None);
        assert!(
            view.contains("Cancel") && view.contains("Clear preset 10"),
            "{view}"
        );
        for (w, h) in [(1, 1), (3, 2), (5, 5), (21, 5)] {
            let _ = screen(&p, w, h, "dark", None);
        }
    }
}
