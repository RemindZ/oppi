//! Public-client sign-in. Credentials are committed by the UI only after a completed, uncancelled grant.
use super::*;
use url::Url;

const DIRECT: &str = "chatgpt.tokens.use.direct";
const RESOURCE: &str = "https://api.openai.com/v1";
const ISSUER: &str = "https://auth.openai.com";
const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
const DYNAMIC: &str = "dynamic_agent_client";
pub(super) const INVALID: &str = "Incomplete or invalid response from the sign-in service.";
const AGAIN: &str =
    "The account needs a new sign-in. Use /login account with the same provider and profile.";
pub(super) const REVOKED: &str =
    "The authorization is no longer valid. Reconnect this profile with /login account.";
const KILO_ISSUER: &str = "https://uts.kiloapps.io";
const KILO_RESOURCE: &str = "https://ai-gateway.kilo.ai";
const KILO_SCOPE: &str = "kilo-gateway:inference";
const KILO_PROFILE: &str = "kilo-gateway:profile.read";
fn kilo_scope(usage: bool) -> &'static str {
    if usage {
        "kilo-gateway:inference kilo-gateway:profile.read"
    } else {
        KILO_SCOPE
    }
}
pub(super) const NETWORK: &str =
    "Could not reach the sign-in service. Check the connection and try again.";

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::getrandom(&mut bytes).map_err(|_| "Cannot generate secure login state.")?;
    Ok(bytes)
}
pub(super) fn secret_value() -> Result<String, String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}

fn host_id(store: &mut Value) -> Result<String, String> {
    if store["hostId"].is_null() {
        let mut bytes = random::<16>()?;
        bytes[6] = (bytes[6] & 15) | 64;
        bytes[8] = (bytes[8] & 63) | 128;
        let h = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        store["hostId"] = json!(format!(
            "urn:uuid:{}-{}-{}-{}-{}",
            &h[..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..]
        ));
    }
    field(store, "hostId").map(str::to_string)
}

fn field<'a>(data: &'a Value, key: &str) -> Result<&'a str, String> {
    data[key]
        .as_str()
        .filter(|s| key_valid(s))
        .ok_or_else(|| INVALID.into())
}

pub(super) fn http(method: &str, url: &str) -> ureq::Request {
    #[cfg(test)]
    let url = &fixture_url(url);
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(10))
        .build()
        .request(method, url)
        .set("user-agent", concat!("OPPi/", env!("CARGO_PKG_VERSION")))
        .set("accept", "application/json")
}

pub(super) fn response(result: Result<ureq::Response, ureq::Error>) -> Result<Value, String> {
    match result {
        Ok(r) => sign_in_json(r),
        Err(ureq::Error::Status(401 | 403, _)) => Err(AGAIN.into()),
        Err(ureq::Error::Status(code, _)) => Err(format!(
            "Sign-in service returned HTTP {code}. No billing method was changed."
        )),
        Err(_) => Err(NETWORK.into()),
    }
}

pub fn sign_in_json(r: ureq::Response) -> Result<Value, String> {
    if !(200..300).contains(&r.status()) {
        return Err("The sign-in service returned an unexpected redirect.".into());
    }
    serde_json::from_reader(r.into_reader().take(1024 * 1024)).map_err(|_| INVALID.into())
}

fn token_url(id: &str, enterprise: Option<&str>) -> Result<String, String> {
    Ok(match id {
        "openai" => "https://auth.openai.com/api/accounts/oauth/token",
        "github-copilot" => {
            return Ok(format!(
                "https://{}/login/oauth/access_token",
                enterprise.unwrap_or(GITHUB_COPILOT_DEFAULT_DOMAIN)
            ));
        }
        "xai" => "https://auth.x.ai/oauth2/token",
        "kimi-coding" => "https://auth.kimi.com/api/oauth/token",
        "kimi-code-global" => "https://auth.kimi.ai/api/oauth/token",
        "radius" => "https://radius.pi.dev/v1/oauth/token",
        "kilo" => "https://uts.kiloapps.io/token",
        "gitlab-duo" => "https://gitlab.com/oauth/token",
        "stencil" => "https://auth.stencil.so/oauth/token",
        "google" | "google-vertex" | "anthropic-google" => "https://oauth2.googleapis.com/token",
        "snowflake" => {
            return Ok(format!(
                "{}/oauth/token-request",
                cloud::snow_origin().map_err(|e| e.message)?
            ));
        }
        "azure" | "anthropic-foundry" => {
            return Ok(format!(
                "https://login.microsoftonline.com/{}/oauth2/v2.0/token",
                cloud::tenant().map_err(|e| e.message)?
            ));
        }
        _ => return Err("No account token endpoint for this provider.".into()),
    }
    .into())
}

fn exchange(id: &str, fields: &[(&str, &str)], enterprise: Option<&str>) -> Result<Value, String> {
    let mut fields = fields.to_vec();
    let secret;
    if matches!(id, "google" | "google-vertex" | "anthropic-google") {
        secret = cloud::setting("OPPI_GOOGLE_CLIENT_SECRET")
            .filter(|v| key_valid(v))
            .ok_or("Set OPPI_GOOGLE_CLIENT_SECRET for your Google Desktop OAuth application.")?;
        fields.push(("client_secret", &secret));
    }
    if id == "kilo" {
        fields.push(("resource", KILO_RESOURCE));
    }
    let url = token_url(id, enterprise)?;
    let mut res = http("POST", &url).send_form(&fields);
    if matches!(id, "kimi-coding" | "kimi-code-global")
        && fields.contains(&("grant_type", "refresh_token"))
    {
        // Kimi allows retrying a failed refresh. Other issuers can retire a token on its first use.
        for delay in [1, 2, 4] {
            if !matches!(
                res,
                Err(ureq::Error::Transport(_) | ureq::Error::Status(429 | 500..=599, _))
            ) {
                break;
            }
            if !cfg!(test) {
                std::thread::sleep(Duration::from_secs(delay));
            }
            res = http("POST", &url).send_form(&fields);
        }
        if matches!(res, Err(ureq::Error::Status(401 | 403, _))) {
            return Err(REVOKED.into());
        }
    }
    match res {
        Err(ureq::Error::Status(429, r))
            if id == "kilo" && fields.contains(&("grant_type", "refresh_token")) =>
        {
            let wait = r
                .header("Retry-After")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(30);
            Err(format!(
                "Kilo limits refresh attempts. Wait {wait}s before retrying. Your login is still saved."
            ))
        }
        Err(ureq::Error::Status(500..=599, _)) if id == "kilo" => Err(REVOKED.into()),
        Err(ureq::Error::Status(400 | 401 | 428 | 429, r)) => {
            let body: Value =
                serde_json::from_reader(r.into_reader().take(16384)).unwrap_or_default();
            match body["error"].as_str().or_else(||body["error"]["code"].as_str()){
                Some(code @ ("authorization_pending"|"slow_down"))=>Ok(json!({"error":code,"interval":body["interval"]})),
                Some("access_denied")=>Err("The sign-in request was declined.".into()),
                Some("expired_token")=>Err("The code expired. Start a new sign-in.".into()),
                Some("invalid_grant"|"bad_refresh_token"|"invalid_refresh_token"|"refresh_token_expired"|"refresh_token_invalidated"|"refresh_token_reused"|"token_expired")=>Err(REVOKED.into()),
                _=>Err("The provider rejected the authorization request. Check the app registration or sign in again.".into())
            }
        }
        other => response(other),
    }
}

fn trusted_url(value: &str, domains: &[&str]) -> Result<Url, String> {
    let u = Url::parse(value).map_err(|_| INVALID)?;
    if u.scheme() != "https"
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
        || !u.host_str().is_some_and(|host| {
            domains
                .iter()
                .any(|d| host == *d || host.ends_with(&format!(".{d}")))
        })
    {
        return Err("The sign-in service returned an untrusted browser address.".into());
    }
    Ok(u)
}

fn verify_id(
    token: &str,
    client: &str,
    nonce: Option<&str>,
    keys: &Value,
    now: i64,
) -> Result<String, String> {
    let err = "Could not verify the OpenAI identity. No connection was changed.";
    let (signed, sig) = token.rsplit_once('.').ok_or(err)?;
    let (header, claims) = signed.split_once('.').ok_or(err)?;
    let decode = |s: &str| URL_SAFE_NO_PAD.decode(s).map_err(|_| err);
    let json_part = |s: &str| serde_json::from_slice::<Value>(&decode(s)?).map_err(|_| err);
    let header = json_part(header)?;
    let kid = field(&header, "kid")?;
    if header["alg"] != "RS256" || header.get("crit").is_some() {
        return Err(err.into());
    }
    let key = keys["keys"]
        .as_array()
        .and_then(|keys| {
            keys.iter().find(|k| {
                k["kid"] == kid
                    && k["kty"] == "RSA"
                    && (k["alg"].is_null() || k["alg"] == "RS256")
                    && (k["use"].is_null() || k["use"] == "sig")
            })
        })
        .ok_or(err)?;
    let public = ring::signature::RsaPublicKeyComponents {
        n: decode(field(key, "n")?)?,
        e: decode(field(key, "e")?)?,
    };
    public
        .verify(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            signed.as_bytes(),
            &decode(sig)?,
        )
        .map_err(|_| err)?;
    let claims = json_part(claims)?;
    let aud = &claims["aud"];
    let valid_aud = aud == client
        || aud.as_array().is_some_and(|a| {
            a.iter().any(|c| c == client) && (a.len() == 1 || claims["azp"] == client)
        });
    if claims["iss"] != ISSUER
        || !valid_aud
        || (!claims["azp"].is_null() && claims["azp"] != client)
        || claims["exp"].as_i64().is_none_or(|t| t <= now)
        || claims["nbf"].as_i64().is_some_and(|t| t > now)
        || claims["iat"].as_i64().is_some_and(|t| t > now + 60)
        || nonce.is_some_and(|n| claims["nonce"] != n)
    {
        return Err(err.into());
    }
    field(&claims, "sub").map(str::to_owned)
}

// The top-level token mirrors the first scope. Only issued_tokens identifies each purpose.
fn kilo_tokens<'a>(
    raw: &'a Value,
    usage: bool,
    entry: &mut Value,
) -> Result<(&'a str, i64), String> {
    let mut access = None;
    let mut profile = None;
    let mut ttl = i64::MAX;
    let tokens = raw["issued_tokens"].as_array().ok_or(INVALID)?;
    for item in tokens {
        if item["audience"] != "kilo-gateway" || item["token_type"] != "Bearer" {
            return Err(INVALID.into());
        }
        let value = field(item, "access_token")?;
        match item["scope"].as_str() {
            Some(KILO_SCOPE) if access.is_none() => access = Some(value),
            Some(KILO_PROFILE) if usage && profile.is_none() => profile = Some(value),
            _ => return Err(INVALID.into()),
        }
        ttl = ttl.min(
            item["expires_in"]
                .as_i64()
                .filter(|s| (1..=31_536_000).contains(s))
                .ok_or(INVALID)?,
        );
    }
    let access = access.ok_or(INVALID)?;
    if usage {
        entry["usageAccess"] = json!(profile.filter(|s| *s != access).ok_or(INVALID)?);
    }
    Ok((access, ttl))
}

fn token(
    id: &str,
    raw: &Value,
    client: &str,
    previous: &Value,
    nonce: Option<&str>,
    usage: bool,
) -> Result<Value, String> {
    let now = now_millis_i64();
    let mut entry = json!({"clientId":client});
    if id == "openai" {
        let scope = raw["scope"]
            .as_str()
            .or_else(|| {
                if nonce.is_none() {
                    previous["scope"].as_str()
                } else {
                    None
                }
            })
            .ok_or(INVALID)?;
        let mut sub = previous["sub"].as_str().map(str::to_owned);
        if raw.get("id_token").is_some() || nonce.is_some() {
            let id_token = field(raw, "id_token")?;
            let keys = response(http("GET", JWKS).call())?;
            let subject = verify_id(id_token, client, nonce, &keys, now / 1000)?;
            if sub.as_ref().is_some_and(|old| *old != subject) {
                return Err(
                    "Different ChatGPT account. Choose a new profile name to keep both.".into(),
                );
            }
            sub = Some(subject);
            entry["idToken"] = json!(id_token);
        } else {
            entry["idToken"] = previous["idToken"].clone();
        }
        entry["sub"] = json!(sub.ok_or(INVALID)?);
        entry["scope"] = json!(scope);
        if !scope.split_ascii_whitespace().any(|s| s == DIRECT) {
            entry["reconnect"] = json!(true);
            return Ok(entry);
        }
    }
    let (access, kilo_ttl) = if id == "kilo" && (usage || raw.get("issued_tokens").is_some()) {
        let (access, ttl) = kilo_tokens(raw, usage, &mut entry)?;
        (access, Some(ttl))
    } else {
        if id == "kilo" && raw.get("scope").is_some_and(|s| s != KILO_SCOPE) {
            return Err(INVALID.into());
        }
        (field(raw, "access_token")?, None)
    };
    if id == "github-copilot" {
        if !copilot_key(access) || access.starts_with("github_pat_") {
            return Err(INVALID.into());
        }
        if raw.get("expires_in").is_none() {
            if previous["refresh"].is_string() || raw.get("refresh_token").is_some() {
                return Err(INVALID.into());
            }
            return Ok(json!({"access":access,"clientId":client,"expires":i64::MAX}));
        }
        let refresh = field(raw, "refresh_token")?;
        if !refresh.starts_with("ghr_") || refresh.len() == 4 {
            return Err(INVALID.into());
        }
    }
    let refresh = if matches!(
        id,
        "xai"
            | "google"
            | "google-vertex"
            | "anthropic-google"
            | "snowflake"
            | "azure"
            | "anthropic-foundry"
    ) && raw.get("refresh_token").is_none()
        && nonce.is_none()
    {
        field(previous, "refresh")?
    } else {
        field(raw, "refresh_token")?
    };
    let ttl = if let Some(ttl) = kilo_ttl {
        ttl
    } else if id == "xai" && raw.get("expires_in").is_none() {
        3600
    } else {
        raw["expires_in"]
            .as_i64()
            .filter(|s| (1..=31_536_000).contains(s))
            .ok_or(INVALID)?
    };
    let margin = match id {
        "xai" => 300,
        "openai" => 180,
        _ => 60,
    };
    let mut expires = now + (ttl - margin.min(ttl / 10)) * 1000;
    entry["access"] = json!(access);
    entry["refresh"] = json!(refresh);
    if matches!(
        id,
        "google"
            | "google-vertex"
            | "anthropic-google"
            | "snowflake"
            | "azure"
            | "anthropic-foundry"
    ) {
        entry["binding"] = cloud::binding(id).map_err(|e| e.message)?;
    }
    if id == "openai"
        && let Some(earliest) = raw["earliest_refresh_at"].as_i64()
    {
        expires = expires.max(earliest.saturating_mul(1000).min(now + ttl * 1000));
    }
    entry["expires"] = json!(expires);
    Ok(entry)
}

pub(super) fn initial(id: &str, profile: &str) -> Result<Grant, String> {
    if !supports_account(id) || !AuthSource::valid_profile(profile) {
        return Err("Invalid account or profile.".into());
    }
    let store = read_store(&storage_path())?;
    Ok(Grant {
        id: id.into(),
        profile: profile.into(),
        previous: store["accounts"][id][profile].clone(),
        credentials: Value::Null,
    })
}

// Ignore preconnects and unrelated requests without consuming an in-flight sign-in.
fn callback_params(
    redirect: &Url,
    raw: &str,
    state: Option<&str>,
) -> Result<BTreeMap<String, String>, String> {
    if !raw.starts_with('/') && !raw.starts_with("http://") {
        return Err("Paste the full local callback URL.".into());
    }
    let url = redirect.join(raw).map_err(|_| INVALID)?;
    if url.origin() != redirect.origin()
        || url.path() != redirect.path()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Invalid login callback URL.".into());
    }
    let mut params = BTreeMap::new();
    for (k, v) in url.query_pairs() {
        if params.insert(k.into_owned(), v.into_owned()).is_some() {
            return Err("Duplicate login callback parameter.".into());
        }
    }
    if state.is_some() && params.get("state").map(String::as_str) != state {
        return Err("Invalid login callback state.".into());
    }
    if !params.contains_key("error") && !params.get("code").is_some_and(|c| key_valid(c)) {
        return Err("Missing authorization code.".into());
    }
    Ok(params)
}

pub fn codex_callback(path: &str, state: &str) -> Option<Result<String, String>> {
    let redirect = Url::parse("http://localhost:1455/auth/callback").ok()?;
    let mut params = callback_params(&redirect, path, Some(state)).ok()?;
    Some(if params.contains_key("error") {
        Err("Sign-in was declined or cancelled.".into())
    } else {
        Ok(params.remove("code")?)
    })
}

pub struct BrowserLogin {
    grant: Grant,
    verifier: String,
    nonce: String,
    state: String,
    redirect: Url,
    authorize: Url,
    pub start_path: String,
    client: String,
    usage: bool,
}

impl BrowserLogin {
    pub fn start(id: &str, profile: &str, port: u16) -> Result<Self, String> {
        Self::start_with_usage(id, profile, port, false)
    }
    pub fn start_with_usage(
        id: &str,
        profile: &str,
        port: u16,
        usage: bool,
    ) -> Result<Self, String> {
        let grant = initial(id, profile)?;
        let verifier = secret_value()?;
        let state = secret_value()?;
        let nonce = secret_value()?;
        let challenge = URL_SAFE_NO_PAD.encode(ring::digest::digest(
            &ring::digest::SHA256,
            verifier.as_bytes(),
        ));
        let origin = format!("http://127.0.0.1:{port}");
        let mut redirect = Url::parse(&origin).map_err(|_| INVALID)?;
        let mut client = String::new();
        let mut authorize = match id {
            "otari" => {
                let api =
                    cloud::otari_origin(cloud::setting("OTARI_REGION")).map_err(|e| e.message)?;
                // Gateways with open apps enabled accept the exact loopback origin as the public client ID.
                client = cloud::setting("OPPI_OTARI_CLIENT_ID").unwrap_or(origin);
                if !key_valid(&client) {
                    return Err(INVALID.into());
                }
                redirect.set_path("/oauth/callback");
                let mut url = Url::parse(&format!("{api}/api/v1/oauth/apps/authorize")).unwrap();
                url.query_pairs_mut().append_pair("client_id", &client);
                url
            }
            "gitlab-duo" | "stencil" => {
                let (url, scope) = if id == "gitlab-duo" {
                    ("https://gitlab.com/oauth/authorize", "api")
                } else {
                    (
                        "https://auth.stencil.so/oauth/authorize",
                        "openid profile email offline_access",
                    )
                };
                client = registered_client(id)?;
                redirect.set_path("/callback");
                let mut url = Url::parse(url).unwrap();
                url.query_pairs_mut()
                    .append_pair("client_id", &client)
                    .append_pair("scope", scope);
                url
            }
            "google" | "google-vertex" | "anthropic-google" => {
                cloud::binding(id).map_err(|e| e.message)?;
                client = registered_client(id)?;
                if cloud::setting("OPPI_GOOGLE_CLIENT_SECRET").is_none() {
                    return Err("Set OPPI_GOOGLE_CLIENT_SECRET for your Google Desktop app before signing in.".into());
                }
                let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
                url.query_pairs_mut()
                    .append_pair("client_id", &client)
                    .append_pair("scope", "https://www.googleapis.com/auth/cloud-platform")
                    .append_pair("access_type", "offline")
                    .append_pair("prompt", "select_account consent");
                url
            }
            "snowflake" => {
                client = "LOCAL_APPLICATION".into();
                let mut url = Url::parse(&format!(
                    "{}/oauth/authorize",
                    cloud::snow_origin().map_err(|e| e.message)?
                ))
                .map_err(|_| INVALID)?;
                url.query_pairs_mut()
                    .append_pair("client_id", &client)
                    .append_pair("scope", "refresh_token");
                url
            }
            "kilo" => {
                redirect.set_path("/oauth/callback");
                client = if let Some(saved) = grant.previous["clientId"]
                    .as_str()
                    .filter(|v| v.starts_with("https://uts.kiloapps.io/oauth/dcr/"))
                {
                    saved.into()
                } else {
                    let data=response(http("POST","https://uts.kiloapps.io/register").send_json(json!({
                        "client_name":"OPPi","redirect_uris":["http://127.0.0.1/oauth/callback"],
                        "response_types":["code"],"grant_types":["authorization_code","refresh_token"],"token_endpoint_auth_method":"none"
                    })))?;
                    field(&data, "client_id")?.to_owned()
                };
                if !client
                    .strip_prefix("https://uts.kiloapps.io/oauth/dcr/")
                    .is_some_and(|s| {
                        s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                    })
                {
                    return Err(INVALID.into());
                }
                let mut url = Url::parse("https://uts.kiloapps.io/authorize").unwrap();
                url.query_pairs_mut()
                    .append_pair("client_id", &client)
                    .append_pair("scope", kilo_scope(usage))
                    .append_pair("resource", KILO_RESOURCE);
                url
            }
            "openrouter" => {
                redirect.set_path(&format!("/oauth/callback/{state}"));
                let mut url = Url::parse("https://openrouter.ai/auth").unwrap();
                url.query_pairs_mut().append_pair("key_label", "OPPi");
                // With no bound listener, OpenRouter displays a one-time code instead.
                if port != 0 {
                    url.query_pairs_mut()
                        .append_pair("callback_url", redirect.as_str());
                }
                url
            }
            "openai" => {
                redirect.set_path("/auth/callback");
                let host = update_store(&storage_path(), host_id)?;
                let saved = &grant.previous;
                let mut url = Url::parse("https://auth.openai.com/api/accounts/authorize").unwrap();
                {
                    let mut q = url.query_pairs_mut();
                    if saved.is_null() {
                        q.append_pair("client_id", DYNAMIC)
                            .append_pair("agent_name_hint", "OPPi");
                    } else {
                        q.append_pair("client_id", field(saved, "clientId")?);
                        if let Some(hint) = saved["idToken"].as_str() {
                            q.append_pair("id_token_hint", hint);
                        }
                        if saved["scope"].is_string() && !saved["access"].is_string() {
                            q.append_pair("prompt", "consent");
                        }
                    }
                    q.append_pair("ext_agent_host_id",&host).append_pair("resource",RESOURCE)
                        .append_pair("nonce",&nonce)
                        .append_pair("scope","openid profile email offline_access resource.invoke chatgpt.tokens.use.direct");
                }
                url
            }
            "radius" => {
                redirect.set_path("/oauth/callback");
                let discovery = response(http("GET", "https://radius.pi.dev/v1/oauth").call())?;
                let mut url = trusted_url(
                    field(&discovery, "authorizationEndpoint")?,
                    &["pi.dev", "earendil.com"],
                )?;
                url.query_pairs_mut()
                    .append_pair("client_id", "pi-gateway")
                    .append_pair("scope", "gateway offline_access")
                    .append_pair("product", "oppi")
                    .append_pair("handoff", "url");
                url
            }
            _ => return Err("This provider requires a device sign-in.".into()),
        };
        if id != "openrouter" {
            authorize
                .query_pairs_mut()
                .append_pair("response_type", "code")
                .append_pair("state", &state)
                .append_pair("redirect_uri", redirect.as_str());
        }
        authorize
            .query_pairs_mut()
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        let start_path = format!("/start/{}", secret_value()?);
        Ok(Self {
            usage,
            grant,
            verifier,
            nonce,
            state,
            redirect,
            authorize,
            start_path,
            client,
        })
    }

    /// The local launcher keeps a returning account's ID-token hint out of command lines and transcripts.
    pub fn redirect_location(&self) -> &str {
        self.authorize.as_str()
    }

    /// Only the automatic local redirect may include a saved account's ID token.
    pub fn manual_link(&self) -> String {
        let mut link = self.authorize.clone();
        link.set_query(None);
        for (name, value) in self.authorize.query_pairs() {
            if !matches!(name.as_ref(), "id_token_hint" | "login_hint") {
                link.query_pairs_mut().append_pair(&name, &value);
            }
        }
        link.to_string()
    }

    fn params(&self, path: &str) -> Result<BTreeMap<String, String>, String> {
        if self.grant.id == "openrouter" && self.redirect.port() == Some(0) {
            let code = path.trim();
            if !key_valid(code)
                || contains_provider_credential(code)
                || !code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.~+/=".contains(&b))
            {
                return Err("Paste only the one-time OpenRouter authorization code.".into());
            }
            return Ok(BTreeMap::from([("code".into(), code.into())]));
        }
        let state = (self.grant.id != "openrouter").then_some(self.state.as_str());
        callback_params(&self.redirect, path, state)
    }

    pub fn accepts(&self, path: &str) -> bool {
        self.params(path).is_ok()
    }

    pub fn finish(mut self, path: &str) -> Result<Grant, String> {
        let id = self.grant.id.as_str();
        let params = self.params(path)?;
        let get = |name: &str| params.get(name).map(String::as_str);
        if (id == "kilo" && get("iss") != Some(KILO_ISSUER))
            || (matches!(id, "google" | "google-vertex" | "anthropic-google")
                && get("iss").is_some_and(|iss| iss != "https://accounts.google.com"))
            || (!self.client.is_empty() && get("client_id").is_some_and(|v| v != self.client))
        {
            return Err("The provider or client changed during sign-in.".into());
        }
        if get("error").is_some() {
            return Err("Sign-in was declined or cancelled.".into());
        }
        let code = get("code").filter(|c| key_valid(c)).ok_or(INVALID)?;
        let old = &self.grant.previous;
        self.grant.credentials = if id == "otari" {
            let origin = self.authorize.origin().ascii_serialization();
            let binding = cloud::binding(id).map_err(|e| e.message)?;
            if get("iss") != Some(origin.as_str()) || binding["origin"] != origin {
                return Err(
                    "The Otari issuer or workspace region changed. Start sign-in again.".into(),
                );
            }
            let data = response(
                http("POST", &format!("{origin}/api/v1/oauth/apps/token")).send_form(&[
                    ("grant_type", "authorization_code"),
                    ("client_id", &self.client),
                    ("redirect_uri", self.redirect.as_str()),
                    ("code", code),
                    ("code_verifier", &self.verifier),
                ]),
            )?;
            if !field(&data, "token_type")?.eq_ignore_ascii_case("bearer") {
                return Err(INVALID.into());
            }
            let key =
                json!({"access":field(&data,"access_token")?,"expires":i64::MAX,"binding":binding});
            // MCP grants share the token endpoint but cannot run models.
            if !data["refresh_token"].is_null()
                || data.get("scope").is_some_and(|s| {
                    !s.as_str().is_some_and(|v| {
                        v.split_ascii_whitespace()
                            .any(|scope| scope == "inference:run")
                    })
                })
            {
                if !revoke(id, &key) {
                    return Err("Otari did not grant model access. Revoke the unused key in Otari and approve inference:run.".into());
                }
                return Err("Otari did not grant model access. Approve an inference:run key for the workspace.".into());
            }
            key
        } else if id == "openrouter" {
            let reply = response(
                http("POST", "https://openrouter.ai/api/v1/auth/keys").send_json(json!({
                    "code":code,"code_verifier":self.verifier,"code_challenge_method":"S256"
                })),
            )?;
            json!({"access":field(&reply,"key")?,"expires":i64::MAX})
        } else {
            let client = if id == "radius" {
                "pi-gateway"
            } else if !self.client.is_empty() {
                &self.client
            } else {
                let previous = old["clientId"].as_str();
                let client = get("client_id")
                    .or(previous)
                    .filter(|v| key_valid(v) && *v != DYNAMIC)
                    .ok_or(INVALID)?;
                if previous.is_some_and(|p| p != client) || get("iss").is_some_and(|i| i != ISSUER)
                {
                    return Err("Issuer or account registration changed. Sign-in stopped.".into());
                }
                client
            };
            let mut fields = vec![
                ("grant_type", "authorization_code"),
                ("client_id", client),
                ("code", code),
                ("code_verifier", &self.verifier),
                ("redirect_uri", self.redirect.as_str()),
            ];
            if id == "openai" {
                fields.push(("resource", RESOURCE));
            }
            match exchange(id, &fields, None) {
                Ok(raw) => token(id, &raw, client, old, Some(&self.nonce), self.usage)?,
                Err(error) if id == "openai" && error == REVOKED && old.is_null() => {
                    json!({"clientId":client,"reconnect":true})
                }
                Err(error) => return Err(error),
            }
        };
        Ok(self.grant)
    }
}

pub fn callback_port(id: &str) -> u16 {
    match id {
        "gitlab-duo" => 53684,
        "stencil" => 54547,
        _ => 0,
    }
}

/// Only registrations issued to this app may be used. Never borrow another CLI's public client ID.
pub fn registration(id: &str) -> Option<&'static str> {
    match id {
        "kimi-coding" | "kimi-code-global" => Some("OPPI_KIMI_CLIENT_ID"),
        "xai" => Some("OPPI_XAI_CLIENT_ID"),
        "github-copilot" => Some("OPPI_GITHUB_CLIENT_ID"),
        "gitlab-duo" => Some("OPPI_GITLAB_CLIENT_ID"),
        "stencil" => Some("OPPI_STENCIL_CLIENT_ID"),
        "google" | "google-vertex" | "anthropic-google" => Some("OPPI_GOOGLE_CLIENT_ID"),
        "azure" | "anthropic-foundry" => Some("OPPI_AZURE_CLIENT_ID"),
        "kilo" => Some("OPPI_KILO_CLIENT_ID"),
        _ => None,
    }
}

/// Codex uses a two-step device exchange distinct from RFC 8628.
pub struct CodexDevice {
    id: String,
    pub user_code: String,
    pub interval: Duration,
    deadline: Instant,
}

impl CodexDevice {
    pub fn start(client: &str) -> Result<Self, String> {
        let reply = response(
            http(
                "POST",
                &format!("{ISSUER}/api/accounts/deviceauth/usercode"),
            )
            .send_json(json!({"client_id":client})),
        )?;
        let delay = reply["interval"]
            .as_u64()
            .or_else(|| reply["interval"].as_str()?.trim().parse().ok())
            .filter(|n| *n < 900)
            .ok_or(INVALID)?;
        let user_code = field(&reply, "user_code")?;
        if user_code.len() > 64 {
            return Err(INVALID.into());
        }
        Ok(Self {
            id: field(&reply, "device_auth_id")?.into(),
            user_code: user_code.into(),
            interval: Duration::from_secs(delay.max(1)),
            deadline: Instant::now() + Duration::from_secs(900),
        })
    }

    pub fn poll(&mut self, client: &str) -> Result<Option<Value>, String> {
        if Instant::now() >= self.deadline {
            return Err("The code expired. Start a new sign-in.".into());
        }
        let result = http("POST", &format!("{ISSUER}/api/accounts/deviceauth/token"))
            .send_json(json!({"device_auth_id":self.id,"user_code":self.user_code}));
        let body = match result {
            Err(ureq::Error::Status(403 | 404, _)) => return Ok(None),
            Err(ureq::Error::Status(400 | 429, r)) => {
                let body: Value =
                    serde_json::from_reader(r.into_reader().take(16384)).unwrap_or_default();
                return match body["error"]
                    .as_str()
                    .or_else(|| body["error"]["code"].as_str())
                {
                    Some("deviceauth_authorization_pending") => Ok(None),
                    Some("slow_down") => {
                        self.interval += Duration::from_secs(5);
                        Ok(None)
                    }
                    _ => Err("Codex declined the sign-in. Start a fresh login.".into()),
                };
            }
            other => response(other)?,
        };
        self.deadline = Instant::now();
        codex_exchange(
            client,
            field(&body, "authorization_code")?,
            field(&body, "code_verifier")?,
            "https://auth.openai.com/deviceauth/callback",
        )
        .map(Some)
    }
}

pub fn codex_exchange(
    client: &str,
    code: &str,
    verifier: &str,
    redirect: &str,
) -> Result<Value, String> {
    response(
        http("POST", "https://auth.openai.com/oauth/token").send_form(&[
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect),
        ]),
    )
}

pub struct DeviceLogin {
    usage: bool,
    enterprise: Option<String>,
    grant: Option<Grant>,
    client: String,
    code: String,
    pub url: String,
    pub user_code: String,
    pub interval: Duration,
    deadline: Instant,
}

fn registered_client(id: &str) -> Result<String, String> {
    let name = registration(id).ok_or("This account requires a browser sign-in.")?;
    cloud::setting(name).filter(|v|key_valid(v)).ok_or_else(||
        format!("This provider requires a client ID registered for OPPi ({name}). API keys are available separately in /login api."))
}

impl DeviceLogin {
    pub fn start(id: &str, profile: &str) -> Result<Self, String> {
        Self::start_with_usage(id, profile, false)
    }
    pub fn start_with_usage(id: &str, profile: &str, usage: bool) -> Result<Self, String> {
        let client = if id == "radius" {
            "pi-gateway".into()
        } else {
            registered_client(id)?
        };
        Self::with_client(id, profile, client, usage, None)
    }
    pub fn github(profile: &str, enterprise: Option<&str>) -> Result<Self, String> {
        let id = GITHUB_COPILOT_PROVIDER_ID;
        Self::with_client(id, profile, registered_client(id)?, false, enterprise)
    }
    fn with_client(
        id: &str,
        profile: &str,
        client: String,
        usage: bool,
        requested: Option<&str>,
    ) -> Result<Self, String> {
        let grant = initial(id, profile)?;
        let enterprise = if id == GITHUB_COPILOT_PROVIDER_ID {
            copilot_host(&grant.previous, requested)?
        } else {
            None
        };
        let github = enterprise
            .as_deref()
            .unwrap_or(GITHUB_COPILOT_DEFAULT_DOMAIN);
        let endpoint_url;
        let (endpoint, domains): (&str, &[&str]) = match id {
            "azure" | "anthropic-foundry" => {
                cloud::binding(id).map_err(|e| e.message)?;
                endpoint_url = format!(
                    "https://login.microsoftonline.com/{}/oauth2/v2.0/devicecode",
                    cloud::tenant().map_err(|e| e.message)?
                );
                (
                    &endpoint_url,
                    &["microsoft.com", "microsoftonline.com", "aka.ms"],
                )
            }
            "github-copilot" => {
                endpoint_url = format!("https://{github}/login/device/code");
                (&endpoint_url, &[github])
            }
            "kilo" => (
                "https://uts.kiloapps.io/device_authorization",
                &["uts.kiloapps.io"],
            ),
            "kimi-coding" => (
                "https://auth.kimi.com/api/oauth/device_authorization",
                &["kimi.com"],
            ),
            "kimi-code-global" => (
                "https://auth.kimi.ai/api/oauth/device_authorization",
                &["kimi.ai"],
            ),
            "xai" => (
                "https://auth.x.ai/oauth2/device/code",
                &["x.ai", "grok.com", "x.com"],
            ),
            "radius" => (
                "https://radius.pi.dev/v1/oauth/device",
                &["pi.dev", "earendil.com"],
            ),
            _ => return Err(INVALID.into()),
        };
        let mut fields = vec![("client_id", client.as_str())];
        if id == "github-copilot" {
            fields.push(("scope", "read:user"));
        }
        if id == "kilo" {
            fields.extend([("scope", kilo_scope(usage)), ("resource", KILO_RESOURCE)]);
        }
        let scope;
        if matches!(id, "azure" | "anthropic-foundry") {
            scope = format!("{} offline_access", cloud::entra_scope(id));
            fields.push(("scope", &scope));
        }
        if id == "xai" {
            fields.extend([
                (
                    "scope",
                    "openid profile email offline_access grok-cli:access api:access",
                ),
                ("referrer", "oppi"),
            ]);
        }
        if id == "radius" {
            fields.extend([("scope", "gateway offline_access"), ("product", "oppi")]);
        }
        let post = http("POST", endpoint);
        let reply = response(post.send_form(&fields))?;
        let url = reply["verification_uri_complete"]
            .as_str()
            .filter(|s| id != "kilo" && !s.is_empty())
            .or_else(|| reply["verification_uri"].as_str())
            .ok_or(INVALID)?;
        let user_code = field(&reply, "user_code")?;
        if id == "github-copilot" && url != format!("https://{github}/login/device") {
            return Err(INVALID.into());
        }
        if user_code.len() > 64 {
            return Err(INVALID.into());
        }
        let ttl = reply["expires_in"].as_u64().unwrap_or(900).min(1800);
        let interval = reply["interval"].as_u64().filter(|n| *n > 0).unwrap_or(5);
        if ttl == 0 || interval > ttl {
            return Err(INVALID.into());
        }
        Ok(Self {
            usage,
            grant: Some(grant),
            client,
            code: field(&reply, "device_code")?.into(),
            url: trusted_url(url, domains)?.to_string(),
            enterprise,
            user_code: user_code.into(),
            interval: Duration::from_secs(interval),
            deadline: Instant::now() + Duration::from_secs(ttl),
        })
    }

    pub fn poll(&mut self) -> Result<Option<Grant>, String> {
        if Instant::now() >= self.deadline {
            return Err("The code expired. Start a new sign-in.".into());
        }
        let g = self.grant.as_mut().ok_or(INVALID)?;
        let id = &g.id;
        let reply = exchange(
            id,
            &[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", &self.client),
                ("device_code", &self.code),
            ],
            self.enterprise.as_deref(),
        )?;
        match reply["error"]
            .as_str()
            .or_else(|| reply["error"]["code"].as_str())
        {
            Some("authorization_pending") => return Ok(None),
            Some("slow_down") => {
                let delay =
                    (self.interval.as_secs() + 5).max(reply["interval"].as_u64().unwrap_or(0));
                if delay > 1800 {
                    return Err("Device login delayed beyond the code lifetime.".into());
                }
                self.interval = Duration::from_secs(delay);
                return Ok(None);
            }
            Some("expired_token") => return Err("The code expired. Start a new sign-in.".into()),
            Some(_) => return Err("Device sign-in was declined. Please try again.".into()),
            None => {}
        }
        // A fresh device approval may be for a different account. Never inherit its predecessor's refresh token.
        g.credentials = token(id, &reply, &self.client, &Value::Null, None, self.usage)?;
        if let Some(domain) = &self.enterprise {
            g.credentials["enterpriseUrl"] = json!(domain);
        }
        Ok(self.grant.take())
    }
}

pub(super) fn refresh(id: &str, old: &Value) -> Result<Value, String> {
    if matches!(id, "openrouter" | "otari") || (id == "github-copilot" && old["refresh"].is_null())
    {
        return Err(AGAIN.into());
    }
    let client = field(old, "clientId")?;
    let refresh = field(old, "refresh")?;
    let mut fields = vec![
        ("grant_type", "refresh_token"),
        ("client_id", client),
        ("refresh_token", refresh),
    ];
    if id == "openai" {
        fields.push(("resource", RESOURCE));
    }
    let enterprise = if id == GITHUB_COPILOT_PROVIDER_ID {
        copilot_host(old, None)?
    } else {
        None
    };
    let reply = exchange(id, &fields, enterprise.as_deref())?;
    if id == GITHUB_COPILOT_PROVIDER_ID && reply.get("error").is_some() {
        return Err(match reply["error"].as_str() {
            Some("bad_refresh_token" | "invalid_grant" | "invalid_refresh_token") => REVOKED,
            _ => AGAIN,
        }
        .into());
    }
    let mut next = token(
        id,
        &reply,
        client,
        old,
        None,
        old["usageAccess"].is_string(),
    )?;
    if let Some(domain) = enterprise {
        next["enterpriseUrl"] = json!(domain);
    }
    if id == "kilo" && next["refresh"] == refresh {
        return Err(REVOKED.into());
    }
    Ok(next)
}

pub(super) fn revoke(id: &str, entry: &Value) -> bool {
    if id == "otari" {
        let Ok(access) = field(entry, "access") else {
            return false;
        };
        let Some(origin @ ("https://api.otari.ai" | "https://eu.api.otari.ai")) =
            entry["binding"]["origin"].as_str()
        else {
            return false;
        };
        return http("POST", &format!("{origin}/api/v1/oauth/apps/revoke"))
            .send_form(&[("token", access)])
            .is_ok_and(|r| r.status() == 200);
    }
    let (Ok(refresh), Ok(client)) = (field(entry, "refresh"), field(entry, "clientId")) else {
        return false;
    };
    if id == "gitlab-duo" {
        let Ok(access) = field(entry, "access") else {
            return false;
        };
        return http("POST", "https://gitlab.com/oauth/revoke")
            .send_form(&[("token", access), ("client_id", client)])
            .is_ok_and(|r| (200..300).contains(&r.status()));
    }
    if id == "kilo" {
        return http("POST", "https://uts.kiloapps.io/revoke")
            .send_form(&[("token", refresh), ("client_id", client)])
            .is_ok_and(|r| (200..300).contains(&r.status()));
    }
    for delay in [0, 250] {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        match http("POST", "https://auth.openai.com/api/accounts/oauth/revoke").send_form(&[
            ("token", refresh),
            ("token_type_hint", "refresh_token"),
            ("client_id", client),
        ]) {
            Ok(r) => return r.status() == 200,
            Err(ureq::Error::Status(400..=499, _)) => break,
            Err(_) => {}
        }
    }
    false
}

#[cfg(test)]
#[path = "flow_tests.rs"]
mod tests;
