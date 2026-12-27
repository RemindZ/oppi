//! Claude Console developer profiles and workload identities only. Never read Claude Code credentials.
use super::*;
use cloud::setting;
const PROFILE: &str = "Select a Claude Console developer profile with /login account anthropic <profile>. This uses Anthropic API billing.";
const WIF: &str = "Set ANTHROPIC_FEDERATION_RULE_ID, ANTHROPIC_ORGANIZATION_ID and exactly one of ANTHROPIC_IDENTITY_TOKEN_FILE or ANTHROPIC_IDENTITY_TOKEN.";
const RENEW: &str = "The Claude Console credential needs renewal. Renew this developer profile with its owner or choose another connection in /login claude.";

fn config_dir() -> Option<PathBuf> {
    setting("ANTHROPIC_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            if cfg!(windows) {
                Some(PathBuf::from(setting("APPDATA")?).join("Anthropic"))
            } else {
                Some(PathBuf::from(setting("HOME")?).join(".config/anthropic"))
            }
        })
        .filter(|p| p.is_absolute())
}

// ant activates new profiles. Keep its browser sign-in separate from the user's default SDK profile.
fn profile_dir(name: &str, browser: bool) -> Result<PathBuf, String> {
    if !AuthSource::valid_profile(name) {
        return Err(PROFILE.into());
    }
    let sdk = config_dir().ok_or(PROFILE)?;
    let own = sdk.join("oppi");
    let file = format!("{name}.json");
    // ant login overwrites an existing name. Missing files are the only safe destinations.
    let occupied = |root: &Path| {
        ["configs", "credentials"].iter().any(|folder| {
            !matches!(root.join(folder).join(&file).symlink_metadata(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        })
    };
    let local = occupied(&own);
    if !browser && !local {
        return Ok(sdk);
    }
    if occupied(&sdk) {
        return Err("This name belongs to an existing SDK profile. Select it in /login claude or use a different name for browser sign-in.".into());
    }
    if browser && local {
        return Err("Choose a new Claude Console profile name. To reuse an existing profile, select it in /login claude.".into());
    }
    if own.is_symlink()
        || ["configs", "credentials", "active_config"]
            .iter()
            .any(|key| own.join(key).is_symlink())
    {
        return Err(PROFILE.into());
    }
    Ok(own)
}

fn read_profile(folder: &str, name: &str) -> Result<Value, String> {
    let path = profile_dir(name, false)?
        .join(folder)
        .join(format!("{name}.json"));
    if path.is_symlink() || !path.is_file() {
        return Err(PROFILE.into());
    }
    let file = fs::File::open(path).map_err(|_| PROFILE)?;
    let v: Value = serde_json::from_reader(file.take(256 * 1024)).map_err(|_| PROFILE)?;
    if v.get("version").is_some() && !v["version"].as_str().is_some_and(|s| s.starts_with("1.")) {
        return Err(PROFILE.into());
    }
    Ok(v)
}

fn developer_scope(value: &Value) -> bool {
    if value.is_null() {
        return true;
    }
    let Some(s) = value.as_str() else {
        return false;
    };
    if matches!(s, "workspace:inference" | "workspace:developer") {
        return true;
    }
    let mut scopes = s.split_ascii_whitespace();
    scopes.clone().any(|v| v == "user:inference")
        && scopes.clone().any(|v| v == "user:developer")
        && scopes.all(|v| matches!(v, "user:profile" | "user:developer" | "user:inference"))
}

fn credential_binding(credential: &Value, data: &Value) -> Result<Value, String> {
    let workspace = &credential["workspace_id"];
    let org = &credential["organization_uuid"];
    if (!credential["type"].is_null() && credential["type"] != "oauth_token")
        || !developer_scope(&credential["scope"])
        || [
            (workspace, &data["workspace_id"]),
            (org, &data["organization_id"]),
        ]
        .iter()
        .any(|(actual, configured)| {
            !actual.is_null()
                && (!actual.as_str().is_some_and(|s| {
                    key_valid(s) && s.len() <= 256 && !contains_provider_credential(s)
                }) || (!configured.is_null() && actual != configured))
        })
    {
        return Err("Check the credential owner and scope. Sign in to the intended Claude Console workspace before linking.".into());
    }
    let scope = credential["scope"]
        .as_str()
        .map(|s| s.split_ascii_whitespace().collect::<BTreeSet<_>>());
    Ok(json!({"organization":org,"workspace":workspace,"scope":scope,"type":credential["type"]}))
}

fn config(name: &str) -> Result<Value, String> {
    let data = read_profile("configs", name)?;
    if !data["base_url"].is_null()
        && data["base_url"]
            .as_str()
            .is_none_or(|url| url.trim_end_matches('/') != "https://api.anthropic.com")
        || [&data["console_url"], &data["authentication"]["console_url"]]
            .iter()
            .any(|v| {
                !v.is_null()
                    && !v.as_str().is_some_and(|u| {
                        matches!(
                            u.trim_end_matches('/'),
                            "https://console.anthropic.com" | "https://platform.claude.com"
                        )
                    })
            })
        || !data["authentication"]["base_url"].is_null()
        || [
            &data["organization_id"],
            &data["workspace_id"],
            &data["client_id"],
            &data["authentication"]["client_id"],
        ]
        .iter()
        .any(|v| {
            !v.is_null()
                && !v.as_str().is_some_and(|s| {
                    key_valid(s) && s.len() <= 256 && !contains_provider_credential(s)
                })
        })
        || !developer_scope(&data["scope"])
        || !developer_scope(&data["authentication"]["scope"])
        || !matches!(
            data["authentication"]["type"].as_str(),
            Some("oidc_federation" | "user_oauth")
        )
    {
        return Err(PROFILE.into());
    }
    Ok(data)
}

pub fn profiles() -> Vec<String> {
    let Some(dir) = config_dir() else {
        return vec![];
    };
    let mut list = [dir.join("configs"), dir.join("oppi/configs")]
        .into_iter()
        .filter_map(|path| fs::read_dir(path).ok())
        .flatten()
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            let name = name.strip_suffix(".json")?;
            config(name).ok()?;
            Some(name.to_string())
        })
        .collect::<Vec<_>>();
    list.sort();
    list
}

pub fn profile_target(name: &str) -> Option<String> {
    let data = config(name).ok()?;
    Some(target_label(
        &data["authentication"]["type"],
        &data["workspace_id"],
    ))
}

fn target_label(method: &Value, id: &Value) -> String {
    let workspace = id.as_str().filter(|id| {
        id.starts_with("wrkspc_")
            && (8..=80).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    });
    let label = if method == "oidc_federation" {
        "Federated"
    } else {
        "Console"
    };
    match workspace {
        _ if id == "default" => format!("{label} · Default workspace"),
        Some(id) => format!("{label} · {id}"),
        None => format!("{label} · SDK profile"),
    }
}

fn binding(name: &str, data: &Value) -> Result<Value, String> {
    // Bind the profile owner, not its rotating access token or the path to a particular token file.
    let dir = profile_dir(name, false)?;
    let owner = |folder: &str| {
        let path = dir
            .join(folder)
            .canonicalize()
            .map_err(|_| PROFILE.to_owned())?;
        Ok::<_, String>(URL_SAFE_NO_PAD.encode(ring::digest::digest(
            &ring::digest::SHA256,
            path.as_os_str().as_encoded_bytes(),
        )))
    };
    let auth = &data["authentication"];
    let mut target = json!({
        "organization":data["organization_id"], "workspace":data["workspace_id"], "method":auth["type"],
        "client":auth["client_id"], "rule":auth["federation_rule_id"], "service":auth["service_account_id"],
        "configs":owner("configs")?, "profileClient":data["client_id"], "scope":data["scope"], "authScope":auth["scope"]
    });
    if auth["type"] == "user_oauth" {
        target["credentials"] = json!(owner("credentials")?);
        target["grant"] =
            credential_binding(&read_profile("credentials", name).map_err(|_| RENEW)?, data)?;
    }
    Ok(target)
}

#[cfg(test)]
pub(super) fn link(name: &str, replace: bool) -> Result<AuthSource, String> {
    prepare(name, replace, None)?
        .save()
        .map(|(_, source)| source)
}
fn profile_lock(name: &str) -> Result<fs::File, String> {
    if !AuthSource::valid_profile(name) {
        return Err(PROFILE.into());
    }
    credential_lock(&storage_path().with_extension(format!("anthropic-{name}.lock")))
}

/// Only pinned identity metadata, never a token. The SDK can change while the dialog is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaudeRelink {
    name: String,
    previous: Value,
    target: Value,
}

impl ClaudeRelink {
    pub fn review(name: &str) -> Result<Self, String> {
        let grant = flows::initial("anthropic", name)?;
        let previous = &grant.previous["developer"];
        if !previous.is_object() {
            return Err(PROFILE.into());
        }
        Ok(Self {
            name: name.into(),
            previous: previous.clone(),
            target: binding(name, &config(name)?)?,
        })
    }

    pub fn detail(&self) -> String {
        let describe = |data: &Value| {
            let workspace = if data["workspace"].is_null() {
                &data["grant"]["workspace"]
            } else {
                &data["workspace"]
            };
            target_label(&data["method"], workspace)
        };
        let new = describe(&self.target);
        let old = describe(&self.previous);
        if old != new {
            format!("Bill future calls to {new}. Replaces {old}.")
        } else if self.target != self.previous {
            format!("Use {new}. The SDK identity or permissions changed. API charges apply.")
        } else {
            format!("Reconnect {new} with the current SDK permissions. API charges apply.")
        }
    }

    pub fn confirm(self) -> Result<Grant, String> {
        let _lock = profile_lock(&self.name)?;
        let grant = flows::initial("anthropic", &self.name)?;
        if grant.previous["developer"] != self.previous {
            return Err("The saved profile changed. Review it again in /login manage.".into());
        }
        let data = linked_profile(&self.name, &self.target)?;
        prepare_link(grant, data, self.target)
    }
}

pub enum ClaudeLogin<'a> {
    Browser(&'a dyn Fn() -> bool),
    Code {
        show: &'a dyn Fn(&str, bool) -> Result<(), String>,
        input: &'a mpsc::Receiver<String>,
    },
}

/// Only the official Console credential owner runs, with no prompt, tools or model arguments.
pub fn prepare(name: &str, replace: bool, login: Option<ClaudeLogin<'_>>) -> Result<Grant, String> {
    let _lock = profile_lock(name)?;
    let grant = flows::initial("anthropic", name)?;
    if login.is_some() {
        run_ant(name, login)?;
    }
    let data = config(name)?;
    let target = binding(name, &data)?;
    let old = &grant.previous["developer"];
    // Older previews pinned only these original fields. Upgrade after explicit selection.
    if !old.is_null()
        && !replace
        && old
            .as_object()
            .is_none_or(|fields| fields.iter().any(|(key, value)| target[key] != *value))
    {
        return Err("The Claude Console profile, billing target or permissions changed. Review the profile in /login manage or relink with --force.".into());
    }
    prepare_link(grant, data, target)
}

fn prepare_link(mut grant: Grant, data: Value, target: Value) -> Result<Grant, String> {
    let name = &grant.profile;
    if data["authentication"]["type"] == "oidc_federation" {
        federation(Some(&data))?;
    } else {
        console_token(name, None, &target)?;
    }
    grant.credentials = json!({"developer":target});
    Ok(grant)
}

const ANT_PATH: &str = "Set OPPI_ANTHROPIC_CLI to the absolute path of the official ant executable for Claude Console sign-in. You can also link an existing developer profile.";
fn ant_command(name: &str, login: bool) -> Result<Command, String> {
    if !AuthSource::valid_profile(name) || name.starts_with('-') {
        return Err(PROFILE.into());
    }
    let dir = profile_dir(name, login)?;
    let path = PathBuf::from(setting("OPPI_ANTHROPIC_CLI").ok_or(ANT_PATH)?);
    let program = if cfg!(windows) { "ant.exe" } else { "ant" };
    if !path.is_absolute()
        || !path.is_file()
        || path.file_name().and_then(|n| n.to_str()) != Some(program)
    {
        return Err(ANT_PATH.into());
    }
    let mut command = Command::new(&path);
    command
        .current_dir(path.parent().ok_or(ANT_PATH)?)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "auth",
            if login { "login" } else { "print-credentials" },
            "--profile",
            name,
        ]);
    if !login {
        command.arg("--access-token");
    }
    for key in [
        "PATH",
        "SystemRoot",
        "WINDIR",
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "TMP",
        "TEMP",
        "TMPDIR",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "LANG",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command.env("ANTHROPIC_CONFIG_DIR", dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    Ok(command)
}

// ant prints diagnostics around the URL. Only expose its documented Console authorization request.
fn console_state(link: &str) -> Option<String> {
    let query = link.strip_prefix("https://platform.claude.com/oauth/authorize?")?;
    if link.len() > 2048 || link.contains('#') || !link.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let mut keys = BTreeSet::new();
    let mut state = None;
    let url_safe = |v: &str| {
        v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if !keys.insert(key.clone()) {
            return None;
        }
        match key.as_ref() {
            "client_id"
                if (1..=128).contains(&value.len())
                    && url_safe(&value)
                    && !contains_provider_credential(&value) => {}
            "redirect_uri"
                if value == "https://platform.claude.com/oauth/code/callback?app=anthropic-cli" => {
            }
            "response_type" if value == "code" => (),
            "scope" if developer_scope(&json!(value)) => (),
            "code_challenge_method" if value == "S256" => (),
            "code_challenge" if value.len() == 43 && url_safe(&value) => (),
            "state" if value.len() == 43 && url_safe(&value) => state = Some(value.into_owned()),
            _ => return None,
        }
    }
    state.filter(|_| keys.len() == 7)
}

const FAILED: &str =
    "Claude Console authentication failed. Check your ant profile and sign in again.";
const CANCELLED: &str = "Sign-in cancelled.";

fn run_ant(name: &str, login: Option<ClaudeLogin<'_>>) -> Result<(), String> {
    let mut command = ant_command(name, login.is_some())?;
    match &login {
        Some(ClaudeLogin::Browser(stop)) if stop() => return Err(CANCELLED.into()),
        Some(ClaudeLogin::Code { .. }) => {
            command
                .arg("--no-browser")
                .stdin(Stdio::piped())
                .stderr(Stdio::piped());
        }
        _ => {}
    }
    let mut child = command.spawn().map_err(|_| ANT_PATH)?;
    let result = wait_for_ant(&mut child, login);
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn wait_for_ant(child: &mut Child, login: Option<ClaudeLogin<'_>>) -> Result<(), String> {
    let (send, links) = mpsc::channel();
    if let Some(pipe) = child.stderr.take() {
        std::thread::spawn(move || {
            let mut reader = BufReader::new(pipe);
            let line = (&mut reader)
                .take(16_384)
                .lines()
                .map_while(Result::ok)
                .find(|l| l.trim().starts_with("https://"));
            if let Some(link) = line.as_deref().map(str::trim)
                && let Some(state) = console_state(link)
            {
                let _ = send.send((link.to_owned(), state));
            }
            drop(send);
            let _ = std::io::copy(&mut reader, &mut std::io::sink());
        });
    }
    let deadline = Instant::now() + Duration::from_secs(if login.is_some() { 300 } else { 15 });
    let mut request = None;
    loop {
        if let Some(status) = child.try_wait().map_err(|_| FAILED)? {
            return if status.success() && child.stdin.is_none() {
                Ok(())
            } else {
                Err(FAILED.into())
            };
        }
        if Instant::now() >= deadline {
            return Err(
                "Claude Console authentication timed out. Check your browser and retry.".into(),
            );
        }
        match &login {
            Some(ClaudeLogin::Browser(stop)) if stop() => return Err(CANCELLED.into()),
            Some(ClaudeLogin::Code { show, input }) => {
                if request.is_none() {
                    match links.try_recv() {
                        Ok((link, state)) => {
                            show(&link, false)?;
                            request = Some((link, state));
                        }
                        Err(mpsc::TryRecvError::Disconnected) => {
                            return Err("Could not verify the Claude Console sign-in link. Check your ant version.".into());
                        }
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                }
                match input.try_recv() {
                    Err(mpsc::TryRecvError::Disconnected) => return Err(CANCELLED.into()),
                    Err(mpsc::TryRecvError::Empty) => {}
                    Ok(value) => {
                        let (link, state) = request.as_ref().ok_or(FAILED)?;
                        let (code, actual) = value.split_once('#').unwrap_or((&value, state));
                        if actual != state
                            || code.is_empty()
                            || code.len() > 1024
                            || contains_provider_credential(code)
                            || !code.bytes().all(|b| {
                                b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~')
                            })
                        {
                            show(link, true)?;
                        } else {
                            let mut pipe = child.stdin.take().ok_or(FAILED)?;
                            writeln!(pipe, "{value}").map_err(|_| FAILED)?;
                        }
                    }
                }
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

#[test]
fn console_link_requires_the_console_callback_pkce_and_developer_permissions() {
    let url = "https://platform.claude.com/oauth/authorize?client_id=test-local&code_challenge=xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx&code_challenge_method=S256&redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback%3Fapp%3Danthropic-cli&response_type=code&scope=user%3Aprofile+user%3Ainference+user%3Adeveloper&state=sssssssssssssssssssssssssssssssssssssssssss";
    assert_eq!(console_state(url), Some("s".repeat(43)));
    for changed in [
        url.replacen("platform.claude.com", "platform.claude.com.example", 1),
        url.replace("anthropic-cli", "fake-client"),
        url.replace("S256", "plain"),
        url.replace("user%3Adeveloper", "org%3Aadmin"),
        url.replace("state=", "other="),
        format!("{url}&client_id=other"),
        format!("{url}#fragment"),
        format!("{url}&access_token=secret"),
    ] {
        assert!(console_state(&changed).is_none());
    }
}

pub(super) fn ready() -> Result<(), String> {
    let has_file = setting("ANTHROPIC_IDENTITY_TOKEN_FILE").is_some();
    let has_token = setting("ANTHROPIC_IDENTITY_TOKEN").is_some();
    if has_file == has_token
        || setting("ANTHROPIC_FEDERATION_RULE_ID").is_none()
        || setting("ANTHROPIC_ORGANIZATION_ID").is_none()
    {
        return Err(WIF.into());
    }
    Ok(())
}

pub(super) fn federation(profile: Option<&Value>) -> Result<Value, String> {
    let (rule, organization, workspace, service, path, jwt) = if let Some(profile) = profile {
        let auth = &profile["authentication"];
        let field = |v: &Value| v.as_str().map(str::to_string);
        let (file, token) = match auth.get("identity_token") {
            None => (
                setting("ANTHROPIC_IDENTITY_TOKEN_FILE"),
                setting("ANTHROPIC_IDENTITY_TOKEN"),
            ),
            Some(source) if source["source"] == "file" => {
                (Some(field(&source["path"]).ok_or(PROFILE)?), None)
            }
            Some(_) => return Err(PROFILE.into()),
        };
        (
            field(&auth["federation_rule_id"]),
            field(&profile["organization_id"]),
            field(&profile["workspace_id"]),
            field(&auth["service_account_id"]),
            file,
            token,
        )
    } else {
        ready()?;
        (
            setting("ANTHROPIC_FEDERATION_RULE_ID"),
            setting("ANTHROPIC_ORGANIZATION_ID"),
            setting("ANTHROPIC_WORKSPACE_ID"),
            setting("ANTHROPIC_SERVICE_ACCOUNT_ID"),
            setting("ANTHROPIC_IDENTITY_TOKEN_FILE"),
            setting("ANTHROPIC_IDENTITY_TOKEN"),
        )
    };
    let token = workload::projected_jwt(path.as_deref(), jwt, None)?;
    let mut body = json!({"grant_type":"urn:ietf:params:oauth:grant-type:jwt-bearer","assertion":token,
        "organization_id":organization.filter(|id|key_valid(id)).ok_or(WIF)?,
        "federation_rule_id":rule.filter(|id|id.starts_with("fdrl_") && key_valid(id)).ok_or(WIF)?});
    if let Some(id) = workspace {
        if id != "default" && (!key_valid(&id) || !id.starts_with("wrkspc_")) {
            return Err(WIF.into());
        }
        body["workspace_id"] = json!(id);
    }
    if let Some(id) = service {
        if !key_valid(&id) || !id.starts_with("svac_") {
            return Err(WIF.into());
        }
        body["service_account_id"] = json!(id);
    }
    Ok(body)
}

pub(super) fn has_developer_token_format(s: &str) -> bool {
    s.starts_with("sk-ant-oat")
        && (12..=16_384).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_graphic())
}

pub(super) fn developer_token(v: &Value) -> Option<&str> {
    v["access_token"]
        .as_str()
        .filter(|s| has_developer_token_format(s))
}

fn console_token(name: &str, rejected: Option<&str>, linked: &Value) -> Result<String, String> {
    let read = || -> Result<Value, String> {
        let value = read_profile("credentials", name).map_err(|_| RENEW)?;
        if credential_binding(&value, &Value::Null)? != linked["grant"] {
            return Err(
                "The Claude Console workspace or scope changed. Review it in /login claude.".into(),
            );
        }
        Ok(value)
    };
    let fresh = |v: &Value| {
        v["expires_at"]
            .as_i64()
            .filter(|t| *t > now_millis_i64() / 1000 + 15)?;
        developer_token(v)
            .filter(|s| Some(*s) != rejected)
            .map(str::to_owned)
    };
    let credentials = read()?;
    if let Some(key) = fresh(&credentials) {
        return Ok(key);
    }
    if !credentials["refresh_token"].is_string() || setting("OPPI_ANTHROPIC_CLI").is_none() {
        return Err(RENEW.into());
    }
    // ant rotates its own grant. Discard its output and revalidate the workspace before reuse.
    run_ant(name, None)?;
    if linked != &binding(name, &config(name)?)? {
        return Err("Claude Console workspace changed during renewal.".into());
    }
    fresh(&read()?).ok_or_else(|| RENEW.into())
}

pub(super) fn linked_profile(name: &str, linked: &Value) -> Result<Value, String> {
    let data = config(name)?;
    if linked != &binding(name, &data)? {
        return Err("The Claude Console profile changed. Review its SDK folder, workspace and permissions, then select it again in /login claude.".into());
    }
    Ok(data)
}

pub(super) fn access(name: &str, linked: &Value, rejected: Option<&str>) -> Result<String, String> {
    // The SDK helper owns rotation. Workers sharing a profile must re-read after the first refresh.
    let _lock = profile_lock(name)?;
    let data = linked_profile(name, linked)?;
    if data["authentication"]["type"] == "oidc_federation" {
        return workload::mint(
            "anthropic",
            "https://api.anthropic.com/v1/oauth/token",
            federation(Some(&data))?,
            linked,
            rejected,
        );
    }
    console_token(name, rejected, linked)
}
