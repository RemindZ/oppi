//! Native credentials live outside Pi's auth.json. Only the provider and profile travel over RPC.
use super::*;

pub const BROWSER_ACCOUNTS: &[&str] = &[
    "openai",
    "openrouter",
    "otari",
    "radius",
    "kilo",
    "snowflake",
    "google",
    "google-vertex",
    "anthropic-google",
    "gitlab-duo",
    "stencil",
];
pub const DEVICE_ACCOUNTS: &[&str] = &[
    "kimi-coding",
    "kimi-code-global",
    "xai",
    "radius",
    "azure",
    "anthropic-foundry",
    "kilo",
    "github-copilot",
];

pub const MUSE_RESTRICTION: &str = "Use /login subscription meta for a Muse Code plan. Choose /login key meta or /login api meta for separate API billing.";
#[path = "service_connections.rs"]
pub mod services;

#[path = "allowance.rs"]
pub mod allowance;

#[path = "anthropic_auth.rs"]
mod anthropic;
pub use anthropic::{
    ClaudeLogin, ClaudeRelink, prepare as prepare_claude_profile,
    profile_target as claude_profile_target, profiles as claude_profiles,
};

pub const CLOUD_PROVIDERS: &[&str] = &[
    "anthropic",
    "google",
    "google-vertex",
    "anthropic-google",
    "azure",
    "anthropic-foundry",
    "anthropic-aws",
    "amazon-bedrock",
    "bedrock-mantle",
];

#[path = "duo.rs"]
pub(super) mod duo;
pub use duo::model as gitlab_model_id;
#[path = "workload.rs"]
mod workload;
pub(super) use workload::aws_request;
pub use workload::{cloud_fields, save_cloud_profile};

pub fn cloud_advice(id: &str) -> Option<String> {
    workload::ready(id).err()
}

pub fn billing_target(id: &str, source: &AuthSource) -> Option<String> {
    if source.is_bridge() && source.delegates_model(id) {
        return bridge::Client::for_id(id)
            .filter(|c| c.accepts(source))
            .map(|c| c.account_label(source));
    }
    if let Some(p) = PiProvider::find(id).filter(|p| p.is_loopback()) {
        return cloud::local_base(p).ok();
    }
    if let AuthSource::CloudProfile(name) = source {
        let route = cloud_route(id, source).ok()?;
        let env = |key: &str| route_field(&route, key);
        return Some(match id {
            "anthropic-aws" => format!(
                "AWS profile {name} · {} · {}",
                cloud::region(env).ok()?,
                cloud::workspace(id, env).ok()?
            ),
            "google-vertex" | "google" | "anthropic-google" => {
                let mut target = if id == "anthropic-google" {
                    format!(
                        "Google Cloud · {} · {}",
                        cloud::claude_project(env).ok()?,
                        cloud::workspace(id, env).ok()?
                    )
                } else if id == "google-vertex" {
                    format!(
                        "Google Cloud · {} · {}",
                        cloud::project(env).ok()?,
                        cloud::location(env).ok()?
                    )
                } else {
                    format!("Google Cloud project {}", cloud::project(env).ok()?)
                };
                if route.get("service_account_impersonation_url").is_some() {
                    target.push_str(" · delegated");
                }
                target
            }
            _ => format!("AWS profile {name} · {}", cloud::region(env).ok()?),
        });
    }
    if source.is_saved_key() && !key_fields(id).is_empty() {
        let data = read_store(&storage_path()).ok()?;
        let route = &key_entry(&data, id, source)["route"];
        let item = |field: &str| {
            route[field].as_str().filter(|v| {
                v.len() <= 65 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        };
        return Some(match id {
            "cloudflare-ai-gateway" | "cloudflare-workers-ai" => {
                "Cloudflare · saved destination".into()
            }
            "anthropic" => format!(
                "Claude Console · {}",
                cloud::workspace(id, |key| route[key].as_str().map(str::to_owned)).ok()?
            ),
            "azure" => "Azure OpenAI · saved resource".into(),
            "anthropic-aws" => format!(
                "AWS · {} · {}",
                item("AWS_REGION")?,
                cloud::workspace(id, |k| route_field(route, k)).ok()?
            ),
            "anthropic-foundry" => "Microsoft Foundry · saved resource".into(),
            "modal" => {
                cloud::modal_base(route["MODAL_BASE_URL"].as_str().map(str::to_owned)).ok()?
            }
            "coreweave" => format!("CoreWeave · {}", route["COREWEAVE_PROJECT"].as_str()?),
            "snowflake" => "Snowflake · saved account".into(),
            "otari" => format!("Otari · {}", item("OTARI_REGION")?),
            "alibaba-coding-plan" | "alibaba-token-plan" => {
                format!("Alibaba · {}", item("ALIBABA_PLAN_REGION")?)
            }
            _ => format!("AWS · {}", item("AWS_REGION")?),
        });
    }
    match (id, source) {
        ("anthropic", AuthSource::Environment) => Some(format!(
            "Claude Console · {}",
            cloud::workspace(id, cloud::setting).ok()?
        )),
        ("anthropic", AuthSource::Account(name)) => {
            let store = read_store(&storage_path()).ok()?;
            let linked = &store["accounts"][id][name]["developer"];
            if anthropic::linked_profile(name, linked).is_err() {
                return Some("Claude Console · check linked profile".into());
            }
            anthropic::profile_target(name)
        }
        ("anthropic", AuthSource::Cloud | AuthSource::Token) => {
            Some("Claude Console · API billing".into())
        }
        ("anthropic-google", _) => Some(format!(
            "Google Cloud · {} · {}",
            cloud::claude_project(cloud::setting).ok()?,
            cloud::workspace(id, cloud::setting).ok()?
        )),
        ("anthropic-aws", _) => Some(format!(
            "Claude on AWS · {} · {}",
            cloud::region(cloud::setting).ok()?,
            cloud::workspace(id, cloud::setting).ok()?
        )),
        ("google" | "google-vertex", AuthSource::Cloud | AuthSource::Account(_)) => Some(format!(
            "Google Cloud project {}",
            cloud::project(cloud::setting).ok()?
        )),
        ("azure" | "anthropic-foundry", _) => Some(format!(
            "Azure resource {}",
            cloud::binding(id).ok()?["origin"].as_str()?
        )),
        ("modal", _) => cloud::modal_base(cloud::setting("MODAL_BASE_URL")).ok(),
        ("snowflake", _) => Some(format!("Snowflake account {}", cloud::snow_origin().ok()?)),
        ("amazon-bedrock" | "bedrock-mantle", AuthSource::Cloud) => {
            let region = cloud::region(cloud::setting).ok()?;
            let label = if cloud::setting("AWS_ACCESS_KEY_ID").is_some() {
                "environment".into()
            } else if let Some(name) =
                cloud::setting("AWS_PROFILE").filter(|s| AuthSource::valid_profile(s))
            {
                format!("profile {name}")
            } else {
                "SDK credentials".into()
            };
            Some(format!("AWS {label} · {region}"))
        }
        ("coreweave", _) => Some(format!(
            "CoreWeave · {}",
            cloud::coreweave_project(cloud::setting).ok()?
        )),
        ("github-copilot", AuthSource::Account(_) | AuthSource::Environment) => {
            let host = match source {
                AuthSource::Account(name) => copilot_enterprise(name, None).ok()?,
                _ => providers::github_copilot_host_at(&providers::github_copilot_auth_path())
                    .ok()?
                    .filter(|h| h != GITHUB_COPILOT_DEFAULT_DOMAIN),
            };
            Some(match host {
                Some(host) => format!("Copilot Enterprise · {host}"),
                None => "GitHub Copilot plan".into(),
            })
        }
        ("github-copilot", AuthSource::Token)
            if environment_token(id).is_some_and(|s| s.starts_with("ghs_")) =>
        {
            Some("GitHub Copilot · organization billing".into())
        }
        ("github-copilot", _) => Some("GitHub Copilot plan".into()),
        ("gitlab-duo", _) => Some("GitLab AI Gateway · cloud.gitlab.com".into()),
        ("otari", _) => Some(format!(
            "Otari · {}",
            cloud::otari_origin(cloud::setting("OTARI_REGION")).ok()?
        )),
        _ => None,
    }
}

pub fn supports_account(id: &str) -> bool {
    id == "anthropic" || BROWSER_ACCOUNTS.contains(&id) || DEVICE_ACCOUNTS.contains(&id)
}

#[cfg(test)]
thread_local! { static FIXTURE:std::cell::RefCell<Option<String>>=const{std::cell::RefCell::new(None)}; }

#[cfg(test)]
pub(super) fn fixture_url(url: &str) -> String {
    FIXTURE.with(|base| {
        format!(
            "{}/{}",
            base.borrow()
                .as_ref()
                .expect("auth tests require loopback fixtures"),
            url.trim_start_matches("https://")
        )
    })
}

#[cfg(test)]
thread_local! { pub(super) static TEST_PATH:std::cell::RefCell<Option<PathBuf>>=const{std::cell::RefCell::new(None)}; }

fn storage_path() -> PathBuf {
    #[cfg(test)]
    if let Some(path) = TEST_PATH.with(|p| p.borrow().clone()) {
        return path;
    }
    default_oppi_agent_dir().join("oppi-accounts.dat")
}

#[cfg(windows)]
fn protect(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes
            .len()
            .try_into()
            .map_err(|_| "Account store is too large.")?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // User-bound DPAPI, no machine-wide access or interactive fallback.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err("Cannot unlock or protect OPPi accounts for this Windows user. No credentials were changed.".into());
        }
        let data = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = data.to_vec();
        data.fill(0);
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

fn read_store(path: &Path) -> Result<Value, String> {
    if path.is_symlink() {
        return Err("Refusing to read a linked account store.".into());
    }
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(json!({"version":1,"accounts":{},"keys":{}}));
        }
        Err(_) => return Err("Cannot read OPPi accounts.".into()),
    };
    #[cfg(windows)]
    let bytes = protect(&bytes, false)?;
    let invalid = "Invalid OPPi account store. No credentials were changed.";
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
    if data["version"] != 1
        || !data["accounts"].is_object()
        || !data["keys"].is_object()
        || ["cloud", "keyProfiles"].iter().any(|k| {
            !data[*k].is_null()
                && !data[*k]
                    .as_object()
                    .is_some_and(|o| o.values().all(Value::is_object))
        })
        || (!data["tools"].is_null() && !data["tools"].is_object())
    {
        return Err(invalid.into());
    }
    Ok(data)
}

fn credential_lock(file: &Path) -> Result<fs::File, String> {
    let unavailable = "Could not lock OPPi’s local account store.";
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|_| unavailable)?;
    }
    if file.is_symlink() {
        return Err(unavailable.into());
    }
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)
        .map_err(|_| unavailable)?;
    lock.lock().map_err(|_| unavailable)?;
    Ok(lock)
}

fn update_store<T>(
    path: &Path,
    update: impl FnOnce(&mut Value) -> Result<T, String>,
) -> Result<T, String> {
    // A rotating token must remain locked through exchange and atomic replacement, even on a slow link.
    let _lock = credential_lock(&path.with_extension("lock"))?;
    let mut data = read_store(path)?;
    let result = update(&mut data)?;
    write_store(path, &data)?;
    Ok(result)
}

#[cfg(windows)]
pub(super) fn claude_code_approved(file: &Value) -> Result<bool, String> {
    Ok(read_store(&storage_path())?["claudeCodeApproval"] == *file)
}

pub(super) fn set_claude_code_approval(file: Value) -> Result<(), String> {
    update_store(&storage_path(), |data| {
        data["claudeCodeApproval"] = file;
        Ok(())
    })
}

fn write_store(path: &Path, data: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec(&data).map_err(|_| "Cannot encode OPPi accounts.")?;
    #[cfg(windows)]
    let bytes = protect(&bytes, true)?;
    replace_private(path, &bytes)
        .map_err(|_| "Could not save OPPi accounts. Check folder permissions.".into())
}

pub fn key_valid(key: &str) -> bool {
    (1..=16_384).contains(&key.len())
        && key.bytes().all(|b| b.is_ascii_graphic())
        && !key.starts_with("sk-ant-oat")
        && !key.starts_with('!')
}

fn copilot_key(key: &str) -> bool {
    key_valid(key)
        && ["gho_", "ghu_", "github_pat_"]
            .iter()
            .any(|prefix| key.starts_with(prefix) && key.len() > prefix.len())
}

fn key_provider(id: &str) -> bool {
    matches!(id, "google" | "github-copilot")
        || PiProvider::find(id).is_some_and(PiProvider::supports_api_key)
        || services::find(id).is_some()
}

pub fn valid_workspace_id(s: &str) -> bool {
    s.strip_prefix("wrkspc_").is_some_and(|v| {
        !v.is_empty() && v.len() <= 64 && v.bytes().all(|c| c.is_ascii_alphanumeric())
    })
}

/// Collect the destination before the secret. Saving both is one atomic update.
pub fn key_fields(id: &str) -> &'static [(&'static str, &'static str)] {
    match id {
        "cloudflare-ai-gateway" => &[
            ("CLOUDFLARE_ACCOUNT_ID", "Account ID"),
            ("CLOUDFLARE_GATEWAY_ID", "Gateway ID"),
        ],
        "cloudflare-workers-ai" => &[("CLOUDFLARE_ACCOUNT_ID", "Account ID")],
        "anthropic" => &[("ANTHROPIC_WORKSPACE_ID", "Console workspace ID · wrkspc_…")],
        "anthropic-aws" => &[
            ("AWS_REGION", "AWS region · e.g. us-east-1"),
            ("ANTHROPIC_AWS_WORKSPACE_ID", "AWS workspace ID · wrkspc_…"),
        ],
        "amazon-bedrock" | "bedrock-mantle" => &[("AWS_REGION", "AWS region · e.g. us-east-1")],
        "azure" => &[(
            "AZURE_OPENAI_RESOURCE_NAME",
            "Azure resource name or HTTPS endpoint",
        )],
        "anthropic-foundry" => &[(
            "ANTHROPIC_FOUNDRY_RESOURCE",
            "Foundry resource name or HTTPS endpoint",
        )],
        "snowflake" => &[("SNOWFLAKE_ACCOUNT", "Account · organization-account")],
        "coreweave" => &[("COREWEAVE_PROJECT", "Team/project")],
        "otari" => &[("OTARI_REGION", "Workspace region · us or eu")],
        "modal" => &[("MODAL_BASE_URL", "Modal · us-west, eu-west or endpoint URL")],
        "alibaba-coding-plan" | "alibaba-token-plan" => {
            &[("ALIBABA_PLAN_REGION", "Plan region · intl or cn")]
        }
        _ => &[],
    }
}

fn check_key_plan(id: &str, key: &str) -> Result<(), String> {
    if key.starts_with("sk-ant-admin") {
        return Err(
            "Admin API keys cannot be used for model requests. Use a developer API key.".into(),
        );
    }
    if id == "firepass" && (!key.starts_with("fpk_") || key.len() <= 4) {
        return Err(
            "Use a dedicated Fire Pass key. A standard Fireworks key can incur API charges.".into(),
        );
    }
    if matches!(id, "fireworks" | "fireworks-nexus") && key.starts_with("fpk_") {
        return Err("This is a Fire Pass key. Choose firepass for covered routes.".into());
    }
    if id == "xiaomi" && (key.starts_with("tp-") || key.starts_with("ttp-")) {
        return Err("This is a MiMo Token Plan key. Choose xiaomi-token-plan-ams, xiaomi-token-plan-sgp or xiaomi-token-plan-cn for your region.".into());
    }
    if id.starts_with("xiaomi-token-plan-") && key.starts_with("sk-") {
        return Err("The MiMo Token Plan needs a plan key. Choose xiaomi explicitly for pay-as-you-go API billing.".into());
    }
    Ok(())
}

pub fn save_key(id: &str, key: &str) -> Result<(), String> {
    save_key_with_fields(id, key, &[])
}

pub fn save_key_with_fields(id: &str, key: &str, values: &[String]) -> Result<(), String> {
    save_private_key(id, &AuthSource::SavedKey, key, values)
}

pub fn save_private_key(
    id: &str,
    source: &AuthSource,
    key: &str,
    values: &[String],
) -> Result<(), String> {
    let key = key.trim();
    if id == "github-copilot" && !copilot_key(key) {
        return Err("Use a fine-grained GitHub token with Copilot Requests permission or a GitHub App user token.".into());
    }
    if !key_provider(id) || !key_valid(key) {
        return Err("Invalid API key. Enter a provider key without whitespace. Subscription tokens and commands are not supported.".into());
    }
    check_key_plan(id, key)?;
    let fields = key_fields(id);
    if !values.is_empty() && fields.len() != values.len() {
        return Err("Incomplete connection settings.".into());
    }
    let entry = if id == "anthropic" && values.is_empty() {
        // A regular saved key never inherits another profile's workspace from the environment.
        json!(key)
    } else if !fields.is_empty() {
        let mut settings = json!({});
        for (i, (field, _)) in fields.iter().enumerate() {
            let val = values
                .get(i)
                .cloned()
                .or_else(|| cloud::setting(field))
                .or_else(|| match *field {
                    "AWS_REGION" => cloud::setting("AWS_DEFAULT_REGION"),
                    "COREWEAVE_PROJECT" => cloud::coreweave_project(cloud::setting).ok(),
                    "ALIBABA_PLAN_REGION" => Some("intl".into()),
                    "OTARI_REGION" => Some("us".into()),
                    "MODAL_BASE_URL" => Some("us-west".into()),
                    "AZURE_OPENAI_RESOURCE_NAME" => cloud::setting("AZURE_OPENAI_BASE_URL"),
                    "ANTHROPIC_FOUNDRY_RESOURCE" => cloud::setting("ANTHROPIC_FOUNDRY_BASE_URL"),
                    _ => None,
                })
                .ok_or_else(|| format!("Missing {field}."))?;
            let field = match *field {
                "AZURE_OPENAI_RESOURCE_NAME" if val.starts_with("https://") => {
                    "AZURE_OPENAI_BASE_URL"
                }
                "ANTHROPIC_FOUNDRY_RESOURCE" if val.starts_with("https://") => {
                    "ANTHROPIC_FOUNDRY_BASE_URL"
                }
                name => name,
            };
            settings[field] = json!(val);
        }
        if matches!(id, "azure" | "anthropic-foundry") {
            let map = cloud::deployment_map(id);
            if let Some(value) = cloud::setting(map) {
                settings[map] = json!(value);
            }
            if id == "azure"
                && let Some(value) = cloud::setting("AZURE_OPENAI_API_VERSION")
            {
                settings["AZURE_OPENAI_API_VERSION"] = json!(value);
            }
        }
        let p = PiProvider::find(id).ok_or("Unknown provider.")?;
        let (model, spec) = p.models().next().unwrap();
        let env = |name: &str| settings[name].as_str().map(str::to_owned);
        cloud::target(p, spec, model, env).map_err(|e| e.message)?;
        if id == "anthropic" {
            cloud::workspace(id, env)
                .map_err(|_| "Enter the Console workspace ID beginning with wrkspc_.")?;
        }
        if id == "coreweave" {
            cloud::coreweave_project(env).map_err(|e| e.message)?;
        }
        if matches!(id, "azure" | "anthropic-foundry") {
            cloud::azure_deployment(id, &json!({"model":model}), env).map_err(|e| e.message)?;
        }
        json!({"key":key,"route":settings})
    } else if let Some(p) = PiProvider::find(id).filter(|p| p.is_loopback()) {
        json!({"key":key,"base":cloud::local_base(p).map_err(|e|e.message)?})
    } else {
        json!(key)
    };
    update_store(&storage_path(), |data| {
        match source {
            AuthSource::SavedKey => data["keys"][id] = entry,
            AuthSource::KeyProfile(name) if AuthSource::valid_profile(name) => {
                data["keyProfiles"][id][name] = entry
            }
            _ => return Err("Use a valid key profile name.".into()),
        }
        Ok(())
    })
}

fn key_entry<'a>(data: &'a Value, id: &str, source: &AuthSource) -> &'a Value {
    match source {
        AuthSource::SavedKey => &data["keys"][id],
        AuthSource::KeyProfile(name) if AuthSource::valid_profile(name) => {
            &data["keyProfiles"][id][name]
        }
        _ => &Value::Null,
    }
}

fn stored<'a>(data: &'a Value, id: &str, source: &AuthSource) -> Option<&'a str> {
    match source {
        AuthSource::Account(name) => data["accounts"][id][name]["access"].as_str(),
        AuthSource::SavedKey | AuthSource::KeyProfile(_) => {
            let item = key_entry(data, id, source);
            item.as_str().or_else(|| item["key"].as_str())
        }
        AuthSource::Environment
        | AuthSource::Token
        | AuthSource::Cloud
        | AuthSource::CloudProfile(_)
        | AuthSource::Local
        | AuthSource::Bridge
        | AuthSource::BridgeProfile(_) => None,
    }
    .filter(|key| key_valid(key))
}

fn connected(data: &Value, id: &str, source: &AuthSource) -> bool {
    if let AuthSource::CloudProfile(name) = source {
        return data["cloud"][id][name].is_object();
    }
    if let AuthSource::Account(name) = source
        && id == "anthropic"
    {
        return data["accounts"][id][name]["developer"].is_object();
    }
    stored(data, id, source).is_some()
}

fn reconnect(data: &Value, id: &str, source: &AuthSource) -> bool {
    matches!(source, AuthSource::Account(name) if data["accounts"][id][name]["reconnect"]==true)
}

/// Only safe selectors leave this module, never the saved credential or claims.
pub fn saved_sources() -> Result<Vec<(String, AuthSource, bool)>, String> {
    let store = read_store(&storage_path())?;
    let mut list = Vec::new();
    for (provider, profiles) in store["accounts"].as_object().unwrap() {
        if supports_account(provider)
            && let Some(map) = profiles.as_object()
        {
            for name in map.keys().filter(|s| AuthSource::valid_profile(s)) {
                let source = AuthSource::Account(name.clone());
                let reconnect = reconnect(&store, provider, &source);
                if connected(&store, provider, &source) || reconnect {
                    list.push((provider.clone(), source, reconnect));
                }
            }
        }
    }
    if let Some(providers) = store["cloud"].as_object() {
        for (id, profiles) in providers {
            if !cloud_fields(id).is_empty()
                && let Some(map) = profiles.as_object()
            {
                for (name, value) in map {
                    if AuthSource::valid_profile(name) && value.is_object() {
                        list.push((id.clone(), AuthSource::CloudProfile(name.clone()), false));
                    }
                }
            }
        }
    }
    if let Some(providers) = store["keyProfiles"].as_object() {
        for (id, profiles) in providers {
            if key_provider(id)
                && let Some(map) = profiles.as_object()
            {
                for name in map.keys() {
                    let source = AuthSource::KeyProfile(name.clone());
                    if stored(&store, id, &source).is_some() {
                        list.push((id.clone(), source, false));
                    }
                }
            }
        }
    }
    for id in store["keys"].as_object().unwrap().keys() {
        if key_provider(id) && stored(&store, id, &AuthSource::SavedKey).is_some() {
            list.push((id.clone(), AuthSource::SavedKey, false));
        }
    }
    Ok(list)
}

pub fn token_env(id: &str) -> Option<&'static str> {
    match id {
        "anthropic" => Some("ANTHROPIC_AUTH_TOKEN"),
        "github-copilot" => Some("COPILOT_GITHUB_TOKEN"),
        "kiro" => Some("KIRO_API_KEY"),
        "xai" => Some("XAI_OAUTH_TOKEN"),
        "qwen-portal" => Some("QWEN_OAUTH_TOKEN"),
        "anthropic-google" => Some("ANTHROPIC_GOOGLE_CLOUD_ACCESS_TOKEN"),
        _ => None,
    }
}

fn environment_token(id: &str) -> Option<String> {
    cloud::setting(token_env(id)?).filter(|s| {
        if id == "github-copilot" {
            copilot_key(s) || (key_valid(s) && s.starts_with("ghs_") && s.len() > 4)
        } else if id == "kiro" {
            s.starts_with("ksk_") && s.len() > 4 && key_valid(s)
        } else if id == "anthropic" {
            anthropic::has_developer_token_format(s)
        } else {
            key_valid(s)
        }
    })
}

pub fn present(id: &str, source: &AuthSource) -> bool {
    if source.is_bridge() {
        // Cheap and local for render paths. Verify the login on selection and again before sending.
        return bridge::Client::for_id(id)
            .is_some_and(|c| c.profile_exists(source) && c.installed());
    }
    if *source == AuthSource::Local {
        return PiProvider::find(id).is_some_and(|p| cloud::local_base(p).is_ok());
    }
    if *source == AuthSource::Cloud {
        return cloud_advice(id).is_none();
    }
    if *source == AuthSource::Token {
        return environment_token(id).is_some();
    }
    read_store(&storage_path()).is_ok_and(|data| connected(&data, id, source))
}

pub fn validate_source(kind: DirectModelProviderKind, source: &AuthSource) -> Result<(), String> {
    let id = kind.id();
    match source {
        _ if source.is_bridge()
            && bridge::Client::for_id(id).is_some_and(|c| c.accepts(source)) =>
        {
            Ok(())
        }
        AuthSource::Token if kind == DirectModelProviderKind::Kiro => Ok(()),
        _ if kind == DirectModelProviderKind::Kiro => {
            Err("Kiro requires /login subscription kiro or --provider kiro.".into())
        }
        AuthSource::Environment if id != "anthropic-google" => Ok(()),
        AuthSource::SavedKey if key_provider(id) => Ok(()),
        AuthSource::KeyProfile(name) if key_provider(id) && AuthSource::valid_profile(name) => {
            Ok(())
        }
        AuthSource::Token if token_env(id).is_some() => Ok(()),
        AuthSource::Cloud if CLOUD_PROVIDERS.contains(&id) => Ok(()),
        AuthSource::CloudProfile(name)
            if !cloud_fields(id).is_empty() && AuthSource::valid_profile(name) =>
        {
            Ok(())
        }
        AuthSource::Local if matches!(kind,DirectModelProviderKind::Catalog(p) if p.is_loopback()) => {
            Ok(())
        }
        AuthSource::Account(_) if id == "meta" => Err(MUSE_RESTRICTION.into()),
        AuthSource::Account(name) if supports_account(id) && AuthSource::valid_profile(name) => {
            Ok(())
        }
        _ => Err(format!(
            "Unsupported sign-in method for {id}. Use /login to select a connection."
        )),
    }
}

pub fn remove(id: &str, source: &AuthSource) -> Result<String, String> {
    update_store(&storage_path(), |data| {
        if !connected(data, id, source) && !reconnect(data, id, source) {
            return Err("No such saved connection.".into());
        }
        match source {
            AuthSource::SavedKey | AuthSource::KeyProfile(_) => {
                if let AuthSource::KeyProfile(name) = source {
                    data["keyProfiles"][id]
                        .as_object_mut()
                        .unwrap()
                        .remove(name);
                } else {
                    data["keys"].as_object_mut().unwrap().remove(id);
                }
                if let Some(s) = services::find(id)
                    && data["tools"][s.role()]["id"] == id
                    && data["tools"][s.role()]["source"] == json!(source)
                {
                    data["tools"][s.role()] = Value::Null;
                }
            }
            AuthSource::CloudProfile(name) => {
                data["cloud"][id].as_object_mut().unwrap().remove(name);
            }
            AuthSource::Account(name) => {
                let entry = &mut data["accounts"][id][name];
                if id == "openai" {
                    let revoked = entry["refresh"].is_null() || flows::revoke(id, entry);
                    *entry = if entry["sub"].is_string() {
                        json!({"clientId":entry["clientId"],"sub":entry["sub"]})
                    } else {
                        Value::Null
                    };
                    if !revoked {
                        return Ok("Signed out locally. Remote revocation was not confirmed. Disconnect OPPi in ChatGPT settings.".into());
                    }
                } else {
                    let revoked =
                        !matches!(id, "kilo" | "gitlab-duo" | "otari") || flows::revoke(id, entry);
                    data["accounts"][id].as_object_mut().unwrap().remove(name);
                    if !revoked {
                        return Ok("Removed locally. Check connected apps with the provider to confirm revocation.".into());
                    }
                }
            }
            AuthSource::Bridge | AuthSource::BridgeProfile(_) => {
                return Err("Use /logout provider to disconnect. The CLI owns its login.".into());
            }
            AuthSource::Environment | AuthSource::Token | AuthSource::Cloud | AuthSource::Local => {
                return Err("Environment variables are managed by your terminal.".into());
            }
        }
        Ok("Removed this connection from OPPi. Other credentials are unchanged.".into())
    })
}

/// New sign-ins use GitHub Enterprise Cloud's tenant host. Never accept a URL path,
/// credentials, or an arbitrary server as a destination for an OAuth grant.
pub fn enterprise_domain(input: &str) -> Result<String, String> {
    let input = input.trim().to_ascii_lowercase();
    let host = input.strip_prefix("https://").unwrap_or(&input);
    let host = host.strip_suffix('/').unwrap_or(host);
    if host
        .strip_suffix(".ghe.com")
        .is_none_or(|s| s.contains('.'))
        || !providers::valid_host(host)
    {
        return Err("Enter your GitHub Enterprise Cloud host, such as company.ghe.com.".into());
    }
    Ok(host.to_owned())
}

fn copilot_host(entry: &Value, requested: Option<&str>) -> Result<Option<String>, String> {
    let saved = entry
        .get("enterpriseUrl")
        .map(|v| enterprise_domain(v.as_str().unwrap_or_default()))
        .transpose()?;
    if let Some(host) = requested {
        let host = enterprise_domain(host)?;
        if !entry.is_null() && saved.as_ref() != Some(&host) {
            return Err("This Copilot profile is connected to another host. Choose a different profile name.".into());
        }
        Ok(Some(host))
    } else {
        Ok(saved)
    }
}

pub fn copilot_enterprise(
    profile: &str,
    requested: Option<&str>,
) -> Result<Option<String>, String> {
    let data = read_store(&storage_path())?;
    copilot_host(
        &data["accounts"][GITHUB_COPILOT_PROVIDER_ID][profile],
        requested,
    )
}

fn check_pin(id: &str, profile: &Value) -> Result<(), String> {
    if id == GITHUB_COPILOT_PROVIDER_ID {
        copilot_host(profile, None)?;
    }
    if profile["binding"] != cloud::binding(id).map_err(|e| e.message)? {
        return Err("The selected cloud project or tenant changed. Restore it or connect a separate profile.".into());
    }
    Ok(())
}

fn check_local(p: PiProvider, stored: &Value) -> Result<(), String> {
    if p.is_loopback() && stored["base"] != cloud::local_base(p).map_err(|e| e.message)? {
        return Err("The local server address changed. Restore it or explicitly save a key for the new server.".into());
    }
    Ok(())
}

fn saved_route(id: &str, entry: &Value) -> Result<Value, String> {
    if id == "anthropic" {
        if entry.is_string() {
            return Ok(json!({}));
        }
        cloud::workspace(id, |name| entry["route"][name].as_str().map(str::to_owned))
            .map_err(|_| "Save the organization key with its Console workspace again.")?;
    }
    // Pre-region Modal keys were only ever used with the US West gateway.
    if id == "modal" && entry.is_string() {
        return Ok(json!({"MODAL_BASE_URL":"us-west"}));
    }
    if !entry["route"].is_object() {
        return Err("Use /login key to save a key and destination together.".into());
    }
    Ok(entry["route"].clone())
}

/// Resolve the same destination as a turn, without starting a sign-in or making a request.
pub fn check_destination(
    kind: DirectModelProviderKind,
    source: &AuthSource,
    model: &str,
) -> Result<Option<String>, String> {
    validate_source(kind, source)?;
    let id = kind.id();
    if source.uses_client(id) {
        let client = bridge::Client::for_id(id).ok_or("Unsupported subscription bridge.")?;
        client.validate_model(model)?;
        return Ok(Some(if *source == AuthSource::Token {
            "Kiro CLI · KIRO_API_KEY".into()
        } else {
            client.account_label(source)
        }));
    }
    let mut route = cloud_route(id, source)?;
    if source.is_saved_key() || matches!(source, AuthSource::Account(_)) {
        let data = read_store(&storage_path())?;
        if !connected(&data, id, source) {
            return Err(format!(
                "No saved {} connection for {id}. Use /login to reconnect.",
                source.label()
            ));
        }
        if let AuthSource::Account(name) = source {
            let entry = &data["accounts"][id][name];
            if id == "anthropic" {
                anthropic::linked_profile(name, &entry["developer"])?;
            } else {
                check_pin(id, entry)?;
            }
        } else if let DirectModelProviderKind::Catalog(p) = kind {
            check_local(p, key_entry(&data, id, source))?;
            if let Some(key) = stored(&data, id, source) {
                check_key_plan(id, key)?;
            }
            if !key_fields(id).is_empty() {
                route = saved_route(id, key_entry(&data, id, source))?;
            }
        }
    }
    let DirectModelProviderKind::Catalog(p) = kind else {
        return Ok(None);
    };
    let spec = p
        .model(model)
        .ok_or("Unknown model for the selected provider. Choose one with /model.")?;
    let env = |name: &str| route_field(&route, name);
    if id == "coreweave" {
        cloud::coreweave_project(env).map_err(|e| e.message)?;
    }
    if matches!(id, "azure" | "anthropic-foundry") {
        cloud::azure_deployment(id, &json!({"model":model}), env).map_err(|e| e.message)?;
    }
    cloud::api_workspace(id, source, env).map_err(|e| e.message)?;
    let endpoint = catalog_api::endpoint(p, spec, model, source, env).map_err(|e| e.message)?;
    if !p.is_loopback() && key_fields(id).is_empty() && endpoint.starts_with(&spec.base) {
        return Ok(Some(spec.base.clone()));
    }
    Ok(Some(
        url::Url::parse(&endpoint)
            .map_err(|_| "Invalid provider URL.")?
            .origin()
            .ascii_serialization(),
    ))
}

pub(super) fn cloud_route(id: &str, source: &AuthSource) -> Result<Value, String> {
    let AuthSource::CloudProfile(name) = source else {
        return Ok(Value::Null);
    };
    let data = read_store(&storage_path())?;
    let route = &data["cloud"][id][name];
    if !route.is_object() {
        return Err(format!(
            "Missing cloud profile. Connect with /login cloud {id} {name}."
        ));
    }
    workload::validate_route(id, route)?;
    Ok(route.clone())
}

pub(super) fn auth_error(message: String) -> RuntimeError {
    RuntimeError::new(
        "provider_auth_missing",
        RuntimeErrorCategory::Provider,
        message,
    )
}

/// A turn can outlive a login. Keep the fingerprint in memory and only a keyed tag on disk.
#[derive(Clone, Default)]
pub(super) struct LoginPin {
    current: std::sync::OnceLock<ring::digest::Digest>,
    expected: Option<(TurnId, String)>,
}

impl std::fmt::Debug for LoginPin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LoginPin")
    }
}

impl LoginPin {
    fn replay_key(create: bool) -> Result<ring::hmac::Key, String> {
        let path = storage_path();
        let read = |data: &Value| {
            let key = data["loginReplayKey"]
                .as_str()
                .filter(|s| s.len() == 43)
                .ok_or("Cannot verify the original login. Check /login and start a new turn.")?;
            Ok(ring::hmac::Key::new(
                ring::hmac::HMAC_SHA256,
                key.as_bytes(),
            ))
        };
        let data = read_store(&path)?;
        if !create || !data["loginReplayKey"].is_null() {
            return read(&data);
        }
        update_store(&path, |data| {
            if data["loginReplayKey"].is_null() {
                data["loginReplayKey"] = json!(flows::secret_value()?);
            }
            read(data)
        })
    }

    pub(super) fn snapshot(&self, turn: &str) -> Option<String> {
        if let Some((_, tag)) = &self.expected {
            return Some(tag.clone());
        }
        let current = self.current.get()?;
        let message = [turn.as_bytes(), current.as_ref()].concat();
        // A storage error must not turn a protected snapshot into an unbound legacy one.
        Some(
            Self::replay_key(true)
                .map(|key| URL_SAFE_NO_PAD.encode(ring::hmac::sign(&key, &message).as_ref()))
                .unwrap_or_default(),
        )
    }

    pub(super) fn restore(snapshot: &ProviderTranscriptReplaySnapshot) -> Self {
        Self {
            current: Default::default(),
            expected: snapshot
                .login_binding
                .as_ref()
                .map(|tag| (snapshot.turn_id.clone(), tag.clone())),
        }
    }

    pub(super) fn check(&self, identity: &str) -> Result<(), String> {
        let changed =
            "The connection changed during this request. Check /login and start a new turn.";
        let current = ring::digest::digest(&ring::digest::SHA256, identity.as_bytes());
        if let Some((turn, tag)) = &self.expected
            && self.current.get().is_none()
        {
            if tag.is_empty() {
                return Err("OPPi couldn't save the original login check. Check the account store and start a new turn.".into());
            }
            let message = [turn.as_bytes(), current.as_ref()].concat();
            let expected = URL_SAFE_NO_PAD.decode(tag).map_err(|_| changed)?;
            ring::hmac::verify(&Self::replay_key(false)?, &message, &expected)
                .map_err(|_| changed)?;
        }
        if self.current.get_or_init(|| current).as_ref() != current.as_ref() {
            return Err(changed.into());
        }
        Ok(())
    }

    fn account(&self, entry: &Value) -> Result<(), String> {
        self.check(&login_id(entry))
    }
}

fn login_id(entry: &Value) -> String {
    // Keep old records readable without migrating them until the first token rotation.
    entry["loginId"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let access = entry["access"].as_str().unwrap_or_default();
            URL_SAFE_NO_PAD.encode(ring::digest::digest(
                &ring::digest::SHA256,
                access.as_bytes(),
            ))
        })
}

pub(super) fn secret_at(
    config: &DirectModelProviderConfig,
    route: &Value,
    rejected: Option<&str>,
    login: &LoginPin,
) -> Result<String, RuntimeError> {
    // Keep both the first attempt and its retry on the same saved destination.
    if matches!(config.auth_source, AuthSource::CloudProfile(_)) {
        return workload::access(config.kind.id(), route, rejected).map_err(auth_error);
    }
    resolve(config.kind, &config.auth_source, rejected, login).map_err(auth_error)
}

pub(super) fn resolve(
    kind: DirectModelProviderKind,
    source: &AuthSource,
    rejected: Option<&str>,
    login: &LoginPin,
) -> Result<String, String> {
    let id = kind.id();
    validate_source(kind, source)?;
    if source.is_cloud() {
        return workload::access(id, &cloud_route(id, source)?, rejected);
    }
    if *source == AuthSource::Token {
        return environment_token(id).ok_or_else(|| {
            format!(
                "Set {} to a current access token for this provider.",
                token_env(id).unwrap_or("the token variable")
            )
        });
    }
    if let AuthSource::Account(name) = source
        && id != "anthropic"
    {
        return account_token(id, name, "access", rejected, None, login);
    }
    let path = storage_path();
    let data = read_store(&path)?;
    let missing = || {
        format!(
            "No saved {} connection for {id}. Use /login to reconnect.",
            source.label()
        )
    };
    if let AuthSource::Account(name) = source
        && id == "anthropic"
    {
        if !connected(&data, id, source) {
            return Err(missing());
        }
        let developer = &data["accounts"][id][name]["developer"];
        login.check(&developer.to_string())?;
        return anthropic::access(name, developer, rejected);
    }
    let access = stored(&data, id, source).ok_or_else(missing)?;
    login.check(access)?;
    check_key_plan(id, access)?;
    if let DirectModelProviderKind::Catalog(p) = kind {
        check_local(p, key_entry(&data, id, source))?;
    }
    Ok(access.to_owned())
}

fn account_token(
    id: &str,
    name: &str,
    field: &str,
    rejected: Option<&str>,
    enterprise: Option<&str>,
    login: &LoginPin,
) -> Result<String, String> {
    let path = storage_path();
    let data = read_store(&path)?;
    let missing = || {
        if field == "usageAccess" {
            format!(
                "To see the Kilo balance, approve profile access with /login account kilo {name} --usage."
            )
        } else {
            format!("No saved account:{name} connection for {id}. Use /login to reconnect.")
        }
    };
    let validate = |entry: &Value| {
        if id == GITHUB_COPILOT_PROVIDER_ID && copilot_host(entry, None)?.as_deref() != enterprise {
            return Err("Copilot host changed. Check the selected profile.".to_string());
        }
        check_pin(id, entry)?;
        login.account(entry)
    };
    let entry = &data["accounts"][id][name];
    let access = entry[field]
        .as_str()
        .filter(|key| key_valid(key))
        .ok_or_else(missing)?;
    validate(entry)?;
    let stale = |entry: &Value| {
        entry["expires"].as_i64().unwrap_or_default() <= now_millis_i64()
            || rejected.is_some_and(|s| entry[field] == s)
    };
    if !stale(entry) {
        return Ok(access.to_owned());
    }
    // Re-read under the cross-process lock. Workers can share rotating refresh tokens.
    update_store(&path, |store| {
        let entry = &mut store["accounts"][id][name];
        if !entry.is_object() || !entry[field].is_string() {
            return Err(missing());
        }
        validate(entry)?;
        if stale(entry) {
            if id == "kilo" {
                // A crash after rotation must never leave the old token available for replay.
                let refresh = entry["refresh"].take();
                write_store(&path, store)?;
                store["accounts"][id][name]["refresh"] = refresh;
            }
            let entry = &mut store["accounts"][id][name];
            match flows::refresh(id, entry) {
                Ok(mut tokens) => {
                    tokens["loginId"] = json!(login_id(entry));
                    *entry = tokens;
                }
                Err(reason)
                    if reason == flows::REVOKED
                        || (id == "kilo"
                            && matches!(reason.as_str(), flows::NETWORK | flows::INVALID)) =>
                {
                    // A Kilo refresh response lost in transit may already have retired the token.
                    *entry =
                        json!({"clientId":entry["clientId"],"sub":entry["sub"],"reconnect":true});
                    if let Some(domain) = enterprise {
                        entry["enterpriseUrl"] = json!(domain);
                    }
                    return Ok(Err(format!(
                        "Reconnect with /login account {id} {name}. The previous token cannot be reused."
                    )));
                }
                // Commit the restored token if the server refused a rotation, e.g. a 429.
                Err(reason) if id == "kilo" => return Ok(Err(reason)),
                Err(reason) => return Err(reason),
            }
        }
        Ok(store["accounts"][id][name][field]
            .as_str()
            .filter(|s| key_valid(s))
            .map(str::to_owned)
            .ok_or_else(missing))
    })?
}

/// GitHub rotates the user's token separately from the short-lived Copilot gateway token.
pub(super) fn enterprise_gateway(
    agent: &ureq::Agent,
    name: &str,
    host: &str,
    rejected: Option<&str>,
    login: &LoginPin,
) -> Result<String, String> {
    let id = GITHUB_COPILOT_PROVIDER_ID;
    let path = storage_path();
    let cached = read_store(&path)?;
    let entry = &cached["accounts"][id][name];
    login.account(entry)?;
    if copilot_host(entry, None)?.as_deref() != Some(host) {
        return Err("The Copilot profile changed. Select it again.".into());
    }
    if let Some(key) = entry["gateway"].as_str().filter(|s| key_valid(s))
        && Some(key) != rejected
        && entry["gatewayExpires"].as_i64().unwrap_or_default() > now_millis_i64()
        && entry["expires"].as_i64().unwrap_or_default() > now_millis_i64()
    {
        return Ok(key.into());
    }
    let access = |rejected| account_token(id, name, "access", rejected, Some(host), login);
    let mut key = access(None)?;
    let gateway = |key: &str| providers::github_gateway(agent, key, Some(host));
    let (token, expires) = match gateway(&key) {
        Err(err) if err.code == "provider_auth_rejected" => {
            key = access(Some(&key))?;
            gateway(&key)
        }
        result => result,
    }
    .map_err(|e| {
        format!(
            "{} Reconnect with /login account github-copilot {name} --force.",
            e.message
        )
    })?;
    update_store(&path, |data| {
        let entry = &mut data["accounts"][id][name];
        login.account(entry)?;
        if entry["access"] != key || copilot_host(entry, None)?.as_deref() != Some(host) {
            return Err("The Copilot profile changed. Select it again.".into());
        }
        entry["gateway"] = json!(token);
        entry["gatewayExpires"] = json!(expires);
        Ok(token)
    })
}

pub fn key_env(p: PiProvider) -> &'static str {
    if cloud::setting(&p.spec().env).is_none()
        && let Some(alias) = p
            .spec()
            .aliases
            .iter()
            .find(|name| cloud::setting(name).is_some())
    {
        return alias;
    }
    &p.spec().env
}

pub(super) fn catalog_connection(
    p: PiProvider,
    source: &AuthSource,
    requested: Option<&str>,
    login: &LoginPin,
) -> Result<(String, Value), String> {
    if requested.is_some_and(|name| !source.is_environment() || !p.accepts_key(name)) {
        return Err("The key variable must belong to this provider.".into());
    }
    let mut route = Value::Null;
    let key = match source {
        AuthSource::Local if p.is_loopback() => String::new(),
        AuthSource::Environment => {
            let name = requested.unwrap_or_else(|| key_env(p));
            cloud::setting(name)
                .filter(|s| key_valid(s))
                .ok_or_else(|| format!("Set {name} to the selected provider’s API key."))?
        }
        source if source.is_saved_key() && !key_fields(p.id()).is_empty() => {
            let data = read_store(&storage_path())?;
            let key = stored(&data, p.id(), source)
                .ok_or("No saved key. Use /login key to reconnect.")?;
            let entry = key_entry(&data, p.id(), source);
            login.check(&entry.to_string())?;
            route = saved_route(p.id(), entry)?;
            key.to_owned()
        }
        _ => resolve(DirectModelProviderKind::Catalog(p), source, None, login)?,
    };
    check_key_plan(p.id(), &key)?;
    Ok((key, route))
}

pub(super) fn route_field(route: &Value, key: &str) -> Option<String> {
    if route.is_null() {
        cloud::setting(key)
    } else {
        route[key].as_str().map(str::to_owned)
    }
}

#[path = "model_list.rs"]
mod model_list;
pub use model_list::{provider_models, supports_model_list};

pub struct Grant {
    id: String,
    profile: String,
    previous: Value,
    credentials: Value,
}

impl Grant {
    pub fn save(mut self) -> Result<(String, AuthSource), String> {
        let granted =
            self.credentials["access"].is_string() || self.credentials["developer"].is_object();
        let verified = self.credentials["sub"].is_string();
        if self.id == "anthropic" {
            anthropic::linked_profile(&self.profile, &self.credentials["developer"])?;
        } else if granted {
            self.credentials["loginId"] = json!(flows::secret_value()?);
        }
        let selection = update_store(&storage_path(), |data| {
            let entries = &mut data["accounts"][&self.id];
            if !entries.is_null() && !entries.is_object() {
                return Err("Invalid account record.".into());
            }
            if entries[&self.profile] != self.previous {
                return Err("The connection changed during sign-in. Please start again.".into());
            }
            entries[&self.profile] = self.credentials;
            Ok((self.id, AuthSource::Account(self.profile)))
        })?;
        if !granted {
            let reason = if verified {
                "Signed in without ChatGPT plan permission."
            } else {
                "The sign-in code expired."
            };
            return Err(format!(
                "{reason} Use /login account openai {} to reconnect. No billing change.",
                selection.1.label().trim_start_matches("account:")
            ));
        }
        Ok(selection)
    }
}

#[path = "flows.rs"]
mod flows;
pub use flows::{
    BrowserLogin, CodexDevice, DeviceLogin, callback_port, codex_callback, codex_exchange,
    registration, sign_in_json,
};
