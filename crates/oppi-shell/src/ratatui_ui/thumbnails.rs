//! Two square pixels per character cell. These rows scroll and clip just like text.
use super::*;

pub(super) fn lines(
    images: &[images::Thumbnail],
    width: usize,
    rows: usize,
    theme: RatatuiThemeTokens,
    settings: &ImageSettings,
    draft: bool,
) -> Vec<Vec<Span<'static>>> {
    if images.is_empty() || width == 0 || rows == 0 {
        return Vec::new();
    }
    let base = if draft {
        Style::new()
    } else {
        RatatuiRowKind::User.body_style(theme)
    };
    let accent = base.fg(theme.accent_soft).bold();
    let dim = base.fg(theme.fg_muted);
    let count = images.len();
    let columns = width.saturating_sub((count - 1) * 2) / count;
    if !settings.show_images || theme.plain || rows < 4 || columns < 9 {
        let names = images
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(" · ");
        let label = if count == 1 {
            "1 image".to_string()
        } else {
            format!("{count} images")
        };
        return vec![vec![Span::styled(
            truncate_plain(&format!("▧ {label} · {names}"), width),
            accent,
        )]];
    }
    let mut lines = vec![vec![]; rows];
    let mut used = 0;
    for (i, thumb) in images.iter().enumerate() {
        let image_width = columns.min(settings.image_width_cells as usize).max(1);
        let size = format!("{} × {}", thumb.width, thumb.height);
        let ratio = thumb.width.max(1) as f64 / thumb.height.max(1) as f64;
        let w = (((rows - 1) as f64 * 2.0 * ratio).round() as usize).clamp(1, image_width);
        let h = ((w as f64 / ratio / 2.0).round() as usize).clamp(1, rows - 1);
        let side = count == 1 && columns >= w + 23 && h >= 4;
        let offset = i * (columns + 2);
        let mut push = |row: usize, col: usize, spans: Vec<Span<'static>>| {
            let line = &mut lines[row];
            let space = (offset + col).saturating_sub(spans_cell_width(line));
            if space > 0 {
                line.push(Span::styled(" ".repeat(space), base));
            }
            line.extend(spans);
            used = used.max(row + 1);
        };
        let Some(pixels) = &thumb.pixels else {
            push(
                0,
                0,
                vec![Span::styled(
                    truncate_plain(&format!("▧ {}", thumb.name), columns),
                    accent,
                )],
            );
            continue;
        };
        let pixels = image::imageops::thumbnail(pixels.as_ref(), w as u32, h as u32 * 2);
        for y in 0..h {
            let spans = (0..w as u32)
                .map(|x| {
                    let color = |dy| {
                        let [r, g, b] = pixels.get_pixel(x, y as u32 * 2 + dy).0;
                        rgb(r, g, b)
                    };
                    Span::styled("▀", Style::new().fg(color(0)).bg(color(1)))
                })
                .collect();
            push(y, 0, spans);
        }
        if side {
            let col = w + 2;
            let row = (h - 2) / 2;
            push(
                row,
                col,
                vec![Span::styled(
                    truncate_plain(&thumb.name, columns - col),
                    accent,
                )],
            );
            push(row + 1, col, vec![Span::styled(size, dim)]);
        } else {
            let label = if count > 1 {
                format!("{}  {}", i + 1, thumb.name)
            } else {
                format!("{}  ·  {size}", thumb.name)
            };
            push(
                h,
                0,
                vec![Span::styled(truncate_plain(&label, columns), accent)],
            );
        }
    }
    lines.truncate(used);
    lines
}

pub(crate) fn fallback(
    session: &ShellSession,
    images: &[images::Thumbnail],
    width: usize,
    rows: usize,
) -> Vec<String> {
    let mut theme = ratatui_theme_tokens_for_shell(&session.theme, session.loaded_theme.as_ref());
    theme.plain |= !ansi_enabled();
    lines(images, width, rows, theme, &session.image_settings, true)
        .into_iter()
        .map(|line| {
            let mut out = String::new();
            for span in line {
                if let (Some(Color::Rgb(r, g, b)), Some(Color::Rgb(x, y, z))) =
                    (span.style.fg, span.style.bg)
                {
                    use std::fmt::Write as _;
                    let _ = write!(out, "\x1b[38;2;{r};{g};{b};48;2;{x};{y};{z}m▀\x1b[0m");
                } else {
                    out.push_str(&span.content);
                }
            }
            out
        })
        .collect()
}
