//! Grok Build's official headless mode. The CLI may also request a session title.
use super::*;

const BROKEN: &str = "Grok Build did not complete a single tool-free reply. Check the CLI version, /model and /usage. No OPPi tool ran.";
const OTHER: &str = "Grok Build did not confirm the requested account billing. Use /login subscription grok login. No API fallback.";

pub(super) fn isolate(cmd: &mut Command, project: Option<&str>) -> Result<(), String> {
    let home = process::profile(cmd, "grok", project)?;
    process::reject_custom(
        &home,
        &[
            "config.toml",
            "hooks.json",
            "mcp.json",
            "agents",
            "plugins",
            "skills",
            "rules",
            "AGENTS.md",
        ],
    )?;
    cmd.arg("--no-auto-update")
        .env("GROK_HOME", home)
        .env("GROK_DISABLE_AUTOUPDATER", "1");
    for feature in [
        "MEMORY",
        "SUBAGENTS",
        "GOAL",
        "WRITE_FILE",
        "WEB_FETCH",
        "LSP_TOOLS",
        "PROMPT_SUGGESTIONS",
        "CURSOR_SKILLS_ENABLED",
        "CURSOR_RULES_ENABLED",
        "CURSOR_AGENTS_ENABLED",
        "CURSOR_MCPS_ENABLED",
        "CURSOR_HOOKS_ENABLED",
        "CLAUDE_SKILLS_ENABLED",
        "CLAUDE_RULES_ENABLED",
        "CLAUDE_AGENTS_ENABLED",
        "CLAUDE_MCPS_ENABLED",
        "CLAUDE_HOOKS_ENABLED",
    ] {
        cmd.env(format!("GROK_{feature}"), "0");
    }
    Ok(())
}

fn billing(v: &Value) -> Result<(), String> {
    if v["isUsingOverage"] == true
        || v["onDemand"] == true
        || v["isApiKey"] == true
        || v.get("apiKeySource")
            .is_some_and(|s| !s.is_null() && s != "none")
        || matches!(
            v["authMethod"].as_str(),
            Some("api_key" | "apiKey" | "xai.api_key")
        )
        || matches!(
            v["billingMode"].as_str(),
            Some("api_key" | "on_demand" | "overage")
        )
    {
        return Err(OTHER.into());
    }
    Ok(())
}

pub(super) fn status(run: &Run<'_>, login: &accounts::LoginPin) -> Result<Option<String>, String> {
    let (code, raw) = run.probe(&["whoami", "--format", "json"])?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| OTHER)?;
    if v["status"] == "unauthenticated" && v["isAuthenticated"] == false {
        return Ok(None);
    }
    billing(&v)?;
    if !code.success()
        || v["isAuthenticated"] != true
        || v["hasAccessToken"] != true
        || v["hasRefreshToken"] != true
    {
        return Err(OTHER.into());
    }
    login.check(&json!([v["email"], v["userId"], v["teamId"]]).to_string())?;
    Ok(Some(
        "Grok Build · account login · check additional usage credits".into(),
    ))
}

pub(super) fn models(run: &Run<'_>) -> Result<Vec<(String, String)>, String> {
    let (code, raw) = run.probe(&["models"])?;
    if !code.success() {
        return Err("Grok Build could not list models. Check the account and plan.".into());
    }
    let list = String::from_utf8_lossy(&raw);
    if list.contains("using its own API key") {
        return Err(OTHER.into());
    }
    Ok(list
        .lines()
        .filter_map(|line| {
            let id = line
                .trim_start()
                .trim_start_matches('*')
                .split_whitespace()
                .next()?;
            run.client.validate_model(id).ok()?;
            Some((id.into(), id.into()))
        })
        .collect())
}

pub(super) fn usage(run: &Run<'_>) -> Result<Vec<String>, String> {
    let (code, raw) = run.probe(&["usage", "--json"])?;
    let mut lines = vec![
        "Grok can also generate session titles. Their tokens may be absent from receipts.".into(),
    ];
    if code.success()
        && let Ok(v) = serde_json::from_slice::<Value>(&raw)
    {
        billing(&v)?;
        if let Some(n) = v["remainingPercent"]
            .as_f64()
            .filter(|n| (0.0..=100.0).contains(n))
        {
            lines.push(format!("Plan · {n:.0}% remaining"));
            return Ok(lines);
        }
    }
    lines.push("Check current allowances in your Grok dashboard.".into());
    Ok(lines)
}

pub(super) fn turn(
    run: &Run<'_>,
    provider: &OpenAiCompatibleModelProvider,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<Reply, RuntimeError> {
    let text::Input {
        marker,
        instructions,
        conversation,
    } = text::input(provider)?;
    run.file("system.txt", instructions.as_bytes())
        .map_err(failed)?;
    run.file("input.txt", conversation.as_bytes())
        .map_err(failed)?;
    let mut cmd = run.command().map_err(failed)?;
    let cfg = &provider.config;
    // An empty --tools means ALL tools. Allow one known name and then deny it
    // and the implicit MCP helpers. Verify the advertised set before any delta.
    cmd.args([
        "--no-plan",
        "--no-subagents",
        "--no-memory",
        "--disable-web-search",
        "--permission-mode",
        "dontAsk",
        "--tools",
        "ask_user_question",
        "--disallowed-tools",
        "read_file,search_tool,use_tool,ask_user_question,exit_plan_mode,send_feedback",
        "--max-turns",
        "1",
        "--model",
        &cfg.model,
        "--verbatim",
        "--system-prompt-file",
        "system.txt",
        "--prompt-file",
        "input.txt",
        "--output-format",
        "streaming-json",
    ]);
    if let Some(level) = cfg.reasoning_effort.as_deref() {
        cmd.args(["--reasoning-effort", level]);
    }
    let mut output = text::Output::default();
    let mut ready = false;
    let mut usage = None;
    let code = run
        .run(cmd, Vec::new(), Duration::from_secs(310), |line| {
            let event: Value = serde_json::from_slice(line).map_err(|_| BROKEN)?;
            billing(&event)?;
            if usage.is_some() {
                return Err(BROKEN.into());
            }
            match event["type"].as_str() {
                Some("available_commands")
                    if !ready && event["tools"].as_array().is_some_and(Vec::is_empty) =>
                {
                    ready = true
                }
                Some("text") if ready => {
                    output.push(event["data"].as_str().ok_or(BROKEN)?, updates)?
                }
                Some("usage" | "thinking" | "reasoning") if ready => {}
                Some("end")
                    if ready && event["stopReason"] == "end_turn" && event["num_turns"] == 1 =>
                {
                    if event["modelUsage"].as_object().is_none_or(|m| m.len() != 1)
                        || event["modelUsage"][&cfg.model]["modelCalls"] != 1
                    {
                        return Err(BROKEN.into());
                    }
                    usage = provider_usage(&event, None);
                }
                _ => return Err(BROKEN.into()),
            }
            Ok(false)
        })
        .map_err(failed)?;
    if !code.success() || usage.is_none() {
        return Err(failed(BROKEN));
    }
    output.complete(&marker, &provider.tools, usage)
}
