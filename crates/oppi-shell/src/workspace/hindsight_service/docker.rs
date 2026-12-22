//! The only Docker operations OPPi can perform. No host paths, remote
//! contexts, project credentials, or user-supplied image references.
use super::*;

pub(super) const NAME: &str = "oppi-hindsight";
pub(super) const VOLUME: &str = "oppi-hindsight-data";
pub(super) const SWAP: &str = "oppi-hindsight-switching";
const LABEL: &str = "ai.oppi.managed=hindsight-v1";
const REPOSITORY: &str = "images.hindsight.ai/hindsight";
const LEGACY: &str = "images.hindsight.ai/hindsight@sha256:469ca4b49bf3863ec383cc0c509483bb58180def7c6ae0e6a592dc27369c9ff5";
pub(super) const IMAGE: &str = "images.hindsight.ai/hindsight@sha256:ca6b4698ea4ce9f1df45cd539fa3f558939ac4a6e6917af0f4c5c0603ec94272";
const LOCAL: &str = "Choose a local Docker Desktop or Unix socket context for Hindsight.";
const CONFLICT: &str = "The Hindsight container is not managed by OPPi or its configuration changed. Check Docker Desktop and /memory setup.";
const BAD_VOLUME: &str =
    "This is not an exclusive OPPi Hindsight data volume. No other installation will be changed.";
const BAD_IMAGE: &str = "Could not verify the official Hindsight release and its image digest. Use /memory setup to check the local service.";
const CATALOG: &str = "http://127.0.0.1:8888/v1/default/banks";
const CATALOG_ERROR: &str =
    "Could not verify the local Hindsight bank counts. Check /memory setup.";

pub(super) type Banks = BTreeMap<String, u64>;

pub(super) trait Host {
    fn progress(&mut self, phase: &'static str);
    fn docker(&mut self, args: &[&str]) -> Result<String, String>;
    fn ready(&mut self) -> Result<(), String>;
    fn banks(&mut self) -> Result<Banks, String>;
}

pub(super) struct Local {
    binary: PathBuf,
    host: String,
    probe: ureq::Agent,
    progress: Option<mpsc::Sender<&'static str>>,
}
impl Local {
    pub(super) fn open(progress: Option<mpsc::Sender<&'static str>>) -> Result<Self, String> {
        if env::var_os("DOCKER_HOST").is_some_and(|s| !s.is_empty()) {
            return Err(LOCAL.into());
        }
        let binary = executable()?;
        let host = output(
            &binary,
            None,
            &[
                "context",
                "inspect",
                "--format",
                "{{.Endpoints.docker.Host}}",
            ],
        )?;
        if !local_context(&host) {
            return Err(LOCAL.into());
        }
        let probe = ureq::AgentBuilder::new()
            .redirects(0)
            .try_proxy_from_env(false)
            .timeout(Duration::from_secs(3))
            .build();
        Ok(Self {
            binary,
            host,
            probe,
            progress,
        })
    }
}
pub(super) fn local_context(host: &str) -> bool {
    (host.starts_with("npipe:////./pipe/") || host.starts_with("unix:///"))
        && !host.contains(['\n', '\r'])
}
impl Host for Local {
    fn progress(&mut self, phase: &'static str) {
        if let Some(tx) = &self.progress {
            let _ = tx.send(phase);
        }
    }
    fn docker(&mut self, args: &[&str]) -> Result<String, String> {
        output(&self.binary, Some(&self.host), args)
    }
    fn ready(&mut self) -> Result<(), String> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(120) {
            if let Ok(response) = self.probe.get("http://127.0.0.1:8888/health").call()
                && let Ok(value) =
                    serde_json::from_reader::<_, Value>(response.into_reader().take(16384))
                && value["status"] == "healthy"
                && value["database"] == "connected"
            {
                return Ok(());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        Err("Hindsight did not pass its health check within two minutes. Check Docker Desktop and /memory setup.".into())
    }
    fn banks(&mut self) -> Result<Banks, String> {
        let mut banks = Banks::new();
        // Compare every project, including empty banks. Never log bank IDs,
        // missions or note contents. Reject incomplete or shifting pages.
        const LIMIT: usize = 100;
        let mut total = None;
        for _ in 0..1000 {
            let url = format!("{CATALOG}?limit={LIMIT}&offset={}", banks.len());
            let response = self.probe.get(&url).call().map_err(|_| CATALOG_ERROR)?;
            let info: Value = serde_json::from_reader(response.into_reader().take(8 * 1024 * 1024))
                .map_err(|_| CATALOG_ERROR)?;
            let n = info["total"].as_u64().ok_or(CATALOG_ERROR)?;
            if *total.get_or_insert(n) != n || info["offset"].as_u64() != Some(banks.len() as u64) {
                return Err(CATALOG_ERROR.into());
            }
            let rows = info["banks"].as_array().ok_or(CATALOG_ERROR)?;
            for row in rows {
                let key = row["bank_id"].as_str().ok_or(CATALOG_ERROR)?;
                let count = row["fact_count"].as_u64().ok_or(CATALOG_ERROR)?;
                if banks.insert(key.to_owned(), count).is_some() {
                    return Err(CATALOG_ERROR.into());
                }
            }
            if banks.len() as u64 == n {
                return Ok(banks);
            }
            if rows.is_empty() || banks.len() as u64 > n {
                break;
            }
        }
        Err(CATALOG_ERROR.into())
    }
}

fn executable() -> Result<PathBuf, String> {
    #[cfg(windows)]
    if let Some(dir) = env::var_os("ProgramFiles") {
        let path = PathBuf::from(dir).join("Docker/Docker/resources/bin/docker.exe");
        if path.is_file() {
            return Ok(path);
        }
    }
    let project = env::current_dir().ok().and_then(|p| p.canonicalize().ok());
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .map(|p| {
            p.join(if cfg!(windows) {
                "docker.exe"
            } else {
                "docker"
            })
        })
        .filter(|p| p.is_file())
        .filter_map(|p| p.canonicalize().ok())
        .find(|p| !project.as_ref().is_some_and(|root| p.starts_with(root)))
        .ok_or(
            "Install and open Docker Desktop, or point OPPI_HINDSIGHT_URL at an existing service."
                .into(),
        )
}

const CLI_FAILED: &str = "Could not run Docker. Check Docker Desktop.";
const TIMEOUT: &str = "Docker did not finish in time. Check Docker Desktop and /memory setup.";

// Drain both streams concurrently so verbose Docker output cannot stop the
// client. Do not retain, print, or parse an unbounded stream of progress text.
fn read_pipe(
    pipe: impl Read + Send + 'static,
) -> Result<mpsc::Receiver<Result<Vec<u8>, &'static str>>, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("oppi-docker-output".into())
        .spawn(move || {
            const LIMIT: u64 = 2 * 1024 * 1024;
            let mut bytes = Vec::new();
            let data = match pipe.take(LIMIT + 1).read_to_end(&mut bytes) {
                Ok(n) if n as u64 <= LIMIT => Ok(bytes),
                Ok(_) => Err("Docker returned too much data to verify safely."),
                Err(_) => Err(CLI_FAILED),
            };
            let _ = tx.send(data);
        })
        .map_err(|_| CLI_FAILED)?;
    Ok(rx)
}

pub(super) fn bounded_output(
    command: &mut Command,
    timeout: Duration,
) -> Result<std::process::Output, String> {
    let deadline = Instant::now() + timeout;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| CLI_FAILED)?;
    let result = (|| {
        let out = read_pipe(child.stdout.take().ok_or(CLI_FAILED)?)?;
        let err = read_pipe(child.stderr.take().ok_or(CLI_FAILED)?)?;
        let remaining = || deadline.saturating_duration_since(Instant::now());
        let stdout = out.recv_timeout(remaining()).map_err(|_| TIMEOUT)??;
        let stderr = err.recv_timeout(remaining()).map_err(|_| TIMEOUT)??;
        loop {
            if let Some(status) = child.try_wait().map_err(|_| CLI_FAILED)? {
                return Ok(std::process::Output {
                    status,
                    stdout,
                    stderr,
                });
            }
            if remaining().is_zero() {
                return Err(TIMEOUT.into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn output(docker: &Path, host: Option<&str>, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(docker);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    if let Some(host) = host {
        command
            .env_remove("DOCKER_CONTEXT")
            .env_remove("DOCKER_HOST")
            .args(["--host", host]);
    }
    let seconds = match args {
        ["image", "pull", ..] => 3600,
        ["run", ..] => 1800, // A stopped database copy may be large.
        ["container", "stop" | "start", ..] => 150,
        _ => 30,
    };
    model::configure(&mut command, args);
    command.args(args).env_remove("OPPI_HINDSIGHT_API_KEY");
    let result = bounded_output(&mut command, Duration::from_secs(seconds))?;
    if !result.status.success() {
        let text = String::from_utf8_lossy(&result.stderr).to_ascii_lowercase();
        let explanation = if text.contains("port is already allocated")
            || text.contains("address already in use")
        {
            "Port 8888 is in use. Check /memory setup for an existing service."
        } else if text.contains("no space") {
            "Docker needs more disk space for the Hindsight image or a copy of the memory volume."
        } else if text.contains("manifest") || text.contains("pull") || text.contains("registry") {
            "Docker could not download the official Hindsight image. Check network access and free space."
        } else {
            "Docker could not complete this operation. Check Docker Desktop and the oppi-hindsight container."
        };
        return Err(explanation.into());
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

// Format only non-sensitive metadata. Inspect by immutable ID for every
// mutation after resolving a name.
const INSPECT: &str = r#"{"id":{{json .Id}},"owner":{{json (index .Config.Labels "ai.oppi.managed")}},"image":{{json .Config.Image}},"version":{{json (index .Config.Labels "ai.oppi.hindsight.version")}},"previous":{{json (index .Config.Labels "ai.oppi.previous")}},"model":{{json (index .Config.Labels "ai.oppi.model")}},"ports":{{json .HostConfig.PortBindings}},"mounts":{{json .Mounts}},"running":{{json .State.Running}},"privileged":{{json .HostConfig.Privileged}},"auto":{{json .HostConfig.AutoRemove}},"network":{{json .HostConfig.NetworkMode}}}"#;
const VOL: &str = r#"{"owner":{{json (index .Labels "ai.oppi.managed")}},"version":{{json (index .Labels "ai.oppi.hindsight.version")}},"driver":{{json .Driver}},"options":{{json .Options}}}"#;
const META: &str = r#"{"version":{{json (index .Config.Labels "org.opencontainers.image.version")}},"digests":{{json .RepoDigests}}}"#;

pub(super) fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn official(image: &str) -> bool {
    image
        .strip_prefix(REPOSITORY)
        .and_then(|s| s.strip_prefix("@sha256:"))
        .is_some_and(|s| hex(s, 64))
}
fn digest(info: &str, patch: u16) -> Result<String, String> {
    let value: Value = serde_json::from_str(info).map_err(|_| BAD_IMAGE)?;
    let references = value["digests"].as_array().ok_or(BAD_IMAGE)?;
    let mut pinned = references
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| official(s));
    let image = pinned.next().ok_or(BAD_IMAGE)?;
    if value["version"] != version(patch)
        || pinned.next().is_some()
        || patch == CURRENT && image != IMAGE
        || patch == 0 && image != LEGACY
    {
        return Err(BAD_IMAGE.into());
    }
    Ok(image.to_owned())
}
pub(super) fn fetch(host: &mut dyn Host, patch: u16) -> Result<String, String> {
    let reference = if patch == CURRENT {
        IMAGE.to_owned()
    } else if patch == 0 {
        LEGACY.to_owned()
    } else {
        format!("{REPOSITORY}:{}", version(patch))
    };
    // Default images are pinned in OPPi and work offline once cached.
    // Later patch releases are pulled by exact tag only on explicit request.
    let inspect = ["image", "inspect", "--format", META, &reference];
    if patch <= CURRENT
        && let Ok(info) = host.docker(&inspect)
    {
        return digest(&info, patch);
    }
    host.progress("Downloading");
    host.docker(&["image", "pull", "--quiet", &reference])?;
    let info = host.docker(&inspect)?;
    digest(&info, patch)
}

#[derive(Debug)]
pub(super) struct Service {
    pub id: String,
    pub volume: String,
    pub patch: u16,
    pub image: String,
    pub previous: Option<String>,
    pub model: Option<Model>,
    pub running: bool,
}
impl Service {
    pub(super) fn parked(&self) -> String {
        parked(&self.id)
    }
}
pub(super) fn parked(id: &str) -> String {
    format!("{NAME}-saved-{id}")
}
fn valid_volume(name: &str) -> bool {
    name == VOLUME
        || name
            .strip_prefix(&format!("{VOLUME}-"))
            .is_some_and(|s| hex(s, 24))
}
pub(super) fn owned_container(shape: &str) -> Result<Service, String> {
    let data: Value = serde_json::from_str(shape).map_err(|_| CONFLICT)?;
    let model = match data["model"].as_str() {
        Some("") | None if data["model"].is_null() || data["model"] == "" => None,
        Some(value) => {
            let Some((provider, id)) = value.split_once(' ') else {
                return Err(CONFLICT.into());
            };
            model::parse(&[provider, id]).map_err(|_| CONFLICT)?
        }
        None => return Err(CONFLICT.into()),
    };
    let mounts = data["mounts"].as_array().ok_or(CONFLICT)?;
    let chatgpt = model.as_ref().is_some_and(|m| m.provider == "chatgpt");
    if mounts.len() != 1 + usize::from(chatgpt) {
        return Err(CONFLICT.into());
    }
    let volume = mounts
        .iter()
        .find(|m| m["Type"] == "volume")
        .ok_or(CONFLICT)?;
    if chatgpt {
        let login = model::login_dir()?;
        if !mounts.iter().any(|m| {
            m["Type"] == "bind"
                && m["Source"].as_str() == login.to_str()
                && m["Destination"] == model::DEST
                && m["RW"] == true
        }) {
            return Err(CONFLICT.into());
        }
    }
    let id = data["id"].as_str().ok_or(CONFLICT)?;
    let image = data["image"].as_str().ok_or(CONFLICT)?;
    let name = volume["Name"].as_str().ok_or(CONFLICT)?;
    let previous = data["previous"].as_str().filter(|s| !s.is_empty());
    let tag = data["version"].as_str().unwrap_or_default();
    let patch = if tag.is_empty() && image == LEGACY {
        0
    } else {
        release(tag).ok_or(CONFLICT)?
    };
    if data["owner"] != "hindsight-v1"
        || !hex(id, 64)
        || !official(image)
        || (patch == 0) != (image == LEGACY)
        || (patch == CURRENT) != (image == IMAGE)
        || previous.is_some_and(|p| !hex(p, 64) || p == id)
        || data["ports"] != json!({"8888/tcp":[{"HostIp":"127.0.0.1","HostPort":"8888"}]})
        || data["privileged"] != false
        || data["auto"] != false
        || !matches!(data["network"].as_str(), Some("bridge" | "default"))
        || volume["Type"] != "volume"
        || !valid_volume(name)
        || volume["Destination"] != "/home/hindsight/.pg0"
        || volume["RW"] != true
    {
        return Err(CONFLICT.into());
    }
    Ok(Service {
        id: id.into(),
        volume: name.into(),
        image: image.into(),
        patch,
        previous: previous.map(str::to_owned),
        model,
        running: data["running"].as_bool().ok_or(CONFLICT)?,
    })
}
pub(super) fn inspect(host: &mut dyn Host, name: &str) -> Result<Service, String> {
    let shape = host.docker(&["container", "inspect", "--format", INSPECT, name])?;
    let instance = owned_container(&shape)?;
    if instance.patch > CURRENT {
        let meta = host.docker(&["image", "inspect", "--format", META, &instance.image])?;
        if digest(&meta, instance.patch)? != instance.image {
            return Err(BAD_IMAGE.into());
        }
    }
    if volume_version(host, &instance.volume, Some(&instance.id))? != instance.patch {
        return Err(BAD_VOLUME.into());
    }
    Ok(instance)
}
pub(super) fn volume_version(
    host: &mut dyn Host,
    name: &str,
    holder: Option<&str>,
) -> Result<u16, String> {
    let raw = host.docker(&["volume", "inspect", "--format", VOL, name])?;
    let data: Value = serde_json::from_str(&raw).map_err(|_| BAD_VOLUME)?;
    if data["owner"] != "hindsight-v1"
        || data["driver"] != "local"
        || !(data["options"].is_null() || data["options"] == json!({}))
    {
        return Err(BAD_VOLUME.into());
    }
    let holders = host.docker(&[
        "container",
        "ls",
        "-aq",
        "--no-trunc",
        "--filter",
        &format!("volume={name}"),
    ])?;
    if holders != holder.unwrap_or_default() {
        return Err(BAD_VOLUME.into());
    }
    let label = data["version"].as_str().unwrap_or_default();
    if label.is_empty() && name == VOLUME {
        return Ok(0);
    }
    release(label).ok_or_else(|| BAD_VOLUME.into())
}

pub(super) fn stores(host: &mut dyn Host) -> Result<String, String> {
    host.docker(&["volume", "ls", "-q"])
}
pub(super) fn containers(host: &mut dyn Host) -> Result<String, String> {
    host.docker(&["container", "ls", "-a", "--format", "{{.Names}}"])
}
pub(super) fn make_volume(host: &mut dyn Host, name: &str, patch: u16) -> Result<(), String> {
    let version = format!("ai.oppi.hindsight.version={}", version(patch));
    if host.docker(&[
        "volume", "create", "--label", LABEL, "--label", &version, name,
    ])? != name
        || volume_version(host, name, None)? != patch
    {
        return Err(BAD_VOLUME.into());
    }
    Ok(())
}
pub(super) fn create(
    host: &mut dyn Host,
    volume: &str,
    patch: u16,
    image: &str,
    previous: Option<&str>,
    model: Option<&Model>,
) -> Result<String, String> {
    let version = format!("ai.oppi.hindsight.version={}", version(patch));
    let prior = format!("ai.oppi.previous={}", previous.unwrap_or_default());
    let mount = format!("type=volume,source={volume},target=/home/hindsight/.pg0");
    let options = model::docker_args(model)?;
    let mut args: Vec<&str> = vec![
        "container",
        "create",
        "--name",
        NAME,
        "--pull=never",
        "--label",
        LABEL,
        "--label",
        &version,
        "--label",
        &prior,
        "--publish",
        "127.0.0.1:8888:8888",
        "--mount",
        &mount,
        "--shm-size=1g",
        "--stop-timeout",
        "75",
        "-e",
        "HINDSIGHT_API_RETAIN_EXTRACTION_MODE=chunks",
        "-e",
        "HINDSIGHT_API_ENABLE_OBSERVATIONS=false",
        "-e",
        "HF_HUB_OFFLINE=1",
        "-e",
        "DO_NOT_TRACK=1",
    ];
    args.extend(options.iter().map(String::as_str));
    args.push(image);
    let id = host.docker(&args)?;
    if !hex(&id, 64) {
        return Err(CONFLICT.into());
    }
    Ok(id)
}
