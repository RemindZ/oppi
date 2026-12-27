//! Local Hindsight management is always an explicit user action.
use super::*;

mod docker;
pub(crate) mod model;
use model::Model;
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
#[derive(Debug, Eq, PartialEq)]
enum Action {
    Start,
    Update(u16),
    Model(Option<Model>),
    Rollback,
}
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
        ("model", _) => Action::Model(model::parse(args)?),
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
        "Start local Hindsight?\nDocker may download the official {} image (several GB). OPPi binds 127.0.0.1:8888, stores data in a persistent oppi-hindsight-data volume and defaults to local embeddings without an LLM. Existing installations keep their version and model. Use /memory start --yes to proceed, then /memory connect once it is ready.",
        version(CURRENT)
    )
}
fn launch(host: &mut dyn Host, names: &str, model: Option<&Model>) -> Result<String, String> {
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
        if let Some(model) = model {
            model::check(model)?;
        }
        if model.is_some() && patch < CURRENT {
            return Err("Use /memory start and /memory update before setting a model.".into());
        }
        let image = fetch(host, patch)?;
        if !exists {
            make_volume(host, VOLUME, patch)?;
        }
        (
            create(host, VOLUME, patch, &image, None, model)?,
            patch,
            false,
        )
    };
    if !running {
        host.progress("Starting");
        host.docker(&["container", "start", &id])?;
    }
    host.progress("Verifying");
    host.ready()?;
    if model.is_some() && inspect(host, NAME)?.model.as_ref() != model {
        return Err("Hindsight model verification failed. Check Docker Desktop.".into());
    }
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
    let installing = !names.lines().any(|name| name == NAME);
    match &request.action {
        Action::Start => launch(host, &names, None),
        Action::Model(model) if installing => launch(
            host,
            &names,
            Some(
                model
                    .as_ref()
                    .ok_or("No managed Hindsight model to remove.")?,
            ),
        ),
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
fn check_fact_model(host: &mut dyn Host) -> Result<(), String> {
    // External servers can share the default port. Only block a positively
    // identified, running OPPi container with its model disabled.
    if let Ok(service) = inspect(host, NAME)
        && service.running
        && service.model.is_none()
    {
        return Err("Local Hindsight has no extraction model. Use /memory model first or keep /memory extraction chunks.".into());
    }
    Ok(())
}

pub(super) fn require_fact_model() -> Result<(), String> {
    if hindsight::managed_endpoint()
        && let Ok(mut local) = Local::open(None)
    {
        check_fact_model(&mut local)?;
    }
    Ok(())
}

fn execute(
    request: Request,
    progress: Option<mpsc::Sender<&'static str>>,
) -> Result<String, String> {
    if request.action == Action::Start && !request.confirmed {
        return Ok(preview_start());
    }
    ensure_local()?;
    if let Action::Model(model) = &request.action
        && !request.confirmed
    {
        return Ok(model::preview(model.as_ref()));
    }
    let _guard = request.confirmed.then(lock).transpose()?;
    let changing_model = matches!(&request.action, Action::Model(Some(_)));
    let mut result = manage(&mut Local::open(progress)?, request)?;
    if changing_model {
        result.push_str("\nThe service model is configured. No test prompt was sent. Review /memory extraction facts for this project.");
    }
    Ok(result)
}
fn cli_text(message: &str) -> String {
    message
        .replace("/memory start", "oppi --start-hindsight")
        .replace("/memory update", "oppi --update-hindsight")
        .replace("/memory rollback", "oppi --rollback-hindsight")
        .replace("/memory model", "oppi mem model")
}
pub(crate) fn standalone(args: &[String]) -> Option<Result<(), String>> {
    let (verb, rest) = match args {
        [first, action, rest @ ..]
            if first == "mem"
                && matches!(action.as_str(), "install" | "model" | "update" | "rollback") =>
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
                "--model-hindsight" => "model",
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
    let result = if verb == "model" && args.is_empty() {
        Ok(model::guide(
            &env::var("OPPI_HINDSIGHT_HINT_PROVIDER").unwrap_or_default(),
            std::iter::empty(),
        ))
    } else {
        parse(verb, &args).and_then(|request| execute(request, None))
    };
    Some(match result {
        Ok(message) => {
            let message = cli_text(&message);
            if as_json {
                let mut value = json!({"backend":"hindsight","ok":true,"message":message});
                if verb == "model" && args.is_empty() {
                    let hint = env::var("OPPI_HINDSIGHT_HINT_PROVIDER").unwrap_or_default();
                    value["models"] = model::suggestions(&hint, std::iter::empty())
                        .into_iter()
                        .map(|(m, suggested)| json!({"provider":m.provider,"id":m.id,"suggested":suggested}))
                        .collect();
                }
                println!("{value}");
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
    pub(super) setup: Option<Box<hindsight::PendingSetup>>,
}
pub(crate) fn command(
    session: &mut ShellSession,
    provider: &ProviderConfig,
    verb: &str,
    args: &str,
    as_json: bool,
) -> Result<(), String> {
    if verb == "model" && args.trim().is_empty() {
        let guide = model::guide(
            provider_name(provider),
            session.account_models.iter().map(|m| m.id.as_str()),
        );
        return session.print_text(&guide, as_json);
    }
    let mut parts = args.split_whitespace().collect::<Vec<_>>();
    if verb == "model"
        && matches!(
            parts.as_slice(),
            ["copilot" | "github-copilot"] | ["copilot" | "github-copilot", "--yes"]
        )
        && matches!(provider_name(provider), "github-copilot" | "copilot")
        && !session.account_models.is_empty()
    {
        let catalog = session
            .account_models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>();
        let pick = model::copilot_pick(&catalog).ok_or(
            "Choose a small model ID from your Copilot catalog with /memory model copilot <id>.",
        )?;
        parts.insert(1, pick);
    }
    let request = parse(verb, &parts)?;
    if !request.confirmed && matches!(request.action, Action::Start | Action::Model(_)) {
        return session.print_text(&execute(request, None)?, as_json);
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
    let (label, message) = match (&request.action, request.confirmed) {
        (_, false) => (
            "Checking",
            "Checking the local Hindsight installation. Nothing will change.",
        ),
        (Action::Start, _) => (
            "Starting",
            "Starting Hindsight in Docker. The first download may take several minutes.",
        ),
        (Action::Model(_), _) => (
            "Configuring",
            "Applying the Hindsight model. Recall and saving are paused until verification finishes.",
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
    let changing = request.confirmed;
    std::thread::Builder::new()
        .name("oppi-hindsight-service".into())
        .spawn(move || {
            let _ = sender.send(execute(request, Some(progress)));
        })
        .map_err(|e| format!("Start Hindsight management thread: {e}"))?;
    session.hindsight_job = Some(Job {
        label,
        changing,
        receiver,
        phases,
        setup: None,
    });
    session.print_text(message, false)
}
const LOST: &str = "Hindsight maintenance ended unexpectedly. Run /memory check.";
pub(crate) fn poll(session: &mut ShellSession) {
    let Some(job) = session.hindsight_job.as_mut() else {
        return;
    };
    if let Some(phase) = job.phases.try_iter().last() {
        job.label = phase;
    }
    let result = match job.receiver.try_recv() {
        Err(mpsc::TryRecvError::Empty) => return,
        Err(mpsc::TryRecvError::Disconnected) => Err(LOST.to_owned()),
        Ok(result) => result,
    };
    let job = session.hindsight_job.take().unwrap();
    let text = complete(session, job, result).unwrap_or_else(|error| error);
    session.ui.push_transcript(text.clone());
    session.status_notice = Some((text, Instant::now()));
}

fn complete(
    session: &mut ShellSession,
    job: Job,
    result: Result<String, String>,
) -> Result<String, String> {
    let message = result?;
    if job.changing {
        session.memory_failure = None;
        session.memory_status = None;
    }
    if let Some(setup) = job.setup {
        return setup
            .finish(session)
            .map_err(|error| format!("Hindsight started. Setup could not finish. {error}"));
    }
    Ok(message)
}

pub(crate) fn finish(session: &mut ShellSession) -> Result<(), String> {
    if let Some(job) = session.hindsight_job.take()
        && job.changing
    {
        eprintln!(
            "{} Hindsight. Waiting for the local service before closing OPPi…",
            job.label
        );
        let result = job.receiver.recv().map_err(|_| LOST)?;
        eprintln!("{}", complete(session, job, result)?);
    }
    Ok(())
}
