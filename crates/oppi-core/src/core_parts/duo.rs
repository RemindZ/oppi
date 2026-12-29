//! GitLab's private access token must never reach the model gateway.
use super::*;

struct Access {
    identity: ring::digest::Digest,
    expires: Instant,
    grant: GatewayToken,
}

fn error(message: &str) -> RuntimeError {
    RuntimeError::new(
        "provider_auth_rejected",
        RuntimeErrorCategory::Provider,
        message,
    )
}

pub fn model(id: &str) -> &str {
    match id {
        "duo-chat-opus-4-6" => "claude-opus-4-6",
        "duo-chat-sonnet-4-6" => "claude-sonnet-4-6",
        "duo-chat-opus-4-5" => "claude-opus-4-5-20251101",
        "duo-chat-sonnet-4-5" => "claude-sonnet-4-5-20250929",
        "duo-chat-haiku-4-5" => "claude-haiku-4-5-20251001",
        "duo-chat-gpt-5-1" => "gpt-5.1-2025-11-13",
        "duo-chat-gpt-5-2" => "gpt-5.2-2025-12-11",
        "duo-chat-gpt-5-mini" => "gpt-5-mini-2025-08-07",
        "duo-chat-gpt-5-codex" => "gpt-5-codex",
        "duo-chat-gpt-5-2-codex" => "gpt-5.2-codex",
        _ => id,
    }
}

struct GatewayToken {
    token: String,
    headers: Vec<(String, String)>,
}

impl GatewayToken {
    fn parse(grant: Value) -> Result<Self, RuntimeError> {
        let invalid = || error("Invalid GitLab Duo direct-access grant.");
        let token = grant["token"]
            .as_str()
            .filter(|s| key_valid(s))
            .ok_or_else(invalid)?;
        let mut headers = vec![];
        for (name, value) in grant["headers"].as_object().ok_or_else(invalid)? {
            let name = name.to_ascii_lowercase();
            if !name.starts_with("x-gitlab-")
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                continue;
            }
            let value = value
                .as_str()
                .filter(|s| s.len() <= 8192 && s.bytes().all(|b| b == b' ' || b.is_ascii_graphic()))
                .ok_or_else(invalid)?;
            headers.push((name, value.to_owned()));
        }
        Ok(Self {
            token: token.to_owned(),
            headers,
        })
    }

    fn apply(&self, request: ureq::Request) -> ureq::Request {
        let mut request = request.set("authorization", &format!("Bearer {}", self.token));
        for (name, value) in &self.headers {
            request = request.set(name, value);
        }
        request
    }
}

pub(in super::super) fn authorize(
    config: &DirectModelProviderConfig,
    request: ureq::Request,
    key: &str,
    renew: bool,
    scope: Option<&std::sync::Weak<str>>,
    login: &LoginPin,
) -> Result<ureq::Request, RuntimeError> {
    let body = json!({"feature_flags":{"DuoAgentPlatformNext":true}});
    if config.auth_source == AuthSource::Bridge {
        // glab can change accounts between turns. Never reuse another account's grant.
        let grant = bridge::gitlab_grant(scope, &body).map_err(auth_error)?;
        return Ok(GatewayToken::parse(grant)?.apply(request));
    }
    static CACHE: Mutex<Option<Access>> = Mutex::new(None);
    let digest = |s: &str| ring::digest::digest(&ring::digest::SHA256, s.as_bytes());
    let mut cache = CACHE
        .lock()
        .map_err(|_| error("GitLab Duo credential cache unavailable."))?;
    if renew
        || !cache.as_ref().is_some_and(|entry| {
            entry.identity.as_ref() == digest(key).as_ref() && entry.expires > Instant::now()
        })
    {
        let get = |key: &str| {
            flows::http(
                "POST",
                "https://gitlab.com/api/v4/ai/third_party_agents/direct_access",
            )
            .set("authorization", &format!("Bearer {key}"))
            .send_json(&body)
        };
        let refreshed;
        let (key, response) = match get(key) {
            Err(ureq::Error::Status(401, _))
                if matches!(config.auth_source, AuthSource::Account(_)) =>
            {
                refreshed = secret_at(config, &Value::Null, Some(key), login)?;
                (refreshed.as_str(), get(&refreshed))
            }
            result => (key, result),
        };
        let grant = flows::response(response).map_err(|_| error(
            "GitLab Duo authorization failed. Check the token scope, subscription and organization permissions."
        ))?;
        *cache = Some(Access {
            identity: digest(key),
            expires: Instant::now() + Duration::from_secs(25 * 60),
            grant: GatewayToken::parse(grant)?,
        });
    }
    Ok(cache.as_ref().unwrap().grant.apply(request))
}
