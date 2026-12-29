use super::*;

pub(crate) fn validate_input_images(
    images: &[InputImage],
    provider: Option<&DirectModelProviderConfig>,
) -> Result<(), RuntimeError> {
    let invalid = |message| {
        RuntimeError::new(
            "invalid_image",
            RuntimeErrorCategory::InvalidRequest,
            message,
        )
    };
    if images.len() > MAX_INPUT_IMAGES {
        return Err(invalid("Too many image attachments."));
    }
    if !images.is_empty()
        && let Some(config) = provider
        && !config.auth_source.supports_image_input(config.kind.id())
    {
        return Err(invalid(
            "This subscription bridge only accepts text. Remove the images or choose another connection.",
        ));
    }
    for image in images {
        let p = &image.preview;
        if p.name.trim().is_empty()
            || p.name.chars().count() > 128
            || p.name.contains(['/', '\\', ':'])
            || p.name.chars().any(char::is_control)
            || !(1..=16_384).contains(&p.width)
            || !(1..=16_384).contains(&p.height)
            || !(1..=THUMBNAIL_EDGE).contains(&p.thumb_width)
            || !(1..=THUMBNAIL_EDGE).contains(&p.thumb_height)
            || p.rgb.len() != (p.thumb_width * p.thumb_height * 4) as usize
            || !STANDARD
                .decode(&p.rgb)
                .is_ok_and(|v| v.len() == (p.thumb_width * p.thumb_height * 3) as usize)
        {
            return Err(invalid("Invalid image preview."));
        }
        let signature: &[u8] = match image.mime_type.as_str() {
            "image/png" => b"\x89PNG\r\n\x1a\n",
            "image/jpeg" => b"\xff\xd8\xff",
            _ => return Err(invalid("Expected a PNG or JPEG attachment.")),
        };
        if image.data.len() > MAX_IMAGE_BYTES.div_ceil(3) * 4
            || !STANDARD
                .decode(&image.data)
                .is_ok_and(|v| v.len() <= MAX_IMAGE_BYTES && v.starts_with(signature))
        {
            return Err(invalid("Image data is invalid or exceeds 4 MiB."));
        }
    }
    Ok(())
}

impl ModelRequest {
    // Seed once, so model continuations keep the images and later user turns do not resend them.
    pub(super) fn seed(&self, messages: &mut Vec<Value>, api: ModelApi) {
        let mut current = false;
        for message in &self.history {
            if message.content.trim().is_empty() {
                continue;
            }
            if message.role == ProviderMessageRole::User
                && !current
                && message.turn_id.as_deref() == Some(&self.turn_id)
            {
                messages.push(user_message(&message.content, &self.images, api));
                current = true;
            } else if api != ModelApi::Responses {
                messages.push(json!({"role":message.role.as_str(), "content":message.content}));
            } else {
                match message.role {
                    ProviderMessageRole::User => {
                        messages.push(codex_user_message(&message.content))
                    }
                    ProviderMessageRole::Assistant => {
                        messages.push(codex_assistant_message(&message.content))
                    }
                    ProviderMessageRole::System => {}
                }
            }
        }
        if !current {
            messages.push(user_message(&self.input, &self.images, api));
        }
    }
}

fn user_message(text: &str, images: &[InputImage], api: ModelApi) -> Value {
    if images.is_empty() {
        return if api == ModelApi::Responses {
            codex_user_message(text)
        } else {
            json!({"role":"user","content":text})
        };
    }
    let mut content = vec![match api {
        ModelApi::Vertex | ModelApi::Bedrock => json!({"text":text}),
        ModelApi::Responses => json!({"type":"input_text","text":text}),
        _ => json!({"type":"text","text":text}),
    }];
    for image in images {
        let mime = &image.mime_type;
        let data = &image.data;
        let url = || format!("data:{mime};base64,{data}");
        content.push(match api {
            ModelApi::Responses => json!({"type":"input_image","image_url":url()}),
            ModelApi::Chat => json!({"type":"image_url","image_url":{"url":url()}}),
            ModelApi::Messages => json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}}),
            ModelApi::Vertex => json!({"inlineData":{"mimeType":mime,"data":data}}),
            ModelApi::Bedrock => json!({"image":{"format":mime.trim_start_matches("image/"),"source":{"bytes":data}}}),
            ModelApi::Radius => json!({"type":"image","mimeType":mime,"data":data}),
        });
    }
    json!({"role":"user","content":content})
}

// Disk snapshots may outlive the session. Keep tool results and signed assistant blocks intact.
pub(super) fn replay_message(message: &Value) -> Value {
    if message["role"] == "user"
        && let Some(parts) = message["content"].as_array()
        && parts.iter().any(is_image)
    {
        let text: Vec<_> = parts.iter().filter(|b| !is_image(b)).collect();
        return json!({"role":"user","content":text});
    }
    message.clone()
}

fn is_image(part: &Value) -> bool {
    matches!(
        part["type"].as_str(),
        Some("image" | "image_url" | "input_image")
    ) || part.get("image").is_some()
        || part.get("inlineData").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> InputImage {
        InputImage {
            data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=".into(),
            mime_type: "image/png".into(),
            preview: ImagePreview {name:"card.png".into(),width:1,height:1,thumb_width:1,thumb_height:1,rgb: "AAAA".into()}
        }
    }

    #[test]
    fn wire_formats_send_bytes_once_and_disk_replay_retains_only_the_text() {
        let pic = image();
        let request = ModelRequest {
            images: vec![pic.clone()].into(),
            input: "question".into(),
            thread_id: "t".into(),
            turn_id: "now".into(),
            continuation: 0,
            history: ["before", "now", "now"]
                .into_iter()
                .zip(["history", "question", "steer"])
                .map(|(id, text)| ProviderHistoryMessage {
                    role: ProviderMessageRole::User,
                    content: text.into(),
                    turn_id: Some(id.into()),
                })
                .collect(),
        };
        assert!(!format!("{request:?}").contains(&pic.data));
        for (api, path) in [
            (ModelApi::Responses, "/image_url"),
            (ModelApi::Chat, "/image_url/url"),
            (ModelApi::Messages, "/source/data"),
            (ModelApi::Vertex, "/inlineData/data"),
            (ModelApi::Bedrock, "/image/source/bytes"),
            (ModelApi::Radius, "/data"),
        ] {
            let mut messages = Vec::new();
            request.seed(&mut messages, api);
            assert_eq!(messages.len(), 3);
            assert_eq!(messages[1]["content"][0]["text"], "question");
            let data = messages[1]["content"][1]
                .pointer(path)
                .unwrap()
                .as_str()
                .unwrap();
            assert!(data.ends_with(&pic.data));
            let wire = serde_json::to_string(&messages).unwrap();
            assert_eq!(wire.matches(&pic.data).count(), 1);
            assert!(!wire.contains("card.png"));
            let replay = replay_message(&messages[1]);
            assert_eq!(replay["content"].as_array().unwrap().len(), 1);
            assert_eq!(replay["content"][0]["text"], "question");
            assert!(!replay.to_string().contains(&pic.data));
        }
        let signed =
            json!({"role":"assistant","content":[{"type":"thinking","signature":"original"}]});
        assert_eq!(replay_message(&signed), signed);
    }

    #[test]
    fn invalid_or_unsupported_images_fail_before_a_turn_is_logged() {
        let pic = image();
        assert!(validate_input_images(std::slice::from_ref(&pic), None).is_ok());
        assert!(validate_input_images(&vec![pic.clone(); MAX_INPUT_IMAGES + 1], None).is_err());
        let google: DirectModelProviderConfig =
            serde_json::from_value(json!({"kind":"google","model":"test","authSource":"bridge"}))
                .unwrap();
        assert!(validate_input_images(std::slice::from_ref(&pic), Some(&google)).is_err());
        let mut invalid = pic.clone();
        invalid.data = "https://invalid.example".into();
        assert!(validate_input_images(&[invalid], None).is_err());
        let mut invalid = pic.clone();
        invalid.preview.name = "../other.png".into();
        assert!(validate_input_images(&[invalid], None).is_err());
        let mut invalid = pic.clone();
        invalid.preview.thumb_width = u32::MAX;
        assert!(validate_input_images(&[invalid], None).is_err());
        let mut invalid = pic;
        invalid.preview.rgb = "iVBORw0KGgo=".into();
        assert!(validate_input_images(&[invalid], None).is_err());
    }
}
