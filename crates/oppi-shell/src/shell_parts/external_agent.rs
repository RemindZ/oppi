//! Hand the terminal to the installed agent. Its credentials and tools stay with it.
use super::*;

const INSTALL: &str = "Install Google's Antigravity CLI (agy) from https://antigravity.google/docs/install/?tab=cli and restart OPPi. For an API key use /login api gemini.";
const BOUNDARY: &str = "Google Antigravity uses its own tools, permissions and billing account. Choose your personal plan at sign-in.";
const BLOCKED: &str =
    "External agents have separate permissions. Finish planning or leave read-only mode first.";

fn command(bin: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.current_dir(cwd);
    for (name, _) in env::vars_os() {
        let key = name.to_string_lossy().to_ascii_uppercase();
        if oppi_protocol::is_provider_credential_env(&key)
            || key.starts_with("OPPI_")
            || key.ends_with("_API_KEY")
            || key.ends_with("_TOKEN")
            || matches!(
                key.as_str(),
                "GOOGLE_APPLICATION_CREDENTIALS"
                    | "GOOGLE_GENAI_USE_VERTEXAI"
                    | "ANTHROPIC_BASE_URL"
            )
        {
            cmd.env_remove(name);
        }
    }
    cmd
}

fn status(cmd: &mut Command) -> Result<(), String> {
    let status = cmd
        .status()
        .map_err(|e| format!("Could not start agy. {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "Google Antigravity exited with {status}. Check agy login and agy models."
        ))
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum ExternalAgent {
    Google,
    Claude,
    ClaudeLogin,
    BridgeLogin(BridgeClient, AuthSource, BridgeLoginMethod),
}

const CLAUDE_INSTALL: &str = "Install the official Claude Code CLI from https://claude.com/download and restart OPPi. For an API key use /login api anthropic.";
const CLAUDE_UNKNOWN: &str =
    "Could not verify Claude Code sign-in. Update Claude Code and check claude auth status.";
const CLAUDE_OTHER: &str = "Claude Code is using another billing method. Use /login subscription claude login for Claude.ai or /login api anthropic for API billing.";

fn claude_account(code: Option<i32>, stdout: &[u8]) -> Result<bool, &'static str> {
    let v: Value = serde_json::from_slice(stdout).map_err(|_| CLAUDE_UNKNOWN)?;
    match (code, v["loggedIn"].as_bool(), v["authMethod"].as_str()) {
        (Some(0), Some(true), Some("claude.ai")) => Ok(true),
        (Some(1), Some(false), _) => Ok(false),
        (Some(0), Some(true), Some(_)) => Err(CLAUDE_OTHER),
        _ => Err(CLAUDE_UNKNOWN),
    }
}

fn claude_signed_in(bin: &Path, cwd: &Path) -> Result<bool, &'static str> {
    // Never echo CLI diagnostics, which may contain the account email and other private data.
    let output = command(bin, cwd)
        .args(["auth", "status", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| CLAUDE_INSTALL)?;
    claude_account(output.status.code(), &output.stdout)
}

impl ExternalAgent {
    fn launch(&self, cwd: &Path) -> Result<(), String> {
        if let Self::BridgeLogin(client, source, method) = self {
            if *client == BridgeClient::GitLab {
                eprintln!(
                    "GitLab CLI changes the shared GitLab.com login. If the OS keyring fails, glab may save the token in plain text."
                );
            } else if *client == BridgeClient::Copilot {
                eprintln!(
                    "Copilot CLI · This changes the active account for this bridge. Cancel if prompted to store a token in plain text."
                );
            } else if *client == BridgeClient::Google {
                eprintln!(
                    "Antigravity · Choose your personal Google plan. Enter any sign-in code only in the official client below."
                );
            } else {
                eprintln!(
                    "{} · Sign in with your plan to return to OPPi. Check extra usage settings before sending.",
                    client.account_label(source)
                );
            }
            return client.login_with(source, method);
        }
        if self == &Self::Google {
            return launch(cwd, &[], None, false);
        }
        let bin = workspace::external_program("claude", cwd).ok_or(CLAUDE_INSTALL)?;
        eprintln!(
            "Claude Code uses its own account, tools, permissions and history. Exit Claude Code to return."
        );
        if self == &Self::ClaudeLogin || !claude_signed_in(&bin, cwd)? {
            let status = command(&bin, cwd)
                .args(["auth", "login", "--claudeai"])
                .status()
                .map_err(|_| CLAUDE_INSTALL)?;
            if !status.success() || !claude_signed_in(&bin, cwd)? {
                return Err(
                    "Claude Code sign-in did not finish. Retry /login subscription claude login."
                        .into(),
                );
            }
            if self == &Self::ClaudeLogin {
                return Ok(());
            }
        }
        let status = command(&bin, cwd).status().map_err(|_| CLAUDE_INSTALL)?;
        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "Claude Code exited with {status}. Check claude auth status."
            ))
        }
    }

    fn result(self) -> &'static str {
        if self == Self::ClaudeLogin {
            "Signed in with Claude.ai. Run /login subscription claude to use the plan in OPPi."
        } else {
            "Back in OPPi. Your previous provider is still selected."
        }
    }
}

fn run_claude(args: &[String]) -> Result<(), String> {
    if !args.is_empty() || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("Use --provider claude-external alone in an interactive terminal. For OPPi tools and prompts use --provider claude-subscription.".into());
    }
    if load_permission_mode_setting(&role_profile_settings_path()).0 == PermissionMode::ReadOnly {
        return Err(BLOCKED.into());
    }
    ExternalAgent::Claude.launch(&env::current_dir().map_err(|e| e.to_string())?)
}

fn launch(cwd: &Path, options: &[String], prompt: Option<&str>, json: bool) -> Result<(), String> {
    let bin = workspace::external_program("agy", cwd).ok_or(INSTALL)?;
    let terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    if prompt.is_none() && (!terminal || json) {
        return Err(
            "Open an interactive terminal or supply a prompt after --provider gemini-external."
                .into(),
        );
    }
    eprintln!("{BOUNDARY}");
    let signed_in = command(&bin, cwd)
        .args(["login", "--status"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Could not check agy login. {e}"))?;
    if !signed_in.success() {
        if prompt.is_some() || signed_in.code() != Some(1) {
            return Err("Sign in with agy login, then retry. No prompt was sent.".into());
        }
        status(command(&bin, cwd).arg("login"))?;
    }
    let mut cmd = command(&bin, cwd);
    cmd.args(options);
    if let Some(text) = prompt {
        // Use the official one-turn stream so prompts never become process flags.
        cmd.args([
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--disable-slash-commands",
            "--print-timeout",
            "5m",
        ]);
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start agy. {e}"))?;
        let input = json!({"event":"user","message":{"content":text}});
        let sent = writeln!(child.stdin.take().unwrap(), "{input}");
        let result = result(BufReader::new(child.stdout.take().unwrap()));
        let status = child
            .wait()
            .map_err(|e| format!("Waiting for agy failed. {e}"))?;
        sent.map_err(|_| "Could not deliver the prompt to agy.")?;
        let result = result?;
        if json {
            println!("{result}");
        }
        if !status.success() || result["status"] != "SUCCESS" {
            return Err(workspace::clean_text(
                result["error"].as_str().unwrap_or("Google agent failed."),
            ));
        }
        if !json {
            let text = result["response"]
                .as_str()
                .ok_or("Missing Google agent response.")?;
            println!("{}", workspace::clean_text(text));
            if let Some(total) = result["usage"]["total_tokens"].as_u64() {
                eprintln!("{total} tokens · Google Antigravity");
            }
        }
        return Ok(());
    }
    status(&mut cmd)
}

fn result(stdout: impl BufRead) -> Result<Value, String> {
    let mut result = None;
    for line in stdout.split(b'\n') {
        let line = line.map_err(|e| format!("Reading agy output failed. {e}"))?;
        if let Ok(mut event) = serde_json::from_slice::<Value>(&line)
            && event["event"] == "result"
        {
            result = Some(event["result"].take());
        }
    }
    result.ok_or("No result from agy. Check your Google sign-in and CLI version.".into())
}

pub(super) fn standalone(args: &[String]) -> Option<Result<(), String>> {
    let args = match args {
        [flag, agent, rest @ ..] if flag == "--provider" && agent == "claude-external" => {
            return Some(run_claude(rest));
        }
        [flag, rest @ ..] if flag == "--provider=claude-external" => {
            return Some(run_claude(rest));
        }
        [flag, agent, rest @ ..] if flag == "--provider" && agent == "gemini-external" => rest,
        [flag, rest @ ..] if flag == "--provider=gemini-external" => rest,
        _ => return None,
    };
    Some(run(args))
}

fn run(mut args: &[String]) -> Result<(), String> {
    let mut options = Vec::new();
    let mut json = false;
    while let Some((flag, rest)) = args.split_first() {
        match flag.as_str() {
            "--" => { args = rest; break; }
            "--json" => json = true,
            "--effort" | "--model" => {
                let (value, tail) = rest.split_first().ok_or("Expected a Google model or effort.")?;
                let valid = if flag == "--effort" {
                    matches!(value.as_str(), "low" | "medium" | "high" | "xhigh" | "max")
                } else {
                    value.starts_with("gemini-") && value.bytes().all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
                };
                if !valid {
                    return Err("Choose a Gemini model from agy models and a supported effort.".into());
                }
                options.extend([flag.clone(), value.clone()]);
                args = tail;
                continue;
            }
            other if other.starts_with('-') => return Err("Use --provider gemini-external [--model <id>] [--effort <level>] [--json] [--] [prompt].".into()),
            _ => break,
        }
        args = rest;
    }
    if load_permission_mode_setting(&role_profile_settings_path()).0 == PermissionMode::ReadOnly {
        return Err(BLOCKED.into());
    }
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let prompt = args.join(" ");
    launch(
        &cwd,
        &options,
        (!prompt.is_empty()).then_some(prompt.as_str()),
        json,
    )
}

impl ShellSession {
    pub(super) fn request_agent(
        &mut self,
        provider: &mut ProviderConfig,
        agent: ExternalAgent,
        json: bool,
    ) -> Result<(), String> {
        self.pending_login_picker = None;
        if json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return Err("Open /login subscription in an interactive terminal.".into());
        }
        if !matches!(agent, ExternalAgent::BridgeLogin(..))
            && (self.permission_mode == PermissionMode::ReadOnly || self.plan.active())
        {
            return Err(BLOCKED.into());
        }
        if self.is_turn_running()
            || self.has_pending_pause()
            || self.signing_in()
            || self.hindsight_job.is_some()
        {
            return Err("Finish the current task, sign-in or Hindsight setup first.".into());
        }
        if self.terminal_ui_active {
            self.external_agent = Some(agent);
        } else {
            self.run_agent(provider, agent)?;
        }
        Ok(())
    }

    pub(super) fn run_agent(
        &mut self,
        provider: &mut ProviderConfig,
        agent: ExternalAgent,
    ) -> Result<(), String> {
        agent.launch(Path::new(&self.cwd))?;
        if let ExternalAgent::BridgeLogin(client, source, _) = agent {
            return self.use_connection(provider, client.id(), source, false);
        }
        self.print_text(agent.result(), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_verified_claude_ai_session_can_launch() {
        assert_eq!(
            claude_account(Some(0), br#"{"loggedIn":true,"authMethod":"claude.ai"}"#),
            Ok(true)
        );
        assert_eq!(
            claude_account(Some(1), br#"{"loggedIn":false,"authMethod":"none"}"#),
            Ok(false)
        );
        for other in [
            "api_key",
            "api_key_helper",
            "third_party",
            "oauth_token",
            "future",
        ] {
            let response =
                json!({"loggedIn":true,"authMethod":other,"email":"private@example.com"});
            assert_eq!(
                claude_account(Some(0), response.to_string().as_bytes()),
                Err(CLAUDE_OTHER)
            );
        }
        assert_eq!(
            claude_account(Some(1), br#"{"loggedIn":true,"authMethod":"claude.ai"}"#),
            Err(CLAUDE_UNKNOWN)
        );
        assert_eq!(
            claude_account(Some(0), b"private error"),
            Err(CLAUDE_UNKNOWN)
        );
        assert!(
            standalone(&["--provider=claude-external".into(), "--print".into()])
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn only_explicit_agent_mode_can_launch_google() {
        assert!(standalone(&["--provider".into(), "gemini".into()]).is_none());
        for flag in [
            "--api-key-env",
            "--base-url",
            "--dangerously-skip-permissions",
            "--system",
            "--model",
        ] {
            assert!(run(&[flag.into(), "--other".into()]).is_err());
        }
    }

    #[test]
    fn uses_only_the_final_result_and_requires_a_complete_turn() {
        let stream = b"{\"event\":\"step_update\"}\n{\"event\":\"result\",\"result\":{\"status\":\"SUCCESS\",\"response\":\"answer\"}}\n";
        assert_eq!(result(stream.as_slice()).unwrap()["response"], "answer");
        assert!(result(b"{\"event\":\"init\"}".as_slice()).is_err());
    }
}
