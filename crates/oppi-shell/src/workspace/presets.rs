use super::*;

pub(crate) const SLOTS: usize = 10;
const USAGE: &str = "Use /presets suggest, /presets N, /presets set N <text>, /presets replace N <text> or /presets clear N.";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Presets(pub BTreeMap<usize, String>);

// These are the only tokens produced by the local pattern matcher. Keeping the
// grammar small leaves JSON, code examples and unrelated braces alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PromptFields {
    source: String,
    fields: Vec<&'static str>,
    answers: Vec<String>,
}

pub(crate) enum FillResult {
    More(PromptFields),
    Ready(String),
}

impl PromptFields {
    pub fn parse(source: &str) -> Option<Self> {
        let mut keys: Vec<_> = ["{input}", "{input2}", "{input3}"]
            .into_iter()
            .filter_map(|s| source.find(s).map(|pos| (pos, s)))
            .collect();
        if keys.is_empty() {
            return None;
        }
        keys.sort_unstable();
        Some(Self {
            source: source.into(),
            fields: keys.into_iter().map(|(_, key)| key).collect(),
            answers: Vec::new(),
        })
    }
    pub fn keys(&self) -> &[&'static str] {
        &self.fields
    }

    pub fn label(&self, key: &str) -> &'static str {
        let text = self.source.to_lowercase();
        let before = text
            .split_once(key)
            .map(|p| p.0.trim_end())
            .unwrap_or_default();
        let first = key == self.fields[0];
        let starts = |terms: &[&str]| terms.iter().any(|term| text.starts_with(term));
        if starts(&["translate ", "vertaal ", "traduire ", "übersetze "]) {
            if ["into", "to", "naar", "en", "in"]
                .contains(&before.split_whitespace().next_back().unwrap_or_default())
            {
                return "Target language";
            }
            if first {
                return "Text to translate";
            }
        }
        if starts(&["compare ", "vergelijk "]) {
            return if first { "First item" } else { "Second item" };
        }
        if first
            && starts(&[
                "review ",
                "inspect ",
                "audit ",
                "refactor ",
                "debug ",
                "check ",
                "test ",
            ])
        {
            return "File or component";
        }
        if first && starts(&["summarize ", "summarise ", "rewrite ", "rephrase "]) {
            return "Source text";
        }
        "Input"
    }

    pub fn current(&self) -> &'static str {
        self.fields[self.answers.len()]
    }

    pub fn title(&self) -> String {
        let key = self.current();
        format!(
            "Fill prompt · {} of {} · {}  {}",
            self.answers.len() + 1,
            self.fields.len(),
            self.label(key),
            key
        )
    }

    pub fn next(&self, value: &str) -> Result<FillResult, String> {
        if value.trim().is_empty() {
            return Err("Enter a value first.".into());
        }
        let mut next = self.clone();
        next.answers.push(value.to_owned());
        let rendered = next.preview();
        validate(&rendered)?;
        Ok(if next.answers.len() == next.fields.len() {
            FillResult::Ready(rendered)
        } else {
            FillResult::More(next)
        })
    }

    pub fn preview(&self) -> String {
        // Substitute only in the original template. An answer can itself
        // contain code with braces or an input token, including another field.
        let mut rest = self.source.as_str();
        let mut out = String::new();
        while let Some((before, tail)) = rest.split_once('{') {
            out.push_str(before);
            if let Some((key, value)) = self
                .fields
                .iter()
                .zip(&self.answers)
                .find(|(k, _)| tail.starts_with(&k[1..]))
            {
                out.push_str(value);
                rest = &tail[key.len() - 1..];
            } else {
                out.push('{');
                rest = tail;
            }
        }
        out.push_str(rest);
        out
    }
}

pub(crate) fn number(raw: &str) -> Result<usize, String> {
    raw.parse()
        .ok()
        .filter(|n| (1..=SLOTS).contains(n) && n.to_string() == raw)
        .ok_or("Choose a preset from 1 to 10.".into())
}

fn validate(input: &str) -> Result<(), String> {
    if input.trim().is_empty() {
        return Err("Enter a prompt or slash command.".into());
    }
    if input.len() > 16 * 1024
        || input
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\t' | '\n'))
    {
        return Err("Use up to 16 KiB of plain text.".into());
    }
    Ok(())
}

impl Presets {
    fn parse(settings: &Value) -> Result<Self, String> {
        let mut result = Self::default();
        if let Some(raw) = settings["oppi"].get("presets") {
            let fields = raw
                .as_object()
                .ok_or("Invalid presets. Your settings were left unchanged.")?;
            for (key, value) in fields {
                let text = value
                    .as_str()
                    .ok_or("Expected a text preset. Your settings were left unchanged.")?;
                validate(text)?;
                result.0.insert(number(key)?, text.into());
            }
        }
        Ok(result)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        Self::parse(&native_preferences(path)?)
    }

    pub fn get(&self, slot: usize) -> Option<&str> {
        self.0.get(&slot).map(String::as_str)
    }

    pub fn save(&self, path: &Path, slot: usize, text: Option<&str>) -> Result<Self, String> {
        if !(1..=SLOTS).contains(&slot) {
            return Err(USAGE.into());
        }
        let mut data = native_preferences(path)?;
        let mut current = Self::parse(&data)?;
        if current.get(slot) != self.get(slot) {
            return Err("This preset changed elsewhere. Reopen /presets before editing.".into());
        }
        if let Some(text) = text {
            validate(text)?;
            current.0.insert(slot, text.into());
        } else {
            current.0.remove(&slot);
        }
        data["oppi"]["presets"] = json!(current.0);
        write_settings_json(path, &data)?;
        Ok(current)
    }
}

pub(super) fn command(session: &mut ShellSession, args: &str, as_json: bool) -> Result<(), String> {
    let (verb, rest) = split(args);
    if matches!(verb, "suggest" | "skill" | "save") {
        return suggestions::command(session, verb, rest, as_json);
    }
    let set = Presets::load(&session.role_profile_path)?;
    if args.is_empty() || args == "list" {
        if as_json {
            return session.print_value(
                "presets",
                Value::Array(
                    set.0
                        .iter()
                        .map(|(slot, text)| json!({"slot":slot,"text":text}))
                        .collect(),
                ),
                true,
            );
        }
        let lines = set
            .0
            .iter()
            .map(|(slot, text)| format!("{slot:>2}  {}", excerpt(text, 100)))
            .collect::<Vec<_>>()
            .join("\n");
        return session.print_text(
            &format!("Presets · {} of {SLOTS}\n{lines}\n{USAGE}", set.0.len()),
            false,
        );
    }
    if rest.is_empty() {
        let slot = number(verb)?;
        let text = set
            .get(slot)
            .ok_or_else(|| format!("Preset {slot} is empty. Use /presets set {slot} <text>."))?;
        return if as_json {
            session.print_value("preset", json!({"slot":slot,"text":text}), true)
        } else {
            session.print_text(&clean_text(text), false)
        };
    }
    let (raw, text) = split(rest);
    let slot = number(raw)?;
    let value = match verb {
        "set" if set.get(slot).is_some() => {
            return Err(format!(
                "Preset {slot} already exists. Use /presets replace {slot} <text>."
            ));
        }
        "set" | "replace" => Some(text),
        "clear" if text.is_empty() => None,
        _ => return Err(USAGE.into()),
    };
    set.save(&session.role_profile_path, slot, value)?;
    let action = if value.is_some() { "saved" } else { "cleared" };
    session.print_text(&format!("Preset {slot} {action}."), as_json)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn template_inputs_are_literal_and_repeated_fields_are_filled_once() {
        assert!(PromptFields::parse("Keep JSON like {\"key\":1} as-is").is_none());
        let fields =
            PromptFields::parse("Translate {input} into {input2}. For {input}, keep the tone.")
                .unwrap();
        assert_eq!(fields.label("{input2}"), "Target language");
        assert!(fields.next(" ").is_err());
        assert!(fields.next(&"a".repeat(9000)).is_err());
        let FillResult::More(next) = fields.next("€ 3 {input2}").unwrap() else {
            panic!()
        };
        assert!(next.title().contains("2 of 2"));
        let FillResult::Ready(text) = next.next("Dutch").unwrap() else {
            panic!()
        };
        assert_eq!(
            text,
            "Translate € 3 {input2} into Dutch. For € 3 {input2}, keep the tone."
        );
        assert_eq!(
            fields.preview(),
            "Translate {input} into {input2}. For {input}, keep the tone."
        );
    }

    #[test]
    fn malformed_or_ambiguous_slots_do_not_discard_existing_preferences() {
        for value in [
            json!({"1":1}),
            json!({"0":"x"}),
            json!({"01":"x"}),
            json!([]),
            json!({"10":"\u{1b}test"}),
        ] {
            assert!(Presets::parse(&json!({"oppi":{"presets":value}})).is_err());
        }
    }
    #[test]
    fn saved_commands_are_text_and_stale_edits_are_rejected() {
        let path = env::temp_dir().join(format!(
            "oppi-presets-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let start = Presets::default();
        let second = start.save(&path, 10, Some("/exit")).unwrap();
        assert_eq!(second.get(10), Some("/exit"));
        assert!(start.save(&path, 10, None).is_err());
        let next = start.save(&path, 2, Some("a\nb")).unwrap();
        assert_eq!(next.get(2), Some("a\nb"));
        assert_eq!(next.get(10), Some("/exit"));
        fs::remove_file(path).unwrap();
    }
}
