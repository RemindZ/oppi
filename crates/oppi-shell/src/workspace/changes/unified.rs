//! Position information for a unified patch. The source stays unchanged for copy.
//! A wrapped code line keeps its color and consumes one source line number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct PatchLine {
    pub marker: char,
    pub before: Option<u32>,
    pub after: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct PatchIndex {
    pub added: usize,
    pub removed: usize,
    pub lines: Vec<PatchLine>,
    pub hunks: Vec<usize>,
}

fn start(header: &str) -> Option<(u32, u32)> {
    let mut fields = header.strip_prefix("@@ -")?.split_whitespace();
    let number = |field: &str| field.split(',').next()?.parse().ok();
    let before = number(fields.next()?)?;
    let after = number(fields.next()?.strip_prefix('+')?)?;
    (fields.next()? == "@@").then_some((before, after))
}

impl PatchIndex {
    pub fn build(text: &str, mut wrap: impl FnMut(&str) -> usize) -> Self {
        let mut result = Self::default();
        let mut position = None;
        for raw in text.lines() {
            let mut line = PatchLine::default();
            if let Some(pair) = start(raw) {
                result.hunks.push(result.lines.len());
                position = Some(pair);
                line.marker = '@';
            } else if raw.starts_with("diff ") || raw.starts_with("@@@") {
                position = None;
                line.marker = 'd';
            } else if let Some((before, after)) = &mut position {
                line.marker = raw.chars().next().unwrap_or_default();
                if matches!(line.marker, '-' | ' ') {
                    line.before = Some(*before);
                    *before = before.saturating_add(1);
                }
                if matches!(line.marker, '+' | ' ') {
                    line.after = Some(*after);
                    *after = after.saturating_add(1);
                }
                result.added += usize::from(line.marker == '+');
                result.removed += usize::from(line.marker == '-');
            } else if raw.starts_with("+++ ") || raw.starts_with("--- ") {
                line.marker = 'f';
            }
            let count = wrap(raw);
            result.lines.push(line);
            result.lines.extend(std::iter::repeat_n(
                PatchLine {
                    marker: line.marker,
                    ..Default::default()
                },
                count.saturating_sub(1),
            ));
        }
        result
    }

    pub fn summary(&self) -> String {
        let count = self.hunks.len();
        format!(
            "+{}  −{}  ·  {count} hunk{}",
            self.added,
            self.removed,
            if count == 1 { "" } else { "s" }
        )
    }

    pub fn jump(&self, current: Option<usize>, scroll: usize, next: bool) -> Option<usize> {
        if self.hunks.is_empty() {
            return None;
        }
        let last = self.hunks.len() - 1;
        Some(match (current, next) {
            (Some(i), true) => i.saturating_add(1).min(last),
            (Some(i), false) => i.saturating_sub(1).min(last),
            (None, true) => self.hunks.partition_point(|&at| at < scroll).min(last),
            (None, false) => self
                .hunks
                .partition_point(|&at| at < scroll)
                .saturating_sub(1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_survive_ambiguous_code_wrapping_and_multiple_edits() {
        let text = "--- a/file\n+++ b/file\n@@ -7,2 +17,2 @@ section\n--- removed\n+++ inserted\n same\n\\ No newline at end of file\n@@ -30 +40,0 @@\n-tail\n";
        let info = PatchIndex::build(text, |s| if s.ends_with("inserted") { 3 } else { 1 });
        assert_eq!((info.added, info.removed), (1, 2));
        assert_eq!(info.lines[3].before, Some(7));
        assert_eq!(info.lines[4].after, Some(17));
        assert_eq!(info.lines[5].marker, '+');
        assert_eq!(info.lines[6].after, None);
        assert_eq!(
            info.lines[7],
            PatchLine {
                marker: ' ',
                before: Some(8),
                after: Some(18)
            }
        );
        assert_eq!(info.lines.last().unwrap().before, Some(30));
        assert_eq!(info.hunks, [2, 9]);
        assert_eq!(info.jump(None, 0, true), Some(0));
        assert_eq!(info.jump(Some(0), 0, true), Some(1));
        assert_eq!(info.jump(Some(1), 5, false), Some(0));
        assert_eq!(info.jump(None, 7, false), Some(0));
        assert!(
            PatchIndex::build("Protected path.", |_| 1)
                .jump(None, 0, true)
                .is_none()
        );
    }
}
