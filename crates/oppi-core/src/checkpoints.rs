//! File checkpoints live next to the event store. Only metadata crosses RPC.
//! Never reset Git, run a shell, or deduce a prior file from model output.
use super::*;
use ring::digest::{SHA256, digest};
use std::io::{self, Seek, SeekFrom};

const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_JOURNAL: u64 = 64 * 1024 * 1024;
const KEEP: usize = 32;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewindParams {
    pub thread_id: String,
    #[serde(default)]
    pub turn_id: Option<String>,
    #[serde(default)]
    pub redo: bool,
    pub sandbox_policy: SandboxPolicy,
    /// Returned by preview. Refuse an outdated confirmation.
    #[serde(default)]
    pub confirm: Option<String>,
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Ledger {
    cwd: String,
    cursor: usize,
    turns: Vec<Batch>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Batch {
    turn: String,
    at: u64,
    changes: Vec<Change>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Change {
    path: String,
    before: Option<String>,
    after: String,
}

struct Replacement {
    path: PathBuf,
    expected: Option<Vec<u8>>,
    target: Option<Vec<u8>>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn single_link(file: &fs::File) -> io::Result<bool> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: File owns the live handle and info is writable for the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the successful call initialized all fields.
        Ok(unsafe { info.assume_init() }.nNumberOfLinks == 1)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(file.metadata()?.nlink() == 1)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = file;
        Ok(false)
    }
}

fn check_components(root: &Path, relative: &Path) -> io::Result<()> {
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(invalid("Expected a file inside this project."));
    }
    let mut at = root.to_path_buf();
    for component in relative.components() {
        at.push(component);
        match fs::symlink_metadata(&at) {
            Ok(meta) if link(&meta) => return Err(invalid("Linked paths cannot be checkpointed.")),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn check_file_path(cwd: &str, path: &Path, store: Option<&Path>) -> io::Result<()> {
    if store.is_some_and(|dir| path.starts_with(dir)) {
        return Err(invalid("OPPi session storage is private."));
    }
    let root = Path::new(cwd);
    let rel = path
        .strip_prefix(root)
        .map_err(|_| invalid("Outside the project."))?;
    if rel.as_os_str().is_empty() {
        return Ok(());
    }
    if rel.components().any(|part| {
        let s = part.as_os_str().to_string_lossy();
        s.eq_ignore_ascii_case("runtime-store")
            && rel
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(".oppi"))
    }) {
        return Err(invalid("OPPi session storage is private."));
    }
    check_components(root, rel)
}

fn open_regular(path: &Path, write: bool) -> io::Result<Option<fs::File>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if link(&meta) || !meta.is_file() => {
            return Err(invalid("Expected a regular file, not a link or directory."));
        }
        Ok(meta) if write && meta.permissions().readonly() => {
            return Err(invalid("File is read-only. No changes were made."));
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    let mut options = fs::OpenOptions::new();
    options.read(true).write(write);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        if write {
            options.share_mode(0);
        }
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if link(&meta) || !meta.is_file() || !single_link(&file)? {
        return Err(invalid(
            "Reparse points and hard links cannot be checkpointed.",
        ));
    }
    Ok(Some(file))
}

fn read_limited(file: &mut fs::File, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("File exceeds the checkpoint size limit."));
    }
    Ok(bytes)
}
fn read_current(path: &Path, write: bool) -> io::Result<Option<Vec<u8>>> {
    open_regular(path, write)?
        .map(|mut f| read_limited(&mut f, MAX_FILE))
        .transpose()
}

fn create_private(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

impl Ledger {
    fn open(path: &Path, cwd: &str) -> io::Result<Self> {
        let Some(mut file) = open_regular(path, false)? else {
            return Ok(Self {
                cwd: cwd.to_string(),
                ..Default::default()
            });
        };
        let bytes = read_limited(&mut file, MAX_JOURNAL)?;
        let ledger: Self = serde_json::from_slice(&bytes)
            .map_err(|_| invalid("Could not read checkpoint data."))?;
        if ledger.cwd != cwd || ledger.cursor > ledger.turns.len() {
            return Err(invalid("Checkpoint data does not belong to this project."));
        }
        Ok(ledger)
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_JOURNAL {
            return Err(invalid("This checkpoint exceeds 64 MiB."));
        }
        let parent = path
            .parent()
            .ok_or_else(|| invalid("Invalid checkpoint storage."))?;
        fs::create_dir_all(parent)?;
        if link(&fs::symlink_metadata(parent)?) {
            return Err(invalid("Linked checkpoint folder."));
        }
        let temp = path.with_extension(format!("{}-{}.tmp", std::process::id(), now_millis()));
        let mut file = create_private(&temp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    fn record(&mut self, turn: &str, change: Change) -> io::Result<()> {
        self.turns.truncate(self.cursor);
        if self.turns.last().is_none_or(|b| b.turn != turn) {
            self.turns.push(Batch {
                turn: turn.into(),
                at: now_millis(),
                changes: Vec::new(),
            });
        }
        let changes = &mut self.turns.last_mut().expect("active checkpoint").changes;
        if let Some(old) = changes.iter_mut().find(|c| c.path == change.path) {
            if Some(&old.after) != change.before.as_ref() {
                return Err(invalid(
                    "File changed independently during this turn. Review the file before editing again.",
                ));
            }
            old.after = change.after;
        } else {
            changes.push(change);
        }
        while self.turns.len() > 1
            && (self.turns.len() > KEEP || serde_json::to_vec(self)?.len() as u64 > MAX_JOURNAL)
        {
            self.turns.remove(0);
        }
        self.cursor = self.turns.len();
        Ok(())
    }
}

impl Replacement {
    fn apply(&self, reverse: bool) -> io::Result<()> {
        let (from, to) = if reverse {
            (&self.target, &self.expected)
        } else {
            (&self.expected, &self.target)
        };
        let mut current = open_regular(&self.path, true)?;
        let bytes = current
            .as_mut()
            .map(|f| read_limited(f, MAX_FILE))
            .transpose()?;
        if &bytes != from {
            return Err(invalid("File changed after preview. No overwrite."));
        }
        if from == to {
            return Ok(());
        }
        if let Some(target) = to {
            match current {
                Some(mut file) => {
                    let write = |f: &mut fs::File, data: &[u8]| -> io::Result<()> {
                        f.seek(SeekFrom::Start(0))?;
                        f.write_all(data)?;
                        f.set_len(data.len() as u64)?;
                        f.sync_data()
                    };
                    if let Err(e) = write(&mut file, target) {
                        if write(&mut file, from.as_deref().unwrap_or_default()).is_err() {
                            return Err(invalid(format!(
                                "Write and recovery failed for {}. Original data is in the checkpoint store.",
                                self.path.display()
                            )));
                        }
                        return Err(e);
                    }
                }
                None => {
                    let mut file = fs::File::create_new(&self.path)?;
                    if let Err(e) = file.write_all(target).and_then(|_| file.sync_data()) {
                        drop(file);
                        let _ = fs::remove_file(&self.path);
                        return Err(e);
                    }
                }
            }
        } else {
            // Only a new file from this exact checkpoint can reach this branch.
            drop(current);
            if &read_current(&self.path, true)? != from {
                return Err(invalid("File changed before removal."));
            }
            fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

fn protected(relative: &Path) -> bool {
    relative.components().any(|c| {
        let name = c.as_os_str().to_string_lossy().to_lowercase();
        matches!(
            name.as_str(),
            ".git"
                | ".oppi"
                | ".ssh"
                | ".codex"
                | "auth.json"
                | ".npmrc"
                | ".pypirc"
                | ".mcp.json"
                | ".claude.json"
        ) || name.starts_with(".env")
            || name.ends_with(".pem")
            || name.ends_with(".key")
            || name.contains(':')
            || cfg!(windows) && name.ends_with(['.', ' '])
    })
}

fn check_target(
    cwd: &str,
    relative: &Path,
    policy: &SandboxPolicy,
    store: &Path,
) -> io::Result<PathBuf> {
    if protected(relative) {
        return Err(invalid("Protected path."));
    }
    let path = Path::new(cwd).join(relative);
    check_file_path(cwd, &path, Some(store))?;
    if !file_path_allowed_by_roots(&path, cwd, policy, true)
        || policy.permission_profile.mode == PermissionMode::ReadOnly
    {
        return Err(invalid(
            "Read-only mode or project permissions prevent restoration.",
        ));
    }
    let request = SandboxExecRequest {
        command: "file-tool:restore".to_string(),
        cwd: cwd.to_string(),
        writes_files: true,
        uses_network: false,
        touches_protected_path: false,
        touched_paths: vec![path.to_string_lossy().to_string()],
    };
    match evaluate_exec(policy, &request) {
        PolicyDecision::Deny { reason } => Err(invalid(reason)),
        PolicyDecision::Ask { reason, .. } if reason.contains("protected path") => {
            Err(invalid(reason))
        }
        _ => Ok(path),
    }
}

fn journal_path(root: &Path, thread_id: &str) -> io::Result<PathBuf> {
    if !thread_id.starts_with("thread-") || !thread_id[7..].bytes().all(|c| c.is_ascii_digit()) {
        return Err(invalid("Invalid checkpoint thread."));
    }
    let relative = PathBuf::from("checkpoints").join(format!("{thread_id}.json"));
    check_components(root, &relative)?;
    Ok(root.join(relative))
}

impl Runtime {
    pub fn set_checkpoint_store(&mut self, store: PathBuf) {
        self.checkpoint_store = Some(store);
    }

    pub(super) fn write_checked(
        &self,
        turn: &Turn,
        cwd: &str,
        path: &Path,
        expected: Option<&[u8]>,
        content: &[u8],
    ) -> io::Result<()> {
        let store = self.checkpoint_store.as_deref();
        let rel = path
            .strip_prefix(cwd)
            .map_err(|_| invalid("Outside project."))?;
        let path = if let Some(store) = store {
            let policy =
                self.sandbox_policy_for_turn(turn, cwd, default_file_tool_policy(cwd, true));
            check_target(cwd, rel, &policy, store)?
        } else {
            check_file_path(cwd, path, None)?;
            path.to_path_buf()
        };
        let name = rel.to_str().ok_or_else(|| invalid("Invalid file path."))?;
        if content.len() as u64 > MAX_FILE {
            return Err(invalid("File exceeds the 8 MiB checkpoint limit."));
        }
        let before = read_current(&path, true)?;
        if expected.is_some() && before.as_deref() != expected {
            return Err(invalid("File changed during editing. Read it again."));
        }
        if before.as_deref() == Some(content) {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        check_file_path(cwd, &path, store)?;
        let update = Replacement {
            path,
            expected: before,
            target: Some(content.into()),
        };
        let Some(store) = store else {
            return update.apply(false);
        };
        let journal = journal_path(store, &turn.thread_id)?;
        let previous = Ledger::open(&journal, cwd)?;
        let mut ledger = previous.clone();
        ledger.record(
            &turn.id,
            Change {
                path: name.to_string(),
                before: update.expected.as_ref().map(|b| STANDARD.encode(b)),
                after: STANDARD.encode(content),
            },
        )?;
        // Save before mutation. Keep the prior redo branch until the write succeeds.
        ledger.save(&journal)?;
        if let Err(e) = update.apply(false) {
            // If recovery itself failed, keep the copy of the pre-write bytes.
            if read_current(&update.path, false).is_ok_and(|bytes| bytes == update.expected) {
                previous.save(&journal).map_err(|err| {
                    invalid(format!(
                        "{e} Could not restore the previous checkpoint list: {err}"
                    ))
                })?;
            }
            return Err(e);
        }
        Ok(())
    }

    pub fn rewind(&mut self, params: RewindParams) -> Result<Value, RuntimeError> {
        let id = &params.thread_id;
        let cwd = self.thread(id)?.project.cwd.clone();
        self.refresh_shell_tasks();
        let data = self.preview_or_apply(&params, &cwd).map_err(|e| {
            RuntimeError::new(
                "checkpoint",
                RuntimeErrorCategory::InvalidRequest,
                e.to_string(),
            )
        })?;
        if data["applied"] == true {
            let action = if params.redo { "Reapplied" } else { "Rewound" };
            self.event(id,None,EventKind::Diagnostic{ diagnostic:Diagnostic{
                level:DiagnosticLevel::Info,
                message: format!("{action} file changes. Inspect the current files before relying on earlier edits."),
                metadata:BTreeMap::from([("component".into(),"oppi.rewind".into())])
            }});
        }
        Ok(data)
    }

    fn preview_or_apply(&self, params: &RewindParams, cwd: &str) -> io::Result<Value> {
        let store = self
            .checkpoint_store
            .as_deref()
            .ok_or_else(|| invalid("Rewind needs a persistent session store."))?;
        let journal = journal_path(store, &params.thread_id)?;
        let mut ledger = Ledger::open(&journal, cwd)?;
        let redo = params.redo;
        let list=ledger.turns[..ledger.cursor].iter().rev().map(|b|json!({
            "turnId":b.turn,"at":b.at,"paths":b.changes.iter().map(|c|c.path.clone()).collect::<Vec<_>>()
        })).collect::<Vec<_>>();
        let mut out = json!({"checkpoints":list,"canRedo":ledger.cursor<ledger.turns.len(),
            "applied":false,"redo":redo});
        if !redo && params.turn_id.is_none() {
            return Ok(out);
        }
        let end = if redo {
            ledger.turns.len()
        } else {
            ledger.turns[..ledger.cursor]
                .iter()
                .position(|b| Some(&b.turn) == params.turn_id.as_ref())
                .ok_or_else(|| {
                    invalid(
                        "No such checkpoint in this session. Use /rewind to see available turns.",
                    )
                })?
        };
        if end == ledger.cursor {
            return Err(invalid("There are no file changes to redo."));
        }
        let window = &ledger.turns[ledger.cursor.min(end)..ledger.cursor.max(end)];
        let fingerprint = digest(
            &SHA256,
            &serde_json::to_vec(&(ledger.cursor, end, &window))?,
        );
        let token = URL_SAFE_NO_PAD.encode(fingerprint.as_ref());
        out["token"] = json!(token);
        out["turns"] = json!(window.iter().map(|b| &b.turn).collect::<Vec<_>>());
        let mut chain: BTreeMap<&str, (&Option<String>, &str, bool)> = BTreeMap::new();
        for change in window.iter().flat_map(|b| &b.changes) {
            chain
                .entry(&change.path)
                .and_modify(|seq| {
                    seq.2 |= Some(seq.1) != change.before.as_deref();
                    seq.1 = &change.after;
                })
                .or_insert((&change.before, &change.after, false));
        }
        let mut files = Vec::new();
        let mut ops = Vec::new();
        let mut conflicts = Vec::<String>::new();
        if self.plans.contains_key(&params.thread_id)
            || self.turns.values().any(|t| {
                t.thread_id == params.thread_id
                    && matches!(
                        t.status,
                        TurnStatus::Running
                            | TurnStatus::WaitingForApproval
                            | TurnStatus::WaitingForUser
                            | TurnStatus::Queued
                    )
            })
            || self
                .agent_runs
                .values()
                .any(|a| matches!(a.status, AgentRunStatus::Running | AgentRunStatus::Blocked))
            || self
                .shell_tasks
                .values()
                .any(|t| matches!(t.status, ShellTaskStatus::Running))
        {
            conflicts.push("Finish pending work before rewinding files.".into());
        }
        if params.confirm.as_ref().is_some_and(|s| s != &token) {
            conflicts.push("Checkpoints changed. Preview again.".into());
        }
        let decode = |s: &str| {
            STANDARD
                .decode(s)
                .map_err(|_| invalid("Corrupt checkpoint content."))
        };
        for (name, (before, after, changed_between)) in chain {
            let before = before.as_deref().map(decode).transpose()?;
            let after = Some(decode(after)?);
            let (expected, target) = if redo {
                (before, after)
            } else {
                (after, before)
            };
            let action = if target.is_none() {
                "remove"
            } else if expected.is_none() {
                "create"
            } else {
                "restore"
            };
            let mut item = json!({"path":name,"action":action,"beforeBytes":expected.as_ref().map(Vec::len),"afterBytes":target.as_ref().map(Vec::len)});
            let check = (|| {
                let path = check_target(cwd, Path::new(name), &params.sandbox_policy, store)?;
                if changed_between || read_current(&path, true)? != expected {
                    return Err(invalid("File changed outside OPPi. Keep your changes."));
                }
                if path.parent().is_none_or(|p| !p.is_dir()) {
                    return Err(invalid("The parent directory is missing."));
                }
                ops.push(Replacement {
                    path,
                    expected,
                    target,
                });
                Ok(())
            })();
            if let Err(e) = check {
                item["conflict"] = json!(e.to_string());
                conflicts.push(format!("{name} · {e}"));
            }
            files.push(item);
        }
        out["files"] = json!(files);
        out["conflicts"] = json!(conflicts);
        if !conflicts.is_empty() || params.confirm.is_none() {
            return Ok(out);
        }
        let mut completed = 0;
        let result = (|| {
            for op in &ops {
                check_file_path(cwd, &op.path, Some(store))?;
                op.apply(false)?;
                completed += 1;
            }
            ledger.cursor = end;
            ledger.save(&journal)
        })();
        if let Err(e) = result {
            let mut failed = Vec::new();
            for op in ops[..completed].iter().rev() {
                if check_file_path(cwd, &op.path, Some(store))
                    .and_then(|_| op.apply(true))
                    .is_err()
                {
                    failed.push(op.path.display().to_string());
                }
            }
            return Err(if failed.is_empty() {
                invalid(format!("Rewind stopped. Prior operations rolled back. {e}"))
            } else {
                invalid(format!(
                    "Partial recovery. Inspect {} before continuing. {e}",
                    failed.join(", ")
                ))
            });
        }
        out["applied"] = json!(true);
        out["canRedo"] = json!(ledger.cursor < ledger.turns.len());
        Ok(out)
    }
}
