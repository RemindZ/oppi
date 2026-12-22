//! Changing project creates a fresh server and UI. The old server stays alive
//! until its replacement has successfully opened and loaded the destination.
use super::*;

#[derive(Clone)]
pub(crate) struct Projects {
    pub server: PathBuf,
    origin: PathBuf,
    override_root: Option<PathBuf>,
    previous: Vec<(PathBuf, String)>,
}

pub(crate) fn project_path(path: &Path) -> Result<PathBuf, String> {
    let path = path
        .canonicalize()
        .map_err(|e| format!("Open folder: {e}"))?;
    if !path.is_dir() {
        return Err("Choose an existing project directory.".into());
    }
    #[cfg(windows)]
    {
        let text = path
            .to_str()
            .ok_or("Choose a folder with a readable name.")?;
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{unc}")));
        }
        if let Some(disk) = text.strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(disk));
        }
    }
    Ok(path)
}

impl Projects {
    pub fn new(server: PathBuf, cwd: &Path) -> Self {
        let server = server.canonicalize().unwrap_or(server);
        let override_root = env::var_os("OPPI_RUNTIME_STORE_DIR")
            .filter(|s| !s.is_empty())
            .map(|p| cwd.join(p));
        Self {
            server,
            origin: cwd.to_owned(),
            override_root,
            previous: vec![],
        }
    }

    pub fn storage(&self, cwd: &Path) -> PathBuf {
        let Some(root) = &self.override_root else {
            return cwd.join(".oppi").join("runtime-store");
        };
        if cwd == self.origin {
            return root.clone();
        }
        let digest = ring::digest::digest(&ring::digest::SHA256, cwd.to_string_lossy().as_bytes());
        root.join("workspaces")
            .join(URL_SAFE_NO_PAD.encode(&digest.as_ref()[..16]))
    }

    pub fn recent(&self) -> impl Iterator<Item = &PathBuf> {
        self.previous.iter().rev().map(|(p, _)| p)
    }

    pub fn resume_command(&self, cwd: &str, id: &str) -> String {
        let command = exit_resume_command(id);
        if self.origin == Path::new(cwd) {
            return command;
        }
        let store = self.storage(Path::new(cwd)).display().to_string();
        if cfg!(windows) {
            let path = cwd.replace('\'', "''");
            let run = if self.override_root.is_some() {
                format!(
                    "$oldStore = $env:OPPI_RUNTIME_STORE_DIR; try {{ $env:OPPI_RUNTIME_STORE_DIR = '{}'; {command} }} finally {{ $env:OPPI_RUNTIME_STORE_DIR = $oldStore }}",
                    store.replace('\'', "''")
                )
            } else {
                command
            };
            format!(
                "Push-Location -LiteralPath '{path}' -ErrorAction Stop; try {{ {run} }} finally {{ Pop-Location }}"
            )
        } else {
            let export = if self.override_root.is_some() {
                format!("OPPI_RUNTIME_STORE_DIR='{}' ", store.replace('\'', "'\\''"))
            } else {
                String::new()
            };
            format!("(cd '{}' && {export}{command})", cwd.replace('\'', "'\\''"))
        }
    }
}

pub(crate) fn idle(session: &mut ShellSession) -> Result<(), String> {
    if session.hindsight_job.is_some()
        || session.is_turn_running()
        || session.has_pending_pause()
        || session.plan.active()
        || session.signing_in()
        || session.pending_login_picker.is_some()
        || session.loading_catalog()
        || !session.follow_up_queue.is_empty()
        || !session.steering_queue.is_empty()
    {
        return Err("Finish pending work, approvals or sign-in before switching projects.".into());
    }
    if session
        .current_goal
        .as_ref()
        .is_some_and(|g| g.status == ThreadGoalStatus::Active)
    {
        return Err("Pause or finish the active goal before switching projects.".into());
    }
    let status = session.rpc.request("workspace/activity", json!({}))?;
    if status["idle"] != true {
        return Err("A background job, agent or memory update is still active. Check /tasks and /memory jobs.".into());
    }
    Ok(())
}

pub(crate) fn command(
    session: &mut ShellSession,
    provider: &ProviderConfig,
    args: &str,
    as_json: bool,
) -> Result<(), String> {
    let previous = &session.projects.previous;
    if args.is_empty() {
        if as_json {
            return session.print_value(
                "cd",
                json!({"cwd":session.cwd,"previous":previous.last().map(|p|&p.0)}),
                true,
            );
        }
        let message = format!(
            "{}\nUse /cd <folder> to open a project or /cd - to return.",
            clean_text(&session.cwd)
        );
        return session.print_text(&message, false);
    }
    let current = PathBuf::from(&session.cwd);
    let path = path_argument(args);
    let path = if args == "-" {
        previous
            .last()
            .map(|p| p.0.clone())
            .ok_or("No previous project yet.")?
    } else if path == "~" || path.starts_with("~/") || path.starts_with("~\\") {
        home_dir()
            .ok_or("Home directory unavailable.")?
            .join(path.get(2..).unwrap_or(""))
    } else {
        if path.is_empty() || path.chars().any(|c| c.is_control()) {
            return Err("Choose a project folder.".into());
        }
        current.join(path)
    };
    let target = project_path(&path)?;
    if target == current {
        if as_json {
            return session.print_value("cd", json!({"cwd":session.cwd,"changed":false}), true);
        }
        return session.print_text("This project is already open.", false);
    }
    idle(session)?;
    let mut projects = session.projects.clone();
    let resume = projects
        .previous
        .iter()
        .position(|(p, _)| *p == target)
        .map(|pos| projects.previous.remove(pos).1);
    projects.previous.push((current, session.thread_id.clone()));
    let mut next = ShellSession::connect_in(projects, target.clone(), resume.clone())?;
    next.terminal_ui_active = session.terminal_ui_active;
    next.uses_ratatui = session.uses_ratatui;
    next.model_explicit = session.model_explicit;
    next.effort_explicit = session.effort_explicit;
    next.account_models = session.account_models.clone();
    next.register_provider_model(provider)?;
    // Extra roots and elevated access never follow a directory change.
    next.permission_sandbox_settings = PermissionSandboxSettings {
        protected_patterns: session
            .permission_sandbox_settings
            .protected_patterns
            .clone(),
        ..Default::default()
    };
    next.permission_mode = match session.permission_mode {
        PermissionMode::FullAccess => PermissionMode::Default,
        mode => mode,
    };
    next.permission_mode_source = "project switch".into();
    next.sync_ui_docks();
    env::set_current_dir(&target).map_err(|e| format!("Cannot enter the project: {e}"))?;
    next.meridian_child = session.meridian_child.take();
    session.shutdown();
    *session = next;
    let mode = session.permission_mode.as_str();
    if as_json {
        session.print_value("cd",json!({"cwd":session.cwd,"changed":true,"resumed":resume.is_some(),"threadId":session.thread_id,"permissionMode":mode}),true)
    } else {
        let message = format!(
            "{} {} · {} · {mode}\nProject access reset to this folder. /cd - returns to the previous project.",
            if resume.is_some() {
                "Resumed"
            } else {
                "Opened"
            },
            clean_text(&session.cwd),
            session.thread_id
        );
        session.print_text(&message, false)
    }
}
