//! Translate block-based providers at the HTTP boundary. Retain the signed
//! assistant blocks for replay, but route calls through OPPi's tool validator.
use super::*;

pub(super) fn api(config: &DirectModelProviderConfig) -> Option<ModelApi> {
    if config.kind == DirectModelProviderKind::Google {
        return Some(ModelApi::Vertex);
    }
    config
        .kind
        .catalog_model(&config.model)
        .map(|m| m.api)
        .filter(|api| matches!(api, ModelApi::Radius | ModelApi::Vertex | ModelApi::Bedrock))
}

pub(super) fn body(provider: &OpenAiCompatibleModelProvider, api: ModelApi) -> Value {
    let c = &provider.config;
    let mut system = Vec::new();
    let mut messages: Vec<Value> = Vec::new();
    let mut names = BTreeMap::new();
    let part = if api == ModelApi::Vertex {
        "parts"
    } else {
        "content"
    };
    for message in &provider.messages {
        let role = message["role"].as_str().unwrap_or_default();
        let content = &message["content"];
        if matches!(role, "system" | "developer") {
            if let Some(text) = content.as_str() {
                system.push(text);
            }
            continue;
        }
        if role == "tool" {
            let id = &message["tool_call_id"];
            let name = names
                .get(id.as_str().unwrap_or_default())
                .copied()
                .unwrap_or("");
            let failed = message["is_error"] == true;
            let block = match api {
                ModelApi::Radius => {
                    messages.push(json!({"role":"toolResult","toolCallId":id,"toolName":name,
                        "content":[{"type":"text","text":content}],"isError":failed,"timestamp":now_millis()}));
                    continue;
                }
                ModelApi::Vertex => {
                    let key = if failed { "error" } else { "output" };
                    let mut response = json!({"name":name,"response":{(key):content}});
                    if !id.as_str().unwrap_or_default().starts_with("oppi-vertex-") {
                        response["id"] = id.clone();
                    }
                    json!({"functionResponse":response})
                }
                _ => {
                    json!({"toolResult":{"toolUseId":id,"content":[{"text":content}],"status":if failed{"error"}else{"success"}}})
                }
            };
            if let Some(last) = messages.last_mut()
                && last["role"] == "user"
                && let Some(parts) = last[part].as_array_mut()
            {
                parts.push(block);
            } else {
                messages.push(json!({"role":"user",(part):[block]}));
            }
            continue;
        }
        if let Some(calls) = message["tool_calls"].as_array() {
            for c in calls {
                if let (Some(id), Some(name)) = (c["id"].as_str(), c["function"]["name"].as_str()) {
                    names.insert(id, name);
                }
            }
        }
        let assistant = role == "assistant";
        if api == ModelApi::Radius {
            if assistant {
                let blocks = if content.is_array() {
                    content.clone()
                } else {
                    json!([{"type":"text","text":content}])
                };
                messages.push(json!({"role":"assistant","content":blocks,"model":c.model,"api":"pi-messages",
                    "provider":"radius","stopReason":if message["tool_calls"].as_array().is_some_and(|a|!a.is_empty()){"toolUse"}else{"stop"},
                    "timestamp":message["timestamp"].as_u64().unwrap_or_else(now_millis),"usage":message["usage"]}));
            } else {
                messages.push(json!({"role":"user","content":content,"timestamp":now_millis()}));
            }
            continue;
        }
        let role = if assistant && api == ModelApi::Vertex {
            "model"
        } else {
            role
        };
        let blocks = if content.is_array() {
            content.clone()
        } else {
            json!([{"text":content}])
        };
        messages.push(json!({"role":role,(part):blocks}));
    }
    let tools:Vec<_>=provider.tools.iter().map(|(name,def)|{
        let description=def.description.as_deref().unwrap_or(&def.name);
        let schema=provider_tool_parameters(def);
        match api {
            ModelApi::Vertex=>json!({"name":name,"description":description,"parametersJsonSchema":schema}),
            ModelApi::Bedrock=>json!({"toolSpec":{"name":name,"description":description,"inputSchema":{"json":schema}}}),
            _=>json!({"name":name,"description":description,"parameters":schema})
        }
    }).collect();
    let mut options = json!({});
    if let Some(max) = c.max_output_tokens {
        options[if api == ModelApi::Vertex {
            "maxOutputTokens"
        } else {
            "maxTokens"
        }] = json!(max);
    }
    if let Some(temp) = c.temperature {
        options["temperature"] = json!(temp);
    }
    let prompt = system.join("\n\n");
    let effort = if let Some(model) = c.kind.catalog_model(&c.model) {
        catalog_api::effort(model, c)
    } else {
        c.reasoning_effort.as_deref()
    }
    .filter(|s| !matches!(*s, "off" | "none"));
    match api {
        ModelApi::Vertex => {
            if c.model.starts_with("gemini-2.5") {
                let budget = match effort {
                    Some("minimal") if c.model.contains("flash-lite") => 512,
                    Some("minimal") => 128,
                    Some("low") => 2048,
                    Some("medium") => 8192,
                    Some("high") if c.model.contains("pro") => 32768,
                    Some("high") => 24576,
                    _ => 0,
                };
                options["thinkingConfig"] = json!({"thinkingBudget":budget});
            } else if let Some(level) = effort {
                options["thinkingConfig"] = json!({"thinkingLevel":level.to_ascii_uppercase()});
            }
            let mut out = json!({"contents":messages,"generationConfig":options});
            if !tools.is_empty() {
                out["tools"] = json!([{"functionDeclarations":tools}]);
            }
            if !prompt.is_empty() {
                out["systemInstruction"] = json!({"parts":[{"text":prompt}]});
            }
            out
        }
        ModelApi::Bedrock => {
            let mut out = json!({"messages":messages,"inferenceConfig":options});
            if !tools.is_empty() {
                out["toolConfig"] = json!({"tools":tools});
            }
            if !prompt.is_empty() {
                out["system"] = json!([{"text":prompt}]);
            }
            out
        }
        _ => {
            if let Some(level) = effort {
                options["reasoning"] = json!(level);
            }
            json!({"model":c.model,"context":{"systemPrompt":prompt,"messages":messages,"tools":tools},"options":options})
        }
    }
}

fn usage(api: ModelApi, data: &Value) -> Option<ProviderTokenUsage> {
    let field = |key: &str| data[key].as_i64().filter(|n| *n >= 0);
    let common = match api {
        ModelApi::Vertex => ProviderTokenUsage {
            input_tokens: field("promptTokenCount")
                .map(|n| n.saturating_add(field("toolUsePromptTokenCount").unwrap_or(0))),
            output_tokens: field("candidatesTokenCount")
                .map(|n| n.saturating_add(field("thoughtsTokenCount").unwrap_or(0))),
            total_tokens: field("totalTokenCount"),
            cached: field("cachedContentTokenCount"),
            ..Default::default()
        },
        _ => {
            let pi = api == ModelApi::Radius;
            let cached = field(if pi {
                "cacheRead"
            } else {
                "cacheReadInputTokens"
            });
            let written = field(if pi {
                "cacheWrite"
            } else {
                "cacheWriteInputTokens"
            });
            ProviderTokenUsage {
                input_tokens: field(if pi { "input" } else { "inputTokens" }).map(|n| {
                    n.saturating_add(cached.unwrap_or(0))
                        .saturating_add(written.unwrap_or(0))
                }),
                output_tokens: field(if pi { "output" } else { "outputTokens" }),
                total_tokens: field("totalTokens"),
                cached,
                written,
                ..Default::default()
            }
        }
    };
    (common != ProviderTokenUsage::default()).then_some(common)
}

#[derive(Default)]
pub(super) struct Stream {
    pub blocks: Vec<Value>,
    pub count: usize,
    pub raw_usage: Value,
    pub tools: Option<bool>,
}

fn events(
    reader: impl BufRead,
    api: ModelApi,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<Stream, RuntimeError> {
    let mut stream = Stream::default();
    let mut partial = None;
    for line in reader.lines() {
        let line = line.map_err(|_| incomplete_stream())?;
        let Some(data) = line.trim().strip_prefix("data:") else {
            continue;
        };
        if data.trim() == "[DONE]" {
            break;
        }
        let mut event: Value =
            serde_json::from_str(data.trim()).map_err(|_| incomplete_stream())?;
        stream.count += 1;
        if api == ModelApi::Vertex {
            if event.get("error").is_some() || event["promptFeedback"].get("blockReason").is_some()
            {
                return Err(incomplete_stream());
            }
            if event["usageMetadata"].is_object() {
                stream.raw_usage = event["usageMetadata"].take();
            }
            let Some(candidates) = event["candidates"].as_array() else {
                continue;
            };
            if candidates.is_empty() {
                continue;
            }
            if candidates.len() != 1 || stream.tools.is_some() {
                return Err(incomplete_stream());
            }
            let candidate = &candidates[0];
            if let Some(parts) = candidate["content"]["parts"].as_array() {
                for part in parts {
                    if let Some(text) = part["text"].as_str()
                        && part["thought"] != true
                    {
                        forward_delta(updates, text)?;
                    }
                    stream.blocks.push(part.clone());
                }
            }
            if let Some(reason) = candidate["finishReason"].as_str() {
                if reason != "STOP" {
                    return Err(incomplete_stream());
                }
                stream.tools = Some(stream.blocks.iter().any(|b| b["functionCall"].is_object()));
            }
            continue;
        }
        let index = event["contentIndex"].as_u64();
        match event["type"].as_str() {
            Some("start") if stream.count == 1 => {}
            Some("text_start" | "thinking_start" | "toolcall_start")
                if partial.is_none() && index == Some(stream.blocks.len() as u64) =>
            {
                partial = Some((
                    event["type"]
                        .as_str()
                        .unwrap_or_default()
                        .trim_end_matches("_start")
                        .to_owned(),
                    String::new(),
                ));
            }
            Some(t) if t.ends_with("_delta") || t.ends_with("_end") => {
                let (kind, buf) = partial.as_mut().ok_or_else(incomplete_stream)?;
                if index != Some(stream.blocks.len() as u64)
                    || t.split_once('_').map(|v| v.0) != Some(kind.as_str())
                {
                    return Err(incomplete_stream());
                }
                if t.ends_with("_delta") {
                    let delta = event["delta"].as_str().ok_or_else(incomplete_stream)?;
                    if kind == "text" {
                        forward_delta(updates, delta)?;
                    }
                    buf.push_str(delta);
                    continue;
                }
                let block = if kind == "toolcall" {
                    let call = event["toolCall"].take();
                    if call["type"] != "toolCall" {
                        return Err(incomplete_stream());
                    }
                    call
                } else {
                    let text = event["content"].as_str().ok_or_else(incomplete_stream)?;
                    if !buf.is_empty() && buf != text {
                        return Err(incomplete_stream());
                    }
                    if kind == "text" && buf.is_empty() {
                        forward_delta(updates, text)?;
                    }
                    let mut block = json!({"type":kind,(kind.as_str()):text});
                    if let Some(sig) = event.get("contentSignature") {
                        block[format!("{kind}Signature")] = sig.clone();
                    }
                    if event["redacted"] == true {
                        block["redacted"] = json!(true);
                    }
                    block
                };
                stream.blocks.push(block);
                partial = None;
            }
            Some("done") if partial.is_none() => {
                stream.tools = Some(match event["reason"].as_str() {
                    Some("toolUse") => true,
                    Some("stop") => false,
                    _ => return Err(incomplete_stream()),
                });
                stream.raw_usage = event["usage"].take();
                break;
            }
            _ => return Err(incomplete_stream()),
        }
    }
    Ok(stream)
}

pub(super) fn read(
    reader: impl BufRead,
    api: ModelApi,
    tools: &BTreeMap<String, ToolDefinition>,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<ProviderReply, RuntimeError> {
    let stream = if api == ModelApi::Bedrock {
        bedrock::read(reader, updates)?
    } else {
        events(reader, api, updates)?
    };
    let mut calls = Vec::new();
    let mut text = String::new();
    let timestamp = now_millis();
    for (i, b) in stream.blocks.iter().enumerate() {
        if b["thought"] == true || b["type"] == "thinking" || b.get("reasoningContent").is_some() {
            continue;
        }
        if let Some(value) = b["text"].as_str() {
            text.push_str(value);
            continue;
        }
        let (id, call, args) = match api {
            ModelApi::Vertex => {
                let f = &b["functionCall"];
                let id = f
                    .get("id")
                    .cloned()
                    .unwrap_or_else(|| json!(format!("oppi-vertex-{timestamp}-{i}")));
                (id, f, &f["args"])
            }
            ModelApi::Radius => (b["id"].clone(), b, &b["arguments"]),
            _ => (
                b["toolUse"]["toolUseId"].clone(),
                &b["toolUse"],
                &b["toolUse"]["input"],
            ),
        };
        if !args.is_object() {
            return Err(incomplete_stream());
        }
        calls.push(
            json!({"id":id,"type":"function","function":{"name":call["name"],"arguments":args}}),
        );
    }
    if stream.tools != Some(!calls.is_empty()) {
        return Err(incomplete_stream());
    }
    let step = parse_openai_compatible_message(&json!({"content":text,"tool_calls":calls}), tools)?;
    let tokens = usage(api, &stream.raw_usage);
    let mut replay = json!({"role":"assistant","content":stream.blocks,"tool_calls":calls});
    if api == ModelApi::Radius {
        replay["timestamp"] = json!(timestamp);
        replay["usage"] = stream.raw_usage;
    }
    Ok((step, replay, stream.count, tokens))
}
