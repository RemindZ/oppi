//! Muse signs in by device code. Subscription capacity, never the presence of a
//! stored credential, is the admission check before every request.
use super::*;

const BROKEN: &str = "Muse Code returned an unexpected reply. Check your Muse version, /model and /usage. No OPPi tool ran.";
const PLAN: &str = "Muse Code could not confirm a subscription allowance. Check /login subscription meta login. No API fallback.";

pub(super) fn isolate(cmd: &mut Command, project: Option<&str>) -> Result<(), String> {
    let home = process::profile(cmd, "muse-code", project)?;
    for dir in ["muse", ".config/muse"] {
        process::reject_custom(
            &home.join(dir),
            &[
                "settings.json",
                "hooks.json",
                "mcp.json",
                "plugins",
                "skills",
                "rules",
                "AGENTS.md",
            ],
        )?;
    }
    cmd.env("MUSE_CONTRIBUTOR_MODE", "0");
    Ok(())
}

fn plan_body(v: &Value) -> Result<&Value, String> {
    let body = v
        .get("subscription")
        .or_else(|| v.get("usage"))
        .unwrap_or(v);
    for value in [v, body] {
        if value["isApiKey"] == true
            || value["isUsingOverage"] == true
            || value["billing"].as_str().is_some_and(|s| {
                matches!(
                    s.to_ascii_lowercase().as_str(),
                    "api" | "api_key" | "pay_as_you_go" | "payasyougo"
                )
            })
            || value["tier"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("api"))
            || value
                .get("apiKeySource")
                .is_some_and(|s| !s.is_null() && s != "none")
        {
            return Err(PLAN.into());
        }
    }
    Ok(body)
}

fn allowance(v: &Value) -> Result<(u64, u64), String> {
    let body = plan_body(v)?;
    if body["tier"].as_str().is_none_or(|t| t.trim().is_empty()) {
        return Err(PLAN.into());
    }
    let remaining = |key: &str| {
        let window = &body[key];
        let used = window
            .get("usedPercent")
            .or_else(|| window.get("used_percent"))
            .and_then(Value::as_u64)
            .ok_or(PLAN)?;
        Ok::<_, &str>(100_u64.saturating_sub(used))
    };
    Ok((remaining("window")?, remaining("weekly")?))
}

pub(super) fn windows(run: &Run<'_>, sending: bool) -> Result<Option<(u64, u64)>, String> {
    let (code, raw) = run.probe(&["usage", "--json"])?;
    if code.code() == Some(1) {
        return Ok(None);
    }
    if !code.success() {
        return Err(PLAN.into());
    }
    let value: Value = serde_json::from_slice(&raw).map_err(|_| PLAN)?;
    let (window, weekly) = allowance(&value)?;
    if sending && (window == 0 || weekly == 0) {
        return Err(
            "Muse Code plan limit reached. Check /usage and wait for the next reset.".into(),
        );
    }
    Ok(Some((window, weekly)))
}

pub(super) fn models(run: &Run<'_>) -> Result<Vec<(String, String)>, String> {
    let (code, raw) = run.probe(&[
        "exec",
        "--provider",
        "meta",
        "--list-models",
        "--contributor-mode",
        "off",
        "--config",
        "telemetry.enabled=false",
    ])?;
    if !code.success() {
        return Err(
            "Muse Code could not fetch the available models. Check your subscription with /usage."
                .into(),
        );
    }
    Ok(String::from_utf8_lossy(&raw)
        .lines()
        .filter_map(|line| {
            let id = line
                .split_whitespace()
                .find(|word| run.client.validate_model(word).is_ok())?;
            Some((id.into(), id.into()))
        })
        .collect())
}

pub(super) fn turn(
    run: &Run<'_>,
    provider: &OpenAiCompatibleModelProvider,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<Reply, RuntimeError> {
    windows(run, true)
        .map_err(failed)?
        .ok_or_else(|| failed(run.client.reconnect()))?;
    let text::Input {
        marker,
        instructions,
        conversation,
    } = text::input(provider)?;
    run.file(
        "input.txt",
        format!("{instructions}\n\n{conversation}").as_bytes(),
    )
    .map_err(failed)?;
    let cfg = &provider.config;
    let mut cmd = run.command().map_err(failed)?;
    cmd.args([
        "exec",
        "--provider",
        "meta",
        "--model",
        &cfg.model,
        "--preset",
        "empty",
        "--json",
        "--config",
        "run.toolset=[]",
        "--config",
        "telemetry.enabled=false",
        "--contributor-mode",
        "off",
        "--max-model-steps",
        "1",
        "--no-session-log",
        "--disable-web-tools",
        "--disable-shell",
        "--disable-write",
        "--disable-reminders",
        "--disable-request-user-input",
        "--no-foreign-personal-context",
        "--approval-judge",
        "off",
        "--sandbox-network",
        "restricted",
        "--prompt-file",
        "input.txt",
    ]);
    if let Some(level) = cfg.reasoning_effort.as_deref() {
        cmd.args(["--reasoning-effort", level]);
    }
    let mut output = text::Output::default();
    let mut terminal = None;
    let mut configured = false;
    let mut usage = None;
    let mut left = None;
    let code = run
        .run(cmd, Vec::new(), Duration::from_secs(310), |line| {
            let event: Value = serde_json::from_slice(line).map_err(|_| BROKEN)?;
            let p = &event["payload"];
            if terminal.is_some() || event["schema_version"] != 1 {
                return Err(BROKEN.into());
            }
            match p["kind"].as_str().ok_or(BROKEN)? {
                "run_model_configured"
                    if !configured && p["provider_id"] == "meta" && p["model_id"] == cfg.model =>
                {
                    configured = true
                }
                "task_lifecycle" if configured => {
                    let task = &p["event"];
                    if task["kind"] == "side_effect_intent"
                        && !task["operation"]
                            .as_str()
                            .is_some_and(|op| op.starts_with("model."))
                    {
                        return Err(
                            "Muse Code requested a local action. OPPi stopped the bridge.".into(),
                        );
                    }
                }
                "run_output_delta" if configured => {
                    output.push(p["text"].as_str().ok_or(BROKEN)?, updates)?
                }
                "run_usage" if configured && usage.is_none() => {
                    let [model] = p["models"].as_array().ok_or(BROKEN)?.as_slice() else {
                        return Err(BROKEN.into());
                    };
                    if p["calls"] != 1 || p["completed_calls"] != 1 || model["model"] != cfg.model {
                        return Err(BROKEN.into());
                    }
                    usage = provider_usage(&json!({"usage":model}), None);
                    if let Some(u) = usage.as_mut() {
                        u.cached = model["cached_tokens"].as_i64().filter(|n| *n >= 0);
                    }
                    plan_body(p)?;
                    plan_body(model)?;
                    if !p["allowance"].is_null() {
                        left = Some(allowance(&p["allowance"])?);
                    }
                }
                "run_terminal" if configured && p["terminal"] == "completed" => {
                    terminal = Some(p["text"].as_str().ok_or(BROKEN)?.to_owned())
                }
                "command_accepted" | "session_run_linked" | "turn_input_user" | "run_started"
                | "task_stream_linked" => {}
                _ => return Err(BROKEN.into()),
            }
            Ok(false)
        })
        .map_err(failed)?;
    if !code.success() || usage.is_none() {
        return Err(failed(BROKEN));
    }
    let mut reply = output.finish(
        &terminal.ok_or_else(|| failed(BROKEN))?,
        &marker,
        &provider.tools,
        usage,
    )?;
    if let Some((window, weekly)) = left {
        reply
            .limits
            .insert("planFiveHourRemaining".into(), window.to_string());
        reply
            .limits
            .insert("planWeekRemaining".into(), weekly.to_string());
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_plan_and_both_windows() {
        for value in [
            json!({"billing":"api","usage":{"tier":"pro","window":{"usedPercent":2},"weekly":{"usedPercent":7}}}),
            json!({"api_key":"dummy"}),
            json!({"tier":"pro"}),
            json!({"tier":"x","window":{"usedPercent":11}}),
        ] {
            assert!(allowance(&value).is_err());
        }
        assert_eq!(allowance(&json!({"usage":{"tier":"pro","window":{"usedPercent":12},"weekly":{"usedPercent":105}}})).unwrap(),(88,0));
    }
}
