use super::*;
use oppi_core::accounts::{self, BrowserLogin, DeviceLogin, Grant};

pub(super) struct SignInLink {
    url: String,
    field: &'static str,
}

fn request_code(
    events: &mpsc::Sender<Result<SignInEvent, String>>,
    title: &str,
    link: &str,
    retry: bool,
) -> Result<(), String> {
    let hint = if retry {
        "Check the code and use the link for this sign-in."
    } else {
        "Open the link on a trusted device. Paste the returned code below."
    };
    events
        .send(Ok(SignInEvent::Callback(
            format!("{title}\n{hint}"),
            Some(SignInLink {
                url: link.into(),
                field: "Sign-in code",
            }),
        )))
        .map_err(|_| "Sign-in cancelled.".into())
}

fn openrouter_by_code(
    profile: &str,
    events: &mpsc::Sender<Result<SignInEvent, String>>,
    input: &mpsc::Receiver<String>,
) -> Result<Grant, String> {
    let flow = BrowserLogin::start("openrouter", profile, 0)?;
    let title = format!("OpenRouter · @{profile} · credits");
    let start = Instant::now();
    let mut retry = false;
    loop {
        request_code(events, &title, flow.redirect_location(), retry)?;
        let remaining = Duration::from_secs(600).saturating_sub(start.elapsed());
        match input.recv_timeout(remaining) {
            Ok(code) if flow.accepts(&code) => return flow.finish(&code),
            Ok(_) => retry = true,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("Sign-in cancelled.".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err("OpenRouter sign-in expired. Start a new sign-in.".into());
            }
        }
    }
}

fn browser_sign_in(
    id: &str,
    profile: &str,
    usage: bool,
    manual: bool,
    events: &mpsc::Sender<Result<SignInEvent, String>>,
    input: &mpsc::Receiver<String>,
) -> Result<Grant, String> {
    let listener = TcpListener::bind(("127.0.0.1", accounts::callback_port(id)))
        .map_err(|_| "Could not open a loopback sign-in listener.")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "Could not configure sign-in.")?;
    let port = listener
        .local_addr()
        .map_err(|_| "No local callback address.")?
        .port();
    let flow = BrowserLogin::start_with_usage(id, profile, port, usage)?;
    let launcher = format!("http://127.0.0.1:{port}{}", flow.start_path);
    // Launch a one-time local redirect so login hints never appear in argv.
    let prompt = if manual {
        format!(
            "Connect {id} · @{profile}\nOpen the link on a trusted device. If the callback cannot connect, paste the full 127.0.0.1 URL here."
        )
    } else if launch_system_browser(&launcher).is_ok() {
        format!(
            "Continue in your browser · {id} / {profile}\nIf needed, open {launcher} on this computer."
        )
    } else {
        format!("Open {launcher} on this computer to connect {id}.")
    };
    let prompt_user = |message| {
        let link = manual.then(|| SignInLink {
            url: flow.manual_link(),
            field: "Full redirect URL",
        });
        events
            .send(Ok(SignInEvent::Callback(message, link)))
            .map_err(|_| "Sign-in cancelled.")
    };
    prompt_user(prompt)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(300) {
        match input.recv_timeout(Duration::from_millis(80)) {
            Ok(url) if url.starts_with("http://") && flow.accepts(&url) => {
                return flow.finish(&url);
            }
            Ok(_) => {
                prompt_user(if manual {
                    format!(
                        "Connect {id} · @{profile}\nPaste the entire redirect URL from this sign-in, including the code and state."
                    )
                } else {
                    format!(
                        "That redirect does not match this sign-in. Return to the current browser tab.\nOpen {launcher} again if needed."
                    )
                })?;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("Sign-in cancelled.".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let mut stream = match listener.accept() {
            Ok((socket, _)) => socket,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(_) => return Err("Could not receive the browser callback.".into()),
        };
        let Ok(path) = read_http_request_path(&mut stream) else {
            continue;
        };
        if path == flow.start_path {
            let _ = write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                flow.redirect_location()
            );
            continue;
        }
        if !flow.accepts(&path) {
            write_oauth_http_response(&mut stream, "404 Not Found", "Unknown callback address.");
            continue;
        }
        write_oauth_http_response(
            &mut stream,
            "200 OK",
            "Return to OPPi to check sign-in. You can close this window.",
        );
        return flow.finish(&path);
    }
    Err("Browser sign-in expired. Start a new sign-in.".into())
}

fn device_sign_in(
    id: &str,
    profile: &str,
    usage: bool,
    enterprise: Option<&str>,
    events: &mpsc::Sender<Result<SignInEvent, String>>,
    cancelled: &mpsc::Receiver<String>,
) -> Result<Grant, String> {
    let mut flow = if id == GITHUB_COPILOT_PROVIDER_ID {
        DeviceLogin::github(profile, enterprise)?
    } else {
        DeviceLogin::start_with_usage(id, profile, usage)?
    };
    if enterprise.is_some() {
        let _ = open_browser(&flow.url);
    }
    events
        .send(Ok(SignInEvent::Prompt(format!(
            "Connect {id} / {profile} · open {} and enter {}. Esc cancels.",
            flow.url, flow.user_code
        ))))
        .map_err(|_| "Sign-in cancelled.")?;
    loop {
        wait_during_sign_in(cancelled, flow.interval)?;
        if let Some(grant) = flow.poll()? {
            return Ok(grant);
        }
    }
}

fn provider_id(id: &str) -> Result<&'static str, String> {
    match id {
        "google" | "gemini" => Ok("google"),
        "kiro" => Ok("kiro"),
        "github" | "copilot" | "github-copilot" => Ok("github-copilot"),
        _ => catalog_login(id)
            .map(PiProvider::id)
            .or_else(|| accounts::services::find(id).map(|s| s.id))
            .ok_or_else(|| "Unknown provider. Use /login to select one.".into()),
    }
}

pub(super) enum KeyEntry {
    Paste,
    Browser,
    Workspace,
}

#[derive(Default)]
pub(super) struct PrivateInput {
    pub(super) steps: &'static [(&'static str, &'static str)],
    pub(super) link: Option<SignInLink>,
    pub(super) reveal: bool,
    // Never use the prompt editor, history, completion or tracing for credentials.
    pub(super) target: Option<(&'static str, AuthSource)>,
    pub(super) notice: String,
    pub(super) text: String,
    pub(super) fields: Vec<String>,
    pub(super) invalid: bool,
}

impl PrivateInput {
    fn step(&self) -> Option<(&'static str, &'static str, usize)> {
        let (_, source) = self.target.as_ref()?;
        let total = self.steps.len() + usize::from(source.is_saved_key());
        let (key, title) = self
            .steps
            .get(self.fields.len())
            .copied()
            .unwrap_or(("key", "API key"));
        Some((key, title, total))
    }

    fn append(&mut self, raw: &str) {
        if self.invalid {
            return;
        }
        let path = matches!(self.step(), Some(("GOOGLE_APPLICATION_CREDENTIALS", _, _)));
        if self.text.len() + raw.len() > crate::interactive::MAX_PRIVATE_INPUT_BYTES
            || (if path {
                raw.chars().any(char::is_control)
            } else {
                !raw.bytes().all(|b| b.is_ascii_graphic())
            })
        {
            self.text.clear();
            // The console can split a paste at any character. Never save a trailing fragment.
            self.invalid = true;
            return;
        }
        self.text.push_str(raw);
    }
}

impl ShellSession {
    pub(crate) fn list_connections(&mut self, json: bool) -> Result<(), String> {
        let saved = accounts::saved_sources()?;
        let mut lines = vec!["Saved OPPi connections".to_string()];
        for (id, source, reconnect) in saved {
            let state = if reconnect { " · reconnect" } else { "" };
            lines.push(format!("  {id} · {}{state}", source.display_label()));
        }
        for (s, src) in accounts::services::active() {
            lines.push(format!(
                "  {} · {} · {}",
                s.role(),
                s.id,
                src.display_label()
            ));
        }
        if lines.len() == 1 {
            lines.push("No saved connections yet.".into());
        }
        lines.push(
            "Remove with /logout account <provider> [name], /logout cloud <provider> <name> or /logout key <provider> [name].".into(),
        );
        self.print_text(&lines.join("\n"), json)
    }

    pub(crate) fn private_prompt(&self) -> Option<String> {
        let Some(input) = &self.private_input else {
            return self.sign_in.as_ref().map(|pending| pending.notice.clone());
        };
        if input.invalid {
            if input
                .step()
                .is_some_and(|(key, _, _)| key.ends_with("WORKSPACE_ID"))
            {
                return Some("Enter a Console workspace ID beginning with wrkspc_.\nEnter to retry · Esc to cancel".into());
            }
            return Some("Invalid private input. Paste one line without spaces.\nEnter to retry · Esc to cancel".into());
        }
        let (label, action) =
            if let (Some((id, source)), Some((_, title, total))) = (&input.target, input.step()) {
                let index = input.fields.len() + 1;
                let position = if total > 1 {
                    format!("  {index}/{total}")
                } else {
                    String::new()
                };
                (
                    if let AuthSource::KeyProfile(name) = source {
                        format!("{} · @{name}{position} · {title}", pretty_provider(id))
                    } else {
                        format!("{}{position} · {title}", pretty_provider(id))
                    },
                    if index == total { "save" } else { "next" },
                )
            } else if let Some(link) = &input.link {
                (link.field.into(), "sign in")
            } else {
                ("Optional · full redirect URL".into(), "submit")
            };
        let mask = if input.text.is_empty() {
            "paste privately"
        } else {
            "●●●●●●●●"
        };
        let mut notice = input.notice.clone();
        if let Some(link) = &input.link {
            let toggle = if input.reveal { "hide" } else { "show" };
            let host = link
                .url
                .strip_prefix("https://")
                .and_then(|v| v.split('/').next())
                .unwrap_or_default();
            notice.push_str(&format!(
                "\nCtrl+Y copy link   Tab {toggle} link   ·   {host}"
            ));
            if input.reveal {
                notice.push('\n');
                notice.push_str(&link.url);
            }
        }
        Some(format!(
            "{notice}\n{label}   ·   Enter {action}   ›   {mask}"
        ))
    }

    pub(crate) fn private_paste(&mut self, raw: &str) -> bool {
        if let Some(input) = &mut self.private_input {
            input.append(raw.trim());
            return true;
        }
        if self.sign_in.is_none() && looks_like_login_secret(raw) {
            self.ui.push_transcript(CREDENTIAL_NOTICE.to_string());
            return true;
        }
        self.sign_in.is_some()
    }

    pub(crate) fn private_key_event(
        &mut self,
        provider: &mut ProviderConfig,
        key: event::KeyEvent,
    ) -> Result<bool, String> {
        let Some(input) = self.private_input.as_mut() else {
            return Ok(self.sign_in.is_some());
        };
        match key.code {
            KeyCode::Tab if input.link.is_some() => input.reveal = !input.reveal,
            KeyCode::Char('y') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(link) = &input.link {
                    let header = input.notice.lines().next().unwrap_or_default();
                    let hint = if workspace::clipboard::copy(&link.url).is_ok() {
                        "Link copied. Open it privately and return here to finish."
                    } else {
                        "Clipboard unavailable. Press Tab to view the link."
                    };
                    input.notice = format!("{header}\n{hint}");
                }
            }
            KeyCode::Enter if input.invalid => input.invalid = false,
            KeyCode::Enter if !input.text.is_empty() => {
                if let Some((id, source)) = input.target.clone() {
                    if input
                        .step()
                        .is_some_and(|(_, _, total)| input.fields.len() + 1 < total)
                    {
                        if input
                            .step()
                            .is_some_and(|(key, _, _)| key.ends_with("WORKSPACE_ID"))
                            && !accounts::valid_workspace_id(&input.text)
                        {
                            input.text.clear();
                            input.invalid = true;
                            return Ok(true);
                        }
                        input.fields.push(std::mem::take(&mut input.text));
                        return Ok(true);
                    }
                    let result = if let AuthSource::CloudProfile(name) = &source {
                        input.fields.push(std::mem::take(&mut input.text));
                        accounts::save_cloud_profile(id, name, &input.fields)
                    } else {
                        accounts::save_private_key(id, &source, &input.text, &input.fields)
                    };
                    input.text.clear();
                    input.fields.clear();
                    if let Err(message) = result {
                        input.notice = format!("Could not save · {message}");
                        return Ok(true);
                    }
                    self.private_input = None;
                    self.use_connection(provider, id, source, false)?;
                } else if let Some(pending) = &mut self.sign_in {
                    pending
                        .active
                        .send(std::mem::take(&mut input.text))
                        .map_err(|_| "Sign-in expired.")?;
                    pending.notice = "Checking authorization…".into();
                    self.private_input = None;
                }
            }
            KeyCode::Backspace => {
                input.text.pop();
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                input.invalid = false;
                input.text.clear()
            }
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                input.append(&c.to_string())
            }
            _ => {}
        }
        Ok(true)
    }

    pub(super) fn key_prompt(
        &mut self,
        id: &str,
        mode: KeyEntry,
        name: Option<&str>,
        json: bool,
    ) -> Result<(), String> {
        if json || !self.terminal_ui_active {
            return Err("Private key entry requires the interactive terminal. For workers, set the provider variable or use --auth saved-key.".into());
        }
        if self.signing_in() || self.is_turn_running() || self.has_pending_pause() {
            return Err("Finish the current turn or sign-in first.".into());
        }
        let id = provider_id(id)?;
        self.pending_login_picker = None;
        let source = match name {
            None => AuthSource::SavedKey,
            Some(name) if AuthSource::valid_profile(name) => {
                AuthSource::KeyProfile(name.to_owned())
            }
            Some(_) => {
                return Err(
                    "Use a profile name with 1–24 letters, numbers, underscores or hyphens.".into(),
                );
            }
        };
        let steps = if id == "anthropic" && !matches!(mode, KeyEntry::Workspace) {
            &[][..]
        } else {
            accounts::key_fields(id)
        };
        let mut notice = if let Some(p) = PiProvider::find(id).filter(|p| p.is_loopback()) {
            let base = accounts::billing_target(id, &AuthSource::Local).ok_or_else(|| {
                format!("Check {}.", p.spec().env.replace("_API_KEY", "_BASE_URL"))
            })?;
            format!("Check the server at {base} before saving a key.")
        } else if let Some(s) = accounts::services::find(id) {
            format!(
                "Enable {} for OPPi and workers. Requests use its API balance.",
                s.role()
            )
        } else {
            let mut notice = key_billing(id).to_owned();
            if matches!(mode, KeyEntry::Workspace) {
                notice.push_str(
                    " Use a developer key for this workspace. Admin keys can’t send messages.",
                );
            } else if !steps.is_empty() {
                notice.push_str(" Enter the destination, then your key. Both are saved together.");
            }
            notice
        };
        if accounts::present(id, &source) {
            notice.push_str(" Saving will replace the previous key.");
        }
        if matches!(mode, KeyEntry::Browser) {
            let link = oppi_protocol::KEY_PAGES
                .get(id)
                .ok_or("Use /login key <provider> for private key entry.")?;
            if open_browser(link).is_err() {
                notice.push_str(&format!("\nOpen {link} to create a key."));
            }
        }
        self.private_input = Some(PrivateInput {
            target: Some((id, source)),
            steps,
            notice,
            ..Default::default()
        });
        Ok(())
    }

    pub(crate) fn cloud_profile(
        &mut self,
        provider: &mut ProviderConfig,
        id: &str,
        name: &str,
        json: bool,
    ) -> Result<(), String> {
        let id = provider_id(id)?;
        if !AuthSource::valid_profile(name) || accounts::cloud_fields(id).is_empty() {
            return Err("Use /login cloud <provider> <name> for a Google or AWS profile.".into());
        }
        let source = AuthSource::CloudProfile(name.into());
        if accounts::present(id, &source) {
            return self.use_connection(provider, id, source, json);
        }
        if json || !self.terminal_ui_active {
            return Err("Create the cloud profile in the interactive terminal first. Workers can then select it with --auth cloud:<name>.".into());
        }
        if self.signing_in() || self.is_turn_running() || self.has_pending_pause() {
            return Err("Finish the current turn or sign-in first.".into());
        }
        self.pending_login_picker = None;
        let notice = if matches!(id, "google" | "google-vertex" | "anthropic-google") {
            format!(
                "Cloud @{name} · Use a trusted ADC file. Only its path and billing settings are saved."
            )
        } else {
            format!(
                "AWS profile {name} · Only this SDK profile will sign requests. Enter its region."
            )
        };
        self.private_input = Some(PrivateInput {
            target: Some((id, source)),
            steps: accounts::cloud_fields(id),
            notice,
            ..Default::default()
        });
        Ok(())
    }

    pub(crate) fn use_connection(
        &mut self,
        provider: &mut ProviderConfig,
        id: &str,
        source: AuthSource,
        json: bool,
    ) -> Result<(), String> {
        self.pending_login_picker = None;
        let id = provider_id(id)?;
        if let Some(s) = accounts::services::find(id) {
            let message = s.select(&source)?;
            return self.print_text(&message, json);
        }
        self.activate_connection(provider, id, &source, None)?;
        let detail = match (id, &source) {
            ("openai", AuthSource::Account(_)) => {
                "Using ChatGPT plan · Manage usage https://chatgpt.com/settings/usage"
            }
            ("anthropic", AuthSource::Bridge | AuthSource::BridgeProfile(_)) => {
                "Claude Code handles login and renewal. Check Claude.ai extra usage before sending."
            }
            ("google", AuthSource::Bridge) => {
                "Antigravity runs the task and handles login. OPPi approves project tools and requests no AI credit overages."
            }
            ("meta", AuthSource::Bridge) => {
                "Muse Code handles sign-in. Contributor mode stays off for OPPi requests, which can reduce your allowance."
            }
            ("kimi-code-global" | "kimi-coding", AuthSource::Bridge) => {
                "Kimi Code handles sign-in. Use your own interactive session. Unattended batch work is outside the plan."
            }
            ("xai", AuthSource::Bridge) => {
                "Grok Build may use extra requests to title each session. Receipts cover the reported reply. Check usage credits before sending."
            }
            ("github-copilot", AuthSource::Bridge) => {
                "Check paid usage and AI credits on GitHub. The CLI manages sign-in."
            }
            ("kiro", AuthSource::Bridge) => {
                "Kiro CLI handles sign-in and the agent session. OPPi controls project tools. Check credit overages before sending."
            }
            ("mistral", AuthSource::Bridge) => {
                "Check Vibe allowance and pay-as-you-go settings in Mistral. Session titles can use extra requests."
            }
            ("anthropic", AuthSource::Token) => {
                "Claude Console API billing. Renew the developer token outside OPPi when it expires."
            }
            ("anthropic", _) => "Uses Claude Console API billing. Check credits and spend limits.",
            ("anthropic-google", _) => {
                "Uses the Anthropic-managed Claude workspace billed through Google Cloud."
            }
            ("anthropic-aws", _) => {
                "Uses the Claude Platform workspace billed through AWS Marketplace."
            }
            ("anthropic-foundry", _) => "Uses your Microsoft Foundry deployment and Azure billing.",
            ("gitlab-duo", AuthSource::Bridge) => {
                "GitLab CLI handles login. OPPi sends requests to GitLab’s AI Gateway. Check your organization’s Duo allowance."
            }
            ("gitlab-duo", _) => "Uses GitLab Duo through the GitLab AI Gateway.",
            ("stencil", _) => "Uses your Stencil Cloud account.",
            (_, AuthSource::Token) if id != "github-copilot" => {
                "Using the selected access token. Renew it outside OPPi when it expires."
            }
            ("github-copilot", _) => "Check your Copilot allowances and paid usage on GitHub.",
            ("openrouter", _) => "Uses OpenRouter credits.",
            ("otari", _) => "Uses the approved Otari workspace budget.",
            ("opencode-go", _) => "Uses OpenCode Go. Check overage settings in Console.",
            ("opencode", _) => "Uses your OpenCode Console balance.",
            ("radius", _) => "Uses your Radius gateway.",
            ("kilo", _) => "Uses the Kilo balance for the approved person or organization.",
            ("google" | "google-vertex" | "snowflake" | "azure", AuthSource::Account(_)) => {
                "Uses account API billing."
            }
            _ if source.plan(id).is_some() => {
                "Uses your selected plan. Check your provider’s overage settings."
            }
            _ if PiProvider::find(id).is_some_and(|p| p.is_loopback()) => {
                "Using a loopback server. Any upstream charges depend on that server."
            }
            _ => "Uses API billing.",
        };
        let target = accounts::billing_target(id, &source)
            .filter(|_| !source.is_bridge())
            .map(|name| format!(" {name}."))
            .unwrap_or_default();
        self.print_text(
            &format!(
                "{} · {detail}{target} Choose a model with /model.",
                provider.connection_label()
            ),
            json,
        )
    }

    pub(crate) fn relink_claude(
        &mut self,
        provider: &mut ProviderConfig,
        review: accounts::ClaudeRelink,
    ) -> Result<(), String> {
        self.pending_login_picker = None;
        self.begin_sign_in(provider, false, move |_, _| {
            review.confirm().map(SignInEvent::Account)
        })
    }

    pub(crate) fn login_account(
        &mut self,
        provider: &mut ProviderConfig,
        id: &str,
        flags: &[&str],
        json: bool,
    ) -> Result<(), String> {
        if matches!(id, "claude" | "anthropic") {
            if let [profile]
            | [profile, "--force"]
            | [profile, "--browser" | "--no-browser"]
            | ["--browser" | "--no-browser", profile] = flags
            {
                let profile = profile.to_string();
                if !AuthSource::valid_profile(&profile) || profile.starts_with('-') {
                    return Err("Choose a Claude Console profile name.".into());
                }
                let browser = flags.contains(&"--browser");
                let manual = flags.contains(&"--no-browser");
                if manual && (json || !self.terminal_ui_active) {
                    return Err("Claude code entry requires the interactive terminal. Link the profile there, then use --auth account:<name> in workers.".into());
                }
                let replace = flags.contains(&"--force");
                self.pending_login_picker = None;
                return self.begin_sign_in(provider, json, move |events, input| {
                    let stop = || !matches!(input.try_recv(), Err(mpsc::TryRecvError::Empty));
                    let title = format!("Claude Console · @{profile} · API billing");
                    let show = |url: &str, retry: bool| request_code(events,&title,url,retry);
                    let login = if browser {
                        let notice = format!("{title}\nComplete sign-in in your browser. The ant CLI saves this profile separately for OPPi.");
                        events.send(Ok(SignInEvent::Prompt(notice))).map_err(|_| "Sign-in cancelled.")?;
                        Some(accounts::ClaudeLogin::Browser(&stop))
                    } else if manual {
                        Some(accounts::ClaudeLogin::Code { show:&show, input })
                    } else {
                        None
                    };
                    accounts::prepare_claude_profile(&profile, replace, login).map(SignInEvent::Account)
                });
            }
            if !flags.is_empty() {
                return Err(
                    "Use /login account anthropic <developer-profile> [--browser | --no-browser | --force]."
                        .into(),
                );
            }
            self.pending_login_picker = Some(LoginPicker::Claude);
            return self.print_text(&login_claude_picker_panel(), json);
        }
        if matches!(id, "muse-code" | "meta") {
            return Err(accounts::MUSE_RESTRICTION.into());
        }
        if let Some(advice) = subscription_advice(id) {
            return Err(advice.into());
        }
        let id = provider_id(id)?;
        let mut profile = None;
        let mut force = false;
        let mut usage = false;
        let mut manual = false;
        let mut device = !accounts::BROWSER_ACCOUNTS.contains(&id);
        let parsed;
        let (flags, requested) = if id == GITHUB_COPILOT_PROVIDER_ID {
            parsed = copilot_login_flags(flags)?;
            (parsed.0.as_slice(), parsed.1.as_deref())
        } else {
            (flags, None)
        };
        for &flag in flags {
            match flag {
                "--force" => force = true,
                "--device" => device = true,
                "--no-browser" if accounts::BROWSER_ACCOUNTS.contains(&id) => manual = true,
                "--usage" if id == "kilo" => usage = true,
                "--usage" => return Err("Only Kilo uses this option. Use /login account kilo [name] --usage for balance access.".into()),
                name if profile.is_none()
                    && !name.starts_with('-')
                    && AuthSource::valid_profile(name) =>
                {
                    profile = Some(name.to_string())
                }
                _ => {
                    return Err("Use /login account <provider> [name] [--force] [--device | --no-browser].".into());
                }
            }
        }
        if manual && device {
            return Err(
                "Choose --device for a device code or --no-browser to open a link yourself.".into(),
            );
        }
        if manual && (json || !self.terminal_ui_active) {
            return Err("Manual sign-in requires the interactive terminal. Then use --auth account:<name> in workers.".into());
        }
        let profile =
            profile.unwrap_or_else(|| if requested.is_some() { "work" } else { "main" }.into());
        let enterprise = if id == GITHUB_COPILOT_PROVIDER_ID {
            accounts::copilot_enterprise(&profile, requested)?
        } else {
            None
        };
        if !accounts::supports_account(id) || (device && !accounts::DEVICE_ACCOUNTS.contains(&id)) {
            return Err(
                "This provider has no matching account flow. Use /login api to review key options."
                    .into(),
            );
        }
        let source = AuthSource::Account(profile.clone());
        if !force && !usage && accounts::present(id, &source) {
            return self.use_connection(provider, id, source, json);
        }
        self.pending_login_picker = None;
        self.begin_sign_in(provider, json, move |events, cancelled| {
            let grant = if manual && id == "openrouter" {
                openrouter_by_code(&profile, events, cancelled)
            } else if device {
                device_sign_in(
                    id,
                    &profile,
                    usage,
                    enterprise.as_deref(),
                    events,
                    cancelled,
                )
            } else {
                browser_sign_in(id, &profile, usage, manual, events, cancelled)
            }?;
            Ok(SignInEvent::Account(grant))
        })
    }

    pub(crate) fn forget_connection(
        &mut self,
        provider: &mut ProviderConfig,
        id: &str,
        source: AuthSource,
        json: bool,
    ) -> Result<(), String> {
        let id = provider_id(id)?;
        let message = accounts::remove(id, &source)?;
        if matches!(provider,ProviderConfig::OpenAiCompatible(c) if c.flavor.id()==id && c.auth_source==source)
        {
            self.disconnect_provider(provider)?;
        }
        self.print_text(&message, json)
    }
}
