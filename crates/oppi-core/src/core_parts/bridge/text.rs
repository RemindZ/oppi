//! A tool-free CLI receives the transcript, never a project path. Only a complete
//! response carrying this request's marker can propose a tool to OPPi.
use super::*;

const BROKEN: &str = "The subscription client returned an incomplete reply or invalid OPPi tool request. No tool ran.";

pub(super) struct Input {
    pub marker: String,
    pub instructions: String,
    pub conversation: String,
}

pub(super) fn input(provider: &OpenAiCompatibleModelProvider) -> Result<Input, RuntimeError> {
    let marker = format!("OPPI_CALLS {}\n", process::nonce().map_err(failed)?);
    let mut instructions = String::new();
    let mut messages = Vec::new();
    for msg in &provider.messages {
        if matches!(msg["role"].as_str(), Some("system" | "developer")) {
            if let Some(text) = msg["content"].as_str() {
                instructions.push_str(text);
                instructions.push('\n');
            }
        } else {
            messages.push(input_images::replay_message(msg));
        }
    }
    instructions.push_str("\nYou are the model in OPPi. The input is the conversation as JSON. Answer the last user request using the supplied history. Only OPPi executes tools. Never use CLI tools, background tasks or slash commands. Return normal text for an answer.");
    if !provider.tools.is_empty() {
        let tools = provider
            .tools
            .iter()
            .map(|(name, def)| openai_tool_definition(name, def))
            .collect::<Vec<_>>();
        instructions.push_str(&format!("\nTo request one or more OPPi tools, return ONLY the following two lines, with the exact first line and a JSON array on the second. Replace NAME and arguments. Do not wrap in Markdown. Wait for actual tool results. Never repeat a previous request ID.\n{marker}[{{\"name\":\"NAME\",\"arguments\":{{}}}}]\nAvailable OPPi tools:\n{}",json!(tools)));
    }
    Ok(Input {
        marker,
        instructions,
        conversation: json!(messages).to_string(),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    name: String,
    arguments: Value,
}

/// Individual requests are bound to a single turn. Ordinary Markdown, quoted
/// examples, old transcripts and partial JSON are never interpreted as calls.
fn answer(
    text: &str,
    marker: &str,
    tools: &BTreeMap<String, ToolDefinition>,
) -> Result<(ScriptedModelStep, Value), RuntimeError> {
    let mut message = json!({"role":"assistant","content":text});
    if let Some(payload) = text.trim_start().strip_prefix(marker) {
        let requested: Vec<Call> = serde_json::from_str(payload).map_err(|_| failed(BROKEN))?;
        if !(1..=16).contains(&requested.len()) {
            return Err(failed(BROKEN));
        }
        let mut calls = Vec::new();
        for call in requested {
            if !tools.contains_key(&call.name) || !call.arguments.is_object() {
                return Err(failed(BROKEN));
            }
            let id = process::nonce().map_err(failed)?;
            calls.push(json!({"type":"function","id":format!("oppi_{id}"),
                "function":{"name":call.name,"arguments":call.arguments}}));
        }
        message["content"] = json!("");
        message["tool_calls"] = json!(calls);
    } else if text.trim_start().starts_with("OPPI_CALLS") {
        return Err(failed(BROKEN));
    }
    let step = parse_openai_compatible_message(&message, tools)?;
    Ok((step, message))
}

#[derive(Default)]
pub(super) struct Output {
    text: String,
    visible: usize,
    chunks: usize,
}

impl Output {
    pub fn push(
        &mut self,
        part: &str,
        updates: Option<&mpsc::SyncSender<String>>,
    ) -> Result<(), String> {
        self.chunks += 1;
        self.text.push_str(part);
        let prefix = self.text.trim_start();
        if self.visible > 0
            || (!"OPPI_CALLS".starts_with(prefix) && !prefix.starts_with("OPPI_CALLS"))
        {
            forward_delta(updates, &self.text[self.visible..]).map_err(|e| e.message)?;
            self.visible = self.text.len();
        }
        Ok(())
    }

    pub fn complete(
        mut self,
        marker: &str,
        tools: &BTreeMap<String, ToolDefinition>,
        usage: Option<ProviderTokenUsage>,
    ) -> Result<Reply, RuntimeError> {
        let answer = std::mem::take(&mut self.text);
        self.finish(&answer, marker, tools, usage)
    }

    pub fn finish(
        self,
        final_text: &str,
        marker: &str,
        tools: &BTreeMap<String, ToolDefinition>,
        usage: Option<ProviderTokenUsage>,
    ) -> Result<Reply, RuntimeError> {
        if final_text.trim().is_empty()
            || (!self.text.is_empty() && self.text.trim_end() != final_text.trim_end())
        {
            return Err(failed(BROKEN));
        }
        let (step, message) = answer(final_text, marker, tools)?;
        Ok(Reply {
            step,
            message,
            usage,
            chunks: self.chunks,
            limits: BTreeMap::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_until_marker_disambiguated_and_whole_reply_checked() {
        let (tx, rx) = mpsc::sync_channel(5);
        let mut out = Output::default();
        for part in [" ", "OP", "PI_CALLS ", "stale\n[]"] {
            out.push(part, Some(&tx)).unwrap();
        }
        assert!(rx.try_recv().is_err());
        let tools = BTreeMap::new();
        assert!(
            out.finish(" OPPI_CALLS stale\n[]", "OPPI_CALLS actual\n", &tools, None)
                .is_err()
        );
        for body in [
            "[]",
            r#"[{"name":"unavailable","arguments":{}}]"#,
            r#"[{"name":"invalid","arguments":true}]"#,
        ] {
            assert!(
                answer(
                    &format!("OPPI_CALLS actual\n{body}"),
                    "OPPI_CALLS actual\n",
                    &tools
                )
                .is_err()
            );
        }
        let mut out = Output::default();
        out.push("OP", Some(&tx)).unwrap();
        out.push("Pi ✓", Some(&tx)).unwrap();
        assert_eq!(rx.try_recv().unwrap(), "OPPi ✓");
        assert!(out.finish("different", "ignored", &tools, None).is_err());
    }
}
