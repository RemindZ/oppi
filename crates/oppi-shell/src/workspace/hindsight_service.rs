//! Local Hindsight management is always an explicit user action.
use super::*;

mod docker;
#[cfg(test)]
mod tests;
mod update;
use docker::*;

// This is the default patch in the 1.3 series. Update the digest in
// docker.rs at the same time. Starting an older install never upgrades it.
const CURRENT: u16 = 2;
fn version(patch: u16) -> String {
    format!("1.3.{patch}")
}
pub(crate) fn bundled_version() -> String {
    version(CURRENT)
}
fn release(value: &str) -> Option<u16> {
    let patch = value.strip_prefix("1.3.")?.parse::<u16>().ok()?;
    (version(patch) == value).then_some(patch)
}
pub(crate) fn newer_release_available(installed: &str) -> bool {
    release(installed).is_some_and(|p| p < CURRENT)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Start,
    Update(u16),
    Rollback,
}
#[derive(Clone, Copy)]
struct Request {
    action: Action,
    confirmed: bool,
    explicit: bool,
}
fn parse(verb: &str, args: &[&str]) -> Result<Request, String> {
    let trimmed = args.strip_suffix(&["--yes"]);
    let confirmed = trimmed.is_some();
    let args = trimmed.unwrap_or(args);
    let update_usage = || {
        format!(
            "Use /memory update for {} or give one exact later 1.3.x release. Add --yes to confirm.",
            bundled_version()
        )
    };
    let action = match (verb, args) {
        ("start", []) => Action::Start,
        ("start", _) => {
            return Err("Use /memory start to review Docker setup, then add --yes.".into());
        }
        ("rollback", []) => Action::Rollback,
        ("rollback", _) => {
            return Err(
                "Use /memory rollback, then add --yes to restore the saved database.".into(),
            );
        }
        ("update", []) => Action::Update(CURRENT),
        ("update", [value]) => Action::Update(
            release(value)
                .filter(|p| *p >= CURRENT)
                .ok_or_else(update_usage)?,
        ),
        _ => return Err(update_usage()),
    };
    Ok(Request {
        action,
        confirmed,
        explicit: !args.is_empty(),
    })
}
fn ensure_local() -> Result<(), String> {
    if !hindsight::selected() || !hindsight::managed_endpoint() {
        return Err("OPPi manages only its own Hindsight at http://127.0.0.1:8888. Manage a custom service at its host and use /memory connect.".into());
    }
    Ok(())
}
fn preview_start() -> String {
    format!(
        "Start local Hindsight?\nDocker may download the official {} image (several GB). OPPi binds 127.0.0.1:8888, stores data in a persistent oppi-hindsight-data volume and uses local embeddings without an LLM. Existing installations keep their version. Use /memory start --yes to proceed, then /memory connect once it is ready.",
        version(CURRENT)
    )
}
fn launch(host: &mut dyn Host, names: &str) -> Result<String, String> {
    if names.lines().any(|name| name == SWAP) {
        return Err(update::INTERRUPTED.into());
    }
    let (id, patch, running) = if names.lines().any(|name| name == NAME) {
        let s = inspect(host, NAME)?;
        (s.id, s.patch, s.running)
    } else {
        let volumes = stores(host)?;
        if names
            .lines()
            .any(|s| s.starts_with(&format!("{NAME}-saved-")))
            || volumes
                .lines()
                .any(|s| s.starts_with(&format!("{VOLUME}-")))
        {
            return Err("Found previous OPPi data without its current container. Check Docker Desktop before choosing a volume. Nothing was started.".into());
        }
        let exists = volumes.lines().any(|name| name == VOLUME);
        let patch = if exists {
            volume_version(host, VOLUME, None)?
        } else {
            CURRENT
        };
        let image = fetch(host, patch)?;
        if !exists {
            make_volume(host, VOLUME, patch)?;
        }
        (create(host, VOLUME, patch, &image, None)?, patch, false)
    };
    if !running {
        host.progress("Starting");
        host.docker(&["container", "start", &id])?;
    }
    host.progress("Verifying");
    host.ready()?;
    let hint = if patch < CURRENT {
        " Review /memory update for the newer version."
    } else {
        ""
    };
    Ok(format!(
        "Hindsight is ready. Local version {}.{hint} Use /memory connect to enable project recall.",
        version(patch)
    ))
}
fn manage(host: &mut dyn Host, request: Request) -> Result<String, String> {
    let names = containers(host)?;
    match request.action {
        Action::Start => launch(host, &names),
        _ => update::maintain(host, request, &names),
    }
}
fn lock() -> Result<fs::File, String> {
    // Release on normal shutdown as well as forced process exit.
    let folder = default_agent_dir();
    let issue = "Could not lock the OPPi profile for local Hindsight maintenance.";
    fs::create_dir_all(&folder).map_err(|_| issue)?;
    let file = fs::File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(folder.join(".hindsight.lock"))
        .map_err(|_| issue)?;
    file.try_lock()
        .map_err(|_| "Another OPPi process is managing Hindsight. Wait for it to finish.")?;
    Ok(file)
}
fn execute(
    request: Request,
    progress: Option<mpsc::Sender<&'static str>>,
) -> Result<String, String> {
    if request.action == Action::Start && !request.confirmed {
        return Ok(preview_start());
    }
    ensure_local()?;
    let _guard = request.confirmed.then(lock).transpose()?;
    manage(&mut Local::open(progress)?, request)
}
fn cli_text(message: &str) -> String {
    message
        .replace("/memory start", "oppi --start-hindsight")
        .replace("/memory update", "oppi --update-hindsight")
        .replace("/memory rollback", "oppi --rollback-hindsight")
}
pub(crate) fn standalone(args: &[String]) -> Option<Result<(), String>> {
    let (verb, rest) = match args {
        [first, action, rest @ ..]
            if first == "mem" && matches!(action.as_str(), "install" | "update" | "rollback") =>
        {
            (
                if action == "install" {
                    "start"
                } else {
                    action.as_str()
                },
                rest,
            )
        }
        [flag, rest @ ..] => (
            match flag.as_str() {
                "--start-hindsight" => "start",
                "--update-hindsight" => "update",
                "--rollback-hindsight" => "rollback",
                _ => return None,
            },
            rest,
        ),
        _ => return None,
    };
    let args: Vec<_> = rest
        .iter()
        .map(String::as_str)
        .filter(|s| *s != "--json")
        .collect();
    let as_json = args.len() != rest.len();
    let result = parse(verb, &args).and_then(|request| execute(request, None));
    Some(match result {
        Ok(message) => {
            let message = cli_text(&message);
            if as_json {
                println!(
                    "{}",
                    json!({"backend":"hindsight","ok":true,"message":message})
                );
            } else {
                println!("{message}");
            }
            Ok(())
        }
        Err(reason) => {
            let reason = cli_text(&reason);
            if as_json {
                println!(
                    "{}",
                    json!({"backend":"hindsight","ok":false,"error":reason})
                );
            }
            Err(reason)
        }
    })
}

pub(crate) struct Job {
    pub(crate) label: &'static str,
    pub(crate) changing: bool,
    receiver: mpsc::Receiver<Result<String, String>>,
    phases: mpsc::Receiver<&'static str>,
}
pub(crate) fn command(
    session: &mut ShellSession,
    verb: &str,
    args: &str,
    as_json: bool,
) -> Result<(), String> {
    let request = parse(verb, &args.split_whitespace().collect::<Vec<_>>())?;
    if request.action == Action::Start && !request.confirmed {
        return session.print_text(&preview_start(), as_json);
    }
    ensure_local()?;
    if request.confirmed
        && (session.plan.active() || session.permission_mode == PermissionMode::ReadOnly)
    {
        return Err(
            "Local Hindsight changes are unavailable in read-only mode or while planning.".into(),
        );
    }
    if session.hindsight_job.is_some() {
        return Err("A local Hindsight operation is already in progress.".into());
    }
    if !session.terminal_ui_active {
        return session.print_text(&execute(request, None)?, as_json);
    }
    let (label, message) = match (request.action, request.confirmed) {
        (_, false) => (
            "Checking",
            "Checking the local Hindsight installation. Nothing will change.",
        ),
        (Action::Start, _) => (
            "Starting",
            "Starting Hindsight in Docker. The first download may take several minutes.",
        ),
        (Action::Update(_), _) => (
            "Updating",
            "Updating Hindsight on a separate volume. Recall and saving are paused until verification finishes.",
        ),
        (Action::Rollback, _) => (
            "Restoring",
            "Restoring Hindsight and its saved notes. Recall and saving are paused until verification finishes.",
        ),
    };
    let (sender, receiver) = mpsc::channel();
    let (progress, phases) = mpsc::channel();
    std::thread::Builder::new()
        .name("oppi-hindsight-service".into())
        .spawn(move || {
            let _ = sender.send(execute(request, Some(progress)));
        })
        .map_err(|e| format!("Start Hindsight management thread: {e}"))?;
    session.hindsight_job = Some(Job {
        label,
        changing: request.confirmed,
        receiver,
        phases,
    });
    session.print_text(message, false)
}
const LOST: &str = "Hindsight maintenance ended unexpectedly. Check /memory setup.";
pub(crate) fn poll(session: &mut ShellSession) {
    let Some(job) = session.hindsight_job.as_mut() else {
        return;
    };
    if let Some(phase) = job.phases.try_iter().last() {
        job.label = phase;
    }
    let text = match job.receiver.try_recv() {
        Err(mpsc::TryRecvError::Empty) => return,
        Err(mpsc::TryRecvError::Disconnected) => LOST.to_owned(),
        Ok(Err(message)) => message,
        Ok(Ok(message)) => {
            if job.changing {
                session.memory_failure = None;
                // A rollback may have changed the number of project notes.
                session.memory_status = None;
            }
            message
        }
    };
    session.hindsight_job = None;
    session.ui.push_transcript(text.clone());
    session.status_notice = Some((text, Instant::now()));
}
pub(crate) fn finish(session: &mut ShellSession) -> Result<(), String> {
    if let Some(job) = session.hindsight_job.take()
        && job.changing
    {
        eprintln!(
            "{} Hindsight. Waiting for the local service before closing OPPi…",
            job.label
        );
        let result = job.receiver.recv().map_err(|_| LOST)??;
        eprintln!("{result}");
    }
    Ok(())
}
