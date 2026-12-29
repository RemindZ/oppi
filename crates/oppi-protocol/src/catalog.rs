//! Offline snapshot of Pi's public model catalog. Regenerate with
//! `node packages/pi-package/scripts/sync-pi-providers.mjs`.
use super::*;
use std::sync::LazyLock;

pub fn contains_provider_credential(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.'))
        .any(|token| {
            token.len() >= 16
                && ((token.starts_with("eyJ") && token.split('.').count() == 3)
                    || [
                        "AIza",
                        "AQ.",
                        "ya29.",
                        "oc_sk_",
                        "sk-",
                        "gsk_",
                        "xai-",
                        "hf_",
                        "nvapi-",
                        "LLM_",
                        "fw_",
                        "fpk_",
                        "kilo_pat_",
                        "kilo_bot_",
                        "ghs_",
                        "gho_",
                        "ghu_",
                        "ghr_",
                        "ghp_",
                        "github_pat_",
                        "glpat-",
                        "ksk_",
                        "cfut_",
                        "wk-",
                        "ws-",
                        "tp-",
                        "ttp-",
                        "AKIA",
                        "ASIA",
                    ]
                    .iter()
                    .any(|prefix| token.starts_with(prefix)))
        })
}

/// Model listings can come from gateways or a local server. Never display a credential as a label.
pub fn safe_model_label(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= 128
        && !text.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
        && !contains_provider_credential(text)
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuthSource {
    #[default]
    Environment,
    Token,
    Local,
    /// A signed-in, unmodified provider CLI transports the model call. No credential in OPPi.
    Bridge,
    BridgeProfile(#[serde(deserialize_with = "plan_profile_name")] String),
    Cloud,
    CloudProfile(#[serde(deserialize_with = "profile_name")] String),
    SavedKey,
    KeyProfile(#[serde(deserialize_with = "profile_name")] String),
    Account(#[serde(deserialize_with = "profile_name")] String),
}

fn profile_name<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let name = String::deserialize(input)?;
    AuthSource::valid_profile(&name)
        .then_some(name)
        .ok_or_else(|| serde::de::Error::custom("invalid profile name"))
}

fn plan_profile_name<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let name = String::deserialize(input)?;
    AuthSource::valid_plan_profile(&name)
        .then_some(name)
        .ok_or_else(|| serde::de::Error::custom("invalid subscription profile name"))
}

impl AuthSource {
    pub fn is_environment(&self) -> bool {
        matches!(self, Self::Environment)
    }

    pub fn is_saved_key(&self) -> bool {
        matches!(self, Self::SavedKey | Self::KeyProfile(_))
    }

    pub fn is_bridge(&self) -> bool {
        matches!(self, Self::Bridge | Self::BridgeProfile(_))
    }

    // One label must refer to the same directory on case-sensitive and case-insensitive hosts.
    pub fn valid_plan_profile(name: &str) -> bool {
        Self::valid_profile(name)
            && name != "default"
            && !name.bytes().any(|b| b.is_ascii_uppercase())
    }

    pub fn uses_client(&self, id: &str) -> bool {
        self.is_bridge() || (id == "kiro" && self == &Self::Token)
    }

    /// GitLab CLI grants gateway access. OPPi sends the model request itself.
    pub fn delegates_model(&self, id: &str) -> bool {
        self.uses_client(id) && id != "gitlab-duo"
    }

    pub fn supports_image_input(&self, id: &str) -> bool {
        !self.delegates_model(id)
            || matches!(
                id,
                "anthropic"
                    | "kiro"
                    | "github-copilot"
                    | "kimi-code-global"
                    | "kimi-coding"
                    | "mistral"
            )
    }

    pub fn is_cloud(&self) -> bool {
        matches!(self, Self::Cloud | Self::CloudProfile(_))
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "env" | "environment" => Ok(Self::Environment),
            "token" => Ok(Self::Token),
            "cloud" => Ok(Self::Cloud),
            "local" => Ok(Self::Local),
            "bridge" => Ok(Self::Bridge),
            "key" | "saved-key" => Ok(Self::SavedKey),
            "account" => Ok(Self::Account("main".into())),
            _ => match value.split_once(':') {
                Some(("bridge", name)) if Self::valid_plan_profile(name) => Ok(Self::BridgeProfile(name.to_owned())),
                Some(("bridge", _)) => Err("Use a lowercase plan name such as work, up to 24 letters, numbers, - or _. The name default is reserved.".into()),
                Some(("cloud", name)) if Self::valid_profile(name) => Ok(Self::CloudProfile(name.to_owned())),
                Some(("saved-key" | "key", name)) if Self::valid_profile(name) => Ok(Self::KeyProfile(name.to_owned())),
                Some(("account", name)) if Self::valid_profile(name) => Ok(Self::Account(name.to_owned())),
                _ => Err("Choose env, token, local, bridge[:name], cloud[:name], saved-key[:name] or account[:name]. Use 1–24 letters, numbers, - or _ for the profile.".into()),
            },
        }
    }

    pub fn valid_profile(name: &str) -> bool {
        (1..=24).contains(&name.len())
            && !name.starts_with('-')
            && !contains_provider_credential(name)
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    }

    pub fn label(&self) -> String {
        match self {
            Self::Environment => "env".into(),
            Self::Token => "token".into(),
            Self::Cloud => "cloud".into(),
            Self::CloudProfile(name) => format!("cloud:{name}"),
            Self::Local => "local".into(),
            Self::Bridge => "bridge".into(),
            Self::BridgeProfile(name) => format!("bridge:{name}"),
            Self::SavedKey => "saved-key".into(),
            Self::KeyProfile(name) => format!("saved-key:{name}"),
            Self::Account(name) => format!("account:{name}"),
        }
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::Environment => "environment".into(),
            Self::Token => "access token".into(),
            Self::Cloud => "cloud credentials".into(),
            Self::CloudProfile(name) => format!("cloud @{name}"),
            Self::Local => "local server".into(),
            Self::Bridge => "subscription bridge".into(),
            Self::BridgeProfile(name) => format!("subscription @{name}"),
            Self::SavedKey => "saved key".into(),
            Self::KeyProfile(name) => format!("key @{name}"),
            Self::Account(name) => format!("@{name}"),
        }
    }

    pub fn plan(&self, id: &str) -> Option<&'static str> {
        if self.is_bridge() {
            return match id {
                "anthropic" => Some("Claude.ai plan"),
                "google" => Some("Antigravity account"),
                "meta" => Some("Muse Code plan"),
                "kimi-code-global" | "kimi-coding" => Some("Kimi Code plan"),
                "xai" => Some("Grok plan"),
                "github-copilot" => Some("Copilot plan"),
                "mistral" => Some("Vibe account"),
                "kiro" => Some("Kiro account"),
                "gitlab-duo" => Some("GitLab Duo"),
                _ => None,
            };
        }
        billing_plan(id, matches!(self, Self::Account(_) | Self::Token))
    }
}

/// Some provider keys draw on a membership even when the catalog lists retail prices.
pub fn billing_plan(id: &str, account: bool) -> Option<&'static str> {
    Some(match id {
        "openai" if account => "ChatGPT plan",
        "openai-codex" => "ChatGPT plan",
        "xai" if account => "Grok plan",
        "kiro" if account => "Kiro CLI key",
        "qwen-portal" if account => "Qwen account",
        "kimi-coding" | "kimi-code-global" => "Kimi Code plan",
        "opencode-go" => "OpenCode Go plan",
        "stencil" => "Stencil Cloud",
        "stepfun-plan" => "Step Plan",
        "stepfun-plan-cn" => "Step Plan (China)",
        "zai" | "zai-coding-cn" | "zhipu-coding-plan" => "GLM Coding Plan",
        "minimax-code" | "minimax-code-cn" => "MiniMax plan",
        "alibaba-coding-plan" => "Alibaba Coding Plan",
        "alibaba-token-plan" => "Alibaba Token Plan",
        "coralbricks-subscription" => "CoralBricks subscription",
        "umans" => "Umans coding plan",
        "cline-pass" => "ClinePass",
        "firepass" => "Fire Pass",
        _ if id.starts_with("qwen-token-plan") => "Qwen Token Plan",
        _ if id.starts_with("xiaomi-token-plan") => "Xiaomi Token Plan",
        _ => return None,
    })
}

/// Model tools get the working environment, without credentials used by OPPi itself.
pub fn is_provider_credential_env(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let name = name.as_str();
    if name.ends_with("_API_KEY")
        && ["OPPI_", "OPENAI_", "AZURE_OPENAI_"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
    {
        return true;
    }
    matches!(
        name,
        "GEMINI_API_KEY"
            | "GOOGLE_API_KEY"
            | "GOOGLE_APPLICATION_CREDENTIALS"
            | "ANTHROPIC_AUTH_TOKEN"
            | "ANTHROPIC_IDENTITY_TOKEN"
            | "ANTHROPIC_IDENTITY_TOKEN_FILE"
            | "COPILOT_GITHUB_TOKEN"
            | "KIRO_API_KEY"
            | "GROK_API_KEY"
            | "XAI_OAUTH_TOKEN"
            | "QWEN_OAUTH_TOKEN"
            | "AZURE_CLIENT_SECRET"
            | "AZURE_FEDERATED_TOKEN_FILE"
            | "AWS_WEB_IDENTITY_TOKEN_FILE"
            | "AWS_ACCESS_KEY_ID"
            | "AWS_SECRET_ACCESS_KEY"
            | "AWS_SESSION_TOKEN"
            | "OPPI_GOOGLE_CLIENT_SECRET"
            | "OPPI_SERVER_AUTH_TOKEN"
            | "OPPI_WINDOWS_SANDBOX_PASSWORD"
            | "OPPI_HOPPI_SYNC_PASSPHRASE"
            | "HINDSIGHT_API_KEY"
            | "EXA_API_KEY"
            | "KAGI_API_KEY"
            | "TAVILY_API_KEY"
            | "PARALLEL_API_KEY"
            | "LIQUID_API_KEY"
            | "NACE_API_KEY"
            | "TYPESAFE_API_KEY"
    ) || PiProvider::all().any(|p| p.accepts_key(name))
}

/// Reviewed provider consoles. These links never contain OAuth parameters or user input.
pub static KEY_PAGES: LazyLock<BTreeMap<&'static str, &'static str>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("key-pages.json")).expect("bundled provider consoles")
});

#[derive(Debug, Deserialize)]
pub struct ProviderSpec {
    pub name: String,
    pub env: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub initial: String,
    #[serde(default)]
    pub discovery: bool,
    #[serde(default)]
    pub refresh: bool,
    #[serde(default)]
    pub advertised: Option<ModelSpec>,
    #[serde(default)]
    pub loopback: bool,
    pub models: BTreeMap<String, ModelSpec>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelApi {
    Chat,
    Messages,
    Responses,
    Radius,
    Vertex,
    Bedrock,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSpec {
    pub api: ModelApi,
    pub base: String,
    pub context: u64,
    pub max: u32,
    pub levels: Vec<String>,
    #[serde(default)]
    pub map: BTreeMap<String, String>,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub replay: bool,
    #[serde(default)]
    pub completion_limit: bool,
    #[serde(default)]
    pub requires_account: bool,
    #[serde(default)]
    pub rate: serde_json::Value,
}

impl ModelSpec {
    pub fn available_to(&self, source: &AuthSource) -> bool {
        !self.requires_account
            || source.is_cloud()
            || matches!(source, AuthSource::Account(_) | AuthSource::Token)
    }
}

static COPILOT_MODELS: LazyLock<BTreeMap<&'static str, ModelSpec>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("copilot-models.json")).expect("bundled Copilot models")
});
static GOOGLE_MODELS: LazyLock<BTreeMap<&'static str, ModelSpec>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("google-models.json")).expect("bundled Gemini models")
});
pub static GEMINI_MODEL_CATALOG: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut ids = GOOGLE_MODELS.keys().copied().collect::<Vec<_>>();
    ids.sort_by_key(|id| *id != "gemini-helium");
    ids
});

static CATALOG: LazyLock<BTreeMap<&'static str, ProviderSpec>> = LazyLock::new(|| {
    let mut providers: BTreeMap<&str, ProviderSpec> =
        serde_json::from_str(include_str!("pi-providers.json"))
            .expect("bundled Pi provider catalog");
    let extra: BTreeMap<&str, ProviderSpec> =
        serde_json::from_str(include_str!("omp-providers.json"))
            .expect("bundled Oh My Pi provider catalog");
    for (id, spec) in extra {
        assert!(
            providers.insert(id, spec).is_none(),
            "duplicate provider {id}"
        );
    }
    let additions: BTreeMap<&str, BTreeMap<String, ModelSpec>> =
        serde_json::from_str(include_str!("omp-models.json")).expect("bundled partner models");
    for (id, models) in additions {
        let catalog = &mut providers.get_mut(id).expect("known provider").models;
        for (model, spec) in models {
            assert!(
                catalog.insert(model, spec).is_none(),
                "duplicate model for {id}"
            );
        }
    }
    providers
});

/// Validated identifier. No endpoint or environment variable is accepted from a session file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PiProvider(&'static str);

impl PiProvider {
    pub fn find(id: &str) -> Option<Self> {
        CATALOG.get_key_value(id).map(|(&id, _)| Self(id))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        CATALOG.keys().copied().map(Self)
    }

    pub fn id(self) -> &'static str {
        self.0
    }
    pub fn spec(self) -> &'static ProviderSpec {
        &CATALOG[self.0]
    }
    pub fn account_catalog(self, source: &AuthSource) -> bool {
        matches!(
            (self.id(), source),
            ("openai", AuthSource::Account(_))
                | (
                    "anthropic",
                    AuthSource::Account(_) | AuthSource::Cloud | AuthSource::Token
                )
        )
    }
    pub fn accepts_key(self, name: &str) -> bool {
        name == self.spec().env || self.spec().aliases.iter().any(|a| a == name)
    }
    pub fn model(self, id: &str) -> Option<&'static ModelSpec> {
        let s = self.spec();
        s.models.get(id).or_else(|| {
            // Discovered model IDs are data only. Reuse the fixed transport, never an advertised URL.
            (s.discovery
                && (self.id() != "fireworks-nexus" || {
                    let slug = id
                        .strip_prefix("accounts/fireworks/routers/")
                        .or_else(|| id.strip_prefix("accounts/fireworks/models/"))
                        .unwrap_or(id);
                    slug.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && slug
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
                })
                && (1..=256).contains(&id.len())
                && id.bytes().all(|b| b.is_ascii_graphic())
                && !id.starts_with('-')
                && !id.contains("://")
                && !contains_provider_credential(id))
            .then(|| s.advertised.as_ref().unwrap_or(&s.models[&s.initial]))
        })
    }

    pub fn models_for(
        self,
        source: &AuthSource,
    ) -> impl Iterator<Item = (&'static str, &'static ModelSpec)> {
        self.models()
            .filter(move |(_, spec)| spec.available_to(source))
    }
    pub fn supports_api_key(self) -> bool {
        self.models_for(&AuthSource::SavedKey).next().is_some()
    }
    pub fn is_loopback(self) -> bool {
        self.spec().loopback
    }
    pub fn models(self) -> impl Iterator<Item = (&'static str, &'static ModelSpec)> {
        let s = self.spec();
        let initial = s.initial.as_str();
        std::iter::once((initial, &s.models[initial])).chain(
            s.models
                .iter()
                .filter(move |(id, _)| id.as_str() != initial)
                .map(|(id, m)| (id.as_str(), m)),
        )
    }

    pub fn is_opencode(self) -> bool {
        matches!(self.0, "opencode" | "opencode-go")
    }
}

impl<'de> Deserialize<'de> for PiProvider {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::find(&String::deserialize(deserializer)?)
            .ok_or_else(|| serde::de::Error::custom("unknown Pi provider"))
    }
}

impl DirectModelProviderKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::OpenAiCompatible => "openai-compatible",
            Self::OpenAiCodex => "openai-codex",
            Self::GitHubCopilot => "github-copilot",
            Self::Google => "google",
            Self::Kiro => "kiro",
            Self::Catalog(p) => p.id(),
        }
    }

    pub fn catalog_model(self, id: &str) -> Option<&'static ModelSpec> {
        match self {
            Self::Catalog(provider) => provider.model(id),
            Self::Google => GOOGLE_MODELS.get(id),
            Self::GitHubCopilot => COPILOT_MODELS.get(id),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json, to_value};

    #[test]
    fn credentials_and_flags_are_never_profile_names() {
        for name in [
            "--force",
            "-work",
            "sk-proj-00000000000000",
            "ghu_0000000000000000",
            "wk-abcde.ws-123456789",
            "tp-fixture000000000",
        ] {
            assert!(AuthSource::parse(&format!("account:{name}")).is_err());
            assert!(AuthSource::parse(&format!("saved-key:{name}")).is_err());
            for field in ["account", "key-profile", "cloud-profile", "bridge-profile"] {
                let err = from_value::<AuthSource>(json!({(field):name})).unwrap_err();
                assert!(!err.to_string().contains(name));
            }
        }
        let source = AuthSource::parse("key:team-work_2").unwrap();
        assert_eq!(json!(source), json!({"key-profile":"team-work_2"}));
        assert_eq!(AuthSource::parse(&source.label()).unwrap(), source);
        assert!(source.is_saved_key() && source.plan("xai").is_none());
    }

    #[test]
    fn subscription_profiles_are_distinct_and_safe_on_disk() {
        let saved = AuthSource::parse("bridge:studio_2").unwrap();
        assert_eq!(json!(saved), json!({"bridge-profile":"studio_2"}));
        assert_eq!(from_value::<AuthSource>(json!(saved)).unwrap(), saved);
        assert_eq!(AuthSource::parse(&saved.label()).unwrap(), saved);
        assert!(saved.delegates_model("anthropic"));
        assert_eq!(saved.plan("anthropic"), Some("Claude.ai plan"));
        assert_ne!(saved, AuthSource::Bridge);
        assert_ne!(saved, AuthSource::parse("account:studio_2").unwrap());
        for name in [
            "",
            "../work",
            "a/b",
            "a\\b",
            "default",
            "Work",
            "work.",
            "--name",
            "sk-proj-000000000000000",
        ] {
            assert!(AuthSource::parse(&format!("bridge:{name}")).is_err());
            assert!(from_value::<AuthSource>(json!({"bridge-profile":name})).is_err());
        }
    }

    #[test]
    fn child_environments_exclude_provider_keys_and_login_tokens() {
        for p in PiProvider::all() {
            for name in std::iter::once(&p.spec().env).chain(p.spec().aliases.iter()) {
                assert!(is_provider_credential_env(name));
                assert!(is_provider_credential_env(&name.to_ascii_lowercase()));
            }
        }
        for name in [
            "GEMINI_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "OPPI_TEST_API_KEY",
            "KIRO_API_KEY",
            "GROK_API_KEY",
            "azure_openai_team_api_key",
            "AWS_SECRET_ACCESS_KEY",
            "OPPI_SERVER_AUTH_TOKEN",
            "OPPI_WINDOWS_SANDBOX_PASSWORD",
        ] {
            assert!(is_provider_credential_env(name));
        }
        for name in [
            "PATH",
            "HOME",
            "AWS_REGION",
            "EDITOR",
            "PROJECT_API_KEY",
            "OPPI_RUNTIME_WORKER_MODEL",
        ] {
            assert!(!is_provider_credential_env(name));
        }
    }

    #[test]
    fn model_labels_keep_localized_text_and_reject_terminal_spoofing() {
        assert!(safe_model_label("Gemini · 研究"));
        for value in [
            "",
            "one\ntwo",
            "one\u{202e}two",
            "one\u{200b}two",
            "\x1b[2J",
            "sk-fake-credential-1234",
        ] {
            assert!(!safe_model_label(value));
        }
    }

    #[test]
    fn stepfun_keys_are_bound_to_one_region_and_billing_method() {
        let routes = [
            ("stepfun", "STEPFUN_API_KEY", "https://api.stepfun.ai/v1"),
            (
                "stepfun-cn",
                "STEPFUN_CN_API_KEY",
                "https://api.stepfun.com/v1",
            ),
            (
                "stepfun-plan",
                "STEPFUN_PLAN_API_KEY",
                "https://api.stepfun.ai/step_plan/v1",
            ),
            (
                "stepfun-plan-cn",
                "STEPFUN_PLAN_CN_API_KEY",
                "https://api.stepfun.com/step_plan/v1",
            ),
        ];
        for (id, env, base) in routes {
            let provider = PiProvider::find(id).unwrap();
            let plan = base.contains("/step_plan/");
            assert!(is_provider_credential_env(env));
            assert!(provider.spec().refresh);
            assert!(provider.model("step-5").is_some());
            assert!(provider.models().all(|(_, model)| model.base == base));
            assert_eq!(AuthSource::SavedKey.plan(id).is_some(), plan);
            assert_eq!(AuthSource::Environment.plan(id).is_some(), plan);
            for (_, other, _) in routes {
                assert_eq!(provider.accepts_key(other), other == env, "{id} {other}");
            }
        }
    }

    #[test]
    fn catalog_ids_round_trip_and_endpoints_stay_pinned() {
        for p in PiProvider::all() {
            let kind = DirectModelProviderKind::Catalog(p);
            assert_eq!(to_value(kind).unwrap(), json!(p.id()));
            assert_eq!(
                from_value::<DirectModelProviderKind>(json!(p.id())).unwrap(),
                kind
            );
            assert!(p.model(&p.spec().initial).is_some());
            for model in p.spec().models.values().chain(p.spec().advertised.iter()) {
                assert!(if p.is_loopback() {
                    model.base.starts_with("http://127.0.0.1:")
                } else {
                    model.base.starts_with("https://")
                });
                assert!(!model.levels.is_empty());
                assert!(!model.levels.iter().any(|l| l == "persistent"));
                if p.is_opencode() {
                    assert!(model.base.starts_with("https://opencode.ai/inference/"));
                    assert_eq!(model.base.contains("/go/"), p.id() == "opencode-go");
                }
            }
        }
        for kind in [
            DirectModelProviderKind::OpenAiCompatible,
            DirectModelProviderKind::Google,
            DirectModelProviderKind::GitHubCopilot,
            DirectModelProviderKind::OpenAiCodex,
        ] {
            assert_eq!(
                from_value::<DirectModelProviderKind>(json!(kind.id())).unwrap(),
                kind
            );
        }
        assert!(from_value::<DirectModelProviderKind>(json!("unknown-provider")).is_err());
    }
}
