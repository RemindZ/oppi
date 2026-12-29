//! Model discovery is metadata only. The local catalog owns the destination, billing and wire format.
use super::*;

pub fn supports_model_list(kind: DirectModelProviderKind) -> bool {
    kind == DirectModelProviderKind::Google
        || matches!(kind, DirectModelProviderKind::Catalog(p) if p.spec().discovery || p.spec().refresh)
}

fn models_endpoint(
    kind: DirectModelProviderKind,
    env: impl Fn(&str) -> Option<String>,
) -> Result<String, RuntimeError> {
    let DirectModelProviderKind::Catalog(p) = kind else {
        return Ok(format!("{GEMINI_BASE_URL}/models?pageSize=1000"));
    };
    let spec = p.spec();
    let base = cloud::api_base(p, &spec.models[&spec.initial], &env)?;
    Ok(match p.id() {
        "anthropic" | "anthropic-aws" | "anthropic-google" => format!("{base}/v1/models?limit=1000"),
        "azure" => format!("{}/openai/v1/models", cloud::azure_origin(env)?),
        "bedrock-mantle" => format!(
            "https://bedrock-mantle.{}.api.aws/v1/models",
            cloud::region(env)?
        ),
        "cline-pass" => format!("{base}/ai/cline/recommended-models"),
        "commandcode" => format!("{base}/v1/models"),
        "fireworks" => "https://api.fireworks.ai/v1/accounts/fireworks/models?filter=supports_serverless%3Dtrue&pageSize=200".into(),
        "fireworks-nexus" => "https://api.fireworks.ai/v1/serverless/models".into(),
        "radius" => format!("{base}/config"),
        "zenmux" => "https://zenmux.ai/api/v1/models".into(),
        "opencode" => "https://opencode.ai/inference/v1/models".into(),
        "opencode-go" => "https://opencode.ai/inference/go/v1/models".into(),
        "openrouter" => format!("{base}/models/user"),
        _ => format!("{base}/models"),
    })
}

pub fn provider_models(
    kind: DirectModelProviderKind,
    source: &AuthSource,
    requested: Option<&str>,
    timeout: Duration,
) -> Result<Vec<ModelRef>, String> {
    if !supports_model_list(kind) {
        return Err("This connection uses the bundled model list.".into());
    }
    validate_source(kind, source)?;
    if requested.is_some() && !source.is_environment() {
        return Err("Choose one credential source for model discovery.".into());
    }
    let id = kind.id();
    let login = LoginPin::default();
    let (mut key, route) = if source.is_cloud() {
        (String::new(), cloud_route(id, source)?)
    } else if let DirectModelProviderKind::Catalog(p) = kind {
        catalog_connection(p, source, requested, &login)?
    } else if source.is_environment() {
        let name = requested.unwrap_or_else(|| gemini_api_key_env());
        if !GEMINI_KEY_NAMES.contains(&name) {
            return Err("Use GEMINI_API_KEY or GOOGLE_API_KEY.".into());
        }
        let key = cloud::setting(name)
            .filter(|s| key_valid(s))
            .ok_or_else(|| format!("Set {name} to the Gemini API key."))?;
        (key, Value::Null)
    } else {
        (resolve(kind, source, None, &login)?, Value::Null)
    };
    let env = |name: &str| route_field(&route, name);
    let workspace = cloud::api_workspace(id, source, env).map_err(|e| e.message)?;
    let endpoint = models_endpoint(kind, env).map_err(|e| e.message)?;
    let agent = ureq::AgentBuilder::new()
        .timeout(timeout)
        .redirects(0)
        .build();
    let mut rejected = String::new();
    let signed = source.is_cloud() && matches!(id, "bedrock-mantle" | "anthropic-aws");
    if source.is_cloud() && !signed {
        key = workload::access(id, &route, None)?;
    }
    let started = std::time::Instant::now();
    let mut budget = 4 * 1024 * 1024;
    let mut combined = Vec::new();
    let mut cursors = BTreeSet::new();
    let mut next: Option<(&str, String)> = None;
    let data = loop {
        let mut page = url::Url::parse(&endpoint).map_err(|_| "Invalid model list endpoint.")?;
        if let Some((name, value)) = &next {
            page.query_pairs_mut().append_pair(name, value);
        }
        let endpoint = page.as_str();
        let result = if signed {
            workload::aws_request(&agent, id, endpoint, None, source, env)
                .map_err(|e| e.message)?
                .1
        } else {
            #[cfg(test)]
            let endpoint = &fixture_url(endpoint);
            let mut get = agent
                .get(endpoint)
                .set("accept", "application/json")
                .set("user-agent", concat!("oppi/", env!("CARGO_PKG_VERSION")));
            let api_key = source.is_environment() || source.is_saved_key();
            if let Some(workspace) = &workspace {
                get = get.set("anthropic-workspace-id", workspace);
            }
            get = match id {
                "anthropic" => get.set("anthropic-version", "2023-06-01"),
                "anthropic-google" | "anthropic-aws" => {
                    get.set("anthropic-version", cloud::WORKSPACE_VERSION)
                }
                "google" if !api_key => get.set(
                    "x-goog-user-project",
                    &cloud::project(env).map_err(|e| e.message)?,
                ),
                "coreweave" => get.set(
                    "openai-project",
                    &cloud::coreweave_project(env).map_err(|e| e.message)?,
                ),
                "stencil" => get.set(
                    "x-stencil-client",
                    concat!("oppi/", env!("CARGO_PKG_VERSION")),
                ),
                _ => get,
            };
            let remaining = timeout
                .checked_sub(started.elapsed())
                .ok_or("Model discovery timed out.")?;
            get = get.timeout(remaining);
            let request = |access: &str| match id {
                "vercel-ai-gateway" | "cline-pass" => get.clone(),
                _ if access.is_empty() => get.clone(),
                "google" if api_key => get.clone().set("x-goog-api-key", access),
                "anthropic" if api_key => get.clone().set("x-api-key", access),
                "azure" if api_key => get.clone().set("api-key", access),
                _ => get
                    .clone()
                    .set("authorization", &format!("Bearer {access}")),
            };

            let renewable = source.is_cloud()
                || (matches!(source, AuthSource::Account(_))
                    && !matches!(id, "openrouter" | "otari"));
            match request(&key).call() {
                Err(ureq::Error::Status(401, _)) if renewable && rejected.is_empty() => {
                    rejected = key;
                    key = if source.is_cloud() {
                        workload::access(id, &route, Some(&rejected))?
                    } else {
                        resolve(kind, source, Some(&rejected), &login)?
                    };
                    request(&key).call()
                }
                result => result,
            }
        };
        let res = result.map_err(|e| match e {
            ureq::Error::Status(n, _) => format!("Model list returned HTTP {n}. Check /login."),
            _ => "Could not reach the model server.".into(),
        })?;
        if res.status() != 200 {
            return Err("Model discovery requires a direct response.".into());
        }
        let mut bytes = vec![];
        res.into_reader()
            .take(budget + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read the model list.")?;
        budget = budget
            .checked_sub(bytes.len() as u64)
            .ok_or("The model list exceeds 4 MiB.")?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid model list.")?;
        let cursor = match id {
            "anthropic" | "anthropic-aws" | "anthropic-google" if data["has_more"] == true => {
                Some((
                    "after_id",
                    data["last_id"]
                        .as_str()
                        .filter(|v| !v.is_empty())
                        .ok_or("Missing model cursor.")?,
                ))
            }
            "google" | "fireworks" => data["nextPageToken"]
                .as_str()
                .filter(|v| !v.is_empty())
                .map(|v| ("pageToken", v)),
            _ => None,
        };
        if next.is_none() && cursor.is_none() {
            break data;
        }
        let rows = model_rows(&data, 4).ok_or("Missing model list.")?;
        if combined.len() + rows.len() > 4096 {
            return Err("The model list exceeds 4,096 entries.".into());
        }
        combined.extend_from_slice(rows);
        let Some((name, value)) = cursor else {
            break Value::Array(combined);
        };
        // Opaque cursors are query parameters on the original endpoint, never provider-supplied URLs.
        if value.len() > 4096
            || value.chars().any(char::is_control)
            || reflects_credential(value, &[&key, &rejected])
            || cursors.len() >= 31
            || !cursors.insert(value.to_owned())
        {
            return Err("Invalid or repeated model cursor.".into());
        }
        next = Some((name, value.to_owned()));
    };
    parse_models(kind, source, &data, [&key, &rejected])
}

fn model_rows(data: &Value, depth: u8) -> Option<&[Value]> {
    if let Some(rows) = data.as_array() {
        return Some(rows);
    }
    let depth = depth.checked_sub(1)?;
    ["data", "models", "items", "result"]
        .iter()
        .find_map(|k| model_rows(data.get(*k)?, depth))
}

fn parse_models(
    kind: DirectModelProviderKind,
    source: &AuthSource,
    data: &Value,
    secrets: [&str; 2],
) -> Result<Vec<ModelRef>, String> {
    let provider = kind.id();
    let sharing = provider == "openai" && matches!(source, AuthSource::Account(_));
    let data = if sharing {
        &data["models"]
    } else if provider == "cline-pass" {
        &data["clinePass"]
    } else {
        data
    };
    let rows = model_rows(data, 4).ok_or("Missing model list.")?;
    let mut models = Vec::new();
    let mut seen = BTreeSet::new();
    if rows.len() > 4096 {
        return Err("The model list exceeds 4,096 entries.".into());
    }
    for row in rows {
        if (sharing && row["visibility"] != "list")
            || (provider == "bedrock-mantle" && row.get("status").is_some_and(|s| s != "available"))
            || (provider == "fireworks-nexus"
                && (row["serverless_mode"]
                    .as_str()
                    .is_some_and(|s| s.ends_with("spot"))
                    || row["service_tier"] == "priority"))
            || row["disabled"] == true
            || row["supports_tools"] == false
            || row["output_modalities"]
                .as_array()
                .is_some_and(|a| !a.iter().any(|x| x == "text"))
            || row["enabled"] == false
            || row["capabilities"]["tools"] == false
            || row["architecture"]["output_modalities"]
                .as_array()
                .is_some_and(|a| !a.is_empty() && !a.iter().any(|x| x == "text"))
            || row["supported_parameters"]
                .as_array()
                .is_some_and(|a| !a.is_empty() && !a.iter().any(|x| x == "tools"))
            || row["supportedGenerationMethods"]
                .as_array()
                .is_some_and(|a| !a.iter().any(|x| x == "generateContent"))
        {
            continue;
        }
        let raw = match provider {
            "google" => row["name"].as_str().and_then(|s| s.strip_prefix("models/")),
            "cline-pass" => row["id"]
                .as_str()
                .and_then(|s| s.strip_prefix("cline-pass/")),
            "fireworks" => row["name"].as_str(),
            "fireworks-nexus" => row["usage_identifier"]
                .as_str()
                .or_else(|| row["id"].as_str()),
            _ if sharing => row["slug"].as_str(),
            _ => row["id"].as_str(),
        };
        let Some(id) = raw else { continue };
        let Some(spec) = kind.catalog_model(id) else {
            continue;
        };
        if !spec.available_to(source) || reflects_credential(id, &secrets) || !seen.insert(id) {
            continue;
        }
        let name = row["display_name"]
            .as_str()
            .or_else(|| row["displayName"].as_str())
            .or_else(|| {
                if provider == "radius" {
                    row["name"].as_str()
                } else {
                    None
                }
            })
            .filter(|s| !reflects_credential(s, &secrets) && oppi_protocol::safe_model_label(s))
            .unwrap_or(id);
        let context_window = [
            &row["context_length"],
            &row["max_model_len"],
            &row["context_window"],
            &row["contextWindow"],
            &row["max_input_tokens"],
            &row["inputTokenLimit"],
            &row["limit"]["context"],
        ]
        .into_iter()
        .filter_map(Value::as_u64)
        .find(|n| (1..=1_000_000_000).contains(n))
        .or_else(|| (spec.context > 0).then_some(spec.context));
        models.push(ModelRef {
            id: id.into(),
            provider: provider.into(),
            display_name: name.into(),
            context_window,
            role: None,
        });
    }
    if models.is_empty() {
        return Err(
            "No compatible models listed. Check the selected connection and model access.".into(),
        );
    }
    if let DirectModelProviderKind::Catalog(p) = kind
        && matches!(
            provider,
            "anthropic" | "anthropic-aws" | "anthropic-google" | "fireworks-nexus"
        )
    {
        models.sort_by_key(|m| m.id != p.spec().initial);
    }
    Ok(models)
}
