use super::*;

/// Settings, help and pickers share a keyboard-focused list. Reserve the description and
/// key hints first so shrinking the terminal never pushes the selected row out of view.
pub(super) fn render_settings_overlay(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    view: &RatatuiViewModel,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let theme = view.theme;
    let title = view.overlay_title.as_str();
    let grouped = matches!(title, "settings" | "help");
    let account = title.starts_with("login") || title.starts_with("Claude › cloud");
    let query = (grouped || account)
        .then(|| view.settings_filter.trim())
        .filter(|q| !q.is_empty());
    let sections = if grouped {
        settings_root_overlay_sections(&view.overlay_items)
    } else {
        Vec::new()
    };
    let active = sections
        .iter()
        .position(|section| section.indices.contains(&view.settings_selected))
        .unwrap_or(0);
    // Account rows already match the provider ID and each word in the query.
    let indices = if let Some(q) = query.filter(|_| grouped) {
        filtered_settings_overlay_indices(&view.overlay_items, q)
    } else if let Some(section) = sections.get(active) {
        section.indices.clone()
    } else {
        (0..view.overlay_items.len()).collect()
    };
    let position = indices
        .iter()
        .position(|i| *i == view.settings_selected)
        .unwrap_or(0);
    let selected = indices
        .get(position)
        .and_then(|i| view.overlay_items.get(*i));

    // On small terminals the dialog can use the editor rows as well. Leave chrome where it fits.
    let speed = matches!(title, "speed" | "settings › speed")
        || (title.starts_with("setup ") && title.ends_with(" · Speed"));
    let width = area.width.min(if speed { 68 } else { 108 });
    let max_height = if area.height >= 17 {
        area.height - 4
    } else {
        area.height
    };
    let list_rows = if grouped && query.is_none() {
        sections
            .iter()
            .map(|section| section.indices.len())
            .max()
            .unwrap_or(0)
            .clamp(4, 10)
    } else {
        indices.len().clamp(2, if account { 20 } else { 13 })
    };
    let compact = width < 62;
    let setting = title.starts_with("setup ");
    let roomy = width >= 92
        && (grouped
            || account
            || setting
            || title.starts_with("memory")
            || title.starts_with("Hoppi")
            || title.starts_with("settings ›")
            || title == "permissions");
    let confirmation = title.starts_with("confirm ›");
    let desired = if speed || confirmation || (setting && !roomy) {
        // Keep both alternatives and the full comparison visible as selection changes.
        let details = view
            .overlay_items
            .iter()
            .map(|item| wrap_plain(&item.detail, usize::from(width).saturating_sub(6)).len())
            .max()
            .unwrap_or(0);
        (indices.len() + 4 + details + usize::from(setting)).max(9)
    } else if roomy {
        (list_rows + 6 + usize::from(grouped || setting)).max(if setting { 15 } else { 14 })
    } else {
        (list_rows
            + 6
            + usize::from(grouped || query.is_some())
            + usize::from(compact)
            + usize::from(setting))
        .max(9)
    } as u16;
    let height = max_height.min(desired);
    let popup = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    let count = if indices.is_empty() {
        "0 results".into()
    } else {
        format!("{}/{}", position + 1, indices.len())
    };
    let heading = truncate_plain(title, (width as usize).saturating_sub(count.len() + 10));
    let block = Block::default()
        .title(Line::from(vec![
            Span::styled(format!(" {heading} "), Style::new().fg(theme.accent).bold()),
            Span::styled(format!(" {count} "), Style::new().fg(theme.fg)),
        ]))
        .style(theme.bg_style())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme.accent));
    frame.render_widget(Clear, popup);
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let rows = usize::from(inner.height);
    let width = usize::from(inner.width);
    if width == 0 || rows == 0 {
        return;
    }
    let mut lines = Vec::new();
    if rows >= 4 {
        if let Some(query) = query {
            lines.push(Line::from(vec![
                Span::styled(
                    if grouped { " filter: " } else { " Find  " },
                    Style::new().fg(theme.accent).bold(),
                ),
                Span::styled(
                    truncate_plain(query, width.saturating_sub(12)),
                    Style::new().fg(theme.fg).bold(),
                ),
                Span::styled("▏", Style::new().fg(theme.accent)),
            ]));
        } else if sections.len() > 1 {
            lines.push(section_bar(&sections, active, width, theme));
        } else if rows >= 8
            && let Some(progress) = setup_progress(title, width, theme)
        {
            lines.push(progress);
        }
    }
    if roomy
        && !speed
        && split_details(
            view,
            inner,
            &mut lines,
            &indices,
            position,
            query.is_some(),
            grouped && query.is_none(),
        )
    {
        frame.render_widget(Paragraph::new(lines), inner);
        return;
    }
    let footer_rows = usize::from(rows > 1);
    let divider = usize::from(rows >= 7);
    let detail_rows = if speed || confirmation {
        rows.saturating_sub(lines.len() + indices.len() + divider + footer_rows)
    } else if setting {
        let detail = selected.map_or("", |item| item.detail.as_str());
        wrap_plain(detail, width.saturating_sub(4))
            .len()
            .min(rows.saturating_sub(lines.len() + divider + footer_rows + 1))
    } else if title == "help" && rows >= 10 {
        4
    } else if (title == "help" || compact) && rows >= 8 {
        3
    } else if rows >= 7 {
        2
    } else {
        usize::from(rows >= 4)
    };
    let available = rows
        .saturating_sub(lines.len() + detail_rows + divider + footer_rows)
        .max(1);
    let start = position
        .saturating_sub(available / 2)
        .min(indices.len().saturating_sub(available));
    let strip_section = grouped && query.is_none();
    let label_width = indices
        .iter()
        .map(|idx| terminal_cell_width(row_label(&view.overlay_items[*idx], strip_section)))
        .max()
        .unwrap_or(0)
        .clamp(if speed { 8 } else { 12 }, (width * 3 / 5).max(12))
        .min(44);
    if indices.is_empty() {
        let message = match title {
            "settings" => " No settings match. Esc clears the filter.",
            "help" => " No commands match. Esc clears the filter.",
            _ => " No matches",
        };
        lines.push(Line::from(Span::styled(
            message,
            Style::new().fg(theme.yellow),
        )));
    }
    for (relative, &idx) in indices.iter().skip(start).take(available).enumerate() {
        let item = &view.overlay_items[idx];
        lines.push(row_line(
            theme,
            item,
            row_label(item, strip_section),
            start + relative == position,
            label_width,
            inner.width,
        ));
    }
    let list_end = rows.saturating_sub(detail_rows + divider + footer_rows);
    while lines.len() < list_end {
        lines.push(Line::from(""));
    }
    if divider > 0 {
        lines.push(Line::from(Span::styled(
            "─".repeat(width),
            Style::new().fg(theme.border_muted),
        )));
    }
    let detail = selected
        .map(|item| item.detail.as_str())
        .unwrap_or_default();
    let style = if confirmation && detail.starts_with("Claude Code signature mismatch") {
        Style::new().fg(theme.orange).bold()
    } else if detail.starts_with("Error:") {
        Style::new().fg(theme.red).bold()
    } else {
        Style::new().fg(theme.fg)
    };
    let wrapped = wrap_plain(detail, width.saturating_sub(4));
    for n in 0..detail_rows {
        let text = wrapped.get(n).map(String::as_str).unwrap_or("").trim_end();
        let line_style = if speed && n == 0 {
            style.fg(theme.accent).bold()
        } else if (speed && text.starts_with("Business"))
            || (title == "help" && text.trim().starts_with('/'))
        {
            style.fg(theme.green)
        } else {
            style
        };
        lines.push(Line::from(Span::styled(format!("  {text}"), line_style)));
    }
    if footer_rows > 0 {
        lines.push(key_hints(view, width, query.is_some()));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Keep the current value and full explanation visible beside a scrollable
/// list on large terminals. Compact terminals retain the stacked layout.
fn split_details(
    view: &RatatuiViewModel,
    size: Rect,
    header: &mut Vec<Line<'static>>,
    indices: &[usize],
    position: usize,
    filtering: bool,
    strip: bool,
) -> bool {
    let t = view.theme;
    let title = view.overlay_title.as_str();
    let w = usize::from(size.width);
    let Some(item) = indices
        .get(position)
        .and_then(|i| view.overlay_items.get(*i))
    else {
        return false;
    };
    let help = title == "help";
    if size.height < 11 {
        return false;
    }
    if item.value.contains('▏') || item.detail.starts_with("Error:") {
        return false;
    }
    let base = t.bg_style().fg(t.fg);
    let left = w * 53 / 100;
    let right = w - left - 5;
    let label = row_label(item, true);
    let mut detail = Vec::new();
    let add = |out: &mut Vec<Line<'static>>, s: &str, style: Style| {
        for line in wrap_plain(&workspace::clean_text(s), right) {
            // The two-column renderer appends spans to the list row. A style
            // on the enclosing Line would be lost when combining the columns.
            out.push(Line::from(Span::styled(line.trim_end().to_string(), style)));
        }
    };
    add(&mut detail, label, base.fg(t.accent_soft).bold());
    if !item.value.is_empty() && !help {
        add(&mut detail, &item.value, base.fg(t.purple).bold());
    }
    detail.push(Line::default());
    if help {
        let mut lines = item.detail.lines();
        let summary = lines.next().unwrap_or_default();
        let (meaning, action) = summary.split_once(" · Enter ").unwrap_or((summary, ""));
        add(&mut detail, meaning, base);
        if let Some(usage) = lines.next().filter(|s| *s != label) {
            detail.push(Line::default());
            add(&mut detail, usage, base.fg(t.green).bold());
        }
        for more in lines {
            if more.starts_with("Usage ") || more.starts_with("Aliases ") {
                continue;
            }
            add(&mut detail, more, base);
        }
        if !action.is_empty() {
            detail.push(Line::default());
            add(
                &mut detail,
                &format!("Enter {action}"),
                base.fg(t.accent_soft),
            );
        }
    } else {
        add(&mut detail, &item.detail, base);
    }
    let top = header.len() + 1;
    let body = usize::from(size.height).saturating_sub(top + 2);
    // Condense decorative whitespace before moving the inspector below the
    // list. Navigating to a slightly longer example should not flip layouts.
    if detail.len() > body && help {
        let mut extra = detail.len() - body;
        detail.retain(|line| {
            if extra > 0 && line.spans.is_empty() {
                extra -= 1;
                return false;
            }
            true
        });
    }
    if detail.len() > body {
        return false;
    }
    let widths = indices
        .iter()
        .map(|idx| terminal_cell_width(row_label(&view.overlay_items[*idx], strip)));
    let col = widths.max().unwrap_or(12).clamp(12, left / 2);
    let start = position
        .saturating_sub(body / 2)
        .min(indices.len().saturating_sub(body));
    let divider = || Line::styled("─".repeat(w), base.fg(t.border_muted));
    header.push(if top > 1 { divider() } else { Line::default() });
    for i in 0..body {
        let mut parts = if let Some(row) = indices
            .get(start + i)
            .and_then(|i| view.overlay_items.get(*i))
        {
            let name = row_label(row, strip);
            let mut line = row_line(t, row, name, start + i == position, col, left as u16);
            if help && start + i != position {
                // In the guide, commands are the things to scan for.
                if let Some(label) = line.spans.get_mut(1) {
                    label.style = base.fg(t.accent);
                }
                if let Some(value) = line.spans.get_mut(3) {
                    value.style = base.fg(t.fg);
                }
            }
            line.spans
        } else {
            vec![]
        };
        let space = left.saturating_sub(spans_cell_width(&parts));
        parts.push(Span::raw(" ".repeat(space)));
        parts.push(Span::styled(" │  ", base.fg(t.border_muted)));
        if let Some(d) = detail.get(i) {
            parts.extend(d.spans.clone());
        }
        header.push(Line::from(parts));
    }
    header.push(divider());
    header.push(key_hints(view, w, filtering));
    true
}

fn setup_progress(title: &str, width: usize, t: RatatuiThemeTokens) -> Option<Line<'static>> {
    let (progress, name) = title.strip_prefix("setup ")?.split_once(" · ")?;
    let (step, count) = progress.split_once('/')?;
    let (step, count) = (step.parse::<usize>().ok()?, count.parse::<usize>().ok()?);
    if !(1..=10).contains(&count) || width < 28 {
        return None;
    }
    let question = match name {
        "Account" => "How would you like to connect?",
        "Default model" => "Which model should start new sessions?",
        "Reasoning" => "How much effort should it use?",
        "Speed" => "Compare usage for the same work.",
        "Permissions" => "When should OPPi ask before acting?",
        "Project memory" => "Use Hindsight for project notes?",
        "Appearance" => "Preview a theme for this terminal.",
        "Review" => "Review your choices before saving.",
        "Hindsight" => "Where should project memories live?",
        "Memory model" => "How should Hindsight process new notes?",
        "Saving memories" => "What should OPPi remember?",
        "Review memory" => "Review storage, processing and sharing.",
        _ => "Set up OPPi",
    };
    let mut spans = vec![Span::raw("  ")];
    let span_width = if width >= 64 { 3 } else { 1 };
    for i in 1..=count {
        spans.push(Span::styled(
            if i == step {
                format!("{:<span_width$}", "◆")
            } else {
                "━".repeat(span_width)
            },
            Style::new().fg(if i == step {
                t.orange
            } else if i < step {
                t.accent
            } else {
                t.border_muted
            }),
        ));
    }
    let room = width.saturating_sub(spans_cell_width(&spans) + 3);
    let label = if terminal_cell_width(question) > room {
        "Set up OPPi"
    } else {
        question
    };
    spans.push(Span::styled(
        format!("  {}", truncate_plain(label, room)),
        Style::new().fg(t.accent_soft).bold(),
    ));
    Some(Line::from(spans))
}

fn row_label(item: &RatatuiOverlayItem, strip: bool) -> &str {
    if strip && let Some((_, label)) = item.label.split_once(" › ") {
        return label;
    }
    &item.label
}

fn row_line(
    theme: RatatuiThemeTokens,
    item: &RatatuiOverlayItem,
    label: &str,
    selected: bool,
    label_width: usize,
    width: u16,
) -> Line<'static> {
    let base = if selected {
        theme.selected_style().bold()
    } else {
        theme.bg_style().fg(theme.fg)
    };
    let value = match item.value.as_str() {
        "enabled" => "On",
        "disabled" => "Off",
        value => value,
    };
    let value_color = match value {
        "On" | "Available" | "current" | "Connected" | "Selected" | "Recommended" | "shown"
        | "Active" => theme.green,
        "Off" | "Not set" | "Review" | "Install Hoppi" | "Set up" | "Connect" | "Confirm"
        | "Needs Hoppi" | "Set up Hindsight" | "Offline" | "Rate unverified" | "Long turns"
        | "hidden" => theme.yellow,
        _ if value.starts_with("1× plan") => theme.green,
        _ if value.contains("× plan") => theme.yellow,
        _ if selected => theme.accent,
        _ => theme.blue,
    };
    let available = usize::from(width).saturating_sub(4);
    let column = if value.is_empty() {
        available
    } else {
        label_width.min(available.saturating_sub(terminal_cell_width(value).min(available / 3) + 2))
    };
    let label = truncate_plain(label, column);
    let gap = column.saturating_sub(terminal_cell_width(&label)) + 2;
    let value_width = available.saturating_sub(column + 1);
    let value = if value.contains('▏') {
        input_window(value, value_width)
    } else {
        truncate_plain(value, value_width)
    };
    styled_line_with_fill(
        vec![
            (
                (if selected { "› " } else { "  " }).into(),
                base.fg(theme.accent),
            ),
            (
                label.clone(),
                if label.starts_with('/') && !selected {
                    base.fg(theme.accent)
                } else {
                    base
                },
            ),
            (" ".repeat(gap), base),
            (
                value,
                if label.starts_with('/') && !selected {
                    base.fg(theme.fg)
                } else {
                    base.fg(value_color)
                },
            ),
        ],
        width,
        selected.then_some(base),
    )
}

pub(super) fn input_window(value: &str, width: usize) -> String {
    let Some((left, right)) = value.split_once('▏') else {
        return truncate_plain(value, width);
    };
    let mut visible = left;
    let mut cells = terminal_cell_width(left);
    while !visible.is_empty() && cells + 1 > width {
        let ch = visible.chars().next().unwrap();
        visible = &visible[ch.len_utf8()..];
        cells = cells.saturating_sub(unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0));
    }
    format!(
        "{visible}▏{}",
        truncate_plain(right, width.saturating_sub(cells + 1))
    )
}

pub(super) fn section_bar(
    sections: &[SettingsOverlaySection],
    active: usize,
    width: usize,
    theme: RatatuiThemeTokens,
) -> Line<'static> {
    let labels = sections
        .iter()
        .enumerate()
        .map(|(i, section)| {
            let label = settings_section_display_label(&section.name);
            if i == active {
                format!("[{label}]")
            } else {
                label
            }
        })
        .collect::<Vec<_>>();
    let mut first = 0;
    let mut last = labels.len();
    let mut used = labels
        .iter()
        .map(|label| terminal_cell_width(label) + 2)
        .sum::<usize>();
    while used > width && last - first > 1 {
        if active - first > last - 1 - active {
            used -= terminal_cell_width(&labels[first]) + 2;
            first += 1;
        } else {
            last -= 1;
            used -= terminal_cell_width(&labels[last]) + 2;
        }
    }
    let mut spans = vec![Span::raw(" ")];
    for (i, label) in labels.into_iter().enumerate().take(last).skip(first) {
        let style = if i == active {
            theme.selected_style().fg(theme.accent).bold()
        } else {
            Style::new().fg(theme.fg)
        };
        if i != first {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(label, style));
    }
    Line::from(spans)
}

fn key_hints(view: &RatatuiViewModel, width: usize, filtering: bool) -> Line<'static> {
    let title = view.overlay_title.as_str();
    let theme = view.theme;
    let hints = match title {
        t if t.contains("login › save a key") && width >= 62 => {
            "↑↓ select  Type to search  Tab name key  Enter save  Esc back"
        }
        t if t.contains("login › save a key") => "↑↓ pick  Tab name key  Enter  Esc",
        t if (t.starts_with("login") && !t.contains("external options"))
            || t.starts_with("Claude › cloud") =>
        {
            "↑↓ select  Type to search  Enter choose  Esc back"
        }
        "settings" | "help" if filtering => "↑↓ select  Type to search  Enter open  Esc clear",
        "settings" => "←/→ sections  ↑/↓ settings  Type to search  Enter/Space open  Esc close",
        "help" => "←/→ sections  ↑/↓ select  Type to search  Enter use  Esc close",
        t if t.starts_with("edit ›") => "Enter save  Esc cancel",
        t if t.starts_with("confirm ›") => "↑↓ select  Enter choose  Esc cancel",
        t if t.starts_with("setup 1/") => "↑↓ choose  Enter select  Esc skip",
        t if t.starts_with("setup") && (t.ends_with("Review") || t.ends_with("Review memory")) => {
            "↑↓ choose  Enter select  Esc back"
        }
        t if t.starts_with("setup") => "↑↓ select  Enter next  Esc back",
        t if t.starts_with("main model") && view.can_refresh_models && width >= 70 => {
            "↑↓ select  Type to search  Tab scope  Shift+Tab refresh  Enter  Esc"
        }
        t if t.starts_with("main model") && view.can_refresh_models && width >= 41 => {
            "↑↓ pick  Shift+Tab refresh  Enter  Esc"
        }
        t if t.starts_with("main model") => {
            "↑↓ select  Type to search  Tab scope  Enter apply  Esc back"
        }
        t if t.starts_with("effort") => "←→ select  A recommended  Enter apply  Esc back",
        t if t.ends_with("theme") => "↑↓ preview  Enter/Space apply  Esc back",
        t if t.starts_with("sessions") => "↑↓ select  Type to search  Enter resume  Esc back",
        _ => "↑↓ select  Enter/Space change  Esc back",
    };
    let hints = if terminal_cell_width(hints) + 2 <= width {
        hints
    } else if title == "settings" || title == "help" {
        if filtering {
            "↑↓ select  Enter use  Esc clear"
        } else if width >= 45 {
            "←→ tabs  ↑↓ move  Type to search  Enter  Esc"
        } else {
            "←→ tabs  Type to search  Esc"
        }
    } else if title.starts_with("confirm") {
        "Enter choose  Esc cancel"
    } else if title.starts_with("setup 1/") {
        "↑↓ pick  Enter use  Esc skip"
    } else if title.starts_with("setup") {
        "↑↓ pick  Enter use  Esc back"
    } else if width >= 32 {
        "↑↓ move  Enter apply  Esc back"
    } else {
        "↑↓  Enter  Esc"
    };
    key_line(hints, theme)
}

pub(super) fn key_line(hints: &'static str, theme: RatatuiThemeTokens) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (i, hint) in hints.split("  ").enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        let (key, action) = hint.split_once(' ').unwrap_or((hint, ""));
        spans.push(Span::styled(key, Style::new().fg(theme.accent).bold()));
        if !action.is_empty() {
            spans.push(Span::styled(
                format!(" {action}"),
                Style::new().fg(theme.fg),
            ));
        }
    }
    Line::from(spans)
}
