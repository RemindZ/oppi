//! The idle screen uses only local workspace data. It never consults a model,
//! starts Git or loads message bodies. Hide it as soon as the user starts work.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Home {
    project: String,
    branch: Option<String>,
    named: Vec<(String, String)>,
    skills: usize,
    memory: Option<String>,
    folder_key: String,
    thread_key: String,
}

fn branch(cwd: &Path) -> Option<String> {
    // Don't follow gitdir pointers, project symlinks or read unbounded files.
    for dir in cwd.ancestors() {
        let git = dir.join(".git");
        let Ok(meta) = git.symlink_metadata() else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return None;
        }
        let head = git.join("HEAD");
        let meta = head.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() > 2048 {
            return None;
        }
        let mut line = String::new();
        std::io::Read::read_to_string(
            &mut std::io::Read::take(fs::File::open(head).ok()?, 2048),
            &mut line,
        )
        .ok()?;
        let name = line.trim().strip_prefix("ref: refs/heads/")?;
        if name.is_empty() || name.contains(char::is_whitespace) {
            return None;
        }
        return Some(workspace::clean_text(name));
    }
    None
}

pub(super) fn project(session: &ShellSession) -> Option<String> {
    if !session.footer_settings.show_path {
        return None;
    }
    let leaf = Path::new(&session.cwd).file_name()?.to_str()?;
    Some(workspace::excerpt(leaf, 60))
}

impl Home {
    pub(super) fn for_session(&mut self, session: &mut ShellSession) -> Self {
        let project = project(session).unwrap_or_default();
        if self.folder_key != session.cwd
            || self.thread_key != session.thread_id
            || self.project != project
        {
            self.folder_key = session.cwd.clone();
            self.thread_key = session.thread_id.clone();
            self.project = project;
            self.branch = if self.project.is_empty() {
                None
            } else {
                branch(Path::new(&session.cwd))
            };
            self.named.clear();
            if let Ok(value) = session.rpc.request("thread/list", json!({}))
                && let Ok(result) = serde_json::from_value::<RuntimeListResult<Thread>>(value)
            {
                for thread in result.items.into_iter().filter(|t| {
                    t.status == ThreadStatus::Active
                        && t.id != session.thread_id
                        && same_project_cwd(&t.project.cwd, &session.cwd)
                }) {
                    let Some(title) = thread
                        .title
                        .filter(|s| !s.trim().is_empty() && s != DEFAULT_SESSION_TITLE)
                    else {
                        continue;
                    };
                    let Some(id) = thread
                        .id
                        .strip_prefix("thread-")
                        .and_then(|s| s.parse::<u64>().ok())
                    else {
                        continue;
                    };
                    self.named.push((
                        id.to_string(),
                        workspace::excerpt(&redact_render_text(&title), 60),
                    ));
                }
                self.named.sort_by_key(|(id, _)| {
                    std::cmp::Reverse(id.parse::<u64>().unwrap_or_default())
                });
                self.named.truncate(3);
            }
        }
        self.skills = session.skill_command_cache.len();
        self.memory = session
            .footer_settings
            .show_memory
            .then(|| session.memory_footer_label());
        self.clone()
    }
}

// Five lines at a 1:2 cell ratio. The lowercase i keeps its warm dot.
pub(super) const MARK: [&str; 5] = [
    " ▄████▄  ██████▄  ██████▄ ",
    "██    ██ ██    ██ ██    ██",
    "██    ██ ██████▀  ██████▀ ",
    "██    ██ ██       ██      ",
    " ▀████▀  ██       ██      ",
];
pub(super) const I: [&str; 5] = [" ▄▄", "   ", " ██", " ██", " ██"];
pub(super) const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

fn line(frame: &mut ratatui::Frame<'_>, area: Rect, i: u16, spans: Vec<Span<'static>>) {
    if i < area.height && area.width > 0 {
        frame.render_widget(
            Line::from(spans),
            Rect::new(area.x, area.y + i, area.width, 1),
        );
    }
}

fn action(
    cmd: &str,
    text: &str,
    width: usize,
    col: usize,
    color: Color,
    t: RatatuiThemeTokens,
) -> Vec<Span<'static>> {
    let col = col.min(width);
    vec![
        Span::styled(
            format!("{:<col$}", truncate_plain(cmd, col)),
            Style::new().fg(color).bold(),
        ),
        Span::styled(truncate_plain(text, width - col), Style::new().fg(t.fg)),
    ]
}

// The last animation frame and the first idle frame share a destination.
pub(super) struct HomeLayout {
    area: Rect,
    header_height: u16,
    gap: u16,
    links: u16,
    headers: bool,
    split: bool,
    paired: bool,
    pub(super) logo: Option<Rect>,
}

pub(super) fn placement(area: Rect) -> HomeLayout {
    let mark = area.height >= 10 && area.width >= 33;
    let split = area.width >= 76;
    let paired = area.width >= 72 && mark;
    let width = area
        .width
        .saturating_sub(4)
        .min(if split { 88 } else { 54 });
    let head = if !mark {
        2
    } else if paired {
        5
    } else {
        7
    };
    let available = area.height.saturating_sub(head);
    let links = if available >= 5 { 3 } else { available.min(2) };
    let headers = available >= 6;
    let gap = if available >= 9 {
        2
    } else if available >= 5 {
        1
    } else {
        0
    };
    let height = head + links + gap + u16::from(headers);
    let area = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let logo = mark.then(|| {
        Rect::new(
            area.x + if paired { 0 } else { (width - 29) / 2 },
            area.y,
            29,
            5,
        )
    });
    HomeLayout {
        area,
        header_height: head,
        gap,
        links,
        headers,
        split,
        paired,
        logo,
    }
}

pub(super) fn swatch(theme: RatatuiThemeTokens, i: usize) -> Color {
    match i {
        0 | 1 => theme.accent_soft,
        2 | 3 => theme.accent,
        _ => theme.accent_dim,
    }
}

pub(super) fn render(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    view: &RatatuiViewModel,
    home: &Home,
) {
    if area.height < 3 || area.width < 22 {
        return;
    }
    let t = view.theme;
    let project = if home.project.is_empty() {
        "Current project"
    } else {
        &home.project
    };
    let HomeLayout {
        area,
        header_height: head,
        gap,
        links,
        headers,
        split,
        paired,
        logo,
    } = placement(area);
    let w = usize::from(area.width);
    let split_at = if split { w / 2 + 2 } else { w };
    let subtitle = match home.memory.as_deref() {
        Some("Setup") => "Set up Hindsight".to_string(),
        Some("Off") => "Memory is off".to_string(),
        Some(label) => format!("Memory · {label}"),
        None => "Preferences".to_string(),
    };
    if let Some(logo) = logo {
        let start = usize::from(logo.x - area.x);
        for i in 0..5 {
            let mut s = vec![
                Span::raw(" ".repeat(start)),
                Span::styled(MARK[i], Style::new().fg(swatch(t, i))),
                Span::styled(
                    I[i],
                    Style::new().fg(if i == 0 { t.orange } else { swatch(t, i) }),
                ),
            ];
            if paired {
                let b = split_at.saturating_sub(3);
                s.push(Span::raw(" ".repeat(b.saturating_sub(29))));
                s.push(Span::styled("│  ", Style::new().fg(t.border_muted)));
                let text = match i {
                    0 => Span::styled(
                        truncate_plain(project, w - split_at),
                        Style::new().fg(t.fg).bold(),
                    ),
                    1 => match &home.branch {
                        Some(branch) => Span::styled(
                            truncate_plain(&format!("╰─ {branch}"), w - split_at),
                            Style::new().fg(t.purple),
                        ),
                        None => Span::styled(view.thread_id.clone(), Style::new().fg(t.fg_muted)),
                    },
                    3 => Span::styled(
                        format!("{} skills available", home.skills),
                        Style::new().fg(t.fg_muted),
                    ),
                    4 => Span::styled(format!("OPPi  {VERSION}"), Style::new().fg(t.accent)),
                    _ => Span::raw(""),
                };
                s.push(text);
            }
            line(frame, area, i as u16, s);
        }
    }
    if !paired {
        let mut name = truncate_plain(project, w);
        if let Some(branch) = &home.branch
            && terminal_cell_width(&name) + terminal_cell_width(branch) + 4 <= w
        {
            name = format!("{name}  · {branch}");
        }
        let pad = (w.saturating_sub(terminal_cell_width(&name))) / 2;
        line(
            frame,
            area,
            head - 2,
            vec![
                Span::raw(" ".repeat(pad)),
                Span::styled(name, Style::new().fg(t.fg).bold()),
            ],
        );
    }
    let y = head + gap;
    if headers {
        let heading = |label: &str, length: usize| {
            Span::styled(
                format!(
                    "{}  {}",
                    label,
                    "─".repeat(length.saturating_sub(label.len() + 2))
                ),
                Style::new().fg(t.fg_muted),
            )
        };
        let mut parts = vec![heading("Project", if split { split_at - 5 } else { w })];
        if split {
            parts.push(Span::raw("     "));
            parts.push(heading(
                if home.named.is_empty() {
                    "Workspace"
                } else {
                    "Saved sessions"
                },
                w - split_at,
            ));
        }
        line(frame, area, y, parts);
    }
    let actions = [
        ("/plan", "Plan a change"),
        ("/diff", "Inspect file changes"),
        ("/tasks", "Check work in progress"),
    ];
    let shortcuts = [
        ("/presets", "Find recurring prompts"),
        (
            if home.memory.is_some() {
                "/memory"
            } else {
                "/settings"
            },
            subtitle.as_str(),
        ),
        ("/resume", "Open a saved session"),
    ];
    for i in 0..usize::from(links) {
        let (cmd, body) = actions[i];
        let mut parts = action(
            cmd,
            body,
            if split { split_at - 4 } else { w },
            10,
            t.accent,
            t,
        );
        if split {
            parts.push(Span::raw(
                " ".repeat(split_at.saturating_sub(spans_cell_width(&parts))),
            ));
            if let Some((id, title)) = home.named.get(i) {
                let cmd = format!("/resume thread-{id}");
                parts.extend(action(
                    &cmd,
                    title,
                    w - split_at,
                    cmd.len() + 2,
                    t.purple,
                    t,
                ));
            } else {
                let (cmd, label) = if home.named.is_empty() {
                    shortcuts[i]
                } else if i == home.named.len() {
                    shortcuts[2]
                } else {
                    shortcuts[0]
                };
                parts.extend(action(cmd, label, w - split_at, 11, t.purple, t));
            }
        }
        line(frame, area, y + u16::from(headers) + i as u16, parts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_name_and_saved_actions_survive_resize() {
        let mut view = super::super::tests::sample_view();
        view.transcript.clear();
        view.home = Some(Home {
            project: "atelier-indigo".into(),
            branch: Some("feature/receipts".into()),
            named: vec![("3".into(), "Receipt layout".into())],
            skills: 3,
            ..Default::default()
        });
        for (width, height) in [(36, 16), (55, 20), (76, 24), (120, 30), (196, 47)] {
            let frame =
                render_ratatui_exact_fixture(&view, width, height, RatatuiFrameMode::Idle).unwrap();
            assert!(frame.contains("atelier-indigo"), "{frame}");
            assert!(frame.contains("/plan"));
            assert!(
                frame
                    .lines()
                    .all(|l| terminal_cell_width(l) <= width as usize)
            );
            if width >= 76 {
                assert!(frame.contains("feature/receipts"));
                assert!(frame.contains("/resume thread-3"));
            }
        }
        let output = render_ratatui_exact_fixture(&view, 24, 7, RatatuiFrameMode::Idle).unwrap();
        assert_eq!(output.lines().count(), 7);
    }
}
