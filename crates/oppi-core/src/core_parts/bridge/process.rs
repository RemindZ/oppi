//! Bound one invocation to one OPPi model step. Never print raw client output.
use super::*;
use ring::rand::{SecureRandom, SystemRandom};
use std::env;
use std::process::ExitStatus;
use std::sync::Weak;

const PIPE_ERROR: &str =
    "The subscription client closed its stream. Check the installed version and retry.";
const PRIVATE_DIR: &str =
    "Could not create a private working directory for the subscription client.";
const LIMIT: u64 = 8 * 1024 * 1024;

pub(super) fn nonce() -> Result<String, String> {
    let mut bytes = [0; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| PRIVATE_DIR)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(super) struct Run<'a> {
    pub client: Client,
    pub source: AuthSource,
    pub root: PathBuf,
    executable: Executable,
    scope: Option<&'a Weak<str>>,
}

pub struct Executable {
    bin: PathBuf,
    search: std::ffi::OsString,
    _verified: Option<fs::File>,
}

impl Executable {
    pub fn path(&self) -> &Path {
        &self.bin
    }
}

pub(super) fn setting(key: &str) -> Option<std::ffi::OsString> {
    #[cfg(test)]
    return cloud::setting(key).map(Into::into);
    #[cfg(not(test))]
    env::var_os(key)
}

pub(super) fn program(
    client: Client,
    project: Option<&Path>,
) -> Result<(PathBuf, std::ffi::OsString), String> {
    let current = env::current_dir()
        .and_then(fs::canonicalize)
        .map_err(|_| PRIVATE_DIR)?;
    let project = project
        .map(fs::canonicalize)
        .transpose()
        .map_err(|_| "Cannot verify the project directory for the subscription bridge.")?;
    let trusted = |p: &Path| {
        !p.starts_with(&current) && !project.as_ref().is_some_and(|dir| p.starts_with(dir))
    };
    let name = format!("{}{}", client.binary(), env::consts::EXE_SUFFIX);
    let path = setting("PATH");
    let dirs = env::split_paths(&path.unwrap_or_default())
        .filter(|p| p.is_absolute())
        .filter_map(|p| p.canonicalize().ok())
        .filter(|p| trusted(p))
        .filter(|p| client != Client::Copilot || !p.ends_with("copilot-shim"))
        .collect::<Vec<_>>();
    let bin = if client == Client::Claude
        && let Some(path) = setting("OPPI_CLAUDE_CODE_CLI")
    {
        let invalid =
            format!("Set OPPI_CLAUDE_CODE_CLI to an absolute path to {name} outside the project.");
        let path = PathBuf::from(path);
        if !path.is_absolute()
            || !path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(&name))
        {
            return Err(invalid);
        }
        path.canonicalize()
            .ok()
            .filter(|p| p.is_file() && trusted(p))
            .ok_or(invalid)?
    } else {
        dirs.iter()
            .map(|dir| dir.join(&name))
            .filter(|p| p.is_file())
            .filter_map(|p| p.canonicalize().ok())
            .find(|p| trusted(p))
            .ok_or_else(|| client.install().to_owned())?
    };
    if cfg!(windows)
        && client == Client::Claude
        && !bin
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err("OPPI_CLAUDE_CODE_CLI must point to a native claude.exe.".into());
    }
    // Copilot tries "gh auth token" when its own login expires. Keep that separate login out.
    let search = env::join_paths(dirs.into_iter().filter(|dir| {
        client != Client::Copilot
            || !["gh", "gh.exe", "gh.cmd", "gh.bat", "gh.com"]
                .iter()
                .any(|name| dir.join(name).is_file())
    }))
    .map_err(|_| client.install())?;
    Ok((bin, search))
}

/// Client-specific state never shares the project's config or the user's global
/// agent hooks. Refuse paths inside either worktree, including symlink targets.
fn outside_project(path: &Path, project: Option<&str>) -> Result<(), String> {
    let error = "Subscription profiles and temporary files must be outside the project.";
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(error.into());
    }
    let dir = path
        .ancestors()
        .find(|p| p.symlink_metadata().is_ok())
        .ok_or(error)?;
    let dir = fs::canonicalize(dir).map_err(|_| error)?;
    let cwd = env::current_dir()
        .and_then(fs::canonicalize)
        .map_err(|_| error)?;
    let project = project
        .map(fs::canonicalize)
        .transpose()
        .map_err(|_| error)?;
    if dir.starts_with(cwd) || project.is_some_and(|p| dir.starts_with(p)) {
        return Err(error.into());
    }
    Ok(())
}

pub(super) fn reject_custom(home: &Path, entries: &[&str]) -> Result<(), String> {
    let bad = "Remove custom settings, tools and hooks from the private subscription profile before connecting.";
    for name in entries {
        let path = home.join(name);
        let info = match path.symlink_metadata() {
            Ok(info) => info,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(bad.into()),
        };
        // Some clients initialize an empty MCP file at startup.
        if crate::checkpoints::link(&info)
            || !(info.is_file() && info.len() == 0
                || info.is_dir() && fs::read_dir(path).map_err(|_| bad)?.next().is_none())
        {
            return Err(bad.into());
        }
    }
    Ok(())
}

pub(super) fn read_settings(path: &Path) -> Result<Value, String> {
    let error = "Cannot verify the subscription client settings. Check the private profile.";
    let info = match path.symlink_metadata() {
        Ok(info) => info,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        Err(_) => return Err(error.into()),
    };
    if crate::checkpoints::link(&info) || !info.is_file() || info.len() > 1024 * 1024 {
        return Err(error.into());
    }
    if info.len() == 0 {
        return Ok(json!({}));
    }
    let config: Value =
        serde_json::from_reader(fs::File::open(path).map_err(|_| error)?).map_err(|_| error)?;
    if !config.is_object() {
        return Err(error.into());
    }
    Ok(config)
}

const CLAUDE_PREFIX: &str = "claude-plan-";

/// Named Claude.ai logins are owned by Claude Code. Inspect only directory
/// names, never the contents of a client profile.
pub fn claude_plan_profiles() -> Vec<String> {
    let Ok(parent) = profile_base() else {
        return vec![];
    };
    if !plain_dir(&parent).unwrap_or(false) || outside_project(&parent, None).is_err() {
        return vec![];
    }
    let Ok(entries) = fs::read_dir(parent) else {
        return vec![];
    };
    let mut names = entries
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name();
            let name = file.to_str()?.strip_prefix(CLAUDE_PREFIX)?;
            (AuthSource::valid_plan_profile(name) && plain_dir(&entry.path()).ok()?)
                .then(|| name.to_owned())
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn plain_dir(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !crate::checkpoints::link(&meta) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err("The subscription profile must be a private directory without links.".into()),
    }
}

pub(super) fn claude_dir(
    name: &str,
    project: Option<&str>,
    create: bool,
) -> Result<Option<PathBuf>, String> {
    if !AuthSource::valid_plan_profile(name) {
        return Err("Invalid Claude.ai profile name.".into());
    }
    dedicated_dir(&format!("{CLAUDE_PREFIX}{name}"), project, create)
}

fn dedicated_dir(
    name: &str,
    project: Option<&str>,
    create: bool,
) -> Result<Option<PathBuf>, String> {
    let dir = profile_path(name)?;
    outside_project(&dir, project)?;
    for path in [dir.parent().ok_or(PRIVATE_DIR)?, &dir] {
        if !plain_dir(path)? {
            if !create {
                return Ok(None);
            }
            private_dir(path)?;
            if !plain_dir(path)? {
                return Err(PRIVATE_DIR.into());
            }
        }
    }
    Ok(Some(dir))
}

fn private_dir(home: &Path) -> Result<(), String> {
    let mut dirs = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dirs.mode(0o700);
    }
    dirs.recursive(true)
        .create(home)
        .map_err(|_| "Cannot prepare the private subscription profile.".to_owned())
}

pub(super) fn profile_path(name: &str) -> Result<PathBuf, String> {
    Ok(profile_base()?.join(name))
}

fn profile_base() -> Result<PathBuf, String> {
    Ok(user_home_dir_for_auth()
        .filter(|p| p.is_absolute())
        .ok_or(PRIVATE_DIR)?
        .join(".oppi"))
}

pub(super) fn profile(
    cmd: &mut Command,
    name: &str,
    project: Option<&str>,
) -> Result<PathBuf, String> {
    let home = dedicated_dir(name, project, true)?.ok_or(PRIVATE_DIR)?;
    set_home(cmd, &home);
    Ok(home)
}

pub(super) fn set_home(cmd: &mut Command, home: &Path) {
    for key in [
        "HOME",
        "USERPROFILE",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "APPDATA",
        "LOCALAPPDATA",
    ] {
        cmd.env(key, home);
    }
}

impl Client {
    pub fn installed(self) -> bool {
        program(self, None).is_ok()
    }

    pub fn setup_advice(self, source: &AuthSource) -> String {
        program(self, None)
            .err()
            .unwrap_or_else(|| self.sign_in_hint(source))
    }

    pub fn executable(self, project: Option<&Path>) -> Result<Executable, String> {
        let (bin, search) = program(self, project)?;
        let _verified = if self == Self::Claude {
            claude_binary::verify(&bin)?
        } else {
            None
        };
        Ok(Executable {
            bin,
            search,
            _verified,
        })
    }
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        // Only the fresh, randomly named directory created in new(), never a user path.
        // On Windows a killed child can briefly hold the directory open even after
        // the launcher exits. Retry only this private directory, never a parent.
        for delay in [0, 15, 40, 100, 200] {
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
            match fs::remove_dir_all(&self.root) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) if cfg!(windows) => continue,
                Err(_) => break,
            }
        }
        eprintln!(
            "OPPi could not remove a temporary subscription folder. Check your temporary files."
        );
    }
}

impl<'a> Run<'a> {
    pub fn new(
        client: Client,
        scope: Option<&'a Weak<str>>,
        source: &AuthSource,
    ) -> Result<Self, String> {
        if !client.accepts(source) {
            return Err("Unsupported subscription profile for this client.".into());
        }
        let project = scope
            .map(|w| w.upgrade().ok_or("OPPi stopped waiting for the client."))
            .transpose()?;
        let executable = client.executable(project.as_deref().map(Path::new))?;
        let temp = env::temp_dir();
        outside_project(&temp, project.as_deref())?;
        let root = temp.join(format!("oppi-bridge-{}", nonce()?));
        #[cfg(unix)]
        let mut b = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        #[cfg(not(unix))]
        let b = fs::DirBuilder::new();
        b.create(&root).map_err(|_| PRIVATE_DIR)?;
        let run = Self {
            client,
            source: source.clone(),
            root,
            executable,
            scope,
        };
        // Copilot walks ancestors for skills. glab looks for repository-specific settings.
        // An empty repository confines discovery to our disposable directory, with or without git on PATH.
        if matches!(client, Client::Copilot | Client::GitLab) {
            for dir in [".git", ".git/objects", ".git/refs"] {
                fs::create_dir(run.root.join(dir)).map_err(|_| PRIVATE_DIR)?;
            }
            run.file(".git/HEAD", b"ref: refs/heads/main\n")?;
        }
        Ok(run)
    }

    pub fn file(&self, name: &str, content: &[u8]) -> Result<PathBuf, String> {
        let path = self.root.join(name);
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| PRIVATE_DIR)?;
        f.write_all(content).map_err(|_| PRIVATE_DIR)?;
        Ok(path)
    }

    pub fn command(&self) -> Result<Command, String> {
        let project = self.scope.and_then(Weak::upgrade);
        let mut cmd = Command::new(self.executable.path());
        cmd.current_dir(&self.root)
            .env_clear()
            .env("PATH", &self.executable.search);
        // Keep OS credential services and browser login functional. Never forward provider
        // tokens, network destinations, key helpers, active projects or runtime injection flags.
        for key in [
            "SystemRoot",
            "windir",
            "COMSPEC",
            "PATHEXT",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "HOMEDRIVE",
            "HOMEPATH",
            "USERNAME",
            "USER",
            "LOGNAME",
            "TEMP",
            "TMP",
            "TMPDIR",
            "LANG",
            "LC_ALL",
            "TERM",
            "COLORTERM",
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
            "SSH_TTY",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        match self.client {
            Client::Claude => {
                if let AuthSource::BridgeProfile(name) = &self.source {
                    let dir = claude_dir(name, project.as_deref(), false)?
                        .ok_or_else(|| self.client.sign_in_hint(&self.source))?;
                    cmd.env("CLAUDE_CONFIG_DIR", dir);
                } else if let Some(dir) = env::var_os("CLAUDE_CONFIG_DIR") {
                    let dir = PathBuf::from(dir);
                    outside_project(&dir, project.as_deref())?;
                    cmd.env("CLAUDE_CONFIG_DIR", dir);
                }
                cmd.args([
                    "--restricted",
                    "--setting-sources",
                    "",
                    "--strict-mcp-config",
                ])
                .env("DISABLE_AUTOUPDATER", "1")
                .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
                .env("CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL", "1")
                .env("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1")
                .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
                .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
                .env("CLAUDE_CODE_MAX_RETRIES", "0")
                .env("DISABLE_AUTO_COMPACT", "1")
                .env("ENABLE_TOOL_SEARCH", "false");
            }
            Client::GitLab => {
                for key in ["GLAB_CONFIG_DIR", "XDG_CONFIG_HOME"] {
                    if let Some(dir) = env::var_os(key) {
                        outside_project(Path::new(&dir), project.as_deref())?;
                        cmd.env(key, dir);
                    }
                }
                cmd.env("GITLAB_HOST", "gitlab.com")
                    .env("GITLAB_API_HOST", "gitlab.com")
                    .env("GLAB_API_PROTOCOL", "https")
                    .env("GLAB_SKIP_TLS_VERIFY", "false")
                    .env("GLAB_DEBUG", "false")
                    .env("GLAB_CHECK_UPDATE", "false")
                    .env("GLAB_SEND_TELEMETRY", "false")
                    .env("GLAB_NO_MINDER_PROMPT", "true")
                    .env("NO_COLOR", "1")
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", self.root.join("empty.gitconfig"));
            }
            Client::Google => google::isolate(&mut cmd, project.as_deref())?,
            Client::Kiro => kiro::isolate(self, &mut cmd, project.as_deref())?,
            Client::Muse => muse::isolate(&mut cmd, project.as_deref())?,
            Client::Kimi | Client::KimiChina => {
                kimi::isolate(&mut cmd, self.client, project.as_deref())?
            }
            Client::Grok => grok::isolate(&mut cmd, project.as_deref())?,
            Client::Vibe | Client::Copilot => {
                acp::isolate(&mut cmd, self.client, project.as_deref(), &self.root)?
            }
        }
        Ok(cmd)
    }

    pub fn probe(&self, args: &[&str]) -> Result<(ExitStatus, Vec<u8>), String> {
        self.probe_input(args, Vec::new())
    }

    pub fn probe_input(
        &self,
        args: &[&str],
        input: Vec<Vec<u8>>,
    ) -> Result<(ExitStatus, Vec<u8>), String> {
        let mut cmd = self.command()?;
        cmd.args(args);
        let mut bytes = Vec::new();
        let code = self.run(cmd, input, Duration::from_secs(20), |line| {
            if bytes.len() + line.len() > LIMIT as usize {
                return Err(PIPE_ERROR.into());
            }
            bytes.extend_from_slice(line);
            Ok(false)
        })?;
        Ok((code, bytes))
    }

    /// Each history batch ends in a no-query user frame. Only its zero-turn
    /// acknowledgement releases the next batch, so replay can never merge with the prompt.
    pub fn run(
        &self,
        cmd: Command,
        batches: Vec<Vec<u8>>,
        timeout: Duration,
        mut line: impl FnMut(&[u8]) -> Result<bool, String>,
    ) -> Result<ExitStatus, String> {
        let mut batches = batches.into_iter();
        self.exchange(cmd, timeout, |input, pipe| {
            if let Some(bytes) = input
                && !line(bytes)?
            {
                return Ok(());
            }
            if let Some(batch) = batches.next() {
                pipe.send(batch)?;
            } else if input.is_some() {
                return Err(PIPE_ERROR.into());
            }
            if batches.len() == 0 {
                pipe.close();
            }
            Ok(())
        })
    }

    /// The first invocation (None) starts the protocol. Writes run away from
    /// the reader so even a client blocked on a large prompt remains cancellable.
    pub fn exchange(
        &self,
        mut cmd: Command,
        timeout: Duration,
        mut frame: impl FnMut(Option<&[u8]>, &mut Pipe) -> Result<(), String>,
    ) -> Result<ExitStatus, String> {
        let start = Instant::now();
        let check = || {
            if self.scope.is_some_and(|owner| owner.strong_count() == 0) {
                Err("OPPi stopped the subscription request.")
            } else if start.elapsed() >= timeout {
                Err("Subscription client timed out. Check the login before retrying.")
            } else {
                Ok(())
            }
        };
        check()?;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| self.client.install())?;
        let mut stdin = child.stdin.take().ok_or(PIPE_ERROR)?;
        let stdout = child.stdout.take().ok_or(PIPE_ERROR)?;
        let mut child = Worker(child);
        #[cfg(windows)]
        let _job = oppi_sandbox::attach_windows_job_object(&child.0)
            .map_err(|_| "Cannot contain the subscription process. No prompt was sent.")?;

        let (tx, rx) = mpsc::sync_channel::<Result<Vec<u8>, ()>>(16);
        let (sender, steps) = mpsc::channel::<Vec<u8>>();
        let mut pipe = Pipe(Some(sender));
        let writer = tx.clone();
        std::thread::spawn(move || {
            for batch in steps {
                if stdin.write_all(&batch).and_then(|_| stdin.flush()).is_err() {
                    let _ = writer.send(Err(()));
                    return;
                }
            }
        });
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut total = 0u64;
            loop {
                let mut buf = Vec::new();
                match reader.by_ref().take(LIMIT + 1).read_until(b'\n', &mut buf) {
                    Ok(0) => {
                        let _ = tx.send(Ok(buf));
                        break;
                    }
                    Ok(n) if n as u64 <= LIMIT && total + n as u64 <= LIMIT * 6 => {
                        total += n as u64;
                        if tx.send(Ok(buf)).is_err() {
                            break;
                        }
                    }
                    _ => {
                        let _ = tx.send(Err(()));
                        break;
                    }
                }
            }
        });
        frame(None, &mut pipe)?;
        let mut ended = None;
        loop {
            check()?;
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(Ok(bytes)) if bytes.is_empty() => {
                    if pipe.0.is_some() {
                        return Err(PIPE_ERROR.into());
                    }
                    break;
                }
                Ok(Ok(bytes)) => {
                    frame(Some(&bytes), &mut pipe)?;
                }
                Ok(Err(_)) => return Err(PIPE_ERROR.into()),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if child.0.try_wait().map_err(|_| PIPE_ERROR)?.is_some()
                        && (pipe.0.is_some()
                            || ended.get_or_insert_with(Instant::now).elapsed()
                                > Duration::from_secs(1))
                    {
                        return Err(PIPE_ERROR.into());
                    }
                }
            }
        }
        loop {
            check()?;
            if let Some(code) = child.0.try_wait().map_err(|_| PIPE_ERROR)? {
                return Ok(code);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

pub(super) struct Pipe(Option<mpsc::Sender<Vec<u8>>>);
impl Pipe {
    pub fn send(&self, data: Vec<u8>) -> Result<(), String> {
        self.0
            .as_ref()
            .ok_or(PIPE_ERROR)?
            .send(data)
            .map_err(|_| PIPE_ERROR.into())
    }
    pub fn close(&mut self) {
        self.0.take();
    }
}

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
