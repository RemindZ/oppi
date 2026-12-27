//! Antigravity runs a complete task through its supported headless interface.
//! Its MCP requests wait for OPPi's permission policy and tool results.
use super::*;
use agent::{Completion, Event};

const BROKEN: &str = "Antigravity returned an incomplete or unexpected reply. Check the installed version and retry.";
const BILLING: &str = "Antigravity reported a different billing source or credit overage. Check the selected plan and credit settings before retrying.";

/// Only the official CLI writes this profile. Keep global CLI hooks, servers, plugins,
/// API settings and saved conversations out of the model transport.
pub(super) fn isolate(cmd: &mut Command, project: Option<&str>) -> Result<(), String> {
    let home = process::profile(cmd, "antigravity", project)?;
    process::reject_custom(
        &home.join(".gemini"),
        &[
            "config/hooks.json",
            "config/mcp_config.json",
            "config/plugins",
            "config/agents.json",
            "config/agents",
            "config/skills",
            "config/rules",
            "antigravity-cli/hooks.json",
            "antigravity-cli/mcp_config.json",
        ],
    )?;
    let config = process::read_settings(&home.join(".gemini/antigravity-cli/settings.json"))?;
    if config
        .get("modelProvider")
        .is_some_and(|p| p != "" && p != "antigravity")
    {
        return Err(BILLING.into());
    }
    Ok(())
}

pub(super) fn models(run: &Run<'_>) -> Result<Vec<(String, String)>, String> {
    let (status, bytes) = run.probe(&["models"])?;
    if !status.success() {
        return Err("Antigravity could not list models. Check its login and plan.".into());
    }
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| {
            let id = line.split_whitespace().next()?;
            if run.client.validate_model(id).is_err() {
                return None;
            }
            let label = line.trim_start().strip_prefix(id)?.trim();
            Some((id.into(), label.into()))
        })
        .collect())
}

fn check_billing(value: &Value) -> Result<(), String> {
    for field in [
        "is_using_overage",
        "isUsingOverage",
        "using_credits",
        "usingCredits",
        "pay_as_you_go",
        "payAsYouGo",
    ] {
        if value.get(field).is_some_and(|v| !v.is_null() && v != false) {
            return Err(BILLING.into());
        }
    }
    for method in [
        &value["auth_method"],
        &value["authMethod"],
        &value["auth"]["type"],
        &value["billing_mode"],
        &value["billingMode"],
        &value["billing"]["mode"],
        &value["billing_source"],
        &value["billingSource"],
        &value["modelProvider"],
    ] {
        if !method.is_null() {
            let mode = method
                .as_str()
                .ok_or(BILLING)?
                .to_ascii_lowercase()
                .replace(['_', '-', ' '], "");
            if matches!(
                mode.as_str(),
                "apikey"
                    | "geminiapikey"
                    | "gemini"
                    | "googleapikey"
                    | "adc"
                    | "googleadc"
                    | "googlecloud"
                    | "googleapplicationcredentials"
                    | "geminienterprise"
                    | "enterprise"
                    | "payg"
                    | "vertex"
                    | "vertexai"
                    | "payasyougo"
                    | "cloud"
                    | "overage"
                    | "credits"
            ) {
                return Err(BILLING.into());
            }
        }
    }
    for field in ["result", "usage", "billing", "auth", "quota", "payment"] {
        if let Some(child) = value.get(field).filter(|v| v.is_object()) {
            check_billing(child)?;
        }
    }
    Ok(())
}

pub(super) fn usage(run: &Run<'_>) -> Result<Vec<String>, String> {
    let (code, raw) = run.probe(&["usage", "--json"])?;
    let bad = "Antigravity did not report plan quota. Check agy usage or choose a personal Google plan with /login subscription google login.";
    if !code.success() {
        return Err(bad.into());
    }
    let value: Value = serde_json::from_slice(&raw).map_err(|_| bad)?;
    if value.as_object().is_none_or(|fields| fields.is_empty())
        || value.get("error").is_some_and(|v| !v.is_null())
        || value
            .get("status")
            .is_some_and(|v| v != "SUCCESS" && v != "success" && v != "ok")
    {
        return Err(bad.into());
    }
    check_billing(&value)?;
    let mut out = Vec::new();
    fn collect(v: &Value, out: &mut Vec<String>) {
        if out.len() >= 8 {
            return;
        }
        if let Some(fields) = v.as_object() {
            let left = fields
                .get("remaining_fraction")
                .or_else(|| fields.get("remainingFraction"))
                .and_then(Value::as_f64)
                .filter(|n| (0.0..=1.0).contains(n));
            let remaining = left.map(|n| format!("{:.0}%", n * 100.)).or_else(|| {
                fields
                    .get("remaining_amount")
                    .or_else(|| fields.get("remainingAmount"))
                    .and_then(Value::as_u64)
                    .map(|amount| amount.to_string())
            });
            if let Some(remaining) = remaining {
                let name = ["model_group", "modelGroup", "label", "name"]
                    .iter()
                    .find_map(|k| v[*k].as_str())
                    .unwrap_or_default()
                    .to_lowercase();
                let label = if name.contains("week") {
                    "Weekly"
                } else if name.contains("5h") || name.contains("5-hour") {
                    "5h"
                } else if name.contains("gemini") {
                    "Gemini"
                } else {
                    "Quota"
                };
                out.push(format!("{label} · {remaining} remaining"));
            } else {
                for sub in fields.values() {
                    collect(sub, out);
                }
            }
        } else if let Some(items) = v.as_array() {
            for sub in items {
                collect(sub, out);
            }
        }
    }
    collect(&value, &mut out);
    if out.is_empty() {
        return Err(bad.into());
    }
    Ok(out)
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
    usage(run)?;
    let (context, history): (Vec<_>, Vec<_>) = messages
        .into_iter()
        .partition(|msg| matches!(msg["role"].as_str(), Some("system" | "developer")));
    let context = context
        .iter()
        .filter_map(|m| m["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let mut agent = String::from(
        "---\nname: oppi\ndescription: OPPi coding agent\nmainAgent: true\nexcludeDefaultComponents: true\ntools: []\ncommandExecutionPolicy: off\n",
    );
    if let Some(mut server) = server {
        server["name"] = json!("oppi");
        agent.push_str(&format!("mcpServers: [{server}]\n"));
    }
    agent.push_str(&format!("---\n{context}\n\nYou are running inside OPPi. Complete the user's task using the provided conversation history. Use the oppi MCP server for all project operations. OPPi handles user approvals. The process directory is temporary. Do not use it as the project.\n"));
    if !inventory.manifest.is_empty() {
        // agy normally refers to schema files, but file tools are intentionally disabled.
        agent.push_str(&format!(
            "Use call_mcp_tool with ServerName oppi, ToolName and Arguments. Available tools:\n{}",
            json!(inventory.manifest)
        ));
    }
    fs::create_dir_all(run.root.join(".agents/agents")).map_err(|_| BROKEN)?;
    run.file(".agents/agents/oppi.md", agent.as_bytes())?;
    let mut cmd = run.command()?;
    let settings = json!({"modelProvider":"","useG1Credits":false,"toolPermission":"request-review","permissions":{
        "allow":["mcp(oppi/*)"],"deny":["command(*)","read_file(*)","write_file(*)","read_url(*)","execute_url(*)"]}});
    cmd.args([
        "--no-server",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--agent",
        "oppi",
        "--disable-slash-commands",
        "--print-timeout",
        "5m",
        "--model",
        &cfg.model,
        "--settings",
    ])
    .arg(settings.to_string());
    if let Some(level) = cfg.reasoning_effort.as_deref()
        && !cfg.model.ends_with(&format!("-{level}"))
    {
        cmd.args(["--effort", level]);
    }
    let frame = json!({"event":"user","message":{"content":json!(history).to_string()}});
    let mut initialized = false;
    let mut result = None;
    let code = run.run(cmd, vec![format!("{frame}\n").into_bytes()], Duration::from_secs(310), |line| {
        if result.is_some() {
            return Err(BROKEN.into());
        }
        let mut v: Value = serde_json::from_slice(line).map_err(|_| BROKEN)?;
        match v["event"].as_str() {
            Some("init") if !initialized => {
                let init = &v["init"];
                check_billing(init)?;
                if init["agent"] != "oppi"
                    || init["model"] != cfg.model
                    || init["permission_mode"] != "request-review"
                {
                    return Err("Antigravity could not confirm the requested agent, model and permissions. Update agy.".into());
                }
                initialized = true;
                tx.send(Event::Ready).map_err(|_| BROKEN)?;
            }
            Some("step_update") if initialized => {
                let step = &v["step_update"];
                if step["step_type"] == "tool" || step["tool_name"].is_string() {
                    match step["tool_name"].as_str() {
                        Some("manage_task" | "list_resources" | "read_resource") => {}
                        Some("call_mcp_tool") if step["tool_info"]["parameters"]["ServerName"] == "oppi" => {}
                        _ => return Err("Antigravity attempted an unexpected tool. OPPi stopped the session.".into()),
                    }
                }
                if step["step_type"] == "agent_response"
                    && let Some(part) = step["text_delta"].as_str()
                {
                    tx.send(Event::Text(part.into())).map_err(|_| BROKEN)?;
                }
            }
            Some("result") => {
                let reply = v["result"].take();
                check_billing(&reply)?;
                if reply["status"] != "SUCCESS" {
                    return Err("Antigravity could not answer. Check /login subscription google status, /model and /usage. No API fallback.".into());
                }
                if !initialized || reply["num_turns"] != 1 {
                    return Err(BROKEN.into());
                }
                result = Some(reply);
            }
            _ => return Err(BROKEN.into()),
        }
        Ok(false)
    })?;
    if !code.success() {
        return Err(BROKEN.into());
    }
    let result = result.ok_or(BROKEN)?;
    let mut usage = provider_usage(&result, None);
    if let Some(u) = usage.as_mut() {
        u.cached = result["usage"]["cache_read_tokens"]
            .as_i64()
            .filter(|n| *n >= 0);
    }
    Ok(Completion {
        text: result["response"].as_str().ok_or(BROKEN)?.into(),
        usage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_api_and_credit_billing() {
        for value in [
            json!({"billingMode":"PAY_AS_YOU_GO"}),
            json!({"auth_method":"api_key"}),
            json!({"auth":{"type":"google_adc"}}),
            json!({"auth":{"type":"google-cloud"}}),
            json!({"usage":{"billing":{"mode":"payAsYouGo"}}}),
            json!({"result":{"usage":{"billingSource":"credits"}}}),
            json!({"modelProvider":"gemini"}),
            json!({"authMethod":"GeminiApiKey"}),
            json!({"isUsingOverage":true}),
            json!({"using_credits":"true"}),
        ] {
            assert_eq!(check_billing(&value).unwrap_err(), BILLING);
        }
        check_billing(&json!({"usingCredits":false,"billing_mode":"subscription","auth":{"type":"oauth-personal"},"credits":250})).unwrap();
    }
}
