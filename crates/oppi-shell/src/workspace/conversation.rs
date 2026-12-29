//! User-visible text is reconstructed from completed chat items, never the rendered
//! scrollback, raw provider snapshots, reasoning deltas or tool payloads.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Message {
    pub role: &'static str,
    pub text: String,
    pub turn: String,
}

impl Message {
    pub fn json(&self) -> Value {
        json!({"role":self.role, "text":self.text, "turnId":self.turn})
    }

    pub fn matches(&self, query: &str) -> bool {
        self.text.to_lowercase().contains(&query.to_lowercase())
    }
}

pub(crate) fn messages(session: &mut ShellSession) -> Result<Vec<Message>, String> {
    let mut messages = Vec::new();
    let mut after = 0;
    loop {
        let reply = session.rpc.request(
            "thread/items",
            json!({
                "threadId": session.thread_id, "filter":"no-tools", "after":after, "limit":500
            }),
        )?;
        let page: ThreadItemsResult =
            serde_json::from_value(reply).map_err(|e| format!("Read conversation: {e}"))?;
        let count = page.entries.len() as u64;
        let next = page.entries.last().map(|entry| entry.event_id);
        for entry in page.entries {
            let item = entry.item;
            let (role, text) = match item.kind {
                ItemKind::AssistantMessage { text } => ("assistant", text),
                ItemKind::UserMessage { text, .. } => ("user", text),
                _ => continue,
            };
            if !text.trim().is_empty() {
                messages.push(Message {
                    role,
                    text,
                    turn: item.turn_id,
                });
            }
        }
        // thread/items counts the entries after the supplied cursor.
        if count >= page.total_count {
            break;
        }
        after = next
            .filter(|id| *id > after)
            .ok_or("Conversation history stopped advancing.")?;
    }
    Ok(messages)
}

pub(crate) fn title_suggestion(chat: &[Message]) -> String {
    chat.iter()
        .rev()
        .filter(|m| m.role == "user")
        .map(|m| m.text.trim())
        .find(|t| !t.is_empty() && !t.starts_with('/'))
        .map(|t| excerpt(t.lines().next().unwrap_or(t), 72))
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CopyTarget {
    pub label: String,
    pub kind: &'static str,
    pub ordinal: usize,
    pub text: String,
}

impl CopyTarget {
    fn new(label: impl Into<String>, kind: &'static str, ordinal: usize, text: String) -> Self {
        Self {
            label: label.into(),
            kind,
            ordinal,
            text,
        }
    }
    pub fn json(&self) -> Value {
        json!({"kind":self.kind,"index":self.ordinal,"text":self.text})
    }
}

fn unindent(line: &str) -> &str {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() <= 3 {
        trimmed
    } else {
        line
    }
}

fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let line = unindent(line);
    let mark = *line.as_bytes().first()?;
    if !matches!(mark, b'`' | b'~') {
        return None;
    }
    let n = line.bytes().take_while(|c| *c == mark).count();
    let suffix = line[n..].trim();
    (n >= 3 && !(mark == b'`' && suffix.contains('`'))).then_some((mark, n, suffix))
}

fn quote(line: &str) -> Option<&str> {
    let text = unindent(line).strip_prefix('>')?;
    Some(text.strip_prefix(' ').unwrap_or(text))
}

pub(crate) fn targets(text: &str) -> Vec<CopyTarget> {
    let mut out = vec![CopyTarget::new("Full reply", "last", 1, text.into())];
    let lines: Vec<_> = text.lines().collect();
    let (mut i, mut code, mut quotes) = (0, 0, 0);
    while i < lines.len() {
        let line = lines[i];
        if let Some((mark, n, info)) = fence(line) {
            let start = i + 1;
            i = start;
            while i < lines.len()
                && !fence(lines[i])
                    .is_some_and(|(m, len, tail)| m == mark && len >= n && tail.is_empty())
            {
                i += 1;
            }
            if i == lines.len() {
                break;
            }
            let body = lines[start..i].join("\n");
            if !body.trim().is_empty() {
                code += 1;
                let lang = info.split_whitespace().next().unwrap_or("text");
                out.push(CopyTarget::new(
                    format!("Code {code} · {lang}"),
                    "code",
                    code,
                    body,
                ));
            }
        } else if quote(line).is_some() {
            let mut selected = Vec::new();
            while i < lines.len() {
                if let Some(t) = quote(lines[i]) {
                    selected.push(t);
                    i += 1;
                } else {
                    break;
                }
            }
            let body = selected.join("\n");
            if !body.trim().is_empty() {
                quotes += 1;
                out.push(CopyTarget::new(
                    format!("Quote {quotes}"),
                    "quote",
                    quotes,
                    body,
                ));
            }
            continue;
        }
        i += 1;
    }
    out
}

pub(crate) fn copy_target(chat: &[Message], args: &str) -> Result<CopyTarget, String> {
    let parts: Vec<_> = args.split_whitespace().collect();
    let (kind, ordinal) = match parts.as_slice() {
        [] | ["last"] => ("last", 1),
        ["prompt"] => {
            return chat
                .iter()
                .rev()
                .find(|m| m.role == "user")
                .map(|m| CopyTarget::new("Last prompt", "prompt", 1, m.text.clone()))
                .ok_or("No prompt in this conversation yet.".into());
        }
        [kind @ ("code" | "quote")] => (*kind, 1),
        [kind @ ("code" | "quote"), n] => (
            *kind,
            n.parse::<usize>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("Choose a block number starting at 1.")?,
        ),
        _ => return Err("Use /copy [last|prompt|code [N]|quote [N]|status].".into()),
    };
    let reply = chat
        .iter()
        .rev()
        .find(|m| m.role == "assistant")
        .ok_or("No reply in this conversation yet.")?;
    targets(&reply.text)
        .into_iter()
        .find(|t| t.kind == kind && t.ordinal == ordinal)
        .ok_or_else(|| format!("The latest reply has no {kind} block {ordinal}."))
}

pub(crate) fn markdown(title: &str, chat: &[Message]) -> Result<String, String> {
    if chat.is_empty() {
        return Err("This conversation has no messages to export.".into());
    }
    let mut output = format!("# {}\n", excerpt(title, 160));
    for message in chat {
        let name = if message.role == "user" {
            "You"
        } else {
            "OPPi"
        };
        output.push_str(&format!("\n## {name}\n\n"));
        output.push_str(&clean_text(&message.text));
        output.push('\n');
    }
    Ok(output)
}

/// User-requested exports are new Markdown files in an existing project directory.
pub(crate) fn export(cwd: &Path, destination: &str, body: &str) -> Result<PathBuf, String> {
    use std::path::Component;
    let destination = path_argument(destination);
    let relative = Path::new(destination);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err("Choose a relative .md filename inside this project.".into());
    }
    let hidden = relative
        .components()
        .any(|part| matches!(part,Component::Normal(s) if s.to_string_lossy().starts_with('.')));
    if hidden
        || destination.contains([':', '\n', '\r', '\0'])
        || !relative
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(
            "Choose a visible Markdown filename ending in .md. Hidden paths are protected.".into(),
        );
    }
    let root = cwd
        .canonicalize()
        .map_err(|e| format!("Read project folder: {e}"))?;
    let parent = root
        .join(relative.parent().unwrap_or_else(|| Path::new("")))
        .canonicalize()
        .map_err(|e| format!("Choose an existing project folder: {e}"))?;
    if !parent.starts_with(&root) {
        return Err("Export must stay inside this project.".into());
    }
    let file = parent.join(relative.file_name().ok_or("Choose a filename.")?);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut handle = options.open(&file).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            "That file already exists. Choose another filename.".to_string()
        } else {
            format!("Create export: {e}")
        }
    })?;
    handle
        .write_all(body.as_bytes())
        .and_then(|_| handle.flush())
        .map_err(|e| format!("Export incomplete: {e}"))?;
    Ok(relative.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fenced_blocks_and_quotes_preserve_content_and_skip_unclosed_fences() {
        let text = "````rust title\r\n  a  \r\n```\r\n> data\r\n````\r\n>  café\r\n>\r\n> > nested\r\n~~~\r\nβ\r\n~~~\r\n```\r\n> not a quote";
        let t = targets(text);
        assert_eq!(t.len(), 4);
        assert_eq!(t[0].text, text);
        assert_eq!(t[1].text, "  a  \n```\n> data");
        assert_eq!(t[2].text, " café\n\n> nested");
        assert_eq!(t[3].ordinal, 2);
        let chat = vec![Message {
            role: "assistant",
            text: text.into(),
            turn: "t".into(),
        }];
        assert_eq!(copy_target(&chat, "code 2").unwrap().text, "β");
        assert!(copy_target(&chat, "code 0").is_err());
        assert!(copy_target(&chat, "quote 2").is_err());
    }
}
