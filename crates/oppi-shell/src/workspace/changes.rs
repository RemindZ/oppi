//! Explicit, local worktree inspection. Paths from Git remain arguments, never shell input.
use super::*;
mod unified;
pub(crate) use unified::PatchIndex;

const STATUS_BYTES: u64 = 4 * 1024 * 1024;
const PATCH_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Staged,
    Unstaged,
    Untracked,
}
impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Unstaged => "unstaged",
            Self::Untracked => "untracked",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub path: String,
    pub original: Option<String>,
    pub stage: Stage,
    pub status: &'static str,
    pub hidden: bool,
}
impl Change {
    pub fn label(&self) -> String {
        let text = match &self.original {
            Some(a) => format!("{a} → {}", self.path),
            None => self.path.clone(),
        };
        clean_text(&text).replace(['\t', '\n'], " ")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Changes {
    pub root: PathBuf,
    pub branch: String,
    pub files: Vec<Change>,
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct Filter {
    pub stage: Option<Stage>,
    pub path: String,
}

impl Filter {
    pub fn parse(args: &str) -> Self {
        let (first, rest) = split(args);
        let stage = match first {
            "staged" | "--staged" | "--cached" => Some(Stage::Staged),
            "unstaged" | "--unstaged" => Some(Stage::Unstaged),
            "untracked" | "--untracked" => Some(Stage::Untracked),
            _ => None,
        };
        let path = if stage.is_some() { rest } else { args };
        let path = path.strip_prefix("-- ").unwrap_or(path);
        let path = path_argument(path);
        let path = path.strip_prefix("./").unwrap_or(path);
        let path = if cfg!(windows) {
            path.replace('\\', "/")
        } else {
            path.to_owned()
        };
        Self { stage, path }
    }
    pub fn includes(&self, change: &Change) -> bool {
        self.stage.is_none_or(|s| s == change.stage)
            && (self.path.is_empty()
                || self.path == change.path
                || change.original.as_deref() == Some(&self.path))
    }
}

/// Read at most 'limit' bytes. Drain concurrently so a full pipe cannot deadlock
/// the child. Bound the wait even if a repository helper retains an open pipe.
fn git(dir: &Path, args: &[&str], limit: u64) -> Result<Vec<u8>, String> {
    let mut child = Command::new("git")
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env_remove("GIT_EXTERNAL_DIFF")
        .args([
            "--no-pager",
            "--no-optional-locks",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-c",
            "core.quotePath=false",
        ])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start Git. Check that git is on PATH. {e}"))?;
    let stdout = child.stdout.take().expect("piped git output");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = tx.send(result);
    });
    let started = Instant::now();
    let timeout = Duration::from_secs(8);
    let cancel = |child: &mut Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    let bytes = match rx.recv_timeout(timeout) {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(e)) => {
            cancel(&mut child);
            return Err(format!("Read Git output: {e}"));
        }
        Err(_) => {
            cancel(&mut child);
            return Err("Git took too long to respond. Try /diff again.".into());
        }
    };
    if bytes.len() as u64 > limit {
        cancel(&mut child);
        return Err(if limit == PATCH_BYTES {
            "Patch exceeds 256 KiB. Open this file in your editor."
        } else {
            "Git returned too many files. Narrow the worktree or adjust ignored paths."
        }
        .into());
    }
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => return Ok(bytes),
            Ok(Some(_)) => {
                return Err(if args.first() == Some(&"rev-parse") {
                    "Open /diff inside a trusted Git worktree."
                } else {
                    "Git could not read these changes. Run git status in this project for details."
                }
                .into());
            }
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                cancel(&mut child);
                return Err("Git did not finish in time.".into());
            }
        }
    }
}

fn protected(path: &str, extra: &[String]) -> bool {
    let path = path.replace('\\', "/").to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    DEFAULT_TURN_PROTECTED_PATTERNS
        .iter()
        .copied()
        .chain([".oppi/", ".git/", ".codex/", ".agents/", "auth.json"])
        .chain(extra.iter().map(String::as_str))
        .any(|pattern| {
            let lower = pattern.replace('\\', "/").to_lowercase();
            let pattern = lower.trim_start_matches("./");
            if let Some(dir) = pattern.strip_suffix('/') {
                return format!("/{path}/").contains(&format!("/{dir}/"));
            }
            let candidate = if pattern.contains('/') {
                path.as_str()
            } else {
                name
            };
            if !pattern.contains('*') {
                return candidate == pattern || candidate.ends_with(&format!("/{pattern}"));
            }
            let mut rest = candidate;
            for (i, piece) in pattern.split('*').enumerate() {
                if piece.is_empty() {
                    continue;
                }
                let Some(pos) = rest.find(piece) else {
                    return false;
                };
                if i == 0 && pos != 0 {
                    return false;
                }
                rest = &rest[pos + piece.len()..];
            }
            pattern.ends_with('*') || candidate.ends_with(pattern.rsplit('*').next().unwrap_or(""))
        })
}

fn decode_path(raw: &[u8]) -> Result<String, String> {
    let s = std::str::from_utf8(raw)
        .map_err(|_| "This worktree contains a non-UTF-8 path. Use git status to inspect it.")?;
    if s.is_empty()
        || Path::new(s)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err("Unexpected path in Git status.".into());
    }
    Ok(s.into())
}

fn parse_status(root: PathBuf, bytes: &[u8], extra: &[String]) -> Result<Changes, String> {
    let mut records = bytes.split(|b| *b == 0).filter(|b| !b.is_empty());
    let mut files = Vec::new();
    let mut branch = String::new();
    while let Some(record) = records.next() {
        if let Some(head) = record.strip_prefix(b"## ") {
            branch = clean_text(&String::from_utf8_lossy(head));
            continue;
        }
        if record.len() < 4 || record[2] != b' ' {
            return Err("Unexpected Git status record.".into());
        }
        let pair = &record[..2];
        let path = decode_path(&record[3..])?;
        // -z lists the destination first. The next NUL-delimited record is the old name.
        let original = if pair.iter().any(|c| matches!(c, b'R' | b'C')) {
            Some(decode_path(
                records.next().ok_or("Missing source for a Git rename.")?,
            )?)
        } else {
            None
        };
        let hidden =
            protected(&path, extra) || original.as_deref().is_some_and(|p| protected(p, extra));
        let mut push = |stage, status, old: Option<String>| {
            files.push(Change {
                stage,
                status,
                path: path.clone(),
                original: old,
                hidden,
            })
        };
        if pair == b"??" {
            push(Stage::Untracked, "new", None);
            continue;
        }
        if matches!(pair, b"DD" | b"AU" | b"UD" | b"UA" | b"DU" | b"AA" | b"UU") {
            push(Stage::Unstaged, "conflict", None);
            continue;
        }
        for (&code, stage) in pair.iter().zip([Stage::Staged, Stage::Unstaged]) {
            let status = match code {
                b' ' | b'!' => continue,
                b'A' => "added",
                b'D' => "deleted",
                b'R' => "renamed",
                b'C' => "copied",
                b'T' => "type",
                _ => "modified",
            };
            let old = if matches!(code, b'R' | b'C') {
                original.clone()
            } else {
                None
            };
            push(stage, status, old);
        }
    }
    files.sort_by_key(|c| c.stage as u8);
    Ok(Changes {
        root,
        branch,
        files,
    })
}

pub(crate) fn list(cwd: &Path, extra: &[String]) -> Result<Changes, String> {
    let bytes = git(cwd, &["rev-parse", "--show-toplevel"], 32768)?;
    let dir = std::str::from_utf8(&bytes)
        .map_err(|_| "Cannot display the current worktree path.")?
        .trim_end_matches(['\n', '\r']);
    let root = PathBuf::from(dir);
    if !root.is_absolute() {
        return Err("Git did not return a worktree root.".into());
    }
    let bytes = git(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--ignore-submodules=dirty",
        ],
        STATUS_BYTES,
    )?;
    parse_status(root, &bytes, extra)
}

fn untracked(root: &Path, path: &str) -> Result<String, String> {
    let file = root.join(path);
    let meta = fs::symlink_metadata(&file).map_err(|_| "File changed. Refresh /diff.")?;
    if !meta.is_file() {
        return Ok("Links and special files are not previewed.".into());
    }
    let actual = file
        .canonicalize()
        .map_err(|_| "File changed. Refresh /diff.")?;
    let root = root
        .canonicalize()
        .map_err(|_| "Worktree is unavailable.")?;
    if actual != root.join(path) {
        return Ok("Linked paths are not previewed.".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(&actual)
        .and_then(|f| f.take(PATCH_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| "Unable to read the new file.")?;
    if bytes.len() as u64 > PATCH_BYTES {
        return Ok("New file exceeds 256 KiB. Open it in your editor.".into());
    }
    if bytes.is_empty() {
        return Ok("New empty file.".into());
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok("Binary or non-UTF-8 file.".into());
    };
    if text.contains('\0') {
        return Ok("Binary file.".into());
    }
    let mut preview = format!(
        "--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n",
        text.lines().count()
    );
    for line in text.lines() {
        preview.push('+');
        preview.push_str(line);
        preview.push('\n');
    }
    if !text.ends_with('\n') {
        preview.push_str("\\ No newline at end of file\n");
    }
    Ok(preview)
}

pub(crate) fn patch(root: &Path, file: &Change) -> Result<String, String> {
    if file.hidden {
        return Ok("Protected path. Contents hidden.".into());
    }
    let text = if file.stage == Stage::Untracked {
        untracked(root, &file.path)?
    } else {
        let mut args = vec![
            "diff",
            "--no-color",
            "--no-relative",
            "--no-ext-diff",
            "--no-textconv",
            "--no-indent-heuristic",
            "--ignore-submodules=dirty",
        ];
        if file.stage == Stage::Staged {
            args.push("--cached");
        }
        args.push("--");
        if let Some(old) = &file.original {
            args.push(old);
        }
        args.push(&file.path);
        let bytes = git(root, &args, PATCH_BYTES)?;
        if bytes.is_empty() {
            return Ok("No changes to show. Refresh /diff if the file changed.".into());
        }
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Ok(clean_text(&text))
}

pub(super) fn command(session: &mut ShellSession, args: &str, as_json: bool) -> Result<(), String> {
    let filter = Filter::parse(args);
    let state = list(
        Path::new(&session.cwd),
        &session.permission_sandbox_settings.protected_patterns,
    )?;
    let mut result = Vec::new();
    let mut lines = vec![format!("Changes · {}", state.branch)];
    for file in state.files.iter().filter(|file| filter.includes(file)) {
        let mut item = json!({"path":file.path,"stage":file.stage.label(),"status":file.status,"original":file.original,"protected":file.hidden});
        if !as_json {
            let flag = if file.hidden { " · protected" } else { "" };
            lines.push(format!(
                "  {:<10} {:<9} {}{flag}",
                file.stage.label(),
                file.status,
                file.label()
            ));
        }
        if !filter.path.is_empty() {
            let body = patch(&state.root, file)?;
            let info = PatchIndex::build(&body, |_| 1);
            if !info.hunks.is_empty() {
                if as_json {
                    item["lines"] =
                        json!({"added":info.added,"removed":info.removed,"hunks":info.hunks.len()});
                } else {
                    lines.push(format!("  {}", info.summary()));
                }
            }
            if as_json {
                item["patch"] = Value::String(body);
            } else {
                lines.push(body);
            }
        }
        result.push(item);
    }
    if as_json {
        return session.print_value(
            "diff",
            json!({"root":state.root,"branch":state.branch,"files":result}),
            true,
        );
    }
    if result.is_empty() {
        lines.push(
            if filter == Filter::default() {
                "Working tree clean."
            } else {
                "No matching changes. Paths are relative to the worktree root."
            }
            .into(),
        );
    } else if filter.path.is_empty() {
        lines.push("Use /diff [staged|unstaged|untracked] <path> to inspect a file.".into());
    }
    session.print_text(&lines.join("\n"), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn git_records_are_nul_delimited_and_rename_sources_stay_private() {
        let status=b"## feature\x00RM renamed.txt\x00.env.dev\x00UU a b\x00?? creds/secret.json\x00?? a[1].md\x00";
        let result = parse_status(PathBuf::new(), status, &["creds/*.json".into()]).unwrap();
        assert_eq!(result.branch, "feature");
        assert_eq!(result.files.len(), 5);
        assert!(result.files[0].hidden);
        assert!(result.files[1].hidden);
        assert_eq!(result.files[2].status, "conflict");
        assert!(result.files[3].hidden);
        assert!(!result.files[4].hidden);
        assert_eq!(
            Filter::parse("--staged renamed.txt").stage,
            Some(Stage::Staged)
        );
        assert_eq!(Filter::parse("-- staged").path, "staged");
        assert!(parse_status(PathBuf::new(), b"R  orphan\x00", &[]).is_err());
        assert!(parse_status(PathBuf::new(), b"?? ../outside\x00", &[]).is_err());
    }
    #[test]
    fn preview_respects_private_paths_and_rejects_terminal_controls() {
        for file in [
            "dir/.ENV.development",
            "nested/private.pem",
            "key.KEY",
            ".git/config",
            "keys/.ssh/id",
            "dir/.oppi/agent/auth.json",
            "dir/oppi-accounts.dat",
            "dir/application_default_credentials.json",
            "folder/.mcp.json",
        ] {
            assert!(protected(file, &[]), "{file}");
        }
        assert!(!protected("hello/envelope.md", &[]));
        assert!(!protected("folder/example.txt", &[]));
        assert_eq!(clean_text("ok\x1b]52;bad\x07\u{009B}\r\n+ok"), "ok\n+ok");
    }
}
