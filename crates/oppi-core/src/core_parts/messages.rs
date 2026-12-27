//! Anthropic Messages. Preserve signed content blocks for a tool round trip,
//! but send only visible text and validated tool calls to the session UI.
use super::*;

pub(super) fn body(provider: &OpenAiCompatibleModelProvider, model: &ModelSpec) -> Value {
    let c = &provider.config;
    let mut system = Vec::new();
    let mut messages: Vec<Value> = Vec::new();
    for message in &provider.messages {
        match message["role"].as_str() {
            Some("system" | "developer") => {
                if let Some(text) = message["content"].as_str() {
                    system.push(text);
                }
            }
            Some("tool") => {
                let result = json!({"type":"tool_result","tool_use_id":message["tool_call_id"],
                    "content":message["content"], "is_error":message["is_error"]==true});
                if let Some(last) = messages.last_mut()
                    && last["role"] == "user"
                    && let Some(items) = last["content"].as_array_mut()
                {
                    items.push(result);
                } else {
                    messages.push(json!({"role":"user","content":[result]}));
                }
            }
            _ => messages.push(message.clone()),
        }
    }
    let limit =
        c.max_output_tokens
            .unwrap_or(16384)
            .min(if model.max == 0 { u32::MAX } else { model.max });
    let mut body =
        json!({"model":c.model, "messages":messages, "max_tokens":limit, "stream":c.stream});
    if !system.is_empty() {
        body["system"] = json!(system.join("\n\n"));
    }
    if !provider.tools.is_empty() {
        body["tools"] = Value::Array(provider.tools.iter().map(|(name, def)|
            json!({"name":name, "description":def.description.as_deref().unwrap_or(&def.name),
                "input_schema":provider_tool_parameters(def)})).collect());
    }
    if let Some(level) = catalog_api::effort(model, c).filter(|l| !matches!(*l, "off" | "none")) {
        if model.style == "adaptive" {
            body["thinking"] = json!({"type":"adaptive"});
            body["output_config"] = json!({"effort":level});
        } else if limit > 1024 {
            let budget = match level {
                "minimal" => 1024,
                "low" => 2048,
                "medium" => 4096,
                _ => 8192,
            };
            body["thinking"] = json!({"type":"enabled","budget_tokens":budget.min(limit-1)});
        }
    }
    if c.kind.id() == "google-vertex" {
        let fields = body.as_object_mut().unwrap();
        fields.remove("model");
        fields.remove("output_config");
        body["anthropic_version"] = json!("vertex-2023-10-16");
    }
    body
}

fn invalid() -> RuntimeError {
    RuntimeError::new(
        "provider_messages_invalid",
        RuntimeErrorCategory::Provider,
        "Invalid Messages response. No tool calls were run.",
    )
}

fn stream(
    reader: impl BufRead,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<(Value, usize), RuntimeError> {
    let mut message = Value::Null;
    let mut current = None;
    let mut input = String::new();
    let mut count = 0;
    for line in reader.lines() {
        let line = line.map_err(|_| incomplete_stream())?;
        let Some(data) = line.trim_start().strip_prefix("data:") else {
            continue;
        };
        let mut event: Value = serde_json::from_str(data.trim()).map_err(|_| invalid())?;
        count += 1;
        if message.is_object() && event["copilot_usage"]["total_nano_aiu"].is_u64() {
            message["copilot_usage"] = event["copilot_usage"].take();
        }
        match event["type"].as_str() {
            Some("message_start") if message.is_null() => {
                message = event["message"].take();
                if !message["content"].as_array().is_some_and(Vec::is_empty)
                    || !matches!(message["usage"], Value::Object(_) | Value::Null)
                {
                    return Err(invalid());
                }
            }
            Some("content_block_start") if current.is_none() => {
                let blocks = message
                    .get_mut("content")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(invalid)?;
                let index = blocks.len();
                if event["index"].as_u64() != Some(index as u64) {
                    return Err(invalid());
                }
                if !event["content_block"].is_object() {
                    return Err(invalid());
                }
                blocks.push(event["content_block"].take());
                current = Some(index);
            }
            Some("content_block_delta" | "content_block_stop") => {
                let index = current.ok_or_else(invalid)?;
                if event["index"].as_u64() != Some(index as u64) {
                    return Err(invalid());
                }
                let block = &mut message["content"][index];
                if event["type"] == "content_block_stop" {
                    if !input.is_empty() {
                        block["input"] = serde_json::from_str(&input).map_err(|_| invalid())?;
                        input.clear();
                    }
                    current = None;
                    continue;
                }
                let delta = &event["delta"];
                let key = match (block["type"].as_str(), delta["type"].as_str()) {
                    (Some("text"), Some("text_delta")) => "text",
                    (Some("thinking"), Some("thinking_delta")) => "thinking",
                    (Some("thinking"), Some("signature_delta")) => "signature",
                    (Some("tool_use"), Some("input_json_delta")) => {
                        input.push_str(delta["partial_json"].as_str().ok_or_else(invalid)?);
                        continue;
                    }
                    _ => return Err(invalid()),
                };
                let part = delta[key].as_str().ok_or_else(invalid)?;
                if key == "text" {
                    forward_delta(updates, part)?;
                }
                if block[key].is_null() {
                    block[key] = json!("");
                }
                if let Value::String(value) = &mut block[key] {
                    value.push_str(part);
                } else {
                    return Err(invalid());
                }
            }
            Some("message_delta") if current.is_none() && message.is_object() => {
                message["stop_reason"] = event["delta"]["stop_reason"].take();
                if let Some(usage) = event["usage"].as_object() {
                    for (key, value) in usage {
                        message["usage"][key] = value.clone();
                    }
                }
            }
            Some("message_stop") if current.is_none() => return Ok((message, count)),
            Some("error") => {
                return Err(RuntimeError::new(
                    "provider_response_failed",
                    RuntimeErrorCategory::Provider,
                    "The Messages API reported an error during streaming. Check access and retry.",
                ));
            }
            Some("ping") => {}
            _ => return Err(invalid()),
        }
    }
    Err(incomplete_stream())
}

pub(super) fn read(
    reader: impl BufRead,
    streaming: bool,
    tools: &BTreeMap<String, ToolDefinition>,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<ProviderReply, RuntimeError> {
    let (value, count) = if streaming {
        stream(reader, updates)?
    } else {
        (serde_json::from_reader(reader).map_err(|_| invalid())?, 1)
    };
    decode(value, count, tools)
}

pub(super) fn decode(
    mut value: Value,
    count: usize,
    tools: &BTreeMap<String, ToolDefinition>,
) -> Result<ProviderReply, RuntimeError> {
    if !matches!(
        value["stop_reason"].as_str(),
        Some("end_turn" | "stop_sequence" | "tool_use")
    ) {
        return Err(incomplete_stream());
    }
    let blocks = value["content"].take();
    let mut calls = Vec::new();
    let mut text = String::new();
    for block in blocks.as_array().ok_or_else(invalid)? {
        match block["type"].as_str() {
            Some("text") => text.push_str(block["text"].as_str().ok_or_else(invalid)?),
            Some("tool_use") if block["input"].is_object() => calls
                .push(json!({"id":block["id"],"type":"function",
                "function":{"name":block["name"],"arguments":block["input"]}})),
            Some("thinking" | "redacted_thinking") => {}
            _ => return Err(invalid()),
        }
    }
    if (value["stop_reason"] == "tool_use") == calls.is_empty() {
        return Err(invalid());
    }
    let step = parse_openai_compatible_message(&json!({"content":text,"tool_calls":calls}), tools)?;
    let usage = provider_usage(&value, None);
    Ok((
        step,
        json!({"role":"assistant","content":blocks}),
        count,
        usage,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> OpenAiCompatibleModelProvider {
        let config: DirectModelProviderConfig = serde_json::from_value(json!({
            "kind":"anthropic","model":"claude-haiku-5-5","reasoningEffort":"max",
            "stream":true, "systemPrompt":"Keep it short."
        }))
        .unwrap();
        OpenAiCompatibleModelProvider::new(
            config,
            vec![ToolDefinition {
                name: "echo".into(),
                namespace: Some("oppi".into()),
                ..Default::default()
            }],
        )
    }

    #[test]
    fn messages_keep_signed_blocks_and_tools_out_of_the_visible_reply() {
        let mut provider = fixture();
        let data = [
            json!({"type":"message_start","message":{"content":[],"usage":{"input_tokens":100, "cache_read_input_tokens":20,"cache_creation_input_tokens":5}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"private"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"signed"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Checking."}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"tool_1","name":"oppi__echo","input":{}}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"text\":"}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"ok\"}"}}),
            json!({"type":"content_block_stop","index":2}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":10}}),
            json!({"type":"message_stop"}),
        ].iter().map(|event|format!("data: {event}\n\n")).collect::<String>();
        let (tx, rx) = mpsc::sync_channel(10);
        let (step, replay, _, counts) =
            read(data.as_bytes(), true, &provider.tools, Some(&tx)).unwrap();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["Checking."]);
        assert_eq!(step.assistant_deltas, ["Checking."]);
        assert!(!step.final_response);
        assert_eq!(step.tool_calls[0].arguments["text"], "ok");
        assert_eq!(counts.unwrap().total(), Some(135));
        assert_eq!(counts.unwrap().cached, Some(20));
        assert_eq!(counts.unwrap().written, Some(5));

        provider.messages = vec![
            json!({"role":"system","content":"Keep it short."}),
            json!({"role":"user","content":"Test"}),
            replay,
            json!({"role":"tool","tool_call_id":"tool_1","content":"ok"}),
        ];
        assert_eq!(
            tool_call_from_provider_snapshot(&provider.snapshot().unwrap(), "tool_1")
                .unwrap()
                .arguments["text"],
            "ok"
        );
        let request = provider.request_body(true);
        assert_eq!(request["system"], "Keep it short.");
        assert_eq!(request["thinking"]["type"], "adaptive");
        assert_eq!(request["output_config"]["effort"], "max");
        assert_eq!(request["tools"][0]["name"], "oppi__echo");
        assert_eq!(request["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(request["messages"][1]["content"][0]["signature"], "signed");
        assert_eq!(
            request["messages"][2]["content"][0]["tool_use_id"],
            "tool_1"
        );
        assert!(request.get("reasoning_effort").is_none());
        assert!(
            read(
                data.split("data: {\"type\":\"message_stop\"}")
                    .next()
                    .unwrap()
                    .as_bytes(),
                true,
                &provider.tools,
                None
            )
            .is_err()
        );
        assert!(
            read(
                data.replace("oppi__echo", "unknown").as_bytes(),
                true,
                &provider.tools,
                None
            )
            .is_err()
        );
        assert!(
            read(
                data.replace("\"partial_json\":\"{", "\"partial_json\":\"bad{")
                    .as_bytes(),
                true,
                &provider.tools,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn messages_accept_non_streaming_reviews_but_reject_partial_or_invalid_data() {
        let reply = json!({"stop_reason":"end_turn","content":[{"type":"text","text":"approved"}],"usage":{"input_tokens":20,"output_tokens":7}});
        let (step, _, _, usage) =
            read(reply.to_string().as_bytes(), false, &BTreeMap::new(), None).unwrap();
        assert_eq!(step.assistant_deltas, ["approved"]);
        assert_eq!(usage.unwrap().total(), Some(27));
        for data in [
            r#"data: {"type":"error"}"#,
            r#"data: {"type":"message_stop"}"#,
            r#"data: {"type":"content_block_delta"}"#,
            r#"data: {"type":"message_start","message":{"content":[],"usage":"bad"}}"#,
            r#"data: {"type":"content_block_start","index":0}"#,
        ] {
            assert!(read(data.as_bytes(), true, &BTreeMap::new(), None).is_err());
        }
        let truncated = reply.to_string().replace("end_turn", "max_tokens");
        assert!(read(truncated.as_bytes(), false, &BTreeMap::new(), None).is_err());
    }
}
