//! Subscription transports. The official client owns login and renewal. Only the OPPi
//! runtime can execute a project tool or commit a result to the transcript.
use super::*;
use accounts::allowance::Allowance;
use process::Run;

mod acp;
pub(crate) mod agent;
mod claude;
mod claude_binary;
mod google;
mod grok;
mod kimi;
mod kiro;
mod mcp;
mod muse;
mod process;
mod text;
pub use claude::{sign_out as sign_out_claude, status as claude_plan_status};
pub use claude_binary::{
    ClaudeCodeCheck, ClaudeCodeReview, check_claude_code, forget_claude_code_approval,
};
pub use mcp::serve_tools;
pub use process::{Executable, claude_plan_profiles};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    Claude,
    Google,
    Muse,
    Kimi,
    KimiChina,
    Grok,
    Copilot,
    Vibe,
    Kiro,
    GitLab,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LoginMethod {
    #[default]
    Standard,
    SingleSignOn,
    Manual,
    GitHub {
        browser: bool,
        enterprise: Option<String>,
    },
}

impl LoginMethod {
    pub fn parse(client: Client, flags: &[&str]) -> Result<Self, String> {
        match (client, flags) {
            (_, []) => Ok(Self::Standard),
            (Client::Claude, ["--sso"]) => Ok(Self::SingleSignOn),
            (Client::Google, ["--no-browser"]) => Ok(Self::Manual),
            (Client::Copilot, ["--browser"]) => Ok(Self::GitHub {
                browser: true,
                enterprise: None,
            }),
            (
                Client::Copilot,
                ["--enterprise", host]
                | ["--browser", "--enterprise", host]
                | ["--enterprise", host, "--browser"],
            ) => Ok(Self::GitHub {
                browser: flags.contains(&"--browser"),
                enterprise: Some(accounts::enterprise_domain(host)?),
            }),
            _ => Err("Unsupported sign-in option. Choose a method in /login.".into()),
        }
    }

    fn args(&self, client: Client) -> Result<Vec<String>, String> {
        let mut args = Vec::new();
        match (client, self) {
            (Client::Claude, Self::SingleSignOn) => args.push("--sso".into()),
            (Client::Google, Self::Manual) => args.push("--no-browser".into()),
            (
                Client::Copilot,
                Self::GitHub {
                    browser,
                    enterprise,
                },
            ) => {
                args.push(
                    if *browser {
                        "--web-flow"
                    } else {
                        "--device-code"
                    }
                    .into(),
                );
                if let Some(host) = enterprise {
                    args.extend([
                        "--host".into(),
                        format!("https://{}", accounts::enterprise_domain(host)?),
                    ]);
                }
            }
            (Client::Copilot, Self::Standard) => args.push("--device-code".into()),
            (_, Self::Standard) => {}
            _ => return Err("This sign-in method belongs to another client.".into()),
        }
        Ok(args)
    }
}

pub struct ClientModels {
    pub models: Vec<ModelRef>,
    pub efforts: BTreeMap<String, Vec<&'static str>>,
}

impl Client {
    pub fn for_id(id: &str) -> Option<Self> {
        match id {
            "anthropic" => Some(Self::Claude),
            "google" => Some(Self::Google),
            "meta" => Some(Self::Muse),
            "kimi-code-global" => Some(Self::Kimi),
            "kimi-coding" => Some(Self::KimiChina),
            "xai" => Some(Self::Grok),
            "github-copilot" => Some(Self::Copilot),
            "mistral" => Some(Self::Vibe),
            "kiro" => Some(Self::Kiro),
            "gitlab-duo" => Some(Self::GitLab),
            _ => None,
        }
    }

    pub fn alias(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "claude-subscription" | "claude-code" => Some(Self::Claude),
            "gemini-subscription" | "antigravity-cli" => Some(Self::Google),
            "meta-subscription" | "muse-code" => Some(Self::Muse),
            "kimi-subscription" | "kimi-cli" => Some(Self::Kimi),
            "kimi-cn-subscription" => Some(Self::KimiChina),
            "grok-subscription" | "grok-cli" => Some(Self::Grok),
            "copilot-cli" => Some(Self::Copilot),
            "vibe" | "mistral-vibe" => Some(Self::Vibe),
            "kiro" | "kiro-cli" => Some(Self::Kiro),
            "glab" | "gitlab-subscription" => Some(Self::GitLab),
            _ => None,
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "claude" => Some(Self::Claude),
            "gitlab" => Some(Self::GitLab),
            "muse" => Some(Self::Muse),
            "kimi" | "kimi-global" => Some(Self::Kimi),
            "kimi-cn" => Some(Self::KimiChina),
            "grok" => Some(Self::Grok),
            "gemini" | "antigravity" => Some(Self::Google),
            _ => Self::for_id(id).or_else(|| Self::alias(id)),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "anthropic",
            Self::Google => "google",
            Self::Muse => "meta",
            Self::Kimi => "kimi-code-global",
            Self::KimiChina => "kimi-coding",
            Self::Grok => "xai",
            Self::Copilot => "github-copilot",
            Self::Vibe => "mistral",
            Self::Kiro => "kiro",
            Self::GitLab => "gitlab-duo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude.ai via Claude Code",
            Self::Google => "Gemini via Antigravity",
            Self::Muse => "Meta via Muse Code",
            Self::Kimi => "Kimi Code · Global",
            Self::KimiChina => "Kimi Code · China",
            Self::Grok => "Grok via Grok Build",
            Self::Copilot => "GitHub Copilot CLI",
            Self::Vibe => "Mistral via Vibe",
            Self::Kiro => "Kiro via Kiro CLI",
            Self::GitLab => "GitLab Duo via glab",
        }
    }

    fn binary(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Google => "agy",
            Self::Muse => "muse",
            Self::Kimi | Self::KimiChina => "kimi",
            Self::Grok => "grok",
            Self::Copilot => "copilot",
            Self::Vibe => "vibe-acp",
            Self::Kiro => "kiro-cli",
            Self::GitLab => "glab",
        }
    }

    pub fn install(self) -> &'static str {
        match self {
            Self::GitLab => {
                "Install GitLab CLI from https://gitlab.com/gitlab-org/cli/-/releases and restart OPPi. Then use /login subscription gitlab."
            }
            Self::Kiro => {
                "Install Kiro CLI 3.14 or newer from https://kiro.dev/docs/getting-started/installation/ and restart OPPi. Then use /login subscription kiro."
            }
            Self::Claude => {
                "Install the official Claude Code executable from https://claude.com/download and restart OPPi. Then use /login subscription claude."
            }
            Self::Muse => {
                "Install Muse Code from https://dev.meta.ai/docs/muse-code/ and restart OPPi. Then use /login subscription meta login."
            }
            Self::Kimi | Self::KimiChina => {
                "Install the standalone Kimi Code CLI from https://www.kimi.com/code/docs/en/ and restart OPPi. Then use /login subscription kimi or /login subscription kimi-cn."
            }
            Self::Grok => {
                "Install the official Grok CLI from https://docs.grok.com/build/overview and restart OPPi. Then use /login subscription grok."
            }
            Self::Copilot => {
                "Install the standalone GitHub Copilot CLI from https://github.com/github/copilot-cli/releases and restart OPPi. Then use /login subscription copilot-cli."
            }
            Self::Vibe => {
                "Install the official Vibe CLI with vibe-acp from https://docs.mistral.ai/vibe/code/cli and restart OPPi. Then use /login subscription vibe."
            }
            Self::Google => {
                "Install Google Antigravity CLI from https://antigravity.google/docs/install/?tab=cli and restart OPPi. Then use /login subscription google."
            }
        }
    }

    pub fn accepts(self, source: &AuthSource) -> bool {
        match source {
            AuthSource::Bridge => true,
            AuthSource::BridgeProfile(name) => {
                self == Self::Claude && AuthSource::valid_plan_profile(name)
            }
            AuthSource::Token => self == Self::Kiro,
            _ => false,
        }
    }

    pub fn profile_exists(self, source: &AuthSource) -> bool {
        match source {
            AuthSource::BridgeProfile(name) if self == Self::Claude => {
                process::claude_dir(name, None, false).is_ok_and(|dir| dir.is_some())
            }
            _ => self.accepts(source),
        }
    }

    pub fn account_label(self, source: &AuthSource) -> String {
        match source {
            AuthSource::BridgeProfile(name) => format!("{} @{name}", self.label()),
            _ => self.label().into(),
        }
    }

    pub fn sign_in_hint(self, source: &AuthSource) -> String {
        match source {
            AuthSource::BridgeProfile(name) => format!(
                "Sign in to Claude.ai @{name} with /login subscription claude login --name {name}."
            ),
            _ => self.reconnect().into(),
        }
    }

    pub fn reconnect(self) -> &'static str {
        match self {
            Self::Claude => {
                "Sign in with /login subscription claude login. Claude Code must use Claude.ai. No API key will be used."
            }
            Self::Muse => {
                "Sign in with /login subscription meta login. A Muse Code subscription is required. No Model API key will be used."
            }
            Self::Kimi => {
                "Connect your Global plan with /login subscription kimi login. No Kimi API key will be used."
            }
            Self::KimiChina => {
                "Connect your China plan with /login subscription kimi-cn login. No Kimi API key will be used."
            }
            Self::Grok => {
                "Sign in with /login subscription grok login. OPPi requires Grok's account login and will not use an API key."
            }
            Self::Copilot => {
                "Use /login subscription copilot-cli login. GitHub Copilot CLI must use its own login."
            }
            Self::Vibe => {
                "Use /login subscription vibe login and choose browser sign-in with Mistral. Use /login key mistral for API billing."
            }
            Self::GitLab => {
                "Use /login subscription gitlab login for the GitLab.com account in glab. Enable OS keyring storage."
            }
            Self::Kiro => {
                "Use /login subscription kiro login. Kiro CLI handles sign-in and renewal. No API key will be used."
            }
            Self::Google => {
                "Sign in with /login subscription google login and choose your personal plan. OPPi will not use Gemini API keys or ADC."
            }
        }
    }

    pub fn defaults(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &["sonnet", "opus", "haiku"],
            Self::Muse => &["muse-spark-1.3", "muse-wonder-1.0", "muse-ember-1.1"],
            Self::Kimi | Self::KimiChina => &["kimi-for-coding", "k3", "k3.1-pro", "k3.2-flash"],
            Self::Grok => &["grok-4.7", "grok-4.6", "grok-4.5", "grok-4.3"],
            Self::Copilot => GITHUB_COPILOT_MODEL_CATALOG,
            Self::Vibe => &["mistral-large-4-0"],
            Self::Kiro => &["auto"],
            Self::GitLab => {
                static MODELS: std::sync::LazyLock<Vec<&str>> = std::sync::LazyLock::new(|| {
                    PiProvider::find("gitlab-duo")
                        .expect("bundled GitLab models")
                        .models()
                        .map(|(id, _)| id)
                        .collect()
                });
                &MODELS
            }
            Self::Google => &[
                "gemini-3.8-flash",
                "gemini-4-neon",
                "gemini-4-carbon",
                "gemini-4-hydrogen",
                "gemini-4-argon",
            ],
        }
    }

    pub fn validate_model(self, id: &str) -> Result<(), String> {
        let slug = if self == Self::Claude {
            id.strip_suffix("[1m]").unwrap_or(id)
        } else {
            id
        };
        let ok = safe_model_label(id)
            && slug
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
            && match self {
                Self::Claude => {
                    matches!(slug, "default" | "sonnet" | "opus" | "haiku" | "fable")
                        || (slug.starts_with("claude-") && slug.len() > 7)
                }
                Self::Muse => slug.starts_with("muse-") && slug.len() > 5,
                Self::Kimi | Self::KimiChina => {
                    slug.starts_with("kimi-")
                        || slug
                            .strip_prefix('k')
                            .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()))
                }
                Self::Grok => {
                    slug.starts_with("grok-")
                        && slug.len() > 5
                        && !slug.contains("imagine")
                        && !slug.contains("image")
                        && !slug.contains("video")
                }
                Self::Kiro => slug.starts_with(|c: char| c.is_ascii_alphanumeric()),
                Self::GitLab => self.defaults().contains(&id),
                Self::Copilot => {
                    slug != "auto" && slug.starts_with(|c: char| c.is_ascii_alphanumeric())
                }
                Self::Vibe => [
                    "mistral-",
                    "ministral-",
                    "magistral-",
                    "codestral-",
                    "devstral-",
                ]
                .iter()
                .any(|prefix| slug.starts_with(prefix)),
                Self::Google => {
                    slug.starts_with("gemini-")
                        && slug.len() > 7
                        && !slug.contains("orchestrator")
                        && !slug.contains("agentic")
                }
            };
        if !ok {
            return Err(format!("Choose a {} model with /model.", self.label()));
        }
        Ok(())
    }

    pub fn efforts(self, model: &str) -> &'static [&'static str] {
        match self {
            Self::Claude => claude::efforts(model),
            Self::Muse => &["minimal", "low", "medium", "high", "xhigh", "max"],
            Self::Kimi | Self::KimiChina | Self::Kiro | Self::GitLab => &[],
            Self::Grok if model.starts_with("grok-4.7") || model.starts_with("grok-4.6") => {
                &["low", "medium", "high", "xhigh"]
            }
            Self::Grok => &["low", "medium", "high"],
            Self::Vibe => &["low", "medium", "high"],
            Self::Copilot if model.starts_with("gpt-") || model.starts_with("claude-") => {
                &["low", "medium", "high", "xhigh"]
            }
            Self::Copilot => &[],
            Self::Google => match model.rsplit_once('-').map(|(_, level)| level) {
                Some("max") => &["max"],
                Some("xhigh") => &["xhigh"],
                Some("high") => &["high"],
                Some("medium") => &["medium"],
                Some("low") => &["low"],
                _ if model == "gemini-3.1-pro" => &["low", "high"],
                _ if matches!(model, "gemini-4-neon" | "gemini-4-hydrogen") => {
                    &["low", "medium", "high", "xhigh"]
                }
                _ => &["low", "medium", "high"],
            },
        }
    }

    /// Return a non-identifying label. No raw account details reach the transcript.
    pub fn status(self, source: &AuthSource) -> Result<Option<String>, String> {
        Run::new(self, None, source)?.verified_status()
    }

    /// Only requested interactively. Workers never start authorization.
    pub fn login(self, source: &AuthSource) -> Result<(), String> {
        self.login_with(source, &LoginMethod::Standard)
    }

    pub fn login_with(self, source: &AuthSource, method: &LoginMethod) -> Result<(), String> {
        let args = method.args(self)?;
        let run = Run::new(self, None, source)?;
        if let AuthSource::BridgeProfile(name) = source {
            process::claude_dir(name, None, true)?;
        }
        let mut cmd = run.command()?;
        match self {
            Self::Claude => cmd.args(["auth", "login", "--claudeai"]),
            Self::Google | Self::Muse | Self::Kiro => cmd.arg("login"),
            Self::Kimi => cmd.args(["login", "--region", "global"]),
            Self::KimiChina => cmd.args(["login", "--region", "mainland-cn"]),
            Self::Grok => cmd.args(["login", "--oauth"]),
            Self::Copilot => cmd.arg("login"),
            Self::GitLab => {
                // Older glab versions default to plaintext storage.
                let (code, help) = run.probe(&["auth", "login", "--help"])?;
                if !code.success() || !String::from_utf8_lossy(&help).contains("--insecure-storage")
                {
                    return Err(
                        "Update glab to a version with default keyring storage before signing in."
                            .into(),
                    );
                }
                cmd.env("GLAB_USE_KEYRING", "true").args([
                    "auth",
                    "login",
                    "--hostname",
                    "gitlab.com",
                    "--web",
                    "--api-host",
                    "gitlab.com",
                    "--api-protocol",
                    "https",
                    "--insecure-storage=false",
                ])
            }
            Self::Vibe => cmd.arg("--setup"),
        };
        if !cmd.args(args).status().is_ok_and(|s| s.success()) || run.verified_status()?.is_none() {
            return Err(self.sign_in_hint(source));
        }
        Ok(())
    }

    pub fn models(self, source: &AuthSource) -> Result<Vec<ModelRef>, String> {
        self.model_catalog(source).map(|catalog| catalog.models)
    }

    pub fn model_catalog(self, source: &AuthSource) -> Result<ClientModels, String> {
        let run = Run::new(self, None, source)?;
        let mut efforts = BTreeMap::new();
        if !matches!(
            self,
            Self::Kimi | Self::KimiChina | Self::Vibe | Self::Copilot | Self::Kiro
        ) {
            run.require_login()?;
        }
        let rows = match self {
            Self::Claude => claude::models(&run, &mut efforts)?,
            Self::Google => google::models(&run)?,
            Self::Kiro => kiro::models(&run)?.ok_or_else(|| self.reconnect().to_owned())?,
            Self::GitLab => self
                .defaults()
                .iter()
                .map(|&id| (id.into(), id.into()))
                .collect(),
            Self::Muse => muse::models(&run)?,
            Self::Kimi | Self::KimiChina => kimi::models(&run)?
                .into_keys()
                .map(|id| (id.clone(), id))
                .collect(),
            Self::Grok => grok::models(&run)?,
            Self::Vibe | Self::Copilot => {
                acp::models(&run)?.ok_or_else(|| self.reconnect().to_owned())?
            }
        };
        let mut seen = BTreeSet::new();
        let models = rows
            .into_iter()
            .filter(|(id, _)| self.validate_model(id).is_ok() && seen.insert(id.clone()))
            .take(128)
            .map(|(id, name)| ModelRef {
                display_name: if safe_model_label(&name) {
                    name
                } else {
                    id.clone()
                },
                provider: self.id().into(),
                id,
                context_window: None,
                role: None,
            })
            .collect::<Vec<_>>();
        if models.is_empty() {
            return Err(
                "The client reported no supported models. Check its login and version.".into(),
            );
        }
        Ok(ClientModels { models, efforts })
    }

    pub fn usage(self, source: &AuthSource) -> Result<Allowance, String> {
        let run = Run::new(self, None, source)?;
        let mut result = Allowance::default();
        let label = if self == Self::Muse {
            let (rolling, week) =
                muse::windows(&run, false)?.ok_or_else(|| self.sign_in_hint(source))?;
            result.five_hour_left = Some(rolling as f64);
            result.week_left = Some(week as f64);
            "Muse Code".into()
        } else {
            run.require_login()?
        };
        let mut lines = Vec::new();
        match self {
            Self::Claude => result = claude::usage(&run)?,
            Self::Google => lines.extend(google::usage(&run)?),
            Self::Muse => lines.push("Contributor mode off for OPPi requests.".into()),
            Self::Kimi | Self::KimiChina => lines.push(
                "Check remaining allowance in Kimi Code. Each request uses a fresh CLI session."
                    .into(),
            ),
            Self::Grok => lines.extend(grok::usage(&run)?),
            Self::Vibe => {
                lines.push("Check Vibe allowance and pay-as-you-go settings in Mistral.".into())
            }
            Self::Copilot => lines.push("Check AI credits and additional usage on GitHub.".into()),
            Self::GitLab => {
                lines.push("Check your GitLab namespace's Duo credits and spending limits.".into())
            }
            Self::Kiro => {
                lines.push("Check remaining credits and paid overages in your Kiro account.".into())
            }
        }
        result.details.insert(0, ("Account".into(), label));
        result
            .details
            .extend(lines.into_iter().map(|value| ("Usage".into(), value)));
        Ok(result)
    }
}

impl Run<'_> {
    fn status(&self, login: &accounts::LoginPin) -> Result<Option<String>, String> {
        match self.client {
            Client::Muse => Ok(muse::windows(self, false)?.map(|(rolling, week)| {
                format!("Muse Code · 5h {rolling}% left · week {week}% left")
            })),
            Client::Grok => grok::status(self, login),
            Client::Kiro => kiro::status(self),
            Client::GitLab => {
                if !self.gitlab_keyring()? {
                    return Ok(None);
                }
                let (code, raw) = self.probe(&["api", "user", "--hostname", "gitlab.com"])?;
                if !code.success() {
                    return Err("GitLab CLI could not confirm the account. Check glab auth status --hostname gitlab.com or use /login subscription gitlab login.".into());
                }
                let user: Value =
                    serde_json::from_slice(&raw).map_err(|_| self.client.reconnect())?;
                if user["id"].as_u64().unwrap_or(0) == 0 || user["state"] != "active" {
                    return Err(self.client.reconnect().into());
                }
                Ok(Some(
                    "GitLab.com · glab signed in · Duo access checked on send".into(),
                ))
            }
            Client::Copilot | Client::Vibe => {
                Ok(acp::models(self)?.map(|_| format!("{} · signed in", self.client.label())))
            }
            Client::Kimi | Client::KimiChina => Ok((!kimi::models(self)?.is_empty()).then(|| {
                format!(
                    "{} · OAuth configured · verified on first request",
                    self.client.label()
                )
            })),
            Client::Claude => {
                if let AuthSource::BridgeProfile(name) = &self.source
                    && process::claude_dir(name, None, false)?.is_none()
                {
                    return Ok(None);
                }
                let (code, raw) = self.probe(&["auth", "status", "--json"])?;
                let status = claude::status_for_login(code.code(), &raw, &self.source, login)?;
                Ok(status.map(|label| match &self.source {
                    AuthSource::BridgeProfile(name) => format!("@{name} · {label}"),
                    _ => label,
                }))
            }
            Client::Google => {
                let (code, _) = self.probe(&["login", "--status"])?;
                match code.code() {
                    Some(0) => Ok(Some(
                        "Antigravity · signed in · AI credit overages disabled for OPPi requests"
                            .into(),
                    )),
                    Some(1) => Ok(None),
                    _ => Err(
                        "Antigravity could not confirm the login. Check agy login --status.".into(),
                    ),
                }
            }
        }
    }

    fn gitlab_keyring(&self) -> Result<bool, String> {
        let (code, raw) = self.probe(&["config", "get", "use_keyring", "--host", "gitlab.com"])?;
        if !code.success() {
            return Err(
                "GitLab CLI could not verify its keyring settings. Check your glab installation."
                    .into(),
            );
        }
        match raw.trim_ascii() {
            b"true" => Ok(true),
            b"" => Ok(false),
            _ => Err("Sign in to GitLab.com with glab using OS keyring storage. Check glab auth login --help.".into()),
        }
    }

    fn verified_status(&self) -> Result<Option<String>, String> {
        let status = self.status(&Default::default())?;
        if self.client == Client::Google && status.is_some() {
            google::usage(self)?;
        }
        Ok(status)
    }

    fn require_login(&self) -> Result<String, String> {
        self.status(&Default::default())?
            .ok_or_else(|| self.client.sign_in_hint(&self.source))
    }
}

/// Only a short-lived gateway grant crosses stdout. The GitLab account token stays in glab.
pub(super) fn gitlab_grant(
    scope: Option<&std::sync::Weak<str>>,
    body: &Value,
) -> Result<Value, String> {
    let run = Run::new(Client::GitLab, scope, &AuthSource::Bridge)?;
    if !run.gitlab_keyring()? {
        return Err(Client::GitLab.reconnect().into());
    }
    let (code, raw) = run.probe_input(
        &[
            "api",
            "ai/third_party_agents/direct_access",
            "--hostname",
            "gitlab.com",
            "--method",
            "POST",
            "--input",
            "-",
            "--header",
            "Content-Type: application/json",
        ],
        vec![body.to_string().into_bytes()],
    )?;
    if !code.success() {
        return Err("GitLab CLI could not obtain Duo access. Check glab auth status and your namespace’s Duo permissions.".into());
    }
    serde_json::from_slice(&raw).map_err(|_| "Invalid GitLab Duo direct-access grant.".into())
}

fn failed(msg: impl Into<String>) -> RuntimeError {
    RuntimeError::new(
        "subscription_bridge_failed",
        RuntimeErrorCategory::Provider,
        msg.into(),
    )
}

pub(super) fn validate(c: &DirectModelProviderConfig) -> Result<Client, RuntimeError> {
    let client =
        Client::for_id(c.kind.id()).ok_or_else(|| failed("Unsupported subscription bridge."))?;
    if !client.accepts(&c.auth_source)
        || !c.auth_source.delegates_model(c.kind.id())
        || c.api_key_env.is_some()
        || c.base_url.is_some()
    {
        return Err(failed(
            "A subscription bridge cannot use a custom URL or credential.",
        ));
    }
    client.validate_model(&c.model).map_err(failed)?;
    if c.max_output_tokens.is_some() && client != Client::Claude {
        return Err(failed(
            "This client controls output length. Remove the output limit.",
        ));
    }
    if c.temperature.is_some() {
        return Err(failed(
            "Subscription clients control temperature. Remove the temperature override.",
        ));
    }
    if c.fast_mode
        || c.reasoning_effort
            .as_deref()
            .is_some_and(|level| !client.efforts(&c.model).contains(&level))
    {
        return Err(failed(
            "Unsupported bridge effort or speed. Choose the model and effort in /model.",
        ));
    }
    Ok(client)
}

struct Reply {
    step: ScriptedModelStep,
    message: Value,
    usage: Option<ProviderTokenUsage>,
    chunks: usize,
    limits: BTreeMap<String, String>,
}

pub(super) fn turn(
    provider: &mut OpenAiCompatibleModelProvider,
    request: &ModelRequest,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<ModelProviderStep, RuntimeError> {
    let client = validate(&provider.config)?;
    let started = Instant::now();
    let updates = if provider.config.stream {
        updates
    } else {
        None
    };
    let reply = if matches!(client, Client::Google | Client::Kiro) {
        agent::turn(client, provider, updates)?
    } else {
        let run = Run::new(
            client,
            provider.bridge_scope.as_ref(),
            &provider.config.auth_source,
        )
        .map_err(failed)?;
        if matches!(client, Client::Claude | Client::Grok)
            && run.status(&provider.login).map_err(failed)?.is_none()
        {
            return Err(failed(client.sign_in_hint(&run.source)));
        }
        match client {
            Client::Claude => claude::turn(&run, provider, updates)?,
            Client::Muse => muse::turn(&run, provider, updates)?,
            Client::Grok => grok::turn(&run, provider, updates)?,
            Client::Kimi | Client::KimiChina | Client::Copilot | Client::Vibe => {
                acp::turn(&run, provider, updates)?
            }
            Client::Google | Client::Kiro | Client::GitLab => unreachable!(),
        }
    };
    let cfg = &provider.config;
    let mut diagnostic = provider_diagnostic(
        cfg,
        &format!("process://{}", client.binary()),
        200,
        started.elapsed(),
        cfg.stream,
        reply.chunks,
        reply.step.tool_calls.len(),
        request.history.len(),
        reply.usage,
    );
    diagnostic.metadata.remove("status");
    diagnostic
        .metadata
        .insert("transport".into(), client.binary().into());
    diagnostic
        .metadata
        .insert("billing".into(), "subscription".into());
    diagnostic.metadata.extend(reply.limits);
    provider.messages.push(reply.message);
    Ok(ModelProviderStep {
        known_token_delta: reply.usage.and_then(ProviderTokenUsage::total).unwrap_or(0),
        step: reply.step,
        // A paused MCP request is part of the same agent turn. Usage arrives at completion.
        diagnostics: if provider.subscription_agent.is_some() {
            Vec::new()
        } else {
            vec![diagnostic]
        },
    })
}

#[test]
fn login_options_are_specific_to_the_official_client() {
    let args = |client, flags: &[&str]| LoginMethod::parse(client, flags)?.args(client);
    assert_eq!(args(Client::Claude, &["--sso"]).unwrap(), ["--sso"]);
    assert_eq!(
        args(Client::Google, &["--no-browser"]).unwrap(),
        ["--no-browser"]
    );
    assert_eq!(args(Client::Copilot, &[]).unwrap(), ["--device-code"]);
    assert_eq!(
        args(Client::Copilot, &["--browser"]).unwrap(),
        ["--web-flow"]
    );
    assert_eq!(
        args(
            Client::Copilot,
            &["--enterprise", "TEAM.ghe.com", "--browser"]
        )
        .unwrap(),
        ["--web-flow", "--host", "https://team.ghe.com"]
    );
    assert!(args(Client::Claude, &["--console"]).is_err());
    assert!(args(Client::Google, &["--sso"]).is_err());
    assert!(args(Client::Copilot, &["--enterprise", "github.com"]).is_err());
    assert!(args(Client::Copilot, &["--with-token"]).is_err());
    assert!(LoginMethod::Manual.args(Client::Claude).is_err());
}
