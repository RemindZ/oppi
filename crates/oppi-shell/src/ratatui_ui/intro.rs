//! One short, input-transparent transition. All motion is a function of elapsed
//! time, so a slow terminal can drop frames without delaying the home screen.
use super::*;
use std::f32::consts::TAU;

const RUN: Duration = Duration::from_secs(3);
const ARRIVAL: f32 = 2.58;

#[derive(Default)]
pub(super) struct Playback(Option<Instant>);

impl Playback {
    pub(super) fn frame(
        &mut self,
        now: Instant,
        area: Rect,
        requested: bool,
        allowed: bool,
    ) -> Option<Duration> {
        if requested {
            self.0 = Some(now);
        }
        let elapsed = now.saturating_duration_since(self.0?);
        if !allowed || elapsed >= RUN || area.width < 33 || area.height < 11 {
            self.stop();
            return None;
        }
        Some(elapsed)
    }

    pub(super) fn stop(&mut self) {
        self.0 = None;
    }

    // Only consume the skip gesture. The first typed character or shortcut
    // must reach the normal editor (and Ctrl+C keeps its normal meaning).
    pub(super) fn key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> bool {
        self.0.take().is_some()
            && modifiers.is_empty()
            && matches!(code, KeyCode::Esc | KeyCode::Enter)
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn ease(t: f32, a: f32, b: f32) -> f32 {
    let v = ((t - a) / (b - a)).clamp(0., 1.);
    v * v * (3. - 2. * v)
}
pub(super) fn tint(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(r, g, b), Color::Rgb(x, y, z)) => {
            let channel = |i: u8, j: u8| mix(i as f32, j as f32, t).round() as u8;
            rgb(channel(r, x), channel(g, y), channel(b, z))
        }
        _ if t < 0.5 => a,
        _ => b,
    }
}

struct Scene<'a> {
    buf: &'a mut ratatui::buffer::Buffer,
    area: Rect,
    theme: RatatuiThemeTokens,
    rx: f32,
    ry: f32,
}

impl Scene<'_> {
    fn dot(&mut self, x: f32, y: f32, ch: char, fg: Color, alpha: f32) {
        let px = x.round() as i32;
        let py = y.round() as i32;
        if alpha <= 0.01
            || px < 0
            || px >= i32::from(self.area.width)
            || py < 0
            || py >= i32::from(self.area.height)
        {
            return;
        }
        self.buf[(self.area.x + px as u16, self.area.y + py as u16)]
            .set_char(ch)
            .set_fg(tint(self.theme.bg, fg, alpha));
    }

    // Two tilted orbits, with a shorter radius on the far side of the mark.
    fn orbit(&self, angle: f32, side: f32) -> (f32, f32, f32) {
        let (z, x) = angle.sin_cos();
        let k = 1. / (1. - 0.18 * z);
        let y = side * x * 0.52 + z * 0.60;
        (
            (self.area.width as f32 - 1.) * 0.5 + self.rx * x * k,
            (self.area.height as f32 - 1.) * 0.5 + self.ry * y * k,
            0.5 + 0.5 * z,
        )
    }

    fn trace(&mut self, t: f32) {
        let strength = 1. - ease(t, 0.5, 1.78);
        if strength <= 0. {
            return;
        }
        for side in [-1., 1.] {
            for i in 0..96 {
                let angle = TAU * (i as f32 / 96. + 0.035 * t) * side;
                let (x, y, z) = self.orbit(angle, side);
                let tone = if side > 0. {
                    self.theme.accent
                } else {
                    self.theme.purple
                };
                self.dot(x, y, '·', tone, (0.09 + 0.25 * z) * strength);
            }
        }
    }

    fn pixels(&mut self, t: f32, x0: f32, y0: f32, opacity: f32) {
        let theme = self.theme;
        for row in 0..5 {
            let cells = home::MARK[row].chars().chain(home::I[row].chars());
            for (column, glyph) in cells.enumerate() {
                if glyph == ' ' || row == 0 && column >= 27 {
                    continue;
                }
                let c = column as f32;
                let r = row as f32;
                let ix = (row * 29 + column) as f32;
                let phase = (ix * 0.618_034).fract();
                let side = if (row + column) % 2 == 0 { 1. } else { -1. };
                let delay = 0.16 + c * 0.025 + phase * 0.17;
                let progress = ease(t, delay, delay + 0.69);
                let angle = TAU * (phase + 0.33 * t) * side;
                let (x, y, z) = self.orbit(angle, side);
                let fixed = home::swatch(theme, row);
                let spark = if side < 0. {
                    theme.purple
                } else {
                    theme.accent_soft
                };
                let brightness = mix(0.27 + 0.65 * z, 1., progress);
                let mut color = tint(spark, fixed, progress);
                let beam = ((t - 1.42) * 46. - c - r * 0.55).abs();
                if beam < 4. {
                    color = tint(color, theme.fg, 0.81 * (1. - beam / 4.));
                }
                let ch = if progress > 0.94 {
                    glyph
                } else if progress > 0.78 {
                    '▓'
                } else if progress > 0.54 {
                    '▒'
                } else if progress > 0.24 {
                    '░'
                } else if z > 0.65 {
                    '•'
                } else {
                    '·'
                };
                self.dot(
                    mix(x, x0 + c, progress),
                    mix(y, y0 + r, progress),
                    ch,
                    color,
                    brightness * opacity,
                );
            }
        }
    }

    // An amber point leaves the orbit, arcs up, then lands as the dot on the i.
    fn comet(&mut self, t: f32, x0: f32, y0: f32, opacity: f32) {
        let amber = self.theme.orange;
        for trail in (0..15).rev() {
            let delay = trail as f32 / 75.;
            let u = t - delay;
            let (x, y, _) = self.orbit(TAU * (u * 0.55 + 0.18), -1.);
            let ease_in = ease(u, 1.16, 1.91);
            let jump = (ease_in * TAU * 0.5).sin() * self.ry * 0.70;
            let x = mix(x, x0 + 27.5, ease_in);
            let y = mix(y, y0, ease_in) - jump;
            let alpha = opacity * (1. - trail as f32 / 15.) * (1. - ease(t, 1.87, 2.01));
            self.dot(
                x,
                y,
                if trail == 0 {
                    '●'
                } else if trail < 4 {
                    '•'
                } else {
                    '·'
                },
                amber,
                alpha,
            );
        }
        let landed = ease(t, 1.82, 1.95);
        if landed > 0. {
            let glow = 1. - ease(t, 1.95, 2.17);
            for c in [27., 28.] {
                self.dot(
                    x0 + c,
                    y0,
                    '▄',
                    tint(amber, self.theme.yellow, glow),
                    landed * opacity,
                );
            }
        }
    }
}

pub(super) fn draw(
    frame: &mut ratatui::Frame<'_>,
    target: Option<Rect>,
    elapsed: Duration,
    theme: RatatuiThemeTokens,
) -> bool {
    let t = elapsed.as_secs_f32();
    if t >= ARRIVAL {
        return false;
    }
    let area = frame.area();
    let w = area.width as f32;
    let h = area.height as f32;
    let mut scene = Scene {
        buf: frame.buffer_mut(),
        area,
        theme,
        rx: (w * 0.415).min(35.),
        ry: (h * 0.39).min(10.),
    };
    let (mut x, mut y) = (((w - 29.) * 0.5).floor(), ((h - 5.) * 0.5).floor());
    let mut opacity = 1.;
    if let Some(home) = target {
        let dock = ease(t, 2.03, ARRIVAL);
        x = mix(x, home.x.saturating_sub(area.x) as f32, dock);
        y = mix(y, home.y.saturating_sub(area.y) as f32, dock);
    } else {
        opacity = 1. - ease(t, 2.27, ARRIVAL);
    }
    scene.trace(t);
    scene.pixels(t, x, y, opacity);
    scene.comet(t, x, y, opacity);
    let hint = tint(theme.bg, theme.fg_muted, 1. - ease(t, 1.99, 2.38));
    let caption = format!("OPPi  {}", home::VERSION);
    let skip = "Esc  skip";
    let bottom = Rect::new(
        area.x + 1,
        area.bottom() - 1,
        area.width.saturating_sub(2),
        1,
    );
    frame.render_widget(Line::styled(caption, Style::new().fg(hint)), bottom);
    frame.render_widget(
        Line::styled(skip, Style::new().fg(hint)).right_aligned(),
        bottom,
    );
    true
}

pub(super) fn reveal(
    frame: &mut ratatui::Frame<'_>,
    target: Option<Rect>,
    elapsed: Duration,
    theme: RatatuiThemeTokens,
) {
    let t = elapsed.as_secs_f32();
    let area = frame.area();
    let buf = frame.buffer_mut();
    for y in area.y..area.bottom() {
        let delay = 0.10 * f32::from(y - area.y) / f32::from(area.height);
        let k = ease(t, ARRIVAL + delay, 2.90 + delay);
        for x in area.x..area.right() {
            if target.is_some_and(|rect| rect.contains((x, y).into())) {
                continue;
            }
            let cell = &mut buf[(x, y)];
            cell.fg = tint(theme.bg, cell.fg, k);
            cell.bg = tint(theme.bg, cell.bg, k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intro_keeps_first_input_and_does_not_restart_on_resize() {
        let mut intro = Playback::default();
        let now = Instant::now();
        let screen = Rect::new(0, 0, 90, 25);
        assert!(intro.frame(now, screen, false, true).is_none());
        assert_eq!(intro.frame(now, screen, true, true), Some(Duration::ZERO));
        assert_eq!(
            intro.frame(
                now + Duration::from_secs(2),
                Rect::new(0, 0, 64, 16),
                false,
                true
            ),
            Some(Duration::from_secs(2))
        );
        assert!(intro.frame(now + RUN, screen, false, true).is_none());
        for (code, mods, consumed) in [
            (KeyCode::Char('/'), KeyModifiers::NONE, false),
            (KeyCode::Char('c'), KeyModifiers::CONTROL, false),
            (KeyCode::Enter, KeyModifiers::NONE, true),
            (KeyCode::Esc, KeyModifiers::NONE, true),
        ] {
            assert!(intro.frame(now, screen, true, true).is_some());
            assert_eq!(intro.key(code, mods), consumed);
            assert!(intro.frame(now, screen, false, true).is_none());
        }
        assert!(intro.frame(now, screen, true, false).is_none());
        assert!(
            intro
                .frame(now, Rect::new(0, 0, 29, 5), true, true)
                .is_none()
        );
        assert!(intro.frame(now, screen, false, true).is_none());
    }
    #[test]
    fn intro_lands_on_the_idle_wordmark_in_both_themes() {
        for theme in [RatatuiThemeTokens::light(), RatatuiThemeTokens::dark()] {
            for (w, h) in [(33, 11), (60, 18), (73, 24), (80, 25), (112, 31), (200, 54)] {
                let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
                let logo = home::placement(Rect::new(0, 1, w, h - 8)).logo;
                for ms in [0, 440, 990, 1580, 1950, 2440, 2579] {
                    terminal
                        .draw(|frame| {
                            assert!(draw(frame, logo, Duration::from_millis(ms), theme));
                        })
                        .unwrap();
                }
                if let Some(rect) = logo {
                    let buf = terminal.backend().buffer();
                    for i in 0..5 {
                        for (x, glyph) in
                            home::MARK[i].chars().chain(home::I[i].chars()).enumerate()
                        {
                            if glyph == ' ' {
                                continue;
                            }
                            let cell = &buf[(x as u16 + rect.x, i as u16 + rect.y)];
                            assert_eq!(cell.symbol(), glyph.to_string());
                            assert_eq!(
                                cell.fg,
                                if i == 0 && x >= 27 {
                                    theme.orange
                                } else {
                                    home::swatch(theme, i)
                                }
                            );
                        }
                    }
                }
            }
        }
    }
}
