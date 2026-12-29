//! Adapted from the MIT pi-claude-code transport. No HTTP relay, session-token access
//! or upstream header overrides. The only MCP server is a read-only list of tool schemas.
use super::mcp::Inventory;
use super::*;

const BROKEN: &str =
    "Incomplete Claude Code reply. Update the CLI or retry. OPPi did not run any tools.";
fn other_billing(source: &AuthSource) -> String {
    format!(
        "Claude Code is using a different billing method. {}",
        Client::Claude.sign_in_hint(source)
    )
}
const OVERAGE: &str = "Claude Code reported usage credits outside plan limits. This request may have incurred a charge. Check Claude usage settings before retrying. No tools were run.";
const PREFIX: &str = "mcp__oppi__";

pub fn status(
    code: Option<i32>,
    raw: &[u8],
    source: &AuthSource,
) -> Result<Option<String>, String> {
    status_for_login(code, raw, source, &Default::default())
}

pub(super) fn status_for_login(
    code: Option<i32>,
    raw: &[u8],
    source: &AuthSource,
    login: &accounts::LoginPin,
) -> Result<Option<String>, String> {
    let bad = "Could not verify Claude Code login. Check claude auth status and update the CLI.";
    let v: Value = serde_json::from_slice(raw).map_err(|_| bad)?;
    if v["loggedIn"] == false && matches!(code, Some(0 | 1)) {
        return Ok(None);
    }
    if code != Some(0) || v["loggedIn"] != true {
        return Err(bad.into());
    }
    if v["authMethod"] != "claude.ai"
        || (!v["apiProvider"].is_null() && v["apiProvider"] != "firstParty")
        || !safe_source(&v["apiKeySource"])
    {
        return Err(other_billing(source));
    }
    login.check(&json!([v["email"], v["orgId"], v["accountUuid"]]).to_string())?;
    let plan = match v["subscriptionType"].as_str() {
        Some("pro") => "Pro",
        Some("max") => "Max",
        Some("ultra") => "Ultra",
        Some("team") => "Team",
        Some("enterprise") => "Enterprise",
        _ => "account",
    };
    Ok(Some(format!(
        "Claude.ai {plan} · signed in through Claude Code"
    )))
}

/// Only the official client may remove its login. A successful exit alone is insufficient.
pub fn sign_out(source: &AuthSource) -> Result<(), String> {
    let run = Run::new(Client::Claude, None, source)?;
    if run.verified_status()?.is_none() {
        return Ok(());
    }
    let failed = || {
        let suffix = match source {
            AuthSource::BridgeProfile(name) => format!(" --name {name}"),
            _ => String::new(),
        };
        format!(
            "Could not confirm Claude Code sign-out. Check /login subscription claude status{suffix}."
        )
    };
    let (exit, _) = run.probe(&["auth", "logout"]).map_err(|_| failed())?;
    if !exit.success() || !matches!(run.verified_status(), Ok(None)) {
        return Err(failed());
    }
    Ok(())
}

fn safe_source(value: &Value) -> bool {
    value.is_null() || matches!(value.as_str(), Some("none" | "claude.ai"))
}

fn base(run: &Run<'_>, model: &str) -> Result<Command, String> {
    let mut cmd = run.command()?;
    cmd.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--model",
        model,
        "--tools",
        "",
        "--disable-slash-commands",
        "--permission-mode",
        "dontAsk",
        "--permission-prompts",
        "none",
        "--no-session-persistence",
        "--settings",
        r#"{"disableAllHooks":true,"autoMemoryEnabled":false,"fastMode":false}"#,
    ]);
    Ok(cmd)
}

// Offline selection and workers can receive a model ID without a client inventory.
pub(super) fn efforts(model: &str) -> &'static [&'static str] {
    let modern = &["low", "medium", "high", "xhigh", "max"];
    let Some(id) = model.strip_prefix("claude-") else {
        return modern;
    };
    let mut parts = id.split(['-', '.', '[']);
    match (parts.next(), parts.next(), parts.next()) {
        (Some("opus" | "sonnet"), Some("4"), Some("6")) => &["low", "medium", "high", "max"],
        (Some("opus"), Some("4"), Some("7" | "8" | "9")) => modern,
        (Some("2" | "3"), ..) | (Some("opus" | "sonnet" | "haiku"), Some("4"), _) => &["off"],
        _ => modern,
    }
}

fn model_efforts(item: &Value, id: &str) -> Vec<&'static str> {
    let available = efforts(item["resolvedModel"].as_str().unwrap_or(id));
    if item["supportsEffort"] == false {
        return vec!["off"];
    }
    let Some(list) = item.get("supportedEffortLevels") else {
        return available.to_vec();
    };
    let levels: Vec<_> = available
        .iter()
        .copied()
        .filter(|level| {
            list.as_array()
                .is_some_and(|values| values.iter().any(|v| v == level))
        })
        .collect();
    if levels.is_empty() {
        vec!["off"]
    } else {
        levels
    }
}

fn control(run: &Run<'_>, id: &str, request: Value, unavailable: &str) -> Result<Value, String> {
    let mut cmd = base(run, "default")?;
    cmd.arg("--safe-mode");
    // A control request cannot fall through to a model prompt on older clients.
    let item = json!({"type":"control_request","request_id":id,"request":request});
    let mut reply = None;
    let code = run.run(
        cmd,
        vec![format!("{item}\n").into_bytes()],
        Duration::from_secs(20),
        |line| {
            let mut v: Value = serde_json::from_slice(line).map_err(|_| unavailable)?;
            if v["type"] == "control_response" && v["response"]["request_id"] == id {
                let r = &mut v["response"];
                if reply.is_some() || r["subtype"] != "success" || !r["response"].is_object() {
                    return Err(unavailable.into());
                }
                reply = Some(r["response"].take());
            }
            Ok(false)
        },
    )?;
    reply
        .filter(|_| code.success())
        .ok_or_else(|| unavailable.into())
}

pub(super) fn models(
    run: &Run<'_>,
    levels: &mut BTreeMap<String, Vec<&'static str>>,
) -> Result<Vec<(String, String)>, String> {
    let reply = control(
        run,
        "oppi-models",
        json!({"subtype":"initialize"}),
        "Claude Code could not list account models.",
    )?;
    let mut rows = Vec::new();
    for item in reply["models"].as_array().into_iter().flatten() {
        if let Some(id) = item["value"]
            .as_str()
            .filter(|id| run.client.validate_model(id).is_ok())
        {
            levels
                .entry(id.to_owned())
                .or_insert_with(|| model_efforts(item, id));
            let display = item["resolvedModel"]
                .as_str()
                .filter(|v| run.client.validate_model(v).is_ok())
                .or_else(|| item["displayName"].as_str())
                .unwrap_or(id);
            rows.push((id.to_string(), display.to_string()));
        }
    }
    rows.sort_by_key(|(id, _)| id != "sonnet");
    Ok(rows)
}

pub(super) fn usage(run: &Run<'_>) -> Result<Allowance, String> {
    let report = control(
        run,
        "oppi-usage",
        json!({"subtype":"get_usage","skip_behaviors":true}),
        "Claude Code could not read plan limits. Update Claude Code or check /usage there.",
    )?;
    Ok(plan_limits(&report["rate_limits"]))
}

fn plan_limits(limits: &Value) -> Allowance {
    let mut result = Allowance::default();
    for row in limits["limits"].as_array().into_iter().flatten().take(32) {
        let Some(used) = row["percent"]
            .as_f64()
            .filter(|n| (0.0..=100.0).contains(n))
        else {
            continue;
        };
        let left = 100. - used;
        let reset = row["resets_at"]
            .as_str()
            .and_then(|s| {
                time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()
            })
            .and_then(|d| d.unix_timestamp().try_into().ok());
        match row["kind"].as_str() {
            Some("session") => {
                result.five_hour_left = Some(left);
                result.five_hour_reset = reset;
            }
            Some("weekly_all") => {
                result.week_left = Some(left);
                result.week_reset = reset;
            }
            Some("weekly_scoped") => {
                let scope = &row["scope"];
                let name = match scope["model"]["display_name"]
                    .as_str()
                    .or_else(|| scope["surface"]["display_name"].as_str())
                {
                    Some(s @ ("Opus" | "Sonnet" | "Haiku" | "Fable" | "Claude Code")) => s,
                    _ => "Scoped",
                };
                result
                    .details
                    .push((format!("{name} week"), format!("{left:.0}% left")));
            }
            _ => {}
        }
    }
    if result.five_hour_left.is_none() && result.week_left.is_none() && result.details.is_empty() {
        result.details.push((
            "Usage".into(),
            "Claude Code did not report plan limits. Check /usage in Claude Code.".into(),
        ));
    }
    // SDKUsageReport session.total_cost_usd is an API estimate, never a charge to the plan.
    let extra = &limits["extra_usage"];
    if let Some(enabled) = extra["is_enabled"].as_bool() {
        let mut line = if enabled { "on" } else { "off" }.to_owned();
        if extra["currency"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("USD"))
            && let Some(used) = extra["used_credits"]
                .as_f64()
                .filter(|v| (0.0..1e15).contains(v))
        {
            line.push_str(&format!(" · ${:.2}", used / 100.));
            if let Some(cap) = extra["monthly_limit"]
                .as_f64()
                .filter(|v| (0.0..1e15).contains(v))
            {
                line.push_str(&format!(" of ${:.2}", cap / 100.));
            }
        }
        result.details.push(("Usage credits".into(), line));
    }
    result
}

fn frames(provider: &OpenAiCompatibleModelProvider) -> Result<Vec<Vec<u8>>, RuntimeError> {
    let mut messages = Vec::new();
    for entry in &provider.messages {
        let (role, content) = match entry["role"].as_str() {
            Some("system" | "developer") => continue,
            Some("tool") => (
                "user",
                json!([{"type":"tool_result","tool_use_id":entry["tool_call_id"],
                "is_error":entry["is_error"]==true,"content":entry["content"]}]),
            ),
            Some("user") if entry["content"].is_array() => ("user", entry["content"].clone()),
            Some("user") => ("user", json!([{"type":"text","text":entry["content"]}])),
            Some("assistant") => (
                "assistant",
                match entry["content"].as_str() {
                    Some(s) => json!([{"type":"text","text":s}]),
                    None => entry["content"].clone(),
                },
            ),
            _ => return Err(failed(BROKEN)),
        };
        if role == "user"
            && let Some(prev) = messages
                .last_mut()
                .filter(|v: &&mut Value| v["role"] == "user")
        {
            prev["content"]
                .as_array_mut()
                .ok_or_else(|| failed(BROKEN))?
                .extend_from_slice(content.as_array().ok_or_else(|| failed(BROKEN))?);
            continue;
        }
        let mut message = json!({"role":role,"content":content});
        if role == "assistant" {
            message["model"] = entry
                .get("model")
                .cloned()
                .unwrap_or_else(|| json!(provider.config.model));
        }
        messages.push(message);
    }
    if messages.last().is_none_or(|m| m["role"] != "user") {
        return Err(failed(BROKEN));
    }
    let mut batches = Vec::new();
    let mut buf = Vec::new();
    for (i, msg) in messages.iter().enumerate() {
        let mut frame = json!({"type":msg["role"],"message":msg});
        if msg["role"] == "user" && i + 1 != messages.len() {
            frame["shouldQuery"] = json!(false);
        }
        writeln!(&mut buf, "{frame}").map_err(|_| failed(BROKEN))?;
        if msg["role"] == "user" {
            batches.push(std::mem::take(&mut buf));
        }
    }
    Ok(batches)
}

#[derive(Default)]
struct Stream {
    replay: usize,
    initialized: bool,
    started: bool,
    stopped: bool,
    blocks: Vec<Value>,
    model: Option<String>,
    result: Option<Value>,
    usage: Option<ProviderTokenUsage>,
    chunks: usize,
    text: String,
    limits: BTreeMap<String, String>,
}

impl Stream {
    fn accept(
        &mut self,
        frame: Value,
        inv: &Inventory,
        source: &AuthSource,
        updates: Option<&mpsc::SyncSender<String>>,
    ) -> Result<bool, String> {
        let kind = frame["type"].as_str().ok_or(BROKEN)?;
        if kind == "rate_limit_event" {
            let info = &frame["rate_limit_info"];
            if info["isUsingOverage"] == true {
                return Err(OVERAGE.into());
            }
            let prefix = match info["rateLimitType"].as_str() {
                Some("five_hour") => "planFiveHour",
                Some("seven_day") => "planWeek",
                None => "plan",
                // Per-model and overage meters are not general plan windows.
                Some(_) => return Ok(false),
            };
            if let Some(fraction) = info["utilization"]
                .as_f64()
                .filter(|n| (0.0..=1.0).contains(n))
            {
                self.limits.insert(
                    format!("{prefix}Remaining"),
                    format!("{:.0}", (1. - fraction) * 100.),
                );
                let key = format!("{prefix}ResetsAt");
                if let Some(reset) = info["resetsAt"]
                    .as_u64()
                    .filter(|n| (1..=253402300799).contains(n))
                {
                    self.limits.insert(key, reset.to_string());
                } else {
                    self.limits.remove(&key);
                }
            }
            return Ok(false);
        }
        if self.result.is_some() {
            return Err(BROKEN.into());
        }
        if kind == "system" && frame["subtype"] == "init" {
            if self.started {
                return Err(BROKEN.into());
            }
            if !safe_source(&frame["apiKeySource"]) {
                return Err(other_billing(source));
            }
            let offered = frame["tools"].as_array().ok_or(BROKEN)?;
            let listed = offered
                .iter()
                .filter_map(Value::as_str)
                .collect::<BTreeSet<_>>();
            if frame["permissionMode"] != "dontAsk"
                || offered.len() != listed.len()
                || listed.len() != inv.names.len()
                || !inv.names.keys().all(|n| listed.contains(n.as_str()))
            {
                return Err("Claude Code did not confirm the isolated OPPi tool inventory. Check the CLI version and managed settings.".into());
            }
            self.initialized = true;
            return Ok(false);
        }
        if self.replay > 0 {
            return match kind {
                "result" if frame["num_turns"] == 0 && frame["is_error"] == false => {
                    self.replay -= 1;
                    Ok(true)
                }
                "system" | "user" => Ok(false),
                _ => Err(BROKEN.into()),
            };
        }
        if frame.get("error").is_some_and(|e| !e.is_null())
            || (kind == "result"
                && frame["is_error"] == true
                && frame["subtype"] != "error_max_turns")
        {
            let text = frame.to_string().to_ascii_lowercase();
            if text.contains("extra usage") || text.contains("usage credits") {
                return Err(OVERAGE.into());
            }
            if text.contains("authentication")
                || text.contains("unauthorized")
                || text.contains("login")
            {
                return Err(Client::Claude.sign_in_hint(source));
            }
            return Err("Claude Code rejected the request. Check the model, sign-in and plan limits. No tools ran.".into());
        }
        match kind {
            "stream_event" if self.initialized && !self.stopped => {
                let event = &frame["event"];
                self.chunks += 1;
                match event["type"].as_str() {
                    Some("message_start") if !self.started => {
                        self.started = true;
                        self.model = event["message"]["model"]
                            .as_str()
                            .filter(|s| Client::Claude.validate_model(s).is_ok())
                            .map(String::from);
                    }
                    Some(_) if !self.started => return Err(BROKEN.into()),
                    Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                        let delta = event["delta"]["text"].as_str().ok_or(BROKEN)?;
                        forward_delta(updates, delta).map_err(|e| e.message)?;
                        self.text.push_str(delta);
                    }
                    Some("message_stop") if self.started => self.stopped = true,
                    Some("error" | "message_start" | "message_stop") | None => {
                        return Err(BROKEN.into());
                    }
                    _ => {}
                }
            }
            "assistant" if self.started => {
                let blocks = frame["message"]["content"].as_array().ok_or(BROKEN)?;
                self.blocks.extend_from_slice(blocks);
            }
            "result" if self.stopped => {
                self.usage = provider_usage(&frame, None);
                self.result = Some(frame);
            }
            "system" | "user" | "tool_progress" => {}
            _ => return Err(BROKEN.into()),
        }
        Ok(false)
    }

    fn finish(
        self,
        code: Option<i32>,
        inv: &Inventory,
        provider: &OpenAiCompatibleModelProvider,
    ) -> Result<Reply, RuntimeError> {
        let result = self.result.ok_or_else(|| failed(BROKEN))?;
        let tool = self.blocks.iter().any(|b| b["type"] == "tool_use");
        // With --max-turns 1 Claude Code ends after denying an MCP call. OPPi
        // validates that exact stop reason before asking its own approval engine.
        let ok = !tool
            && code == Some(0)
            && result["num_turns"] == 1
            && result["is_error"] == false
            && result["subtype"] == "success";
        let boundary = tool
            && code == Some(1)
            && result["num_turns"] == 2
            && result["stop_reason"] == "tool_use"
            && result["is_error"] == true
            && result["subtype"] == "error_max_turns";
        if !(ok || boundary) || result["stop_reason"] == "max_tokens" {
            return Err(failed(BROKEN));
        }
        let mut normalized = self.blocks.clone();
        for block in &mut normalized {
            if block["type"] == "tool_use" {
                let name = block["name"]
                    .as_str()
                    .and_then(|n| inv.names.get(n))
                    .ok_or_else(|| failed(BROKEN))?;
                block["name"] = json!(name);
            }
        }
        let (step, _, chunks, _) = messages::decode(
            json!({"content":normalized,"stop_reason":result["stop_reason"]}),
            self.chunks,
            &provider.tools,
        )?;
        if !self.text.is_empty() && step.assistant_deltas.concat() != self.text {
            return Err(failed(BROKEN));
        }
        let message = json!({"role":"assistant","content":self.blocks,"model":self.model.unwrap_or_else(||provider.config.model.clone())});
        Ok(Reply {
            step,
            message,
            usage: self.usage,
            chunks,
            limits: self.limits,
        })
    }
}

pub(super) fn turn(
    run: &Run<'_>,
    provider: &OpenAiCompatibleModelProvider,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<Reply, RuntimeError> {
    let mut cmd = base(run, &provider.config.model).map_err(failed)?;
    let inv = Inventory::new(PREFIX, &provider.tools);
    if inv.manifest.is_empty() {
        cmd.arg("--safe-mode");
    } else {
        let server = inv
            .configure(run, "--oppi-tool-inventory")
            .map_err(failed)?;
        cmd.arg("--mcp-config")
            .arg(json!({"mcpServers":{"oppi":server}}).to_string());
    }
    let system = provider
        .messages
        .iter()
        .filter(|m| matches!(m["role"].as_str(), Some("system" | "developer")))
        .filter_map(|m| m["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let prompt = format!(
        "{system}\n\nYou are running inside OPPi. Request tools through the supplied OPPi inventory. OPPi handles approvals and execution. Do not simulate results."
    );
    let path = run.file("system.md", prompt.as_bytes()).map_err(failed)?;
    cmd.args([
        "--include-partial-messages",
        "--max-turns",
        "1",
        "--system-prompt-file",
    ])
    .arg(path);
    if let Some(level) = provider
        .config
        .reasoning_effort
        .as_deref()
        .filter(|l| *l != "off")
    {
        cmd.args(["--effort", level]);
    }
    if let Some(max) = provider.config.max_output_tokens {
        cmd.env("CLAUDE_CODE_MAX_OUTPUT_TOKENS", max.to_string());
    }
    let input = frames(provider)?;
    let mut stream = Stream {
        replay: input.len() - 1,
        ..Default::default()
    };
    let code = run
        .run(cmd, input, Duration::from_secs(300), |line| {
            stream.accept(
                serde_json::from_slice(line).map_err(|_| BROKEN)?,
                &inv,
                &run.source,
                updates,
            )
        })
        .map_err(failed)?;
    stream.finish(code.code(), &inv, provider)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_efforts_use_the_client_inventory_and_keep_xhigh_distinct_from_max() {
        let haiku = json!({"resolvedModel":"claude-haiku-5-5","supportedEffortLevels":["medium","xhigh","bad","low","medium"]});
        assert_eq!(model_efforts(&haiku, "haiku"), ["low", "medium", "xhigh"]);
        assert_eq!(
            model_efforts(&json!({"supportsEffort":false}), "sonnet"),
            ["off"]
        );
        assert_eq!(
            model_efforts(&json!({"supportedEffortLevels":["future"]}), "sonnet"),
            ["off"]
        );
        assert_eq!(
            model_efforts(&json!({"resolvedModel":"claude-haiku-4-5"}), "haiku"),
            ["off"]
        );
        assert_eq!(
            efforts("claude-sonnet-4-6[1m]"),
            ["low", "medium", "high", "max"]
        );
        for id in [
            "haiku",
            "claude-haiku-5-5",
            "claude-opus-4.7",
            "claude-sonnet-5-6",
            "fable",
        ] {
            assert_eq!(efforts(id), ["low", "medium", "high", "xhigh", "max"]);
        }
    }

    #[test]
    fn rejects_other_billing_and_login_diagnostics_are_redacted() {
        let mut v = json!({"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty",
            "apiKeySource":"none","subscriptionType":"pro","email":"private@example.test"});
        let source = AuthSource::BridgeProfile("work".into());
        let status_for = |v: &Value| status(Some(0), v.to_string().as_bytes(), &source);
        assert_eq!(
            status_for(&v).unwrap().unwrap(),
            "Claude.ai Pro · signed in through Claude Code"
        );
        for (key, value) in [
            ("authMethod", "api_key"),
            ("authMethod", "api_key_helper"),
            ("authMethod", "third_party"),
            ("authMethod", "oauth_token"),
            ("authMethod", "future"),
            ("apiKeySource", "apiKeyHelper"),
            ("apiProvider", "bedrock"),
        ] {
            let original = v[key].take();
            v[key] = json!(value);
            assert!(
                status_for(&v)
                    .unwrap_err()
                    .contains("/login subscription claude login --name work")
            );
            v[key] = original;
        }
        assert!(status(Some(1), v.to_string().as_bytes(), &source).is_err());
        assert!(status(Some(0), b"invalid", &source).is_err());
        assert_eq!(
            status(
                Some(1),
                br#"{"loggedIn":false,"authMethod":"none"}"#,
                &source
            ),
            Ok(None)
        );
    }

    #[test]
    fn plan_windows_ignore_scoped_meters_and_reject_invalid_values() {
        let inv = Inventory::new(PREFIX, &BTreeMap::new());
        let mut s = Stream::default();
        for (kind, used) in [
            ("five_hour", 0.21),
            ("seven_day", 0.58),
            ("seven_day_opus", 0.93),
            ("seven_day", -1.0),
            ("overage", 1.0),
        ] {
            let frame = json!({"type":"rate_limit_event","rate_limit_info":{
                "rateLimitType":kind,"utilization":used,"resetsAt":1893456000}});
            s.accept(frame, &inv, &AuthSource::Bridge, None).unwrap();
        }
        assert_eq!(s.limits["planFiveHourRemaining"], "79");
        assert_eq!(s.limits["planWeekRemaining"], "42");
        assert_eq!(s.limits["planWeekResetsAt"], "1893456000");
        assert_eq!(s.limits.len(), 4);
    }

    #[test]
    fn claude_usage_is_scoped_and_never_treats_estimates_as_charges() {
        let limits = plan_limits(&json!({"limits":[
            {"kind":"session","percent":0,"resets_at":"2030-01-01T01:00:00+01:00"},
            {"kind":"weekly_scoped","percent":98,"scope":{"model":{"display_name":"private"}}},
            {"kind":"weekly_all","percent":110,"resets_at":"invalid"}
        ],"extra_usage":{"is_enabled":true,"monthly_limit":null,"used_credits":218,"currency":"usd"}}));
        assert_eq!(limits.five_hour_left, Some(100.));
        assert_eq!(limits.five_hour_reset, Some(1893456000));
        assert_eq!(limits.week_left, None);
        assert_eq!(
            limits.details,
            [
                ("Scoped week".into(), "2% left".into()),
                ("Usage credits".into(), "on · $2.18".into())
            ]
        );
        let missing = plan_limits(
            &json!({"limits":null,"extra_usage":{"is_enabled":false,"currency":"JPY","used_credits":321}}),
        );
        assert_eq!(missing.week_left, None);
        assert_eq!(missing.details.last().unwrap().1, "off");
    }

    #[test]
    fn requires_replay_ack_and_one_complete_message() {
        let inv = Inventory::new(PREFIX, &BTreeMap::new());
        let mut s = Stream {
            replay: 1,
            ..Default::default()
        };
        let feed = |s: &mut Stream, x: Value| s.accept(x, &inv, &AuthSource::Bridge, None);
        let init = json!({"type":"system","subtype":"init","permissionMode":"dontAsk","tools":[]});
        let event = |kind: &str| json!({"type":"stream_event","event":{"type":kind}});
        let done = json!({"type":"result","num_turns":1,"is_error":false});
        assert!(feed(&mut s, done.clone()).is_err());
        assert!(
            feed(
                &mut s,
                json!({"type":"result","num_turns":0,"is_error":false})
            )
            .unwrap()
        );
        assert!(feed(&mut s, event("message_start")).is_err());
        feed(&mut s, init.clone()).unwrap();
        assert!(feed(&mut s, event("content_block_delta")).is_err());
        feed(&mut s, event("message_start")).unwrap();
        assert!(feed(&mut s, init).is_err());
        assert!(feed(&mut s, done.clone()).is_err());
        feed(&mut s, event("message_stop")).unwrap();
        feed(&mut s, done).unwrap();
        assert!(feed(&mut s, json!({"type":"user","message":{}})).is_err());
        assert_eq!(
            feed(
                &mut s,
                json!({"type":"rate_limit_event","rate_limit_info":{"isUsingOverage":true}})
            )
            .unwrap_err(),
            OVERAGE
        );
    }
}
