//! Explicit cloud credentials. No provider key fallback or external credential processes.
use super::*;
use cloud::setting;
use ring::{digest, rand, signature};

const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_STS: &str = "https://sts.googleapis.com/v1/token";
const GOOGLE_SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";
const IAM_URL: &str = "service_account_impersonation_url";
const IAM_ERROR: &str = "Check the Google service account, its IAM token grant and the requested lifetime. No fallback credential was used.";

const ADC_ERROR: &str = "Set GOOGLE_CLOUD_PROJECT and use a service account, authorized user or file-based OIDC credential with GOOGLE_APPLICATION_CREDENTIALS.";
const PROJECTED_ERROR: &str =
    "Expected a projected identity JWT or an absolute path to a local JWT file.";
const AWS_ERROR: &str = "Check AWS_REGION and your IAM credentials, profile, IAM Identity Center session or workload role.";
const ENTRA_ERROR: &str = "Set AZURE_TENANT_ID, AZURE_CLIENT_ID and exactly one of AZURE_CLIENT_SECRET or AZURE_FEDERATED_TOKEN_FILE for the selected Azure resource.";

fn adc_path() -> Option<PathBuf> {
    if let Some(path) = setting("GOOGLE_APPLICATION_CREDENTIALS") {
        return Some(PathBuf::from(path));
    }
    let dir = if cfg!(windows) {
        PathBuf::from(setting("APPDATA")?)
    } else {
        PathBuf::from(setting("HOME")?).join(".config")
    };
    Some(dir.join("gcloud/application_default_credentials.json"))
}

pub fn cloud_fields(id: &str) -> &'static [(&'static str, &'static str)] {
    const PROJECT: (&str, &str) = ("GOOGLE_CLOUD_PROJECT", "Billing project ID");
    const FILE: (&str, &str) = (
        "GOOGLE_APPLICATION_CREDENTIALS",
        "Absolute JSON path or adc",
    );
    match id {
        "google" => &[PROJECT, FILE],
        "anthropic-google" => &[
            (
                "ANTHROPIC_GOOGLE_CLOUD_PROJECT",
                "Claude billing project ID",
            ),
            (
                "ANTHROPIC_GOOGLE_CLOUD_WORKSPACE_ID",
                "Claude workspace ID · wrkspc_…",
            ),
            FILE,
        ],
        "google-vertex" => &[
            PROJECT,
            ("GOOGLE_CLOUD_LOCATION", "Location · e.g. global"),
            FILE,
        ],
        "amazon-bedrock" | "bedrock-mantle" | "anthropic-aws" => key_fields(id),
        _ => &[],
    }
}

fn local_file(path: &Path) -> bool {
    #[cfg(windows)]
    if !matches!(path.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return false;
    }
    path.is_absolute() && path.is_file()
}

fn adc_data(path: &Path) -> Result<Value, String> {
    if !local_file(path) {
        return Err(ADC_ERROR.into());
    }
    let file = fs::File::open(path).map_err(|_| ADC_ERROR)?;
    let mut data: Value = serde_json::from_reader(file.take(1024 * 1024)).map_err(|_| ADC_ERROR)?;
    // ADC can request one delegated service account. Never follow an arbitrary token URL.
    let wrapper = data["type"] == "impersonated_service_account";
    let delegated = data.get(IAM_URL).is_some();
    if wrapper && !delegated
        || data
            .get("universe_domain")
            .is_some_and(|v| v != "googleapis.com")
        || data
            .get("delegates")
            .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
        || (!delegated && data.get("service_account_impersonation").is_some())
        || (delegated && !wrapper && data["type"] != "external_account")
    {
        return Err(ADC_ERROR.into());
    }
    let source = if wrapper {
        &data["source_credentials"]
    } else {
        &data
    };
    if source.get("token_uri").is_some_and(|v| v != GOOGLE_TOKEN)
        || source
            .get("universe_domain")
            .is_some_and(|v| v != "googleapis.com")
        || (wrapper
            && [IAM_URL, "service_account_impersonation", "delegates"]
                .iter()
                .any(|k| source.get(*k).is_some()))
    {
        return Err(ADC_ERROR.into());
    }
    let mut credentials = match source["type"].as_str() {
        Some("authorized_user" | "service_account") if !wrapper => return Ok(data),
        Some("authorized_user" | "service_account") => data["source_credentials"].take(),
        Some("external_account") => google_external(source)?,
        _ => return Err(ADC_ERROR.into()),
    };
    if delegated {
        let url = data[IAM_URL].as_str().ok_or(IAM_ERROR)?;
        let name = url
            .strip_prefix("https://iamcredentials.googleapis.com/v1/projects/-/serviceAccounts/")
            .and_then(|s| s.strip_suffix(":generateAccessToken"))
            .ok_or(IAM_ERROR)?;
        if !valid_google_account(name) {
            return Err(IAM_ERROR.into());
        }
        let options = data.get("service_account_impersonation");
        if options.is_some_and(|v| {
            !v.as_object()
                .is_some_and(|o| o.keys().all(|k| k == "token_lifetime_seconds"))
        }) {
            return Err(IAM_ERROR.into());
        }
        let lifetime = match options.and_then(|v| v.get("token_lifetime_seconds")) {
            None => 3600,
            Some(s) => s
                .as_u64()
                .filter(|s| (600..=43200).contains(s))
                .ok_or(IAM_ERROR)?,
        };
        credentials[IAM_URL] = json!(url);
        credentials["lifetime"] = json!(lifetime);
    }
    Ok(credentials)
}
fn valid_google_account(value: &str) -> bool {
    if (10..=30).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    value
        .strip_suffix(".gserviceaccount.com")
        .and_then(|s| s.split_once('@'))
        .is_some_and(|(user, host)| cloud::simple(user) && host.split('.').all(cloud::simple))
}

fn google_service_token(url: &str, seconds: u64, source: &Value) -> Result<Value, String> {
    let token = source["access_token"]
        .as_str()
        .filter(|s| key_valid(s))
        .ok_or(IAM_ERROR)?;
    if source["expires_in"].as_i64().is_none_or(|s| s <= 0)
        || source.get("token_type").is_some_and(|v| v != "Bearer")
    {
        return Err(IAM_ERROR.into());
    }
    let result = flows::response(
        flows::http("POST", url)
            .set("authorization", &format!("Bearer {token}"))
            .send_json(json!({"scope":[GOOGLE_SCOPE],"lifetime":format!("{seconds}s")})),
    )
    .map_err(|_| IAM_ERROR)?;
    let access = result["accessToken"]
        .as_str()
        .filter(|s| key_valid(s))
        .ok_or(IAM_ERROR)?;
    let expires = time::OffsetDateTime::parse(
        result["expireTime"].as_str().ok_or(IAM_ERROR)?,
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|_| IAM_ERROR)?
    .unix_timestamp();
    let ttl = expires - now_millis_i64() / 1000;
    if ttl <= 0 {
        return Err(IAM_ERROR.into());
    }
    Ok(json!({"access_token":access,"expires_in":ttl.min(seconds as i64)}))
}

pub(super) fn validate_route(id: &str, route: &Value) -> Result<(), String> {
    let get = |key: &str| route_field(route, key);
    if cloud_fields(id).is_empty()
        || !route.is_object()
        || cloud_fields(id)
            .iter()
            .any(|(key, _)| !route[*key].is_string())
    {
        return Err("Check the saved cloud profile settings.".into());
    }
    if matches!(id, "google" | "google-vertex" | "anthropic-google") {
        if id == "anthropic-google" {
            cloud::claude_project(get).map_err(|e| e.message)?;
            cloud::workspace(id, get).map_err(|e| e.message)?;
        } else {
            cloud::project(get).map_err(|e| e.message)?;
            cloud::location(get).map_err(|e| e.message)?;
        }
        let file = get("GOOGLE_APPLICATION_CREDENTIALS").ok_or(ADC_ERROR)?;
        if !local_file(Path::new(&file)) {
            return Err("The selected Google credential file is unavailable. Restore the file or choose another profile.".into());
        }
    } else {
        cloud::region(get).map_err(|e| e.message)?;
        if id == "anthropic-aws" {
            cloud::workspace(id, get).map_err(|e| e.message)?;
        }
    }
    Ok(())
}

pub fn save_cloud_profile(id: &str, name: &str, values: &[String]) -> Result<(), String> {
    let fields = cloud_fields(id);
    if !AuthSource::valid_profile(name) || fields.is_empty() || values.len() != fields.len() {
        return Err("Check the cloud profile name and settings.".into());
    }
    let mut route = json!({});
    for ((field, _), value) in fields.iter().zip(values) {
        let value = value.trim();
        if *field == "GOOGLE_APPLICATION_CREDENTIALS" {
            let path = if value == "adc" {
                adc_path().ok_or(ADC_ERROR)?
            } else {
                PathBuf::from(value)
            };
            if let Some(target) = adc_data(&path)?.get(IAM_URL) {
                route[IAM_URL] = target.clone();
            }
            route[*field] = json!(path.to_str().ok_or(ADC_ERROR)?);
        } else {
            if oppi_protocol::contains_provider_credential(value) {
                return Err("Enter the project or region, never a secret.".into());
            }
            route[*field] = json!(value);
        }
    }
    validate_route(id, &route)?;
    update_store(&storage_path(), |data| {
        if !data["cloud"][id][name].is_null() {
            return Err("A profile with that name already exists. Choose another name or remove the old profile in /logout manage.".into());
        }
        data["cloud"][id][name] = route;
        Ok(())
    })
}

pub(super) fn projected_jwt(
    path: Option<&str>,
    token: Option<String>,
    json_field: Option<&str>,
) -> Result<String, String> {
    let token = match (path, token) {
        (None, Some(jwt)) => jwt,
        (Some(path), None) => {
            let path = PathBuf::from(path);
            if !local_file(&path) {
                return Err(PROJECTED_ERROR.into());
            }
            let mut data = String::new();
            fs::File::open(path)
                .and_then(|f| f.take(65_537).read_to_string(&mut data))
                .map_err(|_| PROJECTED_ERROR)?;
            if data.len() > 65_536 {
                return Err(PROJECTED_ERROR.into());
            }
            if let Some(field) = json_field {
                let v: Value = serde_json::from_str(&data).map_err(|_| PROJECTED_ERROR)?;
                v[field].as_str().ok_or(PROJECTED_ERROR)?.to_owned()
            } else {
                data.trim().to_owned()
            }
        }
        _ => return Err("Supply exactly one projected identity token or token file.".into()),
    };
    if token.len() > 65_536
        || token.split('.').count() != 3
        || !token.split('.').all(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
    {
        return Err(PROJECTED_ERROR.into());
    }
    Ok(token)
}

fn google_external(data: &Value) -> Result<Value, String> {
    let source = &data["credential_source"];
    let audience = data["audience"].as_str().ok_or(ADC_ERROR)?;
    let parts: Vec<_> = audience.split('/').collect();
    if data["token_url"] != GOOGLE_STS
        || data["subject_token_type"] != "urn:ietf:params:oauth:token-type:jwt"
        || ["workforce_pool_user_project", "client_id", "client_secret"]
            .iter()
            .any(|k| data.get(k).is_some())
        || !matches!(parts.as_slice(), ["", "", "iam.googleapis.com", "projects", number, "locations", "global", "workloadIdentityPools", pool, "providers", provider]
           if number.parse::<u64>().is_ok_and(|n| n>0) && cloud::simple(pool) && cloud::simple(provider))
        || !source
            .as_object()
            .is_some_and(|o| o.keys().all(|k| matches!(k.as_str(), "file" | "format")))
    {
        return Err(ADC_ERROR.into());
    }
    let field = match source.get("format") {
        None => None,
        Some(fmt) if fmt["type"] == "text" => None,
        Some(fmt) if fmt["type"] == "json" => {
            Some(fmt["subject_token_field_name"].as_str().ok_or(ADC_ERROR)?)
        }
        _ => return Err(ADC_ERROR.into()),
    };
    let token = projected_jwt(source["file"].as_str(), None, field)?;
    Ok(json!({"type":"external_account","audience":audience,"subject_token":token}))
}

pub(super) fn ready(id: &str) -> Result<(), String> {
    match id {
        "anthropic" => return anthropic::ready(),
        "google" | "google-vertex" | "anthropic-google" => {
            cloud::binding(id).map_err(|e| e.message)?;
            if !adc_path().is_some_and(|p| p.is_file()) {
                return Err(ADC_ERROR.into());
            }
        }
        "azure" | "anthropic-foundry" => {
            cloud::binding(id).map_err(|e| e.message)?;
            if ["AZURE_TENANT_ID", "AZURE_CLIENT_ID"]
                .iter()
                .any(|k| !setting(k).is_some_and(|s| key_valid(&s)))
                || setting("AZURE_CLIENT_SECRET").is_some()
                    == setting("AZURE_FEDERATED_TOKEN_FILE").is_some()
                || setting("AZURE_CLIENT_SECRET").is_some_and(|s| !key_valid(&s))
                || setting("AZURE_FEDERATED_TOKEN_FILE")
                    .is_some_and(|s| !PathBuf::from(s).is_file())
            {
                return Err(ENTRA_ERROR.into());
            }
        }
        "amazon-bedrock" | "bedrock-mantle" | "anthropic-aws" => {
            if id == "anthropic-aws" {
                cloud::workspace(id, setting).map_err(|e| e.message)?;
            }
            cloud::region(setting).map_err(|e| e.message)?;
            if setting("AWS_ACCESS_KEY_ID").is_some() != setting("AWS_SECRET_ACCESS_KEY").is_some()
            {
                return Err(AWS_ERROR.into());
            }
        }
        _ => return Err("Cloud credentials are unavailable for this provider.".into()),
    }
    Ok(())
}

fn assertion(data: &Value) -> Result<String, String> {
    let email = data["client_email"]
        .as_str()
        .filter(|s| key_valid(s))
        .ok_or(ADC_ERROR)?;
    let pem = data["private_key"].as_str().ok_or(ADC_ERROR)?.trim();
    let raw = pem
        .strip_prefix("-----BEGIN PRIVATE KEY-----")
        .and_then(|s| s.strip_suffix("-----END PRIVATE KEY-----"))
        .ok_or(ADC_ERROR)?;
    let mut der = STANDARD
        .decode(raw.split_ascii_whitespace().collect::<String>())
        .map_err(|_| ADC_ERROR)?;
    let key = signature::RsaKeyPair::from_pkcs8(&der);
    der.fill(0);
    let key = key.map_err(|_| ADC_ERROR)?;
    let now = now_millis_i64() / 1000;
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let claims =
        json!({"aud":GOOGLE_TOKEN,"iss":email,"scope":GOOGLE_SCOPE,"iat":now,"exp":now+3600});
    let body = format!("{header}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
    let mut sig = vec![0; key.public().modulus_len()];
    key.sign(
        &signature::RSA_PKCS1_SHA256,
        &rand::SystemRandom::new(),
        body.as_bytes(),
        &mut sig,
    )
    .map_err(|_| ADC_ERROR)?;
    Ok(format!("{body}.{}", URL_SAFE_NO_PAD.encode(sig)))
}

struct CachedToken {
    access: String,
    expires: i64,
}

// Only competing renewals of the same credential should wait on one another.
type TokenSlot = Arc<Mutex<Option<CachedToken>>>;
fn cloud_token_slot(identity: digest::Digest) -> Result<TokenSlot, String> {
    static CACHE: Mutex<VecDeque<(digest::Digest, TokenSlot)>> = Mutex::new(VecDeque::new());
    let mut cache = CACHE
        .lock()
        .map_err(|_| "Cloud credential cache unavailable.")?;
    let now = now_millis_i64();
    cache.retain(|(_, slot)| {
        Arc::strong_count(slot) > 1
            || slot
                .try_lock()
                .is_ok_and(|token| token.as_ref().is_some_and(|t| t.expires > now))
    });
    if let Some((_, slot)) = cache
        .iter()
        .find(|(key, _)| key.as_ref() == identity.as_ref())
    {
        return Ok(slot.clone());
    }
    if cache.len() >= 32 {
        if let Some(index) = cache
            .iter()
            .position(|(_, slot)| Arc::strong_count(slot) == 1)
        {
            cache.remove(index);
        } else {
            return Ok(TokenSlot::default());
        }
    }
    let slot = TokenSlot::default();
    cache.push_back((identity, slot.clone()));
    Ok(slot)
}

pub(super) fn access(id: &str, route: &Value, rejected: Option<&str>) -> Result<String, String> {
    let binding;
    let bound = if route.is_null() {
        ready(id)?;
        binding = cloud::binding(id).map_err(|e| e.message)?;
        &binding
    } else {
        validate_route(id, route)?;
        route
    };
    let (url, credentials) = match id {
        "anthropic" => (
            "https://api.anthropic.com/v1/oauth/token".to_owned(),
            anthropic::federation(None)?,
        ),
        "google" | "google-vertex" | "anthropic-google" => {
            let path = if route.is_null() {
                adc_path()
            } else {
                route["GOOGLE_APPLICATION_CREDENTIALS"]
                    .as_str()
                    .map(PathBuf::from)
            };
            let data = adc_data(&path.ok_or(ADC_ERROR)?)?;
            if !route.is_null() && data.get(IAM_URL) != route.get(IAM_URL) {
                return Err("The delegated Google service account changed. Review the file and relink in /login.".into());
            }
            if data["type"] == "external_account" {
                (GOOGLE_STS.to_string(), data)
            } else {
                (GOOGLE_TOKEN.to_string(), data)
            }
        }
        "azure" | "anthropic-foundry" => (
            format!(
                "https://login.microsoftonline.com/{}/oauth2/v2.0/token",
                cloud::tenant().map_err(|e| e.message)?
            ),
            if let Some(file) = setting("AZURE_FEDERATED_TOKEN_FILE") {
                json!({"type":"azure","client_id":setting("AZURE_CLIENT_ID"),"assertion":projected_jwt(Some(&file),None,None)?})
            } else {
                json!({"type":"azure","client_id":setting("AZURE_CLIENT_ID"),"client_secret":setting("AZURE_CLIENT_SECRET")})
            },
        ),
        _ => return Err("This cloud provider requires request signing.".into()),
    };
    mint(id, &url, credentials, bound, rejected)
}

pub(super) fn mint(
    id: &str,
    url: &str,
    credentials: Value,
    bound: &Value,
    rejected: Option<&str>,
) -> Result<String, String> {
    let mut hash = digest::Context::new(&digest::SHA256);
    hash.update(url.as_bytes());
    hash.update(credentials.to_string().as_bytes());
    hash.update(id.as_bytes());
    hash.update(bound.to_string().as_bytes());
    let slot = cloud_token_slot(hash.finish())?;
    let mut cache = slot
        .lock()
        .map_err(|_| "Cloud credential cache unavailable.")?;
    if let Some(entry) = cache.as_ref()
        && entry.expires > now_millis_i64()
        && rejected != Some(entry.access.as_str())
    {
        return Ok(entry.access.clone());
    }
    *cache = None;
    let field = |k: &str| {
        credentials[k]
            .as_str()
            .filter(|s| key_valid(s))
            .ok_or(ADC_ERROR)
    };
    let post = flows::http("POST", url);
    let response = match (id, credentials["type"].as_str()) {
        ("anthropic", _) => post.send_json(&credentials),
        ("azure" | "anthropic-foundry", Some("azure")) => {
            let mut form = vec![
                ("grant_type", "client_credentials"),
                ("client_id", field("client_id")?),
                ("scope", cloud::entra_scope(id)),
            ];
            if let Some(jwt) = credentials["assertion"].as_str() {
                form.push((
                    "client_assertion_type",
                    "urn:ietf:params:oauth:client-assertion-type:jwt-bearer",
                ));
                form.push(("client_assertion", jwt));
            } else {
                form.push(("client_secret", field("client_secret")?));
            }
            post.send_form(&form)
        }
        ("google" | "google-vertex" | "anthropic-google", Some("external_account")) => post
            .send_form(&[
                (
                    "grant_type",
                    "urn:ietf:params:oauth:grant-type:token-exchange",
                ),
                ("audience", field("audience")?),
                ("scope", GOOGLE_SCOPE),
                (
                    "requested_token_type",
                    "urn:ietf:params:oauth:token-type:access_token",
                ),
                ("subject_token_type", "urn:ietf:params:oauth:token-type:jwt"),
                (
                    "subject_token",
                    credentials["subject_token"].as_str().ok_or(ADC_ERROR)?,
                ),
            ]),
        (_, Some("authorized_user")) => post.send_form(&[
            ("grant_type", "refresh_token"),
            ("client_id", field("client_id")?),
            ("client_secret", field("client_secret")?),
            ("refresh_token", field("refresh_token")?),
        ]),
        (_, Some("service_account")) => post.send_form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
            ("assertion", &assertion(&credentials)?),
        ]),
        _ => return Err(ADC_ERROR.into()),
    };
    let raw = flows::response(response).map_err(|_| match id {
        "anthropic" => "Claude Console federation failed. Check the identity, rule and workspace.",
        "azure" | "anthropic-foundry" => ENTRA_ERROR,
        _ => ADC_ERROR,
    })?;
    let raw = if matches!(id, "google" | "google-vertex" | "anthropic-google")
        && let Some(url) = credentials[IAM_URL].as_str()
    {
        google_service_token(
            url,
            credentials["lifetime"].as_u64().ok_or(IAM_ERROR)?,
            &raw,
        )?
    } else {
        raw
    };
    let access = if id == "anthropic" {
        if raw["token_type"] != "Bearer"
            || !matches!(raw["scope"].as_str(),Some("workspace:inference"|"workspace:developer"))
        {
            return Err(
                "Use a Claude Console federation rule scoped to workspace:inference or workspace:developer.".into(),
            );
        }
        anthropic::developer_token(&raw)
    } else {
        raw["access_token"].as_str().filter(|s| key_valid(s))
    }
    .ok_or("Missing cloud access token.")?
    .to_owned();
    let ttl = raw["expires_in"]
        .as_i64()
        .filter(|s| *s > 0)
        .ok_or("Invalid cloud token lifetime.")?
        .min(86400);
    *cache = Some(CachedToken {
        access: access.clone(),
        expires: now_millis_i64() + (ttl - 60).max(0) * 1000,
    });
    Ok(access)
}

fn iam(region: &str, profile: Option<&str>) -> Result<aws_credential_types::Credentials, String> {
    if profile.is_none()
        && let Some(access) = setting("AWS_ACCESS_KEY_ID")
    {
        let secret = setting("AWS_SECRET_ACCESS_KEY").ok_or(AWS_ERROR)?;
        let session = setting("AWS_SESSION_TOKEN");
        if !key_valid(&access)
            || !key_valid(&secret)
            || session.as_ref().is_some_and(|s| !key_valid(s))
        {
            return Err(AWS_ERROR.into());
        }
        return Ok(aws_credential_types::Credentials::new(
            access,
            secret,
            session,
            None,
            "OPPi IAM environment",
        ));
    }
    use aws_config::{profile::ProfileFileCredentialsProvider, provider_config::ProviderConfig};
    use aws_credential_types::provider::ProvideCredentials;
    use aws_smithy_http_client::{Builder, tls};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| AWS_ERROR)?;
    runtime.block_on(async {
        let http = Builder::new()
            .tls_provider(tls::Provider::Rustls(tls::rustls_provider::CryptoMode::Ring)).build_https();
        let config = ProviderConfig::without_region().with_http_client(http)
            .with_region(Some(aws_config::Region::new(region.to_owned())));
        let timeout = Duration::from_secs(20);
        if let Some(name) = profile {
            // Profile-only resolution must fail when the chosen identity is missing.
            let builder = ProfileFileCredentialsProvider::builder().configure(&config).profile_name(name);
            #[cfg(test)]
            #[allow(deprecated)] // Test-only reexports avoid adding aws-runtime just for the in-memory file builder.
            let builder = {
                use aws_config::profile::profile_file::{ProfileFiles,ProfileFileKind};
                builder.profile_files(ProfileFiles::builder()
                    .include_default_credentials_file(false)
                    .include_default_config_file(false)
                    .with_contents(ProfileFileKind::Config,"")
                    .with_contents(ProfileFileKind::Credentials, "[studio]\naws_access_key_id=AKIDPROFILE\naws_secret_access_key=test-profile-secret\n")
                    .build())
            };
            let provider = builder.build();
            return tokio::time::timeout(timeout,provider.provide_credentials()).await.map_err(|_|AWS_ERROR)?.map_err(|_|AWS_ERROR.to_string());
        }
        #[cfg(test)]
        return Err(AWS_ERROR.into());
        #[cfg(not(test))]
        {
            let chain = aws_config::default_provider::credentials::DefaultCredentialsChain::builder()
                .configure(config).region(aws_config::Region::new(region.to_owned())).build().await;
            tokio::time::timeout(timeout, chain.provide_credentials()).await
                .map_err(|_|AWS_ERROR)?.map_err(|_| AWS_ERROR.to_string())
        }
    })
}

pub(in super::super) fn aws_request(
    agent: &ureq::Agent,
    id: &str,
    endpoint: &str,
    body: Option<&Value>,
    source: &AuthSource,
    env: impl Fn(&str) -> Option<String>,
) -> Result<(String, Result<ureq::Response, ureq::Error>), RuntimeError> {
    use aws_sigv4::{
        http_request::{SignableBody, SignableRequest, SigningSettings, sign},
        sign::v4,
    };
    let region = cloud::region(&env)?;
    let auth_error = || {
        RuntimeError::new(
            "provider_auth_missing",
            RuntimeErrorCategory::Provider,
            AWS_ERROR,
        )
    };
    let profile = if let AuthSource::CloudProfile(name) = source {
        Some(name.as_str())
    } else {
        ready(id).map_err(|_| auth_error())?;
        None
    };
    let identity = iam(&region, profile).map_err(|_| auth_error())?.into();
    let service = match id {
        "bedrock-mantle" => "bedrock-mantle",
        "anthropic-aws" => "aws-external-anthropic",
        "amazon-bedrock" => "bedrock",
        _ => return Err(auth_error()),
    };
    let params = v4::SigningParams::builder()
        .identity(&identity)
        .region(&region)
        .name(service)
        .time(SystemTime::now())
        .settings(SigningSettings::default())
        .build()
        .map_err(|_| auth_error())?
        .into();
    let payload = body.map(Value::to_string).unwrap_or_default();
    let method = if body.is_some() { "POST" } else { "GET" };
    let mut headers = Vec::new();
    if body.is_some() {
        headers.push(("content-type", "application/json"));
        if endpoint.ends_with("/anthropic/v1/messages") {
            headers.push(("anthropic-version", "2023-06-01"));
        }
    }
    let workspace;
    if id == "anthropic-aws" {
        workspace = cloud::workspace(id, env)?;
        headers.push(("anthropic-workspace-id", workspace.as_str()));
        headers.push(("anthropic-version", cloud::WORKSPACE_VERSION));
    }
    let signable = SignableRequest::new(
        method,
        endpoint,
        headers.iter().copied(),
        SignableBody::Bytes(payload.as_bytes()),
    )
    .map_err(|_| auth_error())?;
    let (instructions, _) = sign(signable, &params)
        .map_err(|_| auth_error())?
        .into_parts();
    #[cfg(test)]
    let endpoint = &fixture_url(endpoint);
    let mut req = agent
        .request(method, endpoint)
        .set("user-agent", concat!("OPPi/", env!("CARGO_PKG_VERSION")))
        .set(
            "accept",
            if body.is_none() {
                "application/json"
            } else if id == "amazon-bedrock" {
                "application/vnd.amazon.eventstream"
            } else {
                "text/event-stream"
            },
        );
    for (name, value) in headers.into_iter().chain(instructions.headers()) {
        req = req.set(name, value);
    }
    let response = if body.is_some() {
        req.send_bytes(payload.as_bytes())
    } else {
        req.call()
    };
    Ok((endpoint.to_owned(), response))
}
