//! Small, streaming-friendly terminal renderer. Detect block types before
//! wrapping, so continuation lines never turn prose into deletions or headings.
//! The saved transcript, copy action and exports keep their original Markdown.
use super::*;

type Fragments = Vec<Span<'static>>;

fn span(text: &str, style: Style) -> Span<'static> {
    Span::styled(text.to_owned(), style)
}
fn inline(mut text: &str, base: Style, t: RatatuiThemeTokens) -> Fragments {
    let mut parts = Vec::new();
    let code = base.fg(t.accent_soft).bg(if t.plain {
        Color::Reset
    } else {
        t.bg_custom_msg
    });
    while let Some(at) = text.find(['`', '*']) {
        if at > 0 {
            parts.push(span(&text[..at], base));
        }
        text = &text[at..];
        let (tag, style) = if text.starts_with('`') {
            ("`", code)
        } else if text.starts_with("**") {
            ("**", base.bold())
        } else {
            // A lone star can be a glob or an operator.
            let take = text[1..]
                .find(['`', '*'])
                .map(|n| n + 1)
                .unwrap_or(text.len());
            parts.push(span(&text[..take], base));
            text = &text[take..];
            continue;
        };
        let rest = &text[tag.len()..];
        if let Some(end) = rest.find(tag) {
            if end > 0 && !rest[..end].trim().is_empty() {
                parts.push(span(&rest[..end], style));
            } else {
                parts.push(span(&text[..tag.len() * 2 + end], base));
            }
            text = &rest[end + tag.len()..];
        } else {
            // A partial streamed delimiter must not swallow any text.
            parts.push(span(text, base));
            text = "";
            break;
        }
    }
    if !text.is_empty() || parts.is_empty() {
        parts.push(span(text, base));
    }
    parts
}

fn diff(raw: &str, t: RatatuiThemeTokens) -> Color {
    if raw.starts_with("@@") {
        t.purple
    } else if raw.starts_with("+++ ") || raw.starts_with("--- ") || raw.starts_with("diff --git") {
        t.blue
    } else if raw.starts_with('+') {
        t.green
    } else if raw.starts_with('-') {
        t.red
    } else {
        t.fg_muted
    }
}

pub(super) fn fragments(kind: RatatuiRowKind, raw: &str, t: RatatuiThemeTokens) -> Fragments {
    let base = kind.body_style(t);
    if kind == RatatuiRowKind::Diff {
        return vec![span(raw, base.fg(diff(raw, t)))];
    }
    if kind != RatatuiRowKind::Assistant {
        return vec![span(raw, base)];
    }
    let body = raw.trim_start();
    let count = body.bytes().take_while(|c| *c == b'#').count();
    if (1..=6).contains(&count) && body[count..].starts_with(' ') {
        return inline(body[count..].trim_start(), base.fg(t.accent_soft).bold(), t);
    }
    for (marker, bullet, color) in [
        ("- [x] ", "✓ ", t.green),
        ("- [X] ", "✓ ", t.green),
        ("- [ ] ", "○ ", t.yellow),
        ("- ", "• ", t.accent),
        ("* ", "• ", t.accent),
        ("+ ", "• ", t.accent),
        ("> ", "│ ", t.purple),
    ] {
        if let Some(tail) = body.strip_prefix(marker) {
            let mut parts = vec![Span::styled(
                format!("{}{bullet}", &raw[..raw.len() - body.len()]),
                base.fg(color).bold(),
            )];
            parts.extend(inline(
                tail,
                if marker == "> " {
                    base.fg(t.fg_muted)
                } else {
                    base
                },
                t,
            ));
            return parts;
        }
    }
    let length = body.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&length) && body[length..].starts_with(". ") {
        let at = raw.len() - body.len() + length + 2;
        let mut parts = vec![span(&raw[..at], base.fg(t.accent).bold())];
        parts.extend(inline(&raw[at..], base, t));
        return parts;
    }
    inline(raw, base, t)
}

/// Divide styled fragments at the same byte offsets as our text wrapping.
/// A span may cross any number of rows. Never split the bytes of a scalar.
fn wrap(parts: Fragments, width: usize) -> Vec<Fragments> {
    if spans_cell_width(&parts) <= width {
        return vec![parts];
    }
    let joined = parts.iter().map(|s| s.content.as_ref()).collect::<String>();
    let mut at = 0;
    let mut idx = 0;
    let mut lines = vec![];
    for chunk in wrap_plain(&joined, width) {
        let mut spans = vec![];
        let mut remaining = chunk.len();
        while remaining > 0 && idx < parts.len() {
            let part = &parts[idx];
            let end = (at + remaining).min(part.content.len());
            if end > at {
                spans.push(span(&part.content[at..end], part.style));
            }
            remaining -= end - at;
            if end == part.content.len() {
                idx += 1;
                at = 0;
            } else {
                at = end;
            }
        }
        lines.push(spans);
    }
    lines
}

fn code(raw: &str, language: &str, t: RatatuiThemeTokens) -> Fragments {
    let base = Style::new().fg(t.fg);
    if matches!(language, "diff" | "patch") {
        return vec![span(raw, base.fg(diff(raw, t)))];
    }
    if raw.len() > 4096 || matches!(language, "text" | "txt" | "plain" | "") {
        return vec![span(raw, base)];
    }
    let mut body = raw;
    let mut parts = Vec::new();

    let mut i = 0;
    while i < body.len() {
        let rest = &body[i..];
        let c = rest.chars().next().unwrap();
        let (len, fg) = if rest.starts_with("//")
            || rest.starts_with('#')
                && matches!(language, "py" | "python" | "sh" | "bash" | "yaml" | "toml")
        {
            (rest.len(), t.fg_muted)
        } else if matches!(c, '"' | '\'' | '`') {
            let mut escaped = false;
            let mut end = rest.len();
            for (j, ch) in rest.char_indices().skip(1) {
                if !escaped && ch == c {
                    end = j + ch.len_utf8();
                    break;
                }
                escaped = !escaped && ch == '\\';
            }
            (end, t.green)
        } else if c.is_alphanumeric() || c == '_' {
            let end = rest
                .find(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                .unwrap_or(rest.len());
            let token = &rest[..end];
            let fg = match token {
                "const" | "var" | "let" | "fn" | "async" | "await" | "pub" | "def" | "function"
                | "class" | "for" | "while" | "loop" | "return" | "match" | "if" | "else"
                | "from" | "use" | "import" | "export" | "type" | "in" | "as" | "mut" | "enum"
                | "struct" => t.purple,
                "true" | "false" | "null" | "None" | "nil" | "undefined" => t.orange,
                _ if c.is_ascii_digit() => t.orange,
                _ if rest[end..].starts_with('(') => t.blue,
                _ => {
                    i += end;
                    continue;
                }
            };
            (end, fg)
        } else {
            i += c.len_utf8();
            continue;
        };
        if i > 0 {
            parts.push(span(&body[..i], base));
        }
        parts.push(span(&rest[..len], base.fg(fg)));
        body = &rest[len..];
        i = 0;
    }
    if !body.is_empty() {
        parts.push(span(body, base));
    }
    parts
}

pub(super) fn lines(
    kind: RatatuiRowKind,
    text: &str,
    width: usize,
    t: RatatuiThemeTokens,
) -> Vec<Fragments> {
    let mut result = Vec::new();
    let mut fence: Option<(String, String)> = None;
    let clean = workspace::clean_text(text).replace('\t', "    ");
    for raw in clean.split('\n') {
        let start = raw.trim_start();
        if let Some((token, language)) = &fence {
            if start.starts_with(token.as_str())
                && start[token.len()..]
                    .trim()
                    .chars()
                    .all(|c| token.starts_with(c))
            {
                fence = None;
                continue;
            }
            let left = if width >= 4 { "│ " } else { "" };
            let rows = wrap(
                code(raw, language, t),
                width.saturating_sub(left.chars().count()).max(1),
            );
            for parts in rows {
                let base = Style::new().bg(if t.plain {
                    Color::Reset
                } else {
                    t.bg_custom_msg
                });
                let mut row = vec![span(left, base.fg(t.accent_dim))];
                row.extend(
                    parts
                        .into_iter()
                        .map(|s| s.bg(base.bg.unwrap_or(Color::Reset))),
                );
                if !t.plain {
                    let space = width.saturating_sub(spans_cell_width(&row));
                    row.push(Span::styled(" ".repeat(space), base));
                }
                result.push(row);
            }
            continue;
        }
        if kind == RatatuiRowKind::Assistant
            && (start.starts_with("```") || start.starts_with("~~~"))
        {
            let token = start
                .chars()
                .take_while(|c| start.starts_with(*c))
                .collect::<String>();
            let info = start[token.len()..].trim();
            let lang = info
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            // Inline fences with matching delimiters on this line are literal.
            if !info.contains(&token) {
                let name = if info.is_empty() { "code" } else { info };
                let title = truncate_plain(&format!("╭─ {name} "), width);
                result.push(vec![
                    Span::styled(title.clone(), Style::new().fg(t.accent).bold()),
                    Span::styled(
                        "─".repeat(width.saturating_sub(terminal_cell_width(&title))),
                        Style::new().fg(t.border_muted),
                    ),
                ]);
                fence = Some((token, lang));
                continue;
            }
        }
        if raw.len() > 32768 {
            result.extend(wrap(vec![span(raw, kind.body_style(t))], width));
        } else {
            result.extend(wrap(fragments(kind, raw, t), width));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn underline_markers_and_unclosed_input_are_literal() {
        let t = RatatuiThemeTokens::dark();
        for input in [
            "unterminated `a",
            "2 * 3 = 6",
            "src/any_name.rs",
            "Checking **bold",
            "**",
            "  -34",
            "<script>",
            "../foo/*.rs",
        ] {
            let actual = fragments(RatatuiRowKind::Assistant, input, t);
            assert_eq!(Line::from(actual).to_string(), input);
        }
        let raw = "- **sample** `x`";
        assert_eq!(
            Line::from(fragments(RatatuiRowKind::User, raw, t)).to_string(),
            raw
        );
    }
    #[test]
    fn fences_keep_unicode_and_syntax_in_wrapped_code() {
        let t = RatatuiThemeTokens::dark();
        for width in [6, 12, 26, 72] {
            let text = "~~~ts\nconst price = '€ 4,25'; // Français 👩‍💻\n~~~\n- Test **output**";
            let rows = lines(RatatuiRowKind::Assistant, text, width, t);
            for row in &rows {
                assert!(spans_cell_width(row) <= width, "{row:?}");
            }
            let value = rows
                .into_iter()
                .map(|row| Line::from(row).to_string())
                .collect::<String>();
            assert!(value.contains("👩‍💻"));
            assert!(value.contains("€"));
            assert!(!value.contains("**"));
            assert!(!value.contains("~~~"));
        }
    }
}
