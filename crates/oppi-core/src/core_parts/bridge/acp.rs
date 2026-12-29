//! ACP over stdio. Clients authenticate themselves. They cannot call project tools,
//! open a terminal, ask for permissions or supply their own tool results.
use super::*;

const BROKEN: &str = "The subscription client did not confirm the requested model or complete a tool-free reply. Check /model and update the CLI.";
const LOCAL: &str = "The client requested its own tool or permission. OPPi stopped the session.";
const KEY: &str = "Vibe could not rule out API-key billing. Choose browser sign-in with /login subscription vibe login. Use /login key mistral for API billing.";

pub(super) fn isolate(
    cmd: &mut Command,
    client: Client,
    project: Option<&str>,
    root: &Path,
) -> Result<(), String> {
    let home = process::profile(cmd, client.binary(), project)?;
    match client {
        Client::Vibe => {
            process::reject_custom(
                &home,
                &[
                    ".env",
                    "agents",
                    "tools",
                    "skills",
                    "plugins",
                    "mcp.json",
                    "prompts",
                    "config.toml",
                ],
            )?;
            cmd.env("VIBE_HOME", home)
                .env("VIBE_TOKEN_STORE", "keyring")
                .env("VIBE_CLI_OIDC_ENABLED", "1")
                .env("VIBE_DEFAULT_APPROVAL_POLICY", "ask")
                .env("VIBE_DISABLED_TOOLS", r#"["*"]"#)
                .env("VIBE_ENABLED_TOOLS", r#"["oppi_no_tools"]"#)
                .env("VIBE_DISABLED_PLUGINS", r#"["*"]"#)
                .env("VIBE_SESSION_LOGGING__ENABLED", "false")
                .env("PYTHONUTF8", "1");
            for flag in [
                "AUTO_APPROVE",
                "AUTO_UPDATE",
                "UPDATE_CHECKS",
                "MCP",
                "CONNECTORS",
                "PR_MONITORING",
                "TELEMETRY",
                "SUBAGENTS",
                "BACKGROUND_PROCESSES",
                "OTEL",
            ] {
                cmd.env(format!("VIBE_ENABLE_{flag}"), "false");
            }
        }
        Client::Copilot => {
            process::reject_custom(
                &home,
                &[
                    "providers.json",
                    "mcp-config.json",
                    "agents",
                    "hooks",
                    "skills",
                    "plugins",
                    "instructions",
                    "copilot-instructions.md",
                ],
            )?;
            let settings = process::read_settings(&home.join("settings.json"))?;
            if ["hooks", "skillDirectories", "mcpServers"]
                .iter()
                .any(|k| settings.get(k).is_some())
                || settings["telemetry"].get("headersProvider").is_some()
                || settings.get("modelProviderId").is_some_and(|p| {
                    !p.is_null() && p != "" && p != "github-copilot" && p != "copilot"
                })
                || settings["storeTokenPlaintext"] == true
            {
                return Err("Copilot CLI has custom settings in the OPPi profile. Check providers, hooks and credential storage before connecting.".into());
            }
            cmd.env("COPILOT_HOME", home)
                .env(
                    "COPILOT_PROVIDERS_CONFIG",
                    root.join("no-custom-providers.json"),
                )
                .env("GH_CONFIG_DIR", root.join("no-gh"))
                .env("COPILOT_PLUGIN_DIR_ONLY", "true")
                .env("COPILOT_AUTO_UPDATE", "false")
                .env("COPILOT_DISABLE_LOGIN_SHELL_ENV", "1")
                .env("COPILOT_MCP_TOOL_CACHE", "false");
        }
        _ => unreachable!(),
    }
    Ok(())
}

pub(super) fn initialize(pipe: &process::Pipe) -> Result<(), String> {
    send(
        pipe,
        1,
        "initialize",
        json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"oppi","version":env!("CARGO_PKG_VERSION")}}),
    )
}

pub(super) fn send(
    pipe: &process::Pipe,
    id: u8,
    method: &str,
    params: Value,
) -> Result<(), String> {
    let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    pipe.send(format!("{request}\n").into_bytes())
}

pub(super) fn session_id<'a>(value: &'a Value, prefix: &str) -> Option<&'a str> {
    value["sessionId"].as_str().filter(|id| {
        id.len() > prefix.len()
            && id.len() <= 100
            && id.starts_with(prefix)
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    })
}

pub(super) fn option<'a>(value: &'a Value, id: &str) -> &'a Value {
    value["configOptions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["id"] == id)
        .unwrap_or(&Value::Null)
}

pub(super) fn check_billing(value: &Value) -> Result<(), String> {
    for v in [value, &value["_meta"]] {
        if ["isUsingOverage", "isApiKey", "payAsYouGo"]
            .iter()
            .any(|k| v.get(k).is_some_and(|v| !v.is_null() && v != false))
            || ["provider", "authMethod", "billingMode"]
                .iter()
                .filter_map(|k| v[k].as_str())
                .any(|s| {
                    matches!(
                        s.to_ascii_lowercase().replace(['-', '_'], "").as_str(),
                        "byok" | "apikey" | "custom" | "overage" | "payasyougo"
                    )
                })
        {
            return Err("The client reported a different billing source. Check the subscription before retrying.".into());
        }
    }
    Ok(())
}

pub(super) fn model_options(client: Client, value: &Value) -> Vec<(String, String)> {
    option(value, "model")["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry["value"]
                .as_str()
                .filter(|id| client.validate_model(id).is_ok())?;
            (entry["_meta"]["copilotEnablement"] != "disabled")
                .then(|| (id.into(), entry["name"].as_str().unwrap_or(id).into()))
        })
        .collect()
}

fn safe_mode(client: Client, r: &Value) -> Result<(), String> {
    check_billing(r)?;
    let valid = match client {
        Client::Vibe => option(r, "mode")["currentValue"] == "ask",
        Client::Copilot => {
            option(r, "allow_all")["currentValue"] == "off"
                && option(r, "mode")["currentValue"].as_str().is_some_and(|s| {
                    s == "agent"
                        || s == "https://agentclientprotocol.com/protocol/session-modes#agent"
                })
        }
        _ => true,
    };
    if valid { Ok(()) } else { Err(LOCAL.into()) }
}

fn identify(client: Client, r: &Value) -> Result<(), String> {
    let info = &r["agentInfo"];
    let ok = match client {
        Client::Kimi | Client::KimiChina => info["name"] == "Kimi Code CLI",
        Client::Vibe => info["name"] == "@mistralai/mistral-vibe",
        // An empty available-tools list exposed every tool in older releases.
        Client::Copilot => {
            info["name"] == "Copilot"
                && info["version"].as_str().is_some_and(|version| {
                    let mut parts = version.split('.').map(str::parse::<u32>);
                    matches!((parts.next(),parts.next(),parts.next(),parts.next()),
                (Some(Ok(a)),Some(Ok(b)),Some(Ok(c)),None) if (a,b,c)>=(1,0,115))
                })
        }
        _ => false,
    };
    if ok && r["protocolVersion"] == 1 {
        Ok(())
    } else {
        Err(BROKEN.into())
    }
}

#[derive(Default)]
struct Response {
    session: String,
    models: Vec<(String, String)>,
    output: text::Output,
    usage: Option<ProviderTokenUsage>,
}

enum Request<'a> {
    CheckKey,
    Models,
    Prompt {
        model: &'a str,
        effort: Option<&'a str>,
        blocks: Vec<Value>,
    },
}

pub(super) fn prompt_blocks(text: String, messages: &[Value]) -> Vec<Value> {
    let mut blocks = vec![json!({"type":"text","text":text})];
    for message in messages {
        if message["role"] == "user"
            && let Some(parts) = message["content"].as_array()
        {
            blocks.extend(parts.iter().filter(|part| part["type"] == "image").cloned());
        }
    }
    blocks
}

pub(super) fn check_images(init: &Value, blocks: &[Value]) -> Result<(), String> {
    if blocks.len() > 1 && init["agentCapabilities"]["promptCapabilities"]["image"] != true {
        return Err("This client did not advertise image support. No prompt was sent. Choose an image-capable connection or send text only.".into());
    }
    Ok(())
}

fn exchange(
    run: &Run<'_>,
    request: Request<'_>,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<Option<Response>, String> {
    let mut cmd = run.command()?;
    let kimi = matches!(run.client, Client::Kimi | Client::KimiChina);
    if kimi {
        cmd.arg("acp");
    }
    if run.client == Client::Copilot {
        cmd.args([
            "--acp",
            "--stdio",
            "--available-tools=",
            "--deny-tool=shell",
            "--deny-tool=read",
            "--deny-tool=write",
            "--deny-tool=url",
            "--no-auto-update",
            "--disable-client-telemetry",
            "--no-custom-instructions",
            "--no-ask-user",
            "--disable-builtin-mcps",
            "--sync-session=off",
            "--no-bash-env",
            "--no-experimental",
        ]);
        if let Request::Prompt { model, .. } = &request {
            cmd.args(["--model", model]);
        }
    }
    if matches!(request, Request::CheckKey) {
        cmd.env("VIBE_CLI_OIDC_ENABLED", "0")
            .env("VIBE_AUTH_MECHANISM", "api_key")
            .env("VIBE_ENABLE_MODEL_CATALOG", "false");
    }
    let mut out = Response::default();
    let mut next = 1;
    let mut prompting = false;
    let mut unsigned = false;
    let effort_id = if run.client == Client::Vibe {
        "thinking"
    } else {
        "reasoning_effort"
    };
    let timeout = if matches!(request, Request::Prompt { .. }) {
        310
    } else {
        25
    };
    let code = run.exchange(cmd, Duration::from_secs(timeout), |line, pipe| {
        let Some(line) = line else {
            return initialize(pipe);
        };
        let v: Value = serde_json::from_slice(line).map_err(|_| BROKEN)?;
        if v["jsonrpc"] != "2.0" {
            return Err(BROKEN.into());
        }
        if let Some(method) = v["method"].as_str() {
            // Vibe and Copilot announce usage and available commands before session/new returns.
            let p = &v["params"];
            if method != "session/update"
                || v.get("id").is_some()
                || !p["sessionId"].is_string()
                || (!out.session.is_empty() && p["sessionId"] != out.session)
                || (out.session.is_empty() && next != 3)
            {
                return Err(LOCAL.into());
            }
            let u = &p["update"];
            match u["sessionUpdate"].as_str() {
                Some("agent_message_chunk") if prompting && u["content"]["type"] == "text" => {
                    let text = u["content"]["text"].as_str().ok_or(BROKEN)?;
                    out.output.push(text, updates)?;
                }
                Some("agent_thought_chunk") if prompting => {}
                Some("config_option_update") => {
                    safe_mode(run.client, u)?;
                    if prompting
                        && let Request::Prompt { model, effort, .. } = &request
                        && (option(u, "model")["currentValue"] != *model
                            || effort.is_some_and(|level| option(u, effort_id)["currentValue"] != level))
                    {
                        return Err(BROKEN.into());
                    }
                }
                Some("current_mode_update") if kimi => {}
                Some("usage_update" | "session_info_update" | "available_commands_update") => check_billing(u)?,
                _ => return Err(LOCAL.into()),
            }
            return Ok(());
        }
        if next == 0 || v["id"] != next {
            return Err(BROKEN.into());
        }
        let err = &v["error"];
        if err["code"] == -32000 || err["code"] == 401 {
            if matches!(request, Request::CheckKey)
                && (err["code"] != -32000 || err["message"] != "Missing API key for mistral provider.") {
                return Err(KEY.into());
            }
            if !matches!(request, Request::Prompt { .. }) && next == 3 {
                unsigned = true;
                next = 0;
                pipe.close();
                return Ok(());
            }
            return Err(run.client.reconnect().into());
        }
        let r = &v["result"];
        if !r.is_object() || v.get("error").is_some() {
            return Err(BROKEN.into());
        }
        if prompting {
            check_billing(r)?;
            if r["stopReason"] != "end_turn" {
                return Err(BROKEN.into());
            }
            out.usage = provider_usage(r, None);
            if let Some(u) = &mut out.usage {
                u.cached = r["usage"]["cachedReadTokens"].as_i64().filter(|n| *n >= 0);
                u.written = r["usage"]["cachedWriteTokens"].as_i64().filter(|n| *n >= 0);
            }
            prompting = false;
            next = 0;
            pipe.close();
            return Ok(());
        }
        match next {
            1 | 2 => {
                if next == 1 {
                    identify(run.client, r)?;
                    if let Request::Prompt { blocks, .. } = &request {
                        check_images(r,blocks)?;
                    }
                    if kimi {
                        next = 2;
                        return send(pipe, next, "authenticate", json!({"methodId":"login"}));
                    }
                }
                next = 3;
                send(pipe, next, "session/new", json!({"cwd":run.root,"mcpServers":[]}))
            }
            3 => {
                if matches!(request, Request::CheckKey) {
                    return Err(KEY.into());
                }
                let prefix = if kimi { "session_" } else { "" };
                let id = session_id(r, prefix).ok_or(BROKEN)?;
                out.session = id.into();
                safe_mode(run.client, r)?;
                if !kimi {
                    out.models = model_options(run.client, r);
                }
                let Request::Prompt { model, .. } = &request else {
                    next = 0;
                    pipe.close();
                    return Ok(());
                };
                if !kimi && !out.models.iter().any(|(id, _)| id == model) {
                    return Err("The account does not list this model. Use /model refresh and choose another model.".into());
                }
                next = 4;
                send(
                    pipe,
                    next,
                    "session/set_config_option",
                    json!({"sessionId":out.session,"configId":"model","value":model}),
                )
            }
            4 | 5 => {
                let Request::Prompt { model, effort, blocks } = &request else {
                    return Err(BROKEN.into());
                };
                safe_mode(run.client, r)?;
                if option(r, "model")["currentValue"] != *model {
                    return Err(BROKEN.into());
                }
                if let Some(level) = effort {
                    let selected = option(r, effort_id);
                    if next == 4 && selected["currentValue"] != *level {
                        if !selected["options"].as_array().is_some_and(|a| a.iter().any(|x| x["value"] == *level)) {
                            return Err("The client does not offer this effort. Choose an available level with /effort.".into());
                        }
                        next = 5;
                        return send(
                            pipe,
                            next,
                            "session/set_config_option",
                            json!({"sessionId":out.session,"configId":effort_id,"value":level}),
                        );
                    }
                    if selected["currentValue"] != *level {
                        return Err(BROKEN.into());
                    }
                }
                prompting = true;
                next += 1;
                send(
                    pipe,
                    next,
                    "session/prompt",
                    json!({"sessionId":out.session,"prompt":blocks}),
                )
            }
            _ => Err(BROKEN.into()),
        }
    })?;
    if !code.success() || next != 0 {
        return Err(BROKEN.into());
    }
    Ok((!unsigned).then_some(out))
}

fn require_account(run: &Run<'_>) -> Result<(), String> {
    // Vibe can fall back to a key in the OS keyring. Require the same CLI in forced
    // API-key mode to report that no key exists before enabling browser login.
    if run.client == Client::Vibe && exchange(run, Request::CheckKey, None)?.is_some() {
        return Err(KEY.into());
    }
    Ok(())
}

pub(super) fn models(run: &Run<'_>) -> Result<Option<Vec<(String, String)>>, String> {
    require_account(run)?;
    Ok(exchange(run, Request::Models, None)?.map(|s| s.models))
}

pub(super) fn turn(
    run: &Run<'_>,
    provider: &OpenAiCompatibleModelProvider,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<Reply, RuntimeError> {
    require_account(run).map_err(failed)?;
    let config = &provider.config;
    let kimi = matches!(run.client, Client::Kimi | Client::KimiChina);
    let model = if kimi {
        kimi::prepare(run, &config.model)?
    } else {
        config.model.clone()
    };
    let text::Input {
        marker,
        instructions,
        conversation,
    } = text::input(provider)?;
    let request = Request::Prompt {
        model: &model,
        effort: config.reasoning_effort.as_deref(),
        blocks: prompt_blocks(
            format!("OPPi instructions\n{instructions}\n\n{conversation}"),
            &provider.messages,
        ),
    };
    let out = exchange(run, request, updates)
        .map_err(failed)?
        .ok_or_else(|| failed(run.client.reconnect()))?;
    let mut usage = out.usage;
    if kimi {
        usage = kimi::receipt(
            &process::profile_path(run.client.id()).map_err(failed)?,
            &out.session,
        )
        .or(usage);
    }
    if run.client == Client::Copilot
        && let Some(u) = usage.as_mut()
    {
        u.nano_aiu = copilot_credits(&out.session, &model);
    }
    out.output.complete(&marker, &provider.tools, usage)
}

// ACP reports tokens. Only the matching client session's final receipt has AI credits.
fn copilot_credits(session: &str, model: &str) -> Option<u64> {
    use std::io::{Seek, SeekFrom};
    let home = process::profile_path(Client::Copilot.binary()).ok()?;
    let root = home.join("session-state");
    if !root.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let path = root
        .join(session)
        .join("events.jsonl")
        .canonicalize()
        .ok()?;
    if !path.starts_with(root.canonicalize().ok()?) {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(1024 * 1024);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut tail = Vec::new();
    file.take(1024 * 1024).read_to_end(&mut tail).ok()?;
    let last = tail.rsplit(|c| *c == b'\n').find(|line| !line.is_empty())?;
    let row: Value = serde_json::from_slice(last).ok()?;
    let data = &row["data"];
    if row["type"] != "session.shutdown"
        || data["shutdownType"] != "routine"
        || data["currentModel"] != model
    {
        return None;
    }
    let nano = data["totalNanoAiu"].as_u64()?;
    (nano > 0 || data["totalPremiumRequests"] == 0).then_some(nano)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copilot_requires_empty_tool_filter_support_and_explicit_permissions() {
        for v in ["1.0.114", "1.0.115-beta", "unknown"] {
            assert!(
                identify(
                    Client::Copilot,
                    &json!({"protocolVersion":1,"agentInfo":{"name":"Copilot","version":v}})
                )
                .is_err()
            );
        }
        identify(
            Client::Copilot,
            &json!({"protocolVersion":1,"agentInfo":{"name":"Copilot","version":"1.0.129"}}),
        )
        .unwrap();
        assert!(
            safe_mode(
                Client::Copilot,
                &json!({"configOptions":[{"id":"allow_all","currentValue":"on"}]})
            )
            .is_err()
        );
        assert!(
            safe_mode(
                Client::Vibe,
                &json!({"configOptions":[{"id":"mode","currentValue":"accept-edits"}]})
            )
            .is_err()
        );
    }
}
