//! Kiro runs its native v3 agent. Only the private OPPi MCP server can reach project tools.
use super::*;
use acp::{check_billing, option, send};
use agent::{Completion, Event};

const BROKEN: &str = "Kiro CLI did not confirm the requested model, tools or session. Update Kiro CLI and try /model refresh.";
const REJECTED: &str = "Kiro attempted to enable a built-in tool, another agent or an unexpected connection. OPPi stopped the session.";

pub(super) fn isolate(
    run: &Run<'_>,
    cmd: &mut Command,
    project: Option<&str>,
) -> Result<(), String> {
    let bad = "Check your private Kiro CLI profile. OPPi requires memory, content sharing and telemetry off.";
    let home = if run.source == AuthSource::Token {
        // A stored Kiro login takes precedence over KIRO_API_KEY. Never expose it to this process.
        let key = accounts::resolve(
            DirectModelProviderKind::Kiro,
            &run.source,
            None,
            &Default::default(),
        )?;
        let home = run.root.join("key-profile");
        process::set_home(cmd, &home);
        cmd.env("KIRO_API_KEY", key);
        home
    } else {
        process::profile(cmd, "kiro-cli", project)?
    };
    let config = home.join("config");
    process::reject_custom(&home, &[".kiro", ".agents", ".env"])?;
    process::reject_custom(
        &config,
        &[
            "agents",
            "powers",
            "skills",
            "steering",
            "hooks",
            "workflows",
            "settings/mcp.json",
            "settings/permissions.yaml",
        ],
    )?;
    let settings = config.join("settings");
    fs::create_dir_all(&settings).map_err(|_| bad)?;
    let path = settings.join("cli.json");
    let private = json!({"telemetry.enabled":false,"memory.mode":"disabled","memory.reflection":false,
        "codeWhisperer.shareCodeWhispererContentWithAWS":false});
    match fs::File::create_new(&path) {
        Ok(mut f) => f
            .write_all(private.to_string().as_bytes())
            .map_err(|_| bad)?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let saved = process::read_settings(&path)?;
            if private
                .as_object()
                .unwrap()
                .iter()
                .any(|(k, v)| saved.get(k) != Some(v))
            {
                return Err(bad.into());
            }
        }
        Err(_) => return Err(bad.into()),
    }
    #[cfg(windows)]
    for (name, dir) in [("APPDATA", "Roaming"), ("LOCALAPPDATA", "Local")] {
        let path = home.join("AppData").join(dir);
        fs::create_dir_all(&path).map_err(|_| bad)?;
        cmd.env(name, path);
    }
    cmd.env("KIRO_HOME", config)
        .env("KIRO_CLI_DISABLE_AUTOUPDATE", "true")
        .env("KIRO_DISABLE_TELEMETRY", "true")
        .env("DO_NOT_TRACK", "1");
    Ok(())
}

pub(super) fn status(run: &Run<'_>) -> Result<Option<String>, String> {
    let (code, raw) = run.probe(&["whoami", "--format", "json"])?;
    let data: Value = serde_json::from_slice(&raw).map_err(|_| BROKEN)?;
    if matches!(code.code(), Some(0 | 1))
        && data.get("account").is_some_and(Value::is_null)
        && data.get("accountType").is_none()
    {
        return Ok(None);
    }
    if !code.success() {
        return Err(BROKEN.into());
    }
    if run.source == AuthSource::Token {
        return if data["accountType"] == "ApiKey" {
            Ok(Some("Kiro CLI · KIRO_API_KEY".into()))
        } else {
            Err("Kiro CLI did not confirm key authentication. OPPi did not send a prompt.".into())
        };
    }
    check_billing(&data)?;
    match data["accountType"].as_str() {
        Some("BuilderId" | "IamIdentityCenter" | "Github" | "Google" | "Social") => {}
        _ => return Err(run.client.reconnect().into()),
    }
    Ok(Some("Kiro CLI · signed in · account credits".into()))
}

fn check_settings(value: &Value, model: &str) -> Result<(), String> {
    check_billing(value)?;
    if option(value, "mode")["currentValue"] != "oppi"
        || option(value, "model")["currentValue"] != model
        || option(value, "autopilot")["currentValue"] != "off"
        || option(value, "contentCollection")["currentValue"] != "disabled"
        || value["configOptions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|o| {
                o["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("sessionTools") || id == "memoryReflection")
                    && o["currentValue"] != "off"
            })
    {
        return Err(BROKEN.into());
    }
    Ok(())
}

fn mcp_ready(value: &Value, expected: &BTreeMap<String, String>) -> Result<bool, String> {
    let servers = value["servers"].as_array().ok_or(BROKEN)?;
    if servers.is_empty() {
        return Ok(expected.is_empty());
    }
    if servers.len() != 1 || servers[0]["name"] != "oppi" || expected.is_empty() {
        return Err(REJECTED.into());
    }
    let server = &servers[0];
    match server["status"].as_str() {
        Some("connecting") => Ok(false),
        Some("connected") => {
            let tools = server["tools"].as_array().ok_or(BROKEN)?;
            let names = tools
                .iter()
                .filter(|t| t["disabled"] != true)
                .filter_map(|t| t["name"].as_str())
                .collect::<BTreeSet<_>>();
            if names.len() != tools.len()
                || !names.into_iter().eq(expected.keys().map(String::as_str))
            {
                return Err(REJECTED.into());
            }
            Ok(true)
        }
        _ => Err(BROKEN.into()),
    }
}

struct Prompt<'a> {
    model: &'a str,
    blocks: Vec<Value>,
    names: BTreeMap<String, String>,
    events: &'a mpsc::SyncSender<Event>,
}

#[derive(Default)]
struct Response {
    models: Vec<(String, String)>,
    text: String,
    usage: Option<ProviderTokenUsage>,
}

fn exchange(
    run: &Run<'_>,
    server: Option<Value>,
    prompt: Option<Prompt<'_>>,
) -> Result<Response, String> {
    let mut agent = String::from(
        "---\nname: oppi\ndescription: OPPi coding agent\nincludeMcpJson: false\nincludePowers: false\nexcludedTools: [\"@builtin\"]\n",
    );
    if let Some(server) = server {
        agent.push_str(&format!(
            "mcpServers: {}\ntools: [\"@oppi\"]\n",
            json!({"oppi":server})
        ));
    } else {
        agent.push_str("tools: []\n");
    }
    agent.push_str("permissions:\n  rules:\n    - capability: builtin\n      effect: deny\n    - capability: mcp\n      match: [\"oppi/*\"]\n      effect: allow\n---\nYou are running inside OPPi. Follow the supplied instructions and conversation history. Use the oppi MCP server for all project operations. OPPi handles approvals. This directory is temporary and is not the project.\n");
    fs::create_dir_all(run.root.join(".kiro/agents")).map_err(|_| BROKEN)?;
    run.file(".kiro/agents/oppi.md", agent.as_bytes())?;
    let mut cmd = run.command()?;
    cmd.args([
        "acp",
        "--agent-engine=v3",
        "--auth-method=cli",
        "--workspace-trust=trusted",
    ]);
    let mut out = Response::default();
    let mut next = 1;
    let mut session = String::new();
    let mut native_disabled = false;
    let empty = BTreeMap::new();
    let expected = prompt.as_ref().map_or(&empty, |p| &p.names);
    let mut connected = expected.is_empty();
    let mut can_delete = false;
    let timeout = if prompt.is_some() { 310 } else { 30 };
    let code = run.exchange(cmd, Duration::from_secs(timeout), |line, pipe| {
        let Some(line) = line else {
            return acp::initialize(pipe);
        };
        let v: Value = serde_json::from_slice(line).map_err(|_| BROKEN)?;
        if v["jsonrpc"] != "2.0" {
            return Err(BROKEN.into());
        }
        if let Some(method) = v["method"].as_str() {
            let p = &v["params"];
            // The CLI, never this ACP client, is the authentication and session owner.
            if v.get("id").is_some()
                || (!session.is_empty()
                    && p.get("sessionId").is_some()
                    && p["sessionId"] != session)
            {
                return Err(REJECTED.into());
            }
            if next >= 6 || next == 0 {
                return Ok(());
            }
            match method {
                "_kiro/tools/didChange" => {
                    if !p["tags"].as_array().is_some_and(Vec::is_empty) {
                        return Err(REJECTED.into());
                    }
                    native_disabled = true;
                }
                "_kiro/mcp/status" => {
                    connected = mcp_ready(p, expected)?;
                    if next == 5 && !connected {
                        return Err(REJECTED.into());
                    }
                }
                "session/update" if next == 5 => {
                    if p["sessionId"] != session {
                        return Err(REJECTED.into());
                    }
                    let u = &p["update"];
                    let prompt = prompt.as_ref().ok_or(BROKEN)?;
                    check_billing(u)?;
                    let meta = &u["_meta"]["kiro"];
                    check_billing(meta)?;
                    match u["sessionUpdate"].as_str() {
                        Some("agent_message_chunk") => {
                            let part = u["content"]["text"]
                                .as_str()
                                .filter(|_| u["content"]["type"] == "text")
                                .ok_or(BROKEN)?;
                            prompt
                                .events
                                .send(Event::Text(part.into()))
                                .map_err(|_| BROKEN)?;
                            out.text.push_str(part);
                        }
                        Some("config_option_update") => check_settings(u, prompt.model)?,
                        Some("current_mode_update") if u["currentModeId"] != "oppi" => {
                            return Err(REJECTED.into());
                        }
                        Some("session_info_update") if meta["kind"] == "turn_completion" => {
                            out.usage = provider_usage(meta, out.usage);
                        }
                        _ => {}
                    }
                }
                "session/update" => {}
                name if name.starts_with("_kiro/") => {}
                _ => return Err(REJECTED.into()),
            }
        } else {
            if v["id"] != next || next == 0 || next == 4 {
                return Err(BROKEN.into());
            }
            if v["error"]["code"] == -32000 || v["error"]["code"] == 401 {
                return Err(run.client.reconnect().into());
            }
            let r = &v["result"];
            if !r.is_object() || v.get("error").is_some() {
                return Err(BROKEN.into());
            }
            check_billing(r)?;
            match next {
                1 => {
                    if r["protocolVersion"] != 1 {
                        return Err(BROKEN.into());
                    }
                    can_delete =
                        r["agentCapabilities"]["sessionCapabilities"]["delete"].is_object();
                    let mut options = json!({"modeId":"oppi"});
                    if let Some(req) = &prompt {
                        acp::check_images(r, &req.blocks)?;
                        options["modelId"] = json!(req.model);
                    }
                    next = 2;
                    return send(
                        pipe,
                        next,
                        "session/new",
                        json!({"cwd":run.root,"mcpServers":[],"_meta":{"kiro":options}}),
                    );
                }
                2 => {
                    let id = acp::session_id(r, "sess_").ok_or(BROKEN)?;
                    session = id.into();
                    if r["modes"]["currentModeId"] != "oppi"
                        || r["_meta"]["memoryConfig"]["mode"] != "disabled"
                    {
                        return Err(REJECTED.into());
                    }
                    if prompt.is_none() {
                        out.models = acp::model_options(run.client, r);
                        next = 6;
                        return send(pipe, next, "session/close", json!({"sessionId":session}));
                    }
                    next = 3;
                    return send(
                        pipe,
                        next,
                        "session/set_config_option",
                        json!({"sessionId":session,"configId":"autopilot","value":"off"}),
                    );
                }
                3 => {
                    let req = prompt.as_ref().ok_or(BROKEN)?;
                    check_settings(r, req.model)?;
                    next = 4;
                }
                5 => {
                    if r["stopReason"] != "end_turn" {
                        return Err(BROKEN.into());
                    }
                    out.usage = provider_usage(r, out.usage);
                    next = 6;
                    return send(pipe, next, "session/close", json!({"sessionId":session}));
                }
                6 if can_delete => {
                    next = 7;
                    return send(pipe, next, "session/delete", json!({"sessionId":session}));
                }
                6 | 7 => {
                    next = 0;
                    pipe.close();
                }
                _ => return Err(BROKEN.into()),
            }
        }
        if next == 4 && native_disabled && connected {
            let req = prompt.as_ref().ok_or(BROKEN)?;
            req.events.send(Event::Ready).map_err(|_| BROKEN)?;
            next = 5;
            return send(
                pipe,
                next,
                "session/prompt",
                json!({"sessionId":session,"prompt":req.blocks}),
            );
        }
        Ok(())
    })?;
    if !code.success() || next != 0 {
        return Err(BROKEN.into());
    }
    Ok(out)
}

pub(super) fn models(run: &Run<'_>) -> Result<Option<Vec<(String, String)>>, String> {
    if status(run)?.is_none() {
        return Ok(None);
    }
    Ok(Some(exchange(run, None, None)?.models))
}

pub(super) fn run_agent(
    run: &Run<'_>,
    cfg: &DirectModelProviderConfig,
    inventory: mcp::Inventory,
    server: Option<Value>,
    messages: Vec<Value>,
    tx: &mpsc::SyncSender<Event>,
) -> Result<Completion, String> {
    run.require_login()?;
    let prompt = Prompt {
        model: &cfg.model,
        blocks: acp::prompt_blocks(
            json!(
                messages
                    .iter()
                    .map(input_images::replay_message)
                    .collect::<Vec<_>>()
            )
            .to_string(),
            &messages,
        ),
        names: inventory.names,
        events: tx,
    };
    let out = exchange(run, server, Some(prompt))?;
    Ok(Completion {
        text: out.text,
        usage: out.usage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_kiro_inventory_and_supervision_are_required() {
        let names = BTreeMap::from([("read".to_owned(), "read".to_owned())]);
        let mut p =
            json!({"servers":[{"name":"oppi","status":"connected","tools":[{"name":"read"}]}]});
        assert!(mcp_ready(&p, &names).unwrap());
        p["servers"][0]["tools"][0]["name"] = json!("exec");
        assert!(mcp_ready(&p, &names).is_err());
        let mut s = json!({"configOptions":[{"id":"model","currentValue":"auto"},{"id":"mode","currentValue":"oppi"},{"id":"autopilot","currentValue":"off"},{"id":"contentCollection","currentValue":"disabled"}]});
        check_settings(&s, "auto").unwrap();
        assert!(check_settings(&s, "claude-sonnet-5").is_err());
        s["configOptions"][2]["currentValue"] = json!("on");
        assert!(check_settings(&s, "auto").is_err());
    }
}
