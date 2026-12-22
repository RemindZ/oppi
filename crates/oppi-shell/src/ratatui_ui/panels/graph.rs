//! Project the Hindsight map directly into terminal cells. Braille subcells
//! give curves four vertical samples per row without needing graphic escapes.
use super::*;
use crate::ratatui_ui::intro::tint;
use crate::tui::panels::graph::{Map, Point};

#[derive(Clone, Copy)]
struct Ink {
    bits: u8,
    priority: u8,
    color: Color,
}
struct FieldMap {
    area: Rect,
    cells: Vec<Ink>,
}
type Position = (f32, f32);
impl FieldMap {
    fn new(area: Rect) -> Self {
        Self {
            area,
            cells: vec![
                Ink {
                    bits: 0,
                    priority: 0,
                    color: Color::Reset
                };
                usize::from(area.width) * usize::from(area.height)
            ],
        }
    }
    fn at(&self, [x, y, _]: [f32; 3]) -> Position {
        (
            f32::from(self.area.width - 1) * (0.5 + x * 0.455),
            f32::from(self.area.height - 1) * (0.5 + y * 0.46),
        )
    }
    fn dot(&mut self, (x, y): Position, color: Color, priority: u8) {
        let px = (x * 2. + 1.).floor() as i32;
        let py = (y * 4. + 2.).floor() as i32;
        if px < 0
            || py < 0
            || px >= i32::from(self.area.width) * 2
            || py >= i32::from(self.area.height) * 4
        {
            return;
        }
        let (px, py) = (px as usize, py as usize);
        let cell = &mut self.cells[py / 4 * usize::from(self.area.width) + px / 2];
        if priority > cell.priority {
            cell.bits = 0;
        }
        if priority >= cell.priority {
            cell.bits |= [[1, 8], [2, 16], [4, 32], [64, 128]][py % 4][px % 2];
            cell.priority = priority;
            cell.color = color;
        }
    }
    fn arc(&mut self, (x, y): Position, (u, v): Position, color: Color, bright: bool) {
        let (dx, dy) = (u - x, v - y);
        let steps = (dx * 2.).abs().max((dy * 4.).abs()).ceil().max(1.) as usize;
        for i in 1..steps {
            if !bright && i % 3 != 0 {
                continue;
            }
            let t = i as f32 / steps as f32;
            let bend = t * (1. - t) * 0.24;
            self.dot(
                (x + dx * t - dy * bend * 2., y + dy * t + dx * bend / 2.),
                color,
                if bright { 3 } else { 2 },
            );
        }
    }
    fn guide(&mut self, map: &Map, t: RatatuiThemeTokens) {
        // Two fine, inclined great circles. They share the note projection,
        // providing a depth cue even when there are no links in the bank.
        for axis in [false, true] {
            for i in 0..105 {
                let (s, c) = (std::f32::consts::TAU * i as f32 / 105.).sin_cos();
                let p = if axis {
                    [c * 0.5 - s * 0.3, c * 0.22 + s * 0.94, c * 0.83]
                } else {
                    [s * 0.94, c * 0.34 + s * 0.18, c * 0.90 - s * 0.1]
                };
                let pos = map.camera.project(p);
                self.dot(self.at(pos), tint(t.bg, t.accent, 0.19 + pos[2] * 0.095), 1);
            }
        }
    }
    fn paint(&self, frame: &mut ratatui::Frame<'_>) {
        let buffer = frame.buffer_mut();
        let width = usize::from(self.area.width);
        for (i, dot) in self
            .cells
            .iter()
            .enumerate()
            .filter(|(_, dot)| dot.bits != 0)
        {
            let ch = char::from_u32(0x2800 + u32::from(dot.bits)).unwrap();
            buffer[(
                self.area.x + (i % width) as u16,
                self.area.y + (i / width) as u16,
            )]
                .set_char(ch)
                .set_fg(dot.color);
        }
    }
}
fn tone(p: &Point, t: RatatuiThemeTokens) -> Color {
    if p.pinned {
        return t.orange;
    }
    match p.layer.as_str() {
        "episodic" | "experience" => t.purple,
        "buffer" => t.green,
        "trace" => t.blue,
        _ => t.accent,
    }
}
fn diagram(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    visible: &[usize],
    map: &Map,
    active: usize,
    t: RatatuiThemeTokens,
) {
    let mut field = FieldMap::new(area);
    let mut positions = vec![None; map.points.len()];
    let mut adjacent = vec![false; map.points.len()];
    let mut order = visible.to_vec();
    for &i in &order {
        let point = map.projected(i);
        positions[i] = Some((field.at(point), point[2]));
    }
    if order.len() > 1 {
        field.guide(map, t);
    }
    let mut dim = vec![0; map.points.len()];
    for edge in &map.links {
        if !map.camera.temporal && edge.kind == "temporal" {
            continue;
        }
        let (Some((a, z)), Some((b, u))) = (positions[edge.a], positions[edge.b]) else {
            continue;
        };
        let bright = if let Some(index) = edge.other(active) {
            adjacent[index] = true;
            true
        } else {
            if dim[edge.a] >= 2 && dim[edge.b] >= 2 {
                continue;
            }
            dim[edge.a] += 1;
            dim[edge.b] += 1;
            false
        };
        let ink = match edge.kind.as_str() {
            "entity" => t.orange,
            "semantic" => t.accent,
            _ => t.purple,
        };
        field.arc(
            a,
            b,
            tint(t.bg, ink, if bright { 0.72 + (z + u) * 0.09 } else { 0.26 }),
            bright,
        );
    }
    field.paint(frame);
    order.sort_by(|&a, &b| {
        (b == active)
            .cmp(&(a == active))
            .then_with(|| adjacent[b].cmp(&adjacent[a]))
            .then_with(|| positions[b].unwrap().1.total_cmp(&positions[a].unwrap().1))
    });
    // Resolve marker crossings in depth order. Captions get a stable
    // priority of their own so crossing in depth can't reshuffle them.
    let mut occupied = vec![vec![false; area.width as usize]; area.height as usize];
    let buffer = frame.buffer_mut();
    let mut marked = vec![None; map.points.len()];
    for &i in &order {
        let ((px, py), z) = positions[i].unwrap();
        let x = (px.round() as usize).clamp(1, usize::from(area.width) - 2);
        let y = (py.round() as usize).clamp(1, usize::from(area.height) - 2);
        let row = &mut occupied[y];
        if row[x] {
            continue;
        }
        let current = i == active;
        let node = &map.points[i];
        let (glyph, start) = if current {
            ("◖●◗", x - 1)
        } else if node.pinned {
            ("◆", x)
        } else if z < -0.3 {
            ("∘", x)
        } else if z > 0.3 {
            ("◉", x)
        } else {
            ("●", x)
        };
        row[start.saturating_sub(1)
            ..=(x + if current { 2 } else { 1 }).min(usize::from(area.width) - 1)]
            .fill(true);
        let color = if current {
            t.fg
        } else {
            tint(t.bg, tone(node, t), 0.83 + z * 0.17)
        };
        buffer.set_string(
            area.x + start as u16,
            area.y + y as u16,
            glyph,
            t.bg_style().fg(color).bold(),
        );
        marked[i] = Some((x, y));
    }
    order.sort_by_key(|&i| (i != active, !adjacent[i], !map.points[i].pinned, i));
    let mut owners = std::collections::BTreeSet::new();
    let mut remaining = (usize::from(area.width) * usize::from(area.height) / 94).clamp(3, 14);
    for i in order {
        if remaining == 0 {
            break;
        }
        let node = &map.points[i];
        let current = i == active;
        let text = truncate_plain(
            &node.caption,
            if current {
                20
            } else if area.width >= 64 {
                15
            } else {
                11
            },
        );
        // Claim repeated titles before checking visibility. Otherwise a
        // collision can transfer the same text to a distant note for a frame.
        if text.is_empty() || !owners.insert(text.clone()) {
            continue;
        }
        let Some((x, y)) = marked[i] else { continue };
        let width = terminal_cell_width(&text) + 2;
        // Anchor to the note's original hemisphere. A crowded label can
        // clear the way and return, but never flip to a different side.
        let u = x
            .saturating_sub(width / 2)
            .min((area.width as usize).saturating_sub(width));
        let v = if node.label_above() { y - 1 } else { y + 1 };
        if u + width <= area.width as usize
            && (current || !occupied[v][u..u + width].contains(&true))
        {
            occupied[v][u..u + width].fill(true);
            let ink = if current {
                t.selected_style().fg(t.accent).bold()
            } else if adjacent[i] {
                t.bg_style().fg(t.fg)
            } else {
                t.bg_style().fg(t.fg_muted)
            };
            buffer.set_string(
                area.x + u as u16,
                area.y + v as u16,
                format!(" {text} "),
                ink,
            );
            remaining -= 1;
        }
    }
}
fn inspect(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    panel: &Panel,
    map: &Map,
    active: usize,
    t: RatatuiThemeTokens,
) {
    let node = &map.points[active];
    let row = &panel.rows[active];
    let base = t.bg_style();
    let width = usize::from(area.width).saturating_sub(3);
    let mut spans = vec![Span::styled(
        format!(
            "  {}",
            match node.layer.as_str() {
                "semantic" => "Knowledge",
                "trace" => "Trace",
                "episodic" | "experience" => "Experience",
                "buffer" => "Recent",
                "world" => "Fact",
                "observation" => "Observation",
                other => other,
            }
        ),
        base.fg(tone(node, t)).bold(),
    )];
    if node.pinned {
        spans.push(Span::styled("  ◆ Pinned", base.fg(t.orange).bold()));
    }
    if let Some(rank) = node.rank {
        spans.push(Span::styled(format!("  Recall #{rank}"), base.fg(t.green)));
    }
    let mut lines = vec![Line::from(spans)];
    let height = usize::from(area.height);
    if height >= 10 {
        lines.push(Line::raw(""))
    }
    let body = wrap_plain(&ws::excerpt(&row.value, 1400), width);
    let limit = if height < 10 {
        height.saturating_sub(1)
    } else {
        (height / 3).max(3)
    };
    for (i, s) in body.iter().take(limit).enumerate() {
        let text = if i + 1 == limit && body.len() > limit {
            format!("{}…", truncate_plain(s, width - 1))
        } else {
            s.clone()
        };
        lines.push(Line::styled(format!("  {text}"), base.fg(t.fg).bold()));
    }
    if !node.tags.is_empty() {
        if height >= 12 {
            lines.push(Line::raw(""))
        }
        lines.push(Line::styled(
            format!("  {}", truncate_plain(&node.tags, width)),
            base.fg(t.accent),
        ));
    }
    if lines.len() + 3 < height {
        let mut related = map
            .links
            .iter()
            .filter(|edge| map.camera.temporal || edge.kind != "temporal")
            .filter_map(|edge| Some((edge.other(active)?, &edge.label)))
            .filter(|(i, _)| panel.visible.contains(i))
            .collect::<Vec<_>>();
        related.sort_by_key(|(i, _)| *i);
        lines.push(Line::raw(""));
        lines.push(Line::styled(
            format!("  Connected notes  {}", related.len()),
            base.fg(t.fg_muted).bold(),
        ));
        let available = height.saturating_sub(lines.len());
        let shown = if related.len() > available {
            available.saturating_sub(1)
        } else {
            related.len()
        };
        let extra = related.len().saturating_sub(shown);
        for (i, name) in related.into_iter().take(shown) {
            let tag = truncate_plain(&ws::excerpt(name, 44), 10);
            let budget = width.saturating_sub(terminal_cell_width(&tag) + 4);
            lines.push(Line::from(vec![
                Span::styled(format!("  • {tag}  "), base.fg(tone(&map.points[i], t))),
                Span::styled(
                    truncate_plain(&ws::excerpt(&panel.rows[i].value, 120), budget),
                    base.fg(t.fg),
                ),
            ]));
        }
        if extra > 0 {
            lines.push(Line::styled(
                format!("  + {extra} more"),
                base.fg(t.fg_muted),
            ));
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}
pub(super) fn render(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    p: &Panel,
    map: &Map,
    t: RatatuiThemeTokens,
    error: Option<&str>,
) {
    let active = p.visible[p.selected];
    let base = t.bg_style();
    let mut header = vec![
        Span::styled(" 3D ", t.selected_style().fg(t.accent).bold()),
        Span::styled(
            format!(
                "  Orbit {:03}°  Tilt {:+}°  ",
                map.camera.yaw, map.camera.pitch
            ),
            base.fg(t.fg_muted),
        ),
    ];
    if area.width >= 80 {
        header.push(Span::styled(
            format!(
                "{} {}   ",
                p.visible.len(),
                if p.visible.len() == 1 {
                    "note"
                } else {
                    "notes"
                }
            ),
            base.fg(t.fg),
        ));
    }
    if area.width >= 100 && map.links.iter().any(|e| e.kind == "temporal") {
        header.push(Span::styled(
            if map.camera.temporal {
                "Time links on   "
            } else {
                "Time links off   "
            },
            base.fg(if map.camera.temporal {
                t.purple
            } else {
                t.fg_muted
            }),
        ));
    }
    let prior = header.iter().map(Span::width).sum::<usize>();
    let size = usize::from(area.width).saturating_sub(prior + 2);
    header.push(if p.query.is_empty() {
        Span::styled("Type to filter", base.fg(t.fg_muted))
    } else {
        Span::styled(
            overlay::input_window(&format!("{}▏", p.query), size),
            base.fg(t.accent).bold(),
        )
    });
    frame.render_widget(
        Paragraph::new(Line::from(header)),
        Rect::new(area.x + 1, area.y, area.width - 1, 1),
    );
    let note = error.or_else(|| (!p.notice.is_empty()).then_some(p.notice.as_str()));
    let body = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height - 2 - u16::from(note.is_some()),
    );
    let (graph, description) = if area.width >= 78 {
        let width = (area.width * 3 / 8).clamp(30, 46);
        let x = area.right() - width;
        frame.render_widget(
            Block::default()
                .borders(Borders::LEFT)
                .border_style(base.fg(t.border_muted)),
            Rect::new(x, body.y, width, body.height),
        );
        (
            Rect::new(body.x + 1, body.y, area.width - width - 2, body.height),
            Rect::new(x + 1, body.y + 1, width - 1, body.height - 1),
        )
    } else {
        let h = (body.height / 3).clamp(3, 5);
        (
            Rect::new(body.x + 1, body.y, body.width - 2, body.height - h),
            Rect::new(body.x, body.bottom() - h, body.width, h),
        )
    };
    diagram(frame, graph, &p.visible, map, active, t);
    inspect(frame, description, p, map, active, t);
    if let Some(text) = note {
        frame.render_widget(
            Paragraph::new(Line::styled(
                format!(" {}", ws::clean_text(text)),
                base.fg(if error.is_some() { t.red } else { t.green }),
            )),
            Rect::new(area.x, body.bottom(), area.width, 1),
        );
    }
    let hint = if area.width >= 106 && map.links.iter().any(|e| e.kind == "temporal") {
        "↑↓ select  ←→ orbit  PgUp/PgDn tilt  Home reset  Tab list  Shift+Tab time links  Enter open  Esc back"
    } else if area.width >= 93 {
        "↑↓ select  ←→ orbit  PgUp/PgDn tilt  Home reset  Tab list  Enter open  F5 refresh  Esc back"
    } else if area.width >= 70 {
        "↑↓ select  ←→ orbit  PgUp/PgDn tilt  Tab list  Enter open  Esc back"
    } else {
        "↑↓ select  ←→ orbit  Tab list  Enter open  Esc"
    };
    frame.render_widget(
        Paragraph::new(overlay::key_line(hint, t)),
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_map() -> Map {
        let records = (0..15)
            .map(|i| serde_json::json!({"id":i.to_string(), "content":format!("Note{i:02}")}))
            .collect::<Vec<_>>();
        Map::new(&records, &serde_json::Value::Null)
    }

    fn orbit_frames(mut map: Map, mut check: impl FnMut(&Map, &FieldMap, &[String])) {
        let visible = (0..map.points.len()).collect::<Vec<_>>();
        let area = Rect::new(0, 0, 76, 26);
        let field = FieldMap::new(area);
        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        for pitch in [-30, 0, 30] {
            for yaw in (0..360).step_by(15) {
                map.camera.yaw = yaw;
                map.camera.pitch = pitch;
                terminal
                    .draw(|frame| {
                        diagram(frame, area, &visible, &map, 0, RatatuiThemeTokens::dark())
                    })
                    .unwrap();
                let buf = terminal.backend().buffer();
                let lines = (0..area.height)
                    .map(|row| {
                        (0..area.width)
                            .map(|col| buf[(col, row)].symbol())
                            .collect::<String>()
                    })
                    .collect::<Vec<_>>();
                check(&map, &field, &lines);
            }
        }
    }

    #[test]
    fn memory_orbit_keeps_captions_on_the_same_side_of_their_dots() {
        let map = sample_map();
        let mut sides = vec![None; map.points.len()];
        let mut tracked = 0;
        orbit_frames(map, |map, field, lines| {
            for (i, node) in map.points.iter().enumerate() {
                let name = &node.caption;
                let row = lines.iter().position(|line| line.contains(name));
                if i == 0 {
                    assert!(row.is_some(), "selected title hidden at {:?}", map.camera);
                }
                if let Some(row) = row {
                    let (_, y) = field.at(map.projected(i));
                    let side = row as i16 - y.round() as i16;
                    assert_eq!(
                        *sides[i].get_or_insert(side),
                        side,
                        "{name} at {:?}",
                        map.camera
                    );
                    tracked += 1;
                }
            }
        });
        assert!(
            tracked >= 72 * 6,
            "only {tracked} visible labels over 72 frames"
        );
        assert!(sides.iter().all(Option::is_some));
    }

    #[test]
    fn memory_orbit_keeps_one_owner_for_duplicate_titles_during_crossings() {
        let mut map = sample_map();
        for point in &mut map.points[1..] {
            point.caption = "Order cards".into();
        }
        let mut seen = 0;
        orbit_frames(map, |map, field, lines| {
            let (x, y) = field.at(map.projected(1));
            let offset = if map.points[1].label_above() { -1 } else { 1 };
            for (row, line) in lines.iter().enumerate() {
                if let Some(pos) = line.find("Order cards") {
                    let center = line[..pos].chars().count() + "Order cards".len() / 2;
                    assert_eq!(
                        row as i16,
                        y.round() as i16 + offset,
                        "title moved to another note at {:?}",
                        map.camera
                    );
                    assert!(center.abs_diff(x.round() as usize) <= 6);
                    seen += 1;
                }
            }
        });
        assert!(
            seen > 12,
            "duplicate titles should still have a visible owner"
        );
    }
}
