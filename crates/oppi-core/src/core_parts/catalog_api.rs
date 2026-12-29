//! API destinations come exclusively from the built-in catalog, including on resume.
use super::*;

pub(super) fn spec(
    config: &DirectModelProviderConfig,
) -> Result<(PiProvider, &'static ModelSpec), RuntimeError> {
    let bad = |message| {
        RuntimeError::new(
            "invalid_provider_config",
            RuntimeErrorCategory::InvalidRequest,
            message,
        )
    };
    let DirectModelProviderKind::Catalog(p) = config.kind else {
        return Err(bad("Expected a catalog provider."));
    };
    if config.base_url.is_some()
        || config
            .api_key_env
            .as_deref()
            .is_some_and(|k| !config.auth_source.is_environment() || !p.accepts_key(k))
    {
        return Err(bad(
            "Catalog providers use a fixed endpoint and key variable.",
        ));
    }
    let model = p
        .model(&config.model)
        .ok_or_else(|| bad("Unknown model for the selected provider. Choose one with /model."))?;
    if !model.available_to(&config.auth_source) {
        return Err(bad(
            "This model needs an account or cloud identity. Check /login and /model.",
        ));
    }
    Ok((p, model))
}

type RequestResult = Result<ureq::Response, ureq::Error>;

pub(super) fn send_google(
    provider: &OpenAiCompatibleModelProvider,
    body: &Value,
) -> Result<(String, RequestResult), RuntimeError> {
    let config = &provider.config;
    let agent = &provider.agent;
    let endpoint = cloud::google_url(None, &config.model)?;
    #[cfg(test)]
    let endpoint = accounts::fixture_url(&endpoint);
    let request = || {
        agent
            .post(&endpoint)
            .set("user-agent", concat!("OPPi/", env!("CARGO_PKG_VERSION")))
            .set("content-type", "application/json")
            .set("accept", "text/event-stream")
    };
    if config.auth_source.is_environment() || config.auth_source.is_saved_key() {
        let key = provider.api_key()?;
        return Ok((
            endpoint.clone(),
            request().set("x-goog-api-key", &key).send_json(body),
        ));
    }
    let route =
        accounts::cloud_route("google", &config.auth_source).map_err(accounts::auth_error)?;
    if !route.is_null() {
        provider
            .login
            .check(&route.to_string())
            .map_err(accounts::auth_error)?;
    }
    let project = cloud::project(|key| accounts::route_field(&route, key))?;
    let post = |key: &str| {
        request()
            .set("x-goog-user-project", &project)
            .set("authorization", &format!("Bearer {key}"))
    };
    let key = accounts::secret_at(config, &route, None, &provider.login)?;
    let result = match post(&key).send_json(body) {
        Err(ureq::Error::Status(401, _)) => post(&accounts::secret_at(
            config,
            &route,
            Some(&key),
            &provider.login,
        )?)
        .send_json(body),
        result => result,
    };
    Ok((endpoint, result))
}

pub(super) fn endpoint(
    p: PiProvider,
    model: &ModelSpec,
    id: &str,
    source: &AuthSource,
    env: impl Fn(&str) -> Option<String>,
) -> Result<String, RuntimeError> {
    if !model.available_to(source) {
        return Err(RuntimeError::new(
            "provider_account_required",
            RuntimeErrorCategory::InvalidRequest,
            "This model requires an account or cloud identity. Choose a compatible model with /model.",
        ));
    }
    match (
        p.id(),
        source.is_cloud() || matches!(source, AuthSource::Account(_)),
    ) {
        ("google-vertex", true) => cloud::vertex_url(model.api, id, env),
        _ => cloud::target(p, model, id, env),
    }
}

pub(super) fn send(
    agent: &ureq::Agent,
    config: &DirectModelProviderConfig,
    login: &accounts::LoginPin,
    session: &str,
    body: &Value,
    scope: Option<&std::sync::Weak<str>>,
) -> Result<(String, RequestResult), RuntimeError> {
    let (p, model) = spec(config)?;
    let account =
        config.auth_source.is_cloud() || matches!(config.auth_source, AuthSource::Account(_));
    let (key, route) = if config.auth_source.is_cloud() {
        let route =
            accounts::cloud_route(p.id(), &config.auth_source).map_err(accounts::auth_error)?;
        if !route.is_null() {
            login
                .check(&route.to_string())
                .map_err(accounts::auth_error)?;
        }
        if matches!(
            p.id(),
            "amazon-bedrock" | "bedrock-mantle" | "anthropic-aws"
        ) {
            let env = |key: &str| accounts::route_field(&route, key);
            return accounts::aws_request(
                agent,
                p.id(),
                &cloud::target(p, model, &config.model, env)?,
                Some(body),
                &config.auth_source,
                env,
            );
        }
        (accounts::secret_at(config, &route, None, login)?, route)
    } else if p.id() == "gitlab-duo" && config.auth_source == AuthSource::Bridge {
        (String::new(), Value::Null)
    } else {
        accounts::catalog_connection(p, &config.auth_source, config.api_key_env.as_deref(), login)
            .map_err(accounts::auth_error)?
    };
    let env = |key: &str| accounts::route_field(&route, key);
    let workspace = cloud::api_workspace(p.id(), &config.auth_source, env)?;
    let endpoint = endpoint(p, model, &config.model, &config.auth_source, env)?;
    let endpoint = if p.id() == "google-vertex" && body["stream"] == false {
        endpoint.replace(":streamRawPredict", ":rawPredict")
    } else {
        endpoint
    };
    #[cfg(test)]
    let endpoint = accounts::fixture_url(&endpoint);
    let deployment;
    let body = match p.id() {
        "azure" | "anthropic-foundry" => {
            deployment = cloud::azure_deployment(p.id(), body, env)?;
            &deployment
        }
        "gitlab-duo" => {
            let mut mapped = body.clone();
            mapped["model"] = json!(accounts::duo::model(&config.model));
            deployment = mapped;
            &deployment
        }
        _ => body,
    };
    let submit = |key: &str, renew: bool| -> Result<_, RuntimeError> {
        let (endpoint, http) = authorized(
            agent,
            p,
            model,
            session,
            key,
            endpoint.clone(),
            account || config.auth_source == AuthSource::Token,
        )?;
        let http = match p.id() {
            "gitlab-duo" => accounts::duo::authorize(config, http, key, renew, scope, login)?,
            "anthropic" | "anthropic-aws" => match workspace.as_deref() {
                Some(w) => http.set("anthropic-workspace-id", w),
                None => http,
            },
            "coreweave" => http.set("openai-project", &cloud::coreweave_project(env)?),
            _ => http,
        };
        let http = match model.api {
            ModelApi::Bedrock => http.set("accept", "application/vnd.amazon.eventstream"),
            _ if body["stream"] == true
                || matches!(model.api, ModelApi::Radius | ModelApi::Vertex) =>
            {
                http.set("accept", "text/event-stream")
            }
            _ => http,
        };
        Ok((endpoint, http.send_json(body)))
    };
    let (endpoint, result) = submit(&key, false)?;
    if p.id() == "gitlab-duo" && matches!(result, Err(ureq::Error::Status(401, _))) {
        return submit(&key, true);
    }
    if matches!(result, Err(ureq::Error::Status(401, _))) && account {
        if matches!(p.id(), "openrouter" | "otari")
            && let AuthSource::Account(name) = &config.auth_source
        {
            return Err(RuntimeError::new(
                "provider_auth_rejected",
                RuntimeErrorCategory::Provider,
                format!(
                    "{} rejected this grant. Reconnect using /login account {} {name} --force.",
                    p.spec().name,
                    p.id()
                ),
            ));
        }
        let renewed = accounts::secret_at(config, &route, Some(&key), login)?;
        return submit(&renewed, true);
    }
    Ok((endpoint, result))
}

fn authorized(
    agent: &ureq::Agent,
    p: PiProvider,
    model: &ModelSpec,
    session: &str,
    key: &str,
    endpoint: String,
    account: bool,
) -> Result<(String, ureq::Request), RuntimeError> {
    let mut http = agent
        .post(&endpoint)
        .set("content-type", "application/json")
        .set("user-agent", concat!("oppi/", env!("CARGO_PKG_VERSION")));
    if model.api == ModelApi::Messages && p.id() != "google-vertex" {
        let version = if matches!(p.id(), "anthropic-aws" | "anthropic-google") {
            cloud::WORKSPACE_VERSION
        } else {
            "2023-06-01"
        };
        http = http.set("anthropic-version", version);
    }
    if p.id() == "cline-pass" {
        http = http.set("X-Response-Format", "openai");
    }
    http = match (p.id(), model.api) {
        ("gitlab-duo", _) => http,
        _ if p.is_loopback() && key.is_empty() => http,
        ("cloudflare-ai-gateway", _) => http.set("cf-aig-authorization", &format!("Bearer {key}")),
        ("anthropic-aws" | "anthropic-google", _) => {
            http.set("authorization", &format!("Bearer {key}"))
        }
        ("anthropic" | "azure" | "anthropic-foundry" | "google-vertex", _) if account => {
            http.set("authorization", &format!("Bearer {key}"))
        }
        ("stencil", _) => http.set("authorization", &format!("Bearer {key}")).set(
            "x-stencil-client",
            concat!("oppi/", env!("CARGO_PKG_VERSION")),
        ),
        ("commandcode", _) => http.set("authorization", &format!("Bearer {key}")),
        ("azure", _) => http.set("api-key", key),
        ("snowflake", _) => http.set("authorization", &format!("Bearer {key}")).set(
            "X-Snowflake-Authorization-Token-Type",
            if account {
                "OAUTH"
            } else {
                "PROGRAMMATIC_ACCESS_TOKEN"
            },
        ),
        (_, ModelApi::Vertex) => http.set("x-goog-api-key", key),
        (_, ModelApi::Messages) => http.set("x-api-key", key),
        _ => http.set("authorization", &format!("Bearer {key}")),
    };
    let session_header = match p.id() {
        "commandcode" => Some("commandcode-session-id"),
        "litellm" => Some("x-litellm-session-id"),
        "sarvam" => Some("x-session-affinity"),
        "xai" => Some("x-grok-conv-id"),
        _ if p.is_opencode() => Some("x-opencode-session"),
        _ => None,
    };
    if let Some(header) = session_header {
        if session.is_empty() || !session.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(RuntimeError::new(
                "invalid_provider_session",
                RuntimeErrorCategory::InvalidRequest,
                "Invalid provider session ID.",
            ));
        }
        http = http.set(header, session);
    }
    if p.id() == "nvidia" {
        http = http.set("NVCF-POLL-SECONDS", "90");
    }
    Ok((endpoint, http))
}

pub(super) fn effort<'a>(
    model: &'a ModelSpec,
    config: &'a DirectModelProviderConfig,
) -> Option<&'a str> {
    let levels = &model.levels;
    let chosen = config
        .reasoning_effort
        .as_deref()
        .filter(|l| levels.iter().any(|v| v == l))
        .or_else(|| {
            levels
                .iter()
                .find(|l| l.as_str() == "medium")
                .map(String::as_str)
        })
        .or_else(|| levels.first().map(String::as_str))?;
    Some(model.map.get(chosen).map_or(chosen, String::as_str))
}

pub(super) fn chat_options(
    body: &mut Value,
    model: &ModelSpec,
    config: &DirectModelProviderConfig,
) {
    match config.kind.id() {
        "cline-pass" => body["model"] = json!(format!("cline-pass/{}", config.model)),
        "firepass" => {
            body["model"] = json!(format!(
                "accounts/fireworks/routers/{}",
                config.model.replace('.', "p")
            ))
        }
        _ => {}
    }
    if model.completion_limit
        && let Some(max) = config.max_output_tokens
    {
        body.as_object_mut().unwrap().remove("max_tokens");
        body["max_completion_tokens"] = json!(max);
    }
    if model.replay
        && let Some(messages) = body["messages"].as_array_mut()
    {
        for message in messages {
            if message["role"] == "assistant" && message["reasoning_content"].is_null() {
                message["reasoning_content"] = json!("");
            }
        }
    }
    body.as_object_mut().unwrap().remove("reasoning_effort");
    if model.levels == ["off"] {
        return;
    }
    let level = effort(model, config);
    let enabled = !matches!(level, None | Some("off" | "none"));
    let style = model.style.trim_end_matches("-toggle");
    match style {
        "openrouter" => {
            body["reasoning"] = if enabled {
                json!({"effort":level})
            } else {
                json!({"enabled":false})
            };
            return;
        }
        "deepseek" | "zai" => {
            body["thinking"] = json!({"type": if enabled { "enabled" } else { "disabled" }});
            if style == "zai" && enabled {
                body["thinking"]["clear_thinking"] = json!(false);
            }
        }
        "qwen" => body["enable_thinking"] = json!(enabled),
        "together" => body["reasoning"] = json!({"enabled":enabled}),
        _ => {}
    }
    if (enabled || level == Some("none")) && !model.style.ends_with("-toggle") {
        body["reasoning_effort"] = json!(level);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_and_routes_stay_with_the_selected_provider() {
        let agent = ureq::AgentBuilder::new().redirects(0).build();
        for p in PiProvider::all() {
            for (id, m) in p.models_for(&AuthSource::SavedKey) {
                let url = cloud::target(p, m, id, |name| match name {
                    "AZURE_OPENAI_BASE_URL"
                    | "ANTHROPIC_FOUNDRY_BASE_URL"
                    | "AZURE_OPENAI_API_VERSION"
                    | "OTARI_REGION"
                    | "MODAL_BASE_URL"
                    | "ALIBABA_PLAN_REGION" => None,
                    "AWS_REGION" => Some("eu-central-1".into()),
                    "ANTHROPIC_AWS_WORKSPACE_ID" => Some("wrkspc_01Fixture".into()),
                    _ => Some("fixture".into()),
                })
                .unwrap();
                assert!(
                    url.starts_with(if p.is_loopback() {
                        "http://127.0.0.1:"
                    } else {
                        "https://"
                    }) && !url.contains('{')
                );
                let (url, req) =
                    authorized(&agent, p, m, "thread-1", "fixture", url, false).unwrap();
                assert_eq!(
                    req.header("x-opencode-session"),
                    p.is_opencode().then_some("thread-1")
                );
                if p.id() == "gitlab-duo" {
                    assert!(
                        req.header("authorization").is_none() && req.header("x-api-key").is_none()
                    );
                } else if p.id() == "cloudflare-ai-gateway" {
                    assert_eq!(req.header("cf-aig-authorization"), Some("Bearer fixture"));
                    assert!(
                        req.header("authorization").is_none() && req.header("x-api-key").is_none()
                    );
                } else if p.id() == "azure" {
                    assert_eq!(req.header("api-key"), Some("fixture"));
                } else if m.api == ModelApi::Vertex {
                    assert_eq!(req.header("x-goog-api-key"), Some("fixture"));
                } else if matches!(
                    p.id(),
                    "snowflake" | "stencil" | "commandcode" | "anthropic-aws"
                ) {
                    assert_eq!(req.header("authorization"), Some("Bearer fixture"));
                    assert!(req.header("x-api-key").is_none());
                    assert_eq!(
                        req.header("commandcode-session-id"),
                        (p.id() == "commandcode").then_some("thread-1")
                    );
                    if p.id() == "stencil" {
                        assert!(
                            req.header("x-stencil-client")
                                .is_some_and(|s| s.starts_with("oppi/"))
                        );
                    }
                } else if m.api == ModelApi::Messages {
                    assert!(url.ends_with("/v1/messages"));
                    assert_eq!(req.header("x-api-key"), Some("fixture"));
                    assert_eq!(req.header("authorization"), None);
                } else {
                    assert_eq!(req.header("authorization"), Some("Bearer fixture"));
                    assert_eq!(req.header("x-api-key"), None);
                }
            }
        }
        let p = PiProvider::find("opencode-go").unwrap();
        let m = p.model("gpt-6-luna").unwrap();
        let (url, req) = authorized(
            &agent,
            p,
            m,
            "thread-2",
            "fixture",
            cloud::target(p, m, "gpt-6-luna", cloud::setting).unwrap(),
            false,
        )
        .unwrap();
        assert_eq!(url, "https://opencode.ai/inference/go/openai/v1/responses");
        assert!(req.header("user-agent").unwrap().starts_with("oppi/"));
        assert!(authorized(&agent, p, m, "a\nb", "fixture", url, false).is_err());
    }
    fn config(provider: &str, model: &str, effort: &str) -> DirectModelProviderConfig {
        serde_json::from_value(
            json!({"kind":provider, "model":model, "stream":true, "reasoningEffort":effort}),
        )
        .unwrap()
    }

    #[test]
    fn catalog_requests_cannot_redirect_a_key_or_borrow_codex_modes() {
        for (field, value) in [
            ("baseUrl", "https://invalid.invalid"),
            ("apiKeyEnv", "OPENAI_API_KEY"),
            ("model", "unknown"),
        ] {
            let mut input = json!({"kind":"opencode-go","model":"gpt-6-luna"});
            input[field] = json!(value);
            let config = serde_json::from_value(input).unwrap();
            assert!(model_provider(Some(config), vec![], vec![], None).is_err());
        }
        let mut go = config("opencode-go", "gpt-6-luna", "persistent");
        assert!(model_provider(Some(go.clone()), vec![], vec![], None).is_err());
        go.reasoning_effort = Some("high".into());
        go.fast_mode = true;
        assert!(model_provider(Some(go), vec![], vec![], None).is_err());
        let provider =
            OpenAiResponsesModelProvider::new(config("opencode-go", "gpt-6-luna", "off"), vec![]);
        let body = provider.request_body(&ModelRequest {
            images: Default::default(),
            thread_id: "thread-1".into(),
            turn_id: "turn-1".into(),
            history: vec![],
            input: "hi".into(),
            continuation: 0,
        });
        assert_eq!(body["reasoning"]["effort"], "none");
        assert_eq!(body["store"], false);
        assert!(body.get("service_tier").is_none());
        assert!(body.get("text").is_none());
        assert!(uses_responses(&provider.config));
        assert!(!uses_responses(&config(
            "opencode",
            "deepseek-v4-pro",
            "high"
        )));
    }

    #[test]
    fn chat_effort_follows_the_catalog_and_tool_replay_keeps_reasoning_private() {
        let mut deepseek =
            OpenAiCompatibleModelProvider::new(config("deepseek", "deepseek-flash", "max"), vec![]);
        let body = deepseek.request_body(true);
        assert_eq!(body["reasoning_effort"], "max");
        assert_eq!(body["thinking"]["type"], "enabled");
        deepseek.config.reasoning_effort = Some("off".into());
        let body = deepseek.request_body(true);
        assert_eq!(body["thinking"]["type"], "disabled");
        assert!(body.get("reasoning_effort").is_none());
        let router = OpenAiCompatibleModelProvider::new(
            config("openrouter", "openai/gpt-6-luna", "high"),
            vec![],
        );
        assert_eq!(router.request_body(true)["reasoning"]["effort"], "high");
        let echo = ToolDefinition {
            name: "echo".into(),
            ..Default::default()
        };
        let tools = BTreeMap::from([("echo".to_owned(), echo)]);
        let stream = [
            json!({"choices":[{"delta":{"reasoning_content":"hidden"}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"id":"call","function":{"name":"echo","arguments":"{}"}}]}}]}),
            json!({"choices":[{"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":120,"completion_tokens":8,"prompt_cache_hit_tokens":20}})
        ].iter().map(|v|format!("data: {v}\n\n")).collect::<String>();
        let (step, replay, _, usage) =
            parse_openai_compatible_stream(stream.as_bytes(), &tools, None, true).unwrap();
        assert_eq!(replay["reasoning_content"], "hidden");
        assert!(step.assistant_deltas.is_empty());
        assert_eq!(usage.unwrap().cached, Some(20));
        assert_eq!(usage.unwrap().total(), Some(128));
        let (_, replay, _, _) =
            parse_openai_compatible_stream(stream.as_bytes(), &tools, None, false).unwrap();
        assert!(replay.get("reasoning_content").is_none());
    }
}
