//! Resolve host and path components locally. A model, transcript or RPC client cannot supply an origin.
use super::*;

#[cfg(test)]
thread_local! {pub(super) static ENV:std::cell::RefCell<BTreeMap<String,String>>=Default::default();}

pub(super) fn setting(key: &str) -> Option<String> {
    #[cfg(test)]
    return ENV.with(|e| e.borrow().get(key).cloned());
    #[cfg(not(test))]
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn invalid(name: &str) -> RuntimeError {
    RuntimeError::new(
        "invalid_cloud_setting",
        RuntimeErrorCategory::InvalidRequest,
        format!("Set a valid {name} in your environment. No request was sent."),
    )
}

pub(super) fn simple(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(super) fn host(value: &str, suffixes: &[&str]) -> Option<String> {
    let u = url::Url::parse(value).ok()?;
    let host = u.host_str()?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || u.fragment().is_some()
        || u.query().is_some()
        || !matches!(
            u.path().trim_end_matches('/'),
            "" | "/openai" | "/openai/v1" | "/openai/v1/responses"
        )
        || !suffixes.iter().any(|suffix| {
            host.strip_suffix(suffix)
                .is_some_and(|s| s.split('.').all(simple))
        })
    {
        return None;
    }
    Some(format!("https://{host}"))
}

pub(super) fn snowflake(account: &str) -> Result<String, RuntimeError> {
    let url = if account.starts_with("https://") {
        account.to_string()
    } else {
        format!("https://{account}.snowflakecomputing.com")
    };
    host(&url, &[".snowflakecomputing.com"]).ok_or_else(|| invalid("SNOWFLAKE_ACCOUNT"))
}

pub(super) fn region(env: impl Fn(&str) -> Option<String>) -> Result<String, RuntimeError> {
    env("AWS_REGION")
        .or_else(|| env("AWS_DEFAULT_REGION"))
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 40
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        .ok_or_else(|| invalid("AWS_REGION"))
}
pub(super) fn workspace(
    id: &str,
    env: impl Fn(&str) -> Option<String>,
) -> Result<String, RuntimeError> {
    let field = match id {
        "anthropic" => "ANTHROPIC_WORKSPACE_ID",
        "anthropic-google" => "ANTHROPIC_GOOGLE_CLOUD_WORKSPACE_ID",
        "anthropic-aws" => "ANTHROPIC_AWS_WORKSPACE_ID",
        _ => return Err(invalid("workspace")),
    };
    env(field)
        .filter(|s| accounts::valid_workspace_id(s))
        .ok_or_else(|| invalid(field))
}

// Console account tokens are already scoped. An organization-wide API key must name its workspace.
pub(super) fn api_workspace(
    id: &str,
    source: &AuthSource,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Option<String>, RuntimeError> {
    match id {
        "anthropic-aws" => workspace(id, env).map(Some),
        "anthropic"
            if (source.is_environment() || source.is_saved_key())
                && env("ANTHROPIC_WORKSPACE_ID").is_some() =>
        {
            workspace(id, env).map(Some)
        }
        _ => Ok(None),
    }
}

pub(super) const WORKSPACE_VERSION: &str = "2026-10-21";

pub(super) fn entra_scope(provider: &str) -> &'static str {
    if provider == "anthropic-foundry" {
        "https://ai.azure.com/.default"
    } else {
        "https://cognitiveservices.azure.com/.default"
    }
}

pub(super) fn deployment_map(provider: &str) -> &'static str {
    if provider == "anthropic-foundry" {
        "ANTHROPIC_FOUNDRY_DEPLOYMENT_NAME_MAP"
    } else {
        "AZURE_OPENAI_DEPLOYMENT_NAME_MAP"
    }
}

fn foundry_origin(env: impl Fn(&str) -> Option<String>) -> Result<String, RuntimeError> {
    let name = if let Some(value) = env("ANTHROPIC_FOUNDRY_BASE_URL") {
        let endpoint = value.trim_end_matches('/');
        endpoint
            .strip_suffix("/anthropic")
            .unwrap_or(endpoint)
            .strip_prefix("https://")
            .and_then(|host| host.strip_suffix(".services.ai.azure.com"))
            .ok_or_else(|| invalid("ANTHROPIC_FOUNDRY_BASE_URL"))?
            .to_owned()
    } else {
        env("ANTHROPIC_FOUNDRY_RESOURCE").ok_or_else(|| invalid("ANTHROPIC_FOUNDRY_RESOURCE"))?
    };
    if !simple(&name)
        || name.contains('_')
        || name.starts_with('-')
        || name.ends_with('-')
        || name.len() > 63
    {
        return Err(invalid("ANTHROPIC_FOUNDRY_RESOURCE"));
    }
    Ok(format!("https://{name}.services.ai.azure.com"))
}

pub(super) fn azure_origin(env: impl Fn(&str) -> Option<String>) -> Result<String, RuntimeError> {
    if let Some(value) = env("AZURE_OPENAI_BASE_URL") {
        host(
            &value,
            &[
                ".openai.azure.com",
                ".cognitiveservices.azure.com",
                ".ai.azure.com",
            ],
        )
        .ok_or_else(|| invalid("AZURE_OPENAI_BASE_URL"))
    } else {
        let name = env("AZURE_OPENAI_RESOURCE_NAME")
            .filter(|s| simple(s))
            .ok_or_else(|| invalid("AZURE_OPENAI_RESOURCE_NAME"))?;
        Ok(format!("https://{name}.openai.azure.com"))
    }
}

// OAuth credentials stay bound to the tenant or billing project selected at login.
pub(super) fn claude_project(env: impl Fn(&str) -> Option<String>) -> Result<String, RuntimeError> {
    env("ANTHROPIC_GOOGLE_CLOUD_PROJECT")
        .filter(|s| simple(s) && !oppi_protocol::contains_provider_credential(s))
        .ok_or_else(|| invalid("ANTHROPIC_GOOGLE_CLOUD_PROJECT"))
}

pub(super) fn project(env: impl Fn(&str) -> Option<String>) -> Result<String, RuntimeError> {
    env("GOOGLE_CLOUD_PROJECT")
        .or_else(|| env("GCLOUD_PROJECT"))
        .or_else(|| env("GCP_PROJECT"))
        .filter(|s| simple(s))
        .ok_or_else(|| invalid("GOOGLE_CLOUD_PROJECT"))
}

pub(super) fn location(env: impl Fn(&str) -> Option<String>) -> Result<String, RuntimeError> {
    let value = env("GOOGLE_CLOUD_LOCATION")
        .or_else(|| env("GOOGLE_VERTEX_LOCATION"))
        .or_else(|| env("VERTEX_LOCATION"))
        .unwrap_or_else(|| "global".into());
    if !simple(&value) {
        return Err(invalid("GOOGLE_CLOUD_LOCATION"));
    }
    Ok(value)
}

fn vertex_root(env: impl Fn(&str) -> Option<String>) -> Result<String, RuntimeError> {
    let location = location(&env)?;
    let prefix = if location == "global" {
        String::new()
    } else {
        format!("{location}-")
    };
    Ok(format!(
        "https://{prefix}aiplatform.googleapis.com/v1/projects/{}/locations/{location}",
        project(env)?
    ))
}

pub(super) fn vertex_url(
    api: ModelApi,
    id: &str,
    env: impl Fn(&str) -> Option<String>,
) -> Result<String, RuntimeError> {
    let root = vertex_root(env)?;
    if api == ModelApi::Vertex {
        return google_url(Some(&root), id);
    }
    // Only catalog IDs reach partner models. Names containing a slash go into
    // the OpenAI-compatible request body, never into the URL.
    if api == ModelApi::Chat && id.contains('/') {
        return Ok(format!("{root}/endpoints/openapi/chat/completions"));
    }
    let publisher = match api {
        ModelApi::Chat => "mistralai",
        ModelApi::Messages => "anthropic",
        _ => return Err(invalid("Vertex model type")),
    };
    if !id.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'@' | b'_'))
    {
        return Err(invalid("Vertex model ID"));
    }
    Ok(format!(
        "{root}/publishers/{publisher}/models/{id}:streamRawPredict"
    ))
}

pub(super) fn google_url(vertex: Option<&str>, id: &str) -> Result<String, RuntimeError> {
    if id.is_empty()
        || id.len() > 200
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
        || matches!(id, "." | "..")
    {
        return Err(invalid("Gemini model ID"));
    }
    let base = if let Some(root) = vertex {
        format!("{root}/publishers/google")
    } else {
        GEMINI_BASE_URL.into()
    };
    Ok(format!("{base}/models/{id}:streamGenerateContent?alt=sse"))
}

pub(super) fn snow_origin() -> Result<String, RuntimeError> {
    snowflake(&setting("SNOWFLAKE_ACCOUNT").ok_or_else(|| invalid("SNOWFLAKE_ACCOUNT"))?)
}

pub(super) fn tenant() -> Result<String, RuntimeError> {
    let id = setting("AZURE_TENANT_ID").unwrap_or_else(|| "organizations".into());
    if !id.split('.').all(simple) {
        return Err(invalid("AZURE_TENANT_ID"));
    }
    Ok(id)
}

pub(super) fn otari_origin(region: Option<String>) -> Result<&'static str, RuntimeError> {
    match region
        .as_deref()
        .unwrap_or("us")
        .to_ascii_lowercase()
        .as_str()
    {
        "us" => Ok("https://api.otari.ai"),
        "eu" => Ok("https://eu.api.otari.ai"),
        _ => Err(invalid("OTARI_REGION")),
    }
}

pub(super) fn binding(id: &str) -> Result<Value, RuntimeError> {
    Ok(match id {
        "google" => json!({"project":project(setting)?}),
        "anthropic-google" => {
            json!({"project":claude_project(setting)?,"workspace":workspace(id,setting)?})
        }
        "google-vertex" => json!({"project":project(setting)?,"location":location(setting)?}),
        "snowflake" => json!({"origin":snow_origin()?}),
        "otari" => json!({"origin":otari_origin(setting("OTARI_REGION"))?}),
        "azure" => json!({"tenant":tenant()?,"origin":azure_origin(setting)?}),
        "anthropic-foundry" => json!({"tenant":tenant()?,"origin":foundry_origin(setting)?}),
        _ => Value::Null,
    })
}

pub(super) fn local_base(p: PiProvider) -> Result<String, RuntimeError> {
    if !p.is_loopback() {
        return Err(invalid("loopback provider"));
    }
    let spec = p.spec();
    let name = spec.env.replace("_API_KEY", "_BASE_URL");
    let Some(value) = setting(&name) else {
        return Ok(spec.models[&spec.initial].base.clone());
    };
    let u = url::Url::parse(&value).map_err(|_| invalid(&name))?;
    if !matches!(u.scheme(), "http" | "https")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
        || u.query().is_some()
        || !matches!(u.path().trim_end_matches('/'), "" | "/v1")
    {
        return Err(invalid(&name));
    }
    let host = match u.host_str() {
        Some("localhost" | "127.0.0.1") => "127.0.0.1",
        Some("[::1]") => "[::1]",
        _ => return Err(invalid(&name)),
    };
    let port = u
        .port_or_known_default()
        .filter(|n| *n > 0)
        .ok_or_else(|| invalid(&name))?;
    Ok(format!("{}://{host}:{port}/v1", u.scheme()))
}

pub(super) fn coreweave_project(
    env: impl Fn(&str) -> Option<String>,
) -> Result<String, RuntimeError> {
    env("COREWEAVE_PROJECT")
        .or_else(|| env("WANDB_INFERENCE_PROJECT"))
        .or_else(|| {
            let project = env("WANDB_PROJECT")?;
            if project.contains('/') {
                Some(project)
            } else {
                Some(format!("{}/{project}", env("WANDB_ENTITY")?))
            }
        })
        .filter(|s| {
            s.split_once('/')
                .is_some_and(|(team, project)| simple(team) && simple(project))
        })
        .ok_or_else(|| invalid("COREWEAVE_PROJECT (team/project)"))
}

pub(super) fn modal_base(value: Option<String>) -> Result<String, RuntimeError> {
    let bad = || invalid("MODAL_BASE_URL (us-west, eu-west or an HTTPS Modal endpoint)");
    let value = value.as_deref().unwrap_or("us-west").trim_end_matches('/');
    match value {
        "us-west" | "eu-west" => Ok(format!("https://inference.{value}.modal.direct/v1")),
        _ => {
            let origin = value.strip_suffix("/v1").unwrap_or(value);
            let verified = host(origin, &[".us-west.modal.direct", ".eu-west.modal.direct"])
                .filter(|s| s.eq_ignore_ascii_case(origin))
                .ok_or_else(bad)?;
            Ok(format!("{verified}/v1"))
        }
    }
}

pub(super) fn api_base(
    p: PiProvider,
    m: &ModelSpec,
    env: impl Fn(&str) -> Option<String>,
) -> Result<String, RuntimeError> {
    let choice =
        |name: &str, default: &str| env(name).unwrap_or_else(|| default.into()).to_lowercase();
    let base = match p.id() {
        "anthropic-google" => {
            return Ok(format!(
                "{}/v1/projects/{}/locations/global/workspaces/{}/invoke",
                m.base,
                claude_project(&env)?,
                workspace(p.id(), &env)?
            ));
        }
        "anthropic-aws" => {
            workspace(p.id(), &env)?;
            return Ok(m.base.replace("{region}", &region(&env)?));
        }
        "modal" => return modal_base(env("MODAL_BASE_URL")),
        "otari" => return Ok(format!("{}/api/v1", otari_origin(env("OTARI_REGION"))?)),
        "alibaba-coding-plan" | "alibaba-token-plan" => match choice("ALIBABA_PLAN_REGION", "intl")
            .as_str()
        {
            "intl" => &m.base,
            "cn" if p.id() == "alibaba-coding-plan" => "https://coding.dashscope.aliyuncs.com/v1",
            "cn" => "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1",
            _ => return Err(invalid("ALIBABA_PLAN_REGION")),
        },
        _ if p.is_loopback() => return local_base(p),
        _ => &m.base,
    };
    Ok(base.to_owned())
}

pub(super) fn target(
    p: PiProvider,
    m: &ModelSpec,
    id: &str,
    env: impl Fn(&str) -> Option<String>,
) -> Result<String, RuntimeError> {
    let part = |key: &str| env(key).filter(|s| simple(s)).ok_or_else(|| invalid(key));
    let segment = || {
        url::form_urlencoded::byte_serialize(id.as_bytes())
            .collect::<String>()
            .replace('+', "%20")
    };
    let suffix = match m.api {
        ModelApi::Messages => "/v1/messages",
        ModelApi::Responses => "/responses",
        ModelApi::Chat => "/chat/completions",
        ModelApi::Radius => "/messages",
        ModelApi::Vertex => {
            return Ok(format!(
                "https://aiplatform.googleapis.com/v1/publishers/google/models/{}:streamGenerateContent?alt=sse",
                segment()
            ));
        }
        ModelApi::Bedrock => {
            return Ok(format!(
                "https://bedrock-runtime.{}.amazonaws.com/model/{}/converse-stream",
                region(&env)?,
                segment()
            ));
        }
    };
    let base = match p.id() {
        "anthropic-foundry" => format!("{}/anthropic", foundry_origin(&env)?),
        "azure" => {
            let origin = azure_origin(&env)?;
            let version = env("AZURE_OPENAI_API_VERSION").unwrap_or_else(|| "v1".into());
            if !simple(&version) {
                return Err(invalid("AZURE_OPENAI_API_VERSION"));
            }
            let query = if m.api == ModelApi::Responses {
                format!("?api-version={version}")
            } else {
                String::new()
            };
            return Ok(format!("{origin}/openai/v1{suffix}{query}"));
        }
        "cloudflare-ai-gateway" | "cloudflare-workers-ai" => {
            let mut base = m
                .base
                .replace("{CLOUDFLARE_ACCOUNT_ID}", &part("CLOUDFLARE_ACCOUNT_ID")?);
            if p.id() == "cloudflare-ai-gateway" {
                base = base.replace("{CLOUDFLARE_GATEWAY_ID}", &part("CLOUDFLARE_GATEWAY_ID")?);
            }
            base
        }
        "bedrock-mantle" => m.base.replace("{region}", &region(&env)?),
        "snowflake" => m.base.replace(
            "https://snowflake-account.invalid",
            &snowflake(&env("SNOWFLAKE_ACCOUNT").ok_or_else(|| invalid("SNOWFLAKE_ACCOUNT"))?)?,
        ),
        _ => api_base(p, m, env)?,
    };
    Ok(format!("{base}{suffix}"))
}

pub(super) fn azure_deployment(
    provider: &str,
    body: &Value,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Value, RuntimeError> {
    let mut mapped = body.clone();
    let name = deployment_map(provider);
    if let Some(map) = env(name) {
        for pair in map.split(',').filter(|s| !s.trim().is_empty()) {
            let (id, deployment) = pair.split_once('=').ok_or_else(|| invalid(name))?;
            if body["model"] == id.trim() {
                if deployment.trim().is_empty() || deployment.chars().any(char::is_control) {
                    return Err(invalid(name));
                }
                mapped["model"] = json!(deployment.trim());
                break;
            }
        }
    }
    Ok(mapped)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cloud_credentials_stay_on_the_provider_origin() {
        let endpoint = |name: &str, value: &str| {
            let p = PiProvider::find(name).unwrap();
            let (id, m) = p.models().next().unwrap();
            target(p, m, id, |_| Some(value.into()))
        };
        for id in [
            "azure",
            "anthropic-google",
            "anthropic-aws",
            "anthropic-foundry",
            "snowflake",
            "cloudflare-ai-gateway",
            "cloudflare-workers-ai",
            "amazon-bedrock",
            "bedrock-mantle",
        ] {
            for bad in [
                "../other",
                "a/b",
                "a@evil.invalid",
                "https://evil.invalid",
                "https://a.openai.azure.com.evil.invalid",
                "bad\r\nHost: evil",
            ] {
                assert!(endpoint(id, bad).is_err(), "{id} {bad}");
            }
        }
        assert!(
            host(
                "https://east.openai.azure.com/openai/v1/",
                &[".openai.azure.com"]
            )
            .is_some()
        );
        assert!(
            host(
                "https://token@east.openai.azure.com",
                &[".openai.azure.com"]
            )
            .is_none()
        );
        assert!(
            endpoint("snowflake", "org-account")
                .unwrap()
                .starts_with("https://org-account.snowflakecomputing.com/")
        );
        assert!(
            endpoint("amazon-bedrock", "us-west-2")
                .unwrap()
                .ends_with("nova-lite-v1%3A0/converse-stream")
        );
    }
}
