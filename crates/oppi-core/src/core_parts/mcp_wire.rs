//! MCP 2026-07-28 is stateless. Probe before the first operation so a
//! compatibility retry can never execute a tool twice.
use super::*;

pub(super) const VERSION: &str = "2026-07-28";
pub(super) const DISCOVER: &str = "server/discover";
pub(super) const LEGACY: &str = "2025-11-25";
pub(super) const SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

pub(super) fn client() -> Value {
    json!({"name":"oppi-native","version":env!("CARGO_PKG_VERSION")})
}

pub(super) fn parameters(method: &str, mut params: Value) -> Result<Value, RuntimeError> {
    if matches!(method, "resources/subscribe" | "resources/unsubscribe") {
        return Err(mcp_error(
            "mcp_subscription_unsupported",
            "This server needs a persistent MCP subscription listener. Use /mcp resources to refresh instead.",
        ));
    }
    let meta = &mut params["_meta"];
    meta["io.modelcontextprotocol/protocolVersion"] = json!(VERSION);
    meta["io.modelcontextprotocol/clientInfo"] = client();
    meta["io.modelcontextprotocol/clientCapabilities"] = json!({});
    Ok(params)
}

pub(super) fn legacy() -> RuntimeError {
    mcp_error(
        "mcp_legacy",
        "The server requires the earlier MCP handshake.",
    )
}

pub(super) fn rpc_error(method: &str, error: &Value) -> RuntimeError {
    match error["code"].as_i64() {
        Some(-32022) => mcp_error(
            "mcp_protocol_version",
            format!(
                "The server does not support MCP {VERSION}. No compatible modern version was negotiated."
            ),
        ),
        Some(-32021) => mcp_error(
            "mcp_capability_missing",
            "This MCP request needs a client capability that OPPi did not advertise.",
        ),
        Some(-32020) => mcp_error(
            "mcp_header_mismatch",
            "The MCP server rejected the routing headers. Reload its tool list before trying again.",
        ),
        _ if method == DISCOVER => legacy(),
        code => mcp_error(
            "mcp_jsonrpc_error",
            format!(
                "MCP {method} returned a JSON-RPC error{}.",
                code.map(|n| format!(" ({n})")).unwrap_or_default()
            ),
        ),
    }
}

pub(super) fn complete(method: &str, value: Value) -> Result<Value, RuntimeError> {
    // Some legacy stdio servers use a tool-style error for every unknown method.
    if method == DISCOVER && value["isError"] == true && value.get("resultType").is_none() {
        return Err(legacy());
    }
    match value.get("resultType").and_then(Value::as_str) {
        Some("complete") => Ok(value),
        Some("input_required") => Err(mcp_error(
            "mcp_input_required",
            "The MCP server requested additional input. OPPi did not provide it or repeat the operation.",
        )),
        _ => Err(mcp_error(
            "mcp_result_invalid",
            "A modern MCP result must include a recognized resultType.",
        )),
    }
}

pub(super) fn negotiate(transport: &mut dyn McpTransportSession) -> Result<Value, RuntimeError> {
    match transport.request(DISCOVER, json!({})) {
        Ok(mut discovery) => {
            if !discovery["supportedVersions"]
                .as_array()
                .is_some_and(|versions| versions.iter().any(|v| v == VERSION))
            {
                return Err(mcp_error(
                    "mcp_protocol_version",
                    format!("The server did not advertise MCP {VERSION}."),
                ));
            }
            if !discovery["capabilities"].is_object() {
                return Err(mcp_error(
                    "mcp_discovery_invalid",
                    "MCP discovery omitted server capabilities.",
                ));
            }
            discovery["protocolVersion"] = json!(VERSION);
            discovery["serverInfo"] = discovery["_meta"][SERVER_INFO].clone();
            transport.set_version(Some(VERSION));
            Ok(discovery)
        }
        Err(e) if e.code == "mcp_legacy" => {
            let init = transport.request(
                "initialize",
                json!({
                    "protocolVersion":LEGACY,"clientInfo":client(),"capabilities":{}
                }),
            )?;
            if !matches!(
                init["protocolVersion"].as_str(),
                Some(LEGACY | "2025-06-18" | "2025-03-26" | "2024-11-05")
            ) {
                return Err(mcp_error(
                    "mcp_protocol_version",
                    "The server returned an unsupported legacy MCP version.",
                ));
            }
            transport.set_version(init["protocolVersion"].as_str());
            if let Err(error) = transport.notify("notifications/initialized", json!({})) {
                transport.set_version(None);
                return Err(error);
            }
            Ok(init)
        }
        Err(e) => Err(e),
    }
}

fn encode(value: &str) -> String {
    if value.trim() != value
        || !value
            .bytes()
            .all(|b| b.is_ascii_graphic() || matches!(b, b' ' | b'\t'))
        || value.starts_with("=?base64?") && value.ends_with("?=")
    {
        format!("=?base64?{}?=", STANDARD.encode(value))
    } else {
        value.to_owned()
    }
}

// Only static property paths may be reflected into Mcp-Param headers. Walk
// other schema branches too so misplaced annotations cannot go unnoticed.
pub(super) fn headers(
    schema: &Value,
    arguments: &Value,
) -> Result<Vec<(String, String)>, RuntimeError> {
    let invalid = || {
        mcp_error(
            "mcp_header_invalid",
            "Invalid x-mcp-header annotation or parameter value.",
        )
    };
    let mut names = BTreeSet::new();
    let mut out = Vec::new();
    let mut stack = vec![(schema, Some(arguments), false)];
    while let Some((node, instance, property)) = stack.pop() {
        if let Some(annotation) = node.get("x-mcp-header") {
            let name = annotation.as_str().ok_or_else(invalid)?;
            let kind = node["type"].as_str().ok_or_else(invalid)?;
            if !property
                || name.is_empty()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
                || !names.insert(name.to_ascii_lowercase())
                || !matches!(kind, "string" | "boolean" | "integer")
            {
                return Err(invalid());
            }
            if let Some(value) = instance.filter(|v| !v.is_null()) {
                let body = match kind {
                    "string" => encode(value.as_str().ok_or_else(invalid)?),
                    "boolean" => value.as_bool().ok_or_else(invalid)?.to_string(),
                    "integer" => value
                        .as_f64()
                        .filter(|n| n.fract() == 0. && n.abs() <= 9_007_199_254_740_991.)
                        .map(|v| (v as i64).to_string())
                        .ok_or_else(invalid)?,
                    _ => unreachable!(),
                };
                out.push((format!("Mcp-Param-{name}"), body));
            }
        }
        if let Some(object) = node.as_object() {
            for (key, value) in object {
                if key == "properties" && instance.is_some() {
                    if let Some(fields) = value.as_object() {
                        for (name, field) in fields {
                            stack.push((field, Some(&instance.unwrap()[name]), true));
                        }
                    }
                } else if value.is_object() || value.is_array() {
                    stack.push((value, None, false));
                }
            }
        } else if let Some(items) = node.as_array() {
            stack.extend(items.iter().map(|item| (item, None, false)));
        }
    }
    Ok(out)
}

pub(super) fn http(
    mut request: ureq::Request,
    method: &str,
    params: &Value,
    schema: Option<&Value>,
) -> Result<ureq::Request, RuntimeError> {
    request = request
        .set("MCP-Protocol-Version", VERSION)
        .set("Mcp-Method", method);
    let name = match method {
        "tools/call" | "prompts/get" => Some(&params["name"]),
        "resources/read" => Some(&params["uri"]),
        _ => None,
    };
    if let Some(name) = name {
        let name = name
            .as_str()
            .ok_or_else(|| mcp_error("mcp_name_missing", "Missing MCP name or resource URI."))?;
        request = request.set("Mcp-Name", &encode(name));
    }
    if let Some(schema) = schema {
        for (name, value) in headers(schema, &params["arguments"])? {
            request = request.set(&name, &value);
        }
    }
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_values_and_static_paths() {
        let s = json!({"properties":{"nested":{"properties":{
            "name":{"type":"string","x-mcp-header":"Region"},
            "enabled":{"type":"boolean","x-mcp-header":"Flag"},
            "count":{"type":"integer","x-mcp-header":"Count"}
        }}}});
        let h = headers(
            &s,
            &json!({"nested":{"name":" padded ","enabled":false,"count":-7}}),
        )
        .unwrap()
        .into_iter()
        .collect::<BTreeMap<_, _>>();
        assert_eq!(h["Mcp-Param-Region"], "=?base64?IHBhZGRlZCA=?=");
        assert_eq!(h["Mcp-Param-Count"], "-7");
        assert_eq!(h["Mcp-Param-Flag"], "false");
        assert_eq!(
            encode("=?base64?literal?="),
            "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="
        );
        assert_eq!(encode("Hello, 世界"), "=?base64?SGVsbG8sIOS4lueVjA==?=");
        assert!(
            headers(&s, &json!({"nested":{"name":null}}))
                .unwrap()
                .is_empty()
        );
        assert!(headers(&s, &json!({"nested":{"count":9007199254740992u64}})).is_err());
        for invalid in [
            json!({"properties":{"one":{"type":"string","x-mcp-header":"A"},"two":{"type":"string","x-mcp-header":"a"}}}),
            json!({"properties":{"bad":{"type":"string","x-mcp-header":"Bad\r\n"}}}),
            json!({"properties":{"bad":{"type":"number","x-mcp-header":"N"}}}),
            json!({"items":s}),
            json!({"anyOf":[s]}),
        ] {
            assert!(headers(&invalid, &Value::Null).is_err());
        }
    }
    #[test]
    fn negotiation_never_retries_an_operation_or_downgrades_modern_errors() {
        assert_eq!(
            rpc_error(DISCOVER, &json!({"code":-32602})).code,
            "mcp_legacy"
        );
        for code in [-32022, -32021, -32020] {
            assert_ne!(
                rpc_error(DISCOVER, &json!({"code":code})).code,
                "mcp_legacy"
            );
        }
        let error = rpc_error("tools/call", &json!({"code":-32601,"message":"private"}));
        assert_eq!(error.code, "mcp_jsonrpc_error");
        assert!(!error.message.contains("private"));
        assert_eq!(
            complete("tools/call", json!({"resultType":"input_required"}))
                .unwrap_err()
                .code,
            "mcp_input_required"
        );
        assert!(complete("tools/call", json!({})).is_err());
        assert_eq!(
            complete(DISCOVER, json!({"isError":true}))
                .unwrap_err()
                .code,
            "mcp_legacy"
        );
        assert!(
            complete(
                "tools/call",
                json!({"isError":true,"resultType":"complete"})
            )
            .is_ok()
        );
    }
}
