//! Amazon EventStream framing for Bedrock ConverseStream.
use super::*;

fn frame(reader: &mut impl Read) -> Result<(String, Value), RuntimeError> {
    let mut prelude = [0; 12];
    reader
        .read_exact(&mut prelude)
        .map_err(|_| incomplete_stream())?;
    let int = |bytes: &[u8]| u32::from_be_bytes(bytes.try_into().expect("four bytes"));
    let size = int(&prelude[..4]) as usize;
    let headers = int(&prelude[4..8]) as usize;
    if crc32fast::hash(&prelude[..8]) != int(&prelude[8..])
        || headers > 128 * 1024
        || !(16 + headers..=16 + headers + 24 * 1024 * 1024).contains(&size)
    {
        return Err(incomplete_stream());
    }
    let mut bytes = vec![0; size];
    bytes[..12].copy_from_slice(&prelude);
    reader
        .read_exact(&mut bytes[12..])
        .map_err(|_| incomplete_stream())?;
    if crc32fast::hash(&bytes[..size - 4]) != int(&bytes[size - 4..]) {
        return Err(incomplete_stream());
    }
    let mut fields = &bytes[12..12 + headers];
    let (mut message, mut event) = (None, None);
    while !fields.is_empty() {
        let len = fields[0] as usize;
        let (key, rest) = fields[1..]
            .split_at_checked(len)
            .ok_or_else(incomplete_stream)?;
        let [7, hi, lo, rest @ ..] = rest else {
            return Err(incomplete_stream());
        };
        let (value, rest) = rest
            .split_at_checked(u16::from_be_bytes([*hi, *lo]) as usize)
            .ok_or_else(incomplete_stream)?;
        match key {
            b":message-type" if message.is_none() => message = Some(value),
            b":event-type" if event.is_none() => event = Some(value),
            b":message-type" | b":event-type" => return Err(incomplete_stream()),
            _ => {}
        }
        fields = rest;
    }
    if message != Some(b"event".as_slice()) {
        return Err(incomplete_stream());
    }
    let name = std::str::from_utf8(event.ok_or_else(incomplete_stream)?)
        .map_err(|_| incomplete_stream())?;
    let body =
        serde_json::from_slice(&bytes[12 + headers..size - 4]).map_err(|_| incomplete_stream())?;
    Ok((name.into(), body))
}

pub(super) fn read(
    mut reader: impl Read,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<structured::Stream, RuntimeError> {
    let mut stream = structured::Stream::default();
    let mut text = String::new();
    let mut signature = String::new();
    let mut partial = None;
    let mut tool = None;
    loop {
        let (name, event) = frame(&mut reader)?;
        stream.count += 1;
        if stream.count == 1 && (name != "messageStart" || event["role"] != "assistant") {
            return Err(incomplete_stream());
        }
        if name.starts_with("contentBlock")
            && (stream.tools.is_some()
                || event["contentBlockIndex"].as_u64() != Some(stream.blocks.len() as u64))
        {
            return Err(incomplete_stream());
        }
        match name.as_str() {
            "messageStart" if stream.count == 1 => {}
            "contentBlockStart" if partial.is_none() && event["start"]["toolUse"].is_object() => {
                tool = Some(event["start"]["toolUse"].clone());
                partial = Some("tool");
            }
            "contentBlockDelta" => {
                let delta = &event["delta"];
                if let Some(value) = delta["text"].as_str()
                    && *partial.get_or_insert("text") == "text"
                {
                    forward_delta(updates, value)?;
                    text.push_str(value);
                } else if let Some(fragment) = delta["toolUse"]["input"].as_str()
                    && partial == Some("tool")
                {
                    text.push_str(fragment);
                } else if let Some(reasoning) = delta.get("reasoningContent")
                    && *partial.get_or_insert("thinking") == "thinking"
                {
                    if let Some(value) = reasoning["text"].as_str() {
                        text.push_str(value);
                    } else if let Some(value) = reasoning["signature"].as_str() {
                        signature.push_str(value);
                    } else {
                        return Err(incomplete_stream());
                    }
                } else {
                    return Err(incomplete_stream());
                }
            }
            "contentBlockStop" => {
                let block = match partial.take() {
                    Some("text") => json!({"text":text}),
                    Some("thinking") if !signature.is_empty() => {
                        json!({"reasoningContent":{"reasoningText":{"text":text,"signature":signature}}})
                    }
                    Some("tool") => {
                        let input: Value =
                            serde_json::from_str(if text.is_empty() { "{}" } else { &text })
                                .map_err(|_| incomplete_stream())?;
                        let mut call = tool.take().ok_or_else(incomplete_stream)?;
                        call["input"] = input;
                        json!({"toolUse":call})
                    }
                    _ => return Err(incomplete_stream()),
                };
                stream.blocks.push(block);
                text.clear();
                signature.clear();
            }
            "messageStop" if partial.is_none() && stream.tools.is_none() => {
                stream.tools = Some(match event["stopReason"].as_str() {
                    Some("tool_use") => true,
                    Some("end_turn" | "stop_sequence") => false,
                    _ => return Err(incomplete_stream()),
                });
            }
            "metadata" if stream.tools.is_some() => {
                stream.raw_usage = event["usage"].clone();
                return Ok(stream);
            }
            _ => return Err(incomplete_stream()),
        }
    }
}
