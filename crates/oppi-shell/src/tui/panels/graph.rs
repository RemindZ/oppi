//! The graph layout belongs to the panel, so filtering, selecting a row or
//! resizing the terminal never reassigns a note to another point in space.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Point {
    pub tags: String,
    pub caption: String,
    pub pinned: bool,
    pub rank: Option<u64>,
    pub layer: String,
    place: [f32; 3],
}
impl Point {
    pub fn label_above(&self) -> bool {
        self.place[1] <= 0.
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link {
    pub a: usize,
    pub b: usize,
    pub kind: String,
    pub label: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Camera {
    pub yaw: i16,
    pub pitch: i16,
    pub list: bool,
    pub temporal: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Map {
    pub points: Vec<Point>,
    pub links: Vec<Link>,
    pub camera: Camera,
    // The compact and plain renderers expose a list. Let its page keys work.
    pub available: Cell<bool>,
}
impl Link {
    pub fn other(&self, index: usize) -> Option<usize> {
        if self.a == index {
            Some(self.b)
        } else if self.b == index {
            Some(self.a)
        } else {
            None
        }
    }
}
impl Camera {
    pub(super) fn turn(&mut self, key: &EditorInput) -> bool {
        use EditorInput::*;
        match key {
            Tab => self.list = !self.list,
            BackTab if !self.list => self.temporal = !self.temporal,
            _ if self.list => return false,
            Left => self.yaw = (self.yaw - 15).rem_euclid(360),
            Right => self.yaw = (self.yaw + 15) % 360,
            PageUp => self.pitch = (self.pitch + 15).min(75),
            PageDown => self.pitch = (self.pitch - 15).max(-75),
            Home => {
                self.yaw = 0;
                self.pitch = 0;
            }
            _ => return false,
        }
        true
    }
    pub fn project(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let (s, c) = f32::from(self.yaw).to_radians().sin_cos();
        let (u, v) = f32::from(self.pitch).to_radians().sin_cos();
        let (x, z) = (x * c + z * s, z * c - x * s);
        let (y, z) = (y * v - z * u, z * v + y * u);
        let scale = 0.93 / (1. - 0.34 * z);
        [x * scale, y * scale, z]
    }
}
fn caption(body: &str) -> String {
    let cleaned = ws::clean_text(body);
    let body = cleaned.trim();
    let subject = if body.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("at ")) {
        body.split_once(',')
            .filter(|(where_, _)| where_.len() <= 18)
            .map(|(_, text)| text)
            .unwrap_or(body)
    } else {
        body
    };
    let mut parts = subject.split_whitespace().peekable();
    while parts.peek().is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "at" | "the"
                | "a"
                | "an"
                | "use"
                | "please"
                | "keep"
                | "choose"
                | "test"
                | "enable"
                | "set"
                | "prefer"
                | "run"
                | "check"
                | "review"
                | "make"
                | "always"
        )
    }) {
        parts.next();
    }
    let mut words = Vec::new();
    for word in parts.take(2) {
        if !words.is_empty()
            && matches!(
                word.to_ascii_lowercase().as_str(),
                "is" | "are" | "and" | "or" | "to" | "with" | "for" | "in" | "on"
            )
        {
            break;
        }
        let token = word.trim_end_matches(['.', ',', ':', '?', '!']);
        words.push(token);
        if word != token {
            break;
        }
    }
    let label = words.join(" ");
    let label = if label.is_empty() {
        ws::excerpt(body, 24)
    } else {
        label
    };
    let mut chars = label.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
impl Map {
    pub(crate) fn new(records: &[Value], edges: &Value) -> Self {
        let mut keys = BTreeMap::new();
        let n = records.len();
        let mut points = Vec::with_capacity(n);
        for (i, row) in records.iter().enumerate() {
            let key = row["id"].as_str().unwrap_or_default();
            if !key.is_empty() {
                keys.insert(key, i);
            }
            // Spread the points over a sphere, with a central anchor for the
            // first retrieval hit. Unlinked notes still have a fixed home.
            let place = if n == 2 {
                let sign = if i == 0 { -1. } else { 1. };
                [sign * 0.53, sign * 0.29, sign * 0.41]
            } else if i == 0 {
                [0.; 3]
            } else {
                let a = 2.399963 * i as f32;
                let z = 1. - 2. * (i as f32 - 0.5) / (n - 1) as f32;
                let r = (1. - z * z).sqrt();
                [r * a.cos(), r * a.sin(), z]
            };
            let tags = row["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|s| format!("#{}", ws::excerpt(s, 64)))
                .collect::<Vec<_>>()
                .join(" ");
            points.push(Point {
                place,
                tags,
                pinned: row["pinned"] == true,
                rank: row["rank"].as_u64(),
                layer: ws::excerpt(row["layer"].as_str().unwrap_or("Note"), 18),
                caption: caption(row["content"].as_str().unwrap_or("")),
            });
        }
        let mut links = Vec::new();
        let mut pairs = BTreeSet::new();
        let mut offsets = vec![[0_f32; 3]; n];
        let mut weights = vec![0_f32; n];
        // Merge multiple reasons for the same pair into one arc. Prefer
        // named entities and semantic connections over chronology.
        let mut edges = edges.as_array().into_iter().flatten().collect::<Vec<_>>();
        edges.sort_by_key(|e| match e["type"].as_str() {
            Some("entity") => 0,
            Some("temporal") => 2,
            _ => 1,
        });
        for edge in edges {
            let end = |s: &str| keys.get(edge[s].as_str()?).copied();
            let (Some(a), Some(b)) = (end("source"), end("target")) else {
                continue;
            };
            if a == b || !pairs.insert((a.min(b), a.max(b))) {
                continue;
            }
            let kind = edge["type"].as_str().unwrap_or("related");
            let label = ws::clean_text(
                edge["entity"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(kind),
            );
            let weight = match kind {
                "entity" => 1.0,
                "temporal" => 0.14,
                _ => 0.67,
            };
            for (to, from) in [(a, b), (b, a)] {
                weights[to] += weight;
                for (offset, coord) in offsets[to].iter_mut().zip(points[from].place) {
                    *offset += coord * weight;
                }
            }
            links.push(Link {
                a,
                b,
                kind: kind.into(),
                label,
            });
        }
        for i in 1..n {
            if n > 2 && weights[i] > 0. {
                for (coord, offset) in points[i].place.iter_mut().zip(offsets[i]) {
                    *coord = *coord * 0.8 + offset * 0.2 / weights[i];
                }
            }
        }
        Self {
            points,
            links,
            camera: Camera::default(),
            available: Cell::new(false),
        }
    }
    pub fn projected(&self, i: usize) -> [f32; 3] {
        self.camera.project(self.points[i].place)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_orbit_changes_depth_without_moving_the_note_bindings() {
        let notes = vec![
            json!({"id":"a","content":"Marigold heading","rank":1}),
            json!({"id":"b","content":"Use indigo labels.","pinned":true,"tags":["receipt"]}),
            json!({"id":"c","content":"Tax summary"}),
        ];
        let mut map = Map::new(
            &notes,
            &json!([
            {"source":"b","target":"a","type":"semantic"},
            {"source":"a","target":"b","type":"entity","entity":"ink"},
            {"source":"a","target":"unknown"},{"source":"c","target":"c"}]),
        );
        assert_eq!(map.links.len(), 1);
        assert_eq!(map.links[0].label, "ink");
        assert_eq!(map.points[1].tags, "#receipt");
        assert_eq!(map.points[1].caption, "Indigo labels");
        assert_eq!(
            caption("At checkout, the receipt heading uses gold."),
            "Receipt heading"
        );
        assert_eq!(
            caption("Run the thermal printer alignment check."),
            "Thermal printer"
        );
        assert_eq!(caption("請求書\nを確認"), "請求書 を確認");
        let p = map.projected(1);
        for _ in 0..6 {
            assert!(map.camera.turn(&EditorInput::Right));
        }
        let q = map.projected(1);
        assert_ne!(p[0], q[0]);
        assert_ne!(p[2], q[2]);
        map.camera.turn(&EditorInput::PageUp);
        assert_ne!(map.projected(1)[1], q[1]);
        map.camera.turn(&EditorInput::Tab);
        assert!(!map.camera.turn(&EditorInput::Left));
        map.camera.turn(&EditorInput::Tab);
        map.camera.turn(&EditorInput::BackTab);
        assert!(map.camera.temporal);
        map.camera.turn(&EditorInput::Home);
        assert_eq!(map.projected(1), p);
    }
}
