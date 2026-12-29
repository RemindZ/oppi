//! Connection pickers use only public selectors. Secrets never enter the editor.
use super::*;
use oppi_core::accounts;

pub(super) fn root(provider: &ProviderConfig) -> Vec<SettingsPanelItem> {
    let mut items = vec![
        settings_panel_link_item(
            "Sign in to an account",
            "Browser or code",
            "Use a plan or sign in with a provider. Type a name to find the account, then review how usage is billed.",
            SettingsSubpanel::LoginSubscription,
            false,
        ),
        settings_panel_link_item(
            "Claude in OPPi",
            "Plan or API",
            "Choose your Claude.ai plan, Console API billing or a cloud deployment.",
            SettingsSubpanel::LoginClaude,
            provider.bridge() == Some(BridgeClient::Claude),
        ),
        settings_panel_link_item(
            "Gemini in OPPi",
            "Plan or API",
            "Choose Antigravity for your plan, AI Studio for keys or Google Cloud.",
            SettingsSubpanel::LoginGemini,
            provider.bridge() == Some(BridgeClient::Google),
        ),
        settings_panel_link_item(
            "Cloud credentials",
            "Workload or SDK",
            "Use AWS IAM, Entra ID, Google ADC or Claude workload identity.",
            SettingsSubpanel::LoginCloud,
            false,
        ),
        settings_panel_link_item(
            "Save an API key",
            "Private entry",
            "Type to find a provider. The key stays out of chat and command history.",
            SettingsSubpanel::LoginKey,
            false,
        ),
        settings_panel_link_item(
            "Use an environment key",
            "Terminal",
            "Find an existing API key by provider or variable name.",
            SettingsSubpanel::LoginApi,
            false,
        ),
        settings_panel_link_item(
            "Local server",
            "Loopback",
            "Use a running OpenAI-compatible server without a key. For authenticated servers, choose Save an API key.",
            SettingsSubpanel::LoginLocal,
            false,
        ),
    ];
    items.extend(claude_plans(provider));
    match accounts::saved_sources() {
        Ok(saved) if !saved.is_empty() => {
            for (id, source, reconnect) in saved {
                let current = !reconnect
                    && matches!(provider,ProviderConfig::OpenAiCompatible(c) if c.flavor.id()==id && c.auth_source==source);
                let (value, command) = match &source {
                    AuthSource::Account(name) => {
                        let label = if reconnect { "Reconnect" } else { "Profile" };
                        (
                            format!("{label} · {name}"),
                            format!("/login account {id} {name}"),
                        )
                    }
                    AuthSource::CloudProfile(name) => (
                        format!("Cloud · {name}"),
                        format!("/login cloud {id} {name}"),
                    ),
                    AuthSource::SavedKey => ("Saved key".into(), format!("/login saved {id}")),
                    AuthSource::KeyProfile(name) => {
                        (format!("Key · {name}"), format!("/login saved {id} {name}"))
                    }
                    _ => continue,
                };
                items.push(settings_command_item(
                    pretty_provider(&id),
                    value,
                    match (id.as_str(),&source) {
                        ("openai",AuthSource::Account(_))=>"Use the ChatGPT plan for this profile. Manage usage in ChatGPT settings.",
                        ("xai",AuthSource::Account(_))=>"Use the Grok plan linked to this profile.",
                        ("kimi-coding"|"kimi-code-global",AuthSource::Account(_))=>"Use the Kimi Code membership for this profile.",
                        ("github-copilot",AuthSource::Account(_))=>"Use the GitHub Copilot plan for this profile.",
                        ("gitlab-duo",AuthSource::Account(_))=>"Use GitLab Duo with this profile.",
                        (_,AuthSource::CloudProfile(_))=>"Use this cloud profile. Check the billing project or region with /usage.",
                        _=>key_billing(&id),
                    },
                    current,
                    command,
                ));
            }
            items.push(settings_panel_link_item(
                "Manage connections",
                "Renew or remove",
                "Review saved accounts and keys on this computer.",
                SettingsSubpanel::LoginManage,
                false,
            ));
        }
        Err(message) => items.push(settings_command_item(
            "Store unavailable",
            "Check access",
            message,
            false,
            "/provider status",
        )),
        _ => {}
    }
    for (s, source) in accounts::services::active() {
        items.push(settings_command_item(
            format!("Disable {} · {}", s.role(), s.id),
            source.display_label(),
            "Turn off this optional tool for OPPi and workers. Keep the key.",
            false,
            format!("/logout tool {}", s.id),
        ));
    }
    items.push(settings_command_item(
        "Current connection",
        provider.label(),
        "Inspect this connection without a live call.",
        false,
        "/provider status",
    ));
    items.push(settings_command_item(
        "Disconnect",
        "Session only",
        "Keep all saved connections and switch this session offline.",
        false,
        "/logout provider",
    ));
    items
}

pub(super) fn local(provider: &ProviderConfig) -> Vec<SettingsPanelItem> {
    PiProvider::all().filter(|p|p.is_loopback()).map(|p|{
        let target=accounts::billing_target(p.id(),&AuthSource::Local).unwrap_or_else(||"Check URL".into());
        let env=p.spec().env.replace("_API_KEY","_BASE_URL");
        settings_command_item(&p.spec().name,target,
            format!("No key · Set {env} to change the URL. The server may forward requests to a billed service."),
            provider.catalog_provider()==Some(p) && provider.auth_source()==&AuthSource::Local,format!("/login local {}",p.id()))
    }).collect()
}

pub(super) fn manage() -> Vec<SettingsPanelItem> {
    let mut rows = vec![];
    if let Ok(saved) = accounts::saved_sources() {
        for (id, source, _) in saved {
            let provider = pretty_provider(&id);
            let (label, command) = match source {
                AuthSource::Account(name) => {
                    if id == "anthropic" {
                        rows.push(SettingsPanelItem {
                            label: format!("Relink Claude · {name}"),
                            value: "Review".into(),
                            detail: "Check the SDK workspace and permissions before updating the saved link.".into(),
                            current: false,
                            action: SettingsPanelAction::RelinkClaude(name.clone()),
                        });
                    } else {
                        rows.push(settings_command_item(
                            format!("Renew {provider}"),
                            &name,
                            "Sign in again for this profile.",
                            false,
                            format!("/login account {id} {name} --force"),
                        ));
                    }
                    (
                        format!("{provider} · {name}"),
                        format!("/logout account {id} {name}"),
                    )
                }
                AuthSource::CloudProfile(name) => (
                    format!("{provider} · cloud {name}"),
                    format!("/logout cloud {id} {name}"),
                ),
                AuthSource::KeyProfile(name) => (
                    format!("{provider} · key {name}"),
                    format!("/logout key {id} {name}"),
                ),
                AuthSource::SavedKey => (
                    format!("{provider} · saved key"),
                    format!("/logout key {id}"),
                ),
                _ => continue,
            };
            let effect = if command.starts_with("/logout cloud ")
                || (id == "anthropic" && command.starts_with("/logout account "))
            {
                "Remove this link from OPPi. The external credentials and files stay in place."
            } else if id == "openai" && command.starts_with("/logout account") {
                "Revoke access and remove the saved token."
            } else {
                "Remove this connection from OPPi. Revoke it separately with the provider."
            };
            rows.push(settings_confirm_item(
                &format!("Remove {label}"),
                effect,
                &command,
            ));
        }
    }
    if rows.is_empty() {
        rows.push(settings_command_item(
            "No saved connections",
            "Status",
            "Use /login to connect.",
            false,
            "/provider status",
        ));
    }
    rows
}

pub(super) fn keys() -> Vec<SettingsPanelItem> {
    let mut rows = vec![];
    let mut ids = PiProvider::all()
        .filter(|p| p.supports_api_key())
        .map(PiProvider::id)
        .collect::<Vec<_>>();
    ids.extend(["google", "github-copilot"]);
    ids.sort_by_key(|id| {
        (
            [
                "anthropic",
                "google",
                "openai",
                "opencode-go",
                "opencode",
                "openrouter",
            ]
            .iter()
            .position(|key| key == id)
            .unwrap_or(9),
            *id,
        )
    });
    for id in ids {
        rows.push(settings_command_item(
            if id == "google" {
                "Google Gemini"
            } else {
                pretty_provider(id)
            },
            id,
            key_billing(id),
            false,
            format!("/login key {id}"),
        ));
    }
    rows.extend(tools(true));
    for item in &mut rows {
        if let Some(page) = oppi_protocol::KEY_PAGES.get(item.value.as_str()) {
            let host = page
                .trim_start_matches("https://")
                .split('/')
                .next()
                .unwrap_or_default();
            item.detail = format!("→ Open {host} · Enter to paste privately. {}", item.detail);
        }
    }
    rows
}

pub(super) fn tools(saved: bool) -> Vec<SettingsPanelItem> {
    accounts::services::ALL.iter().map(|s|{
        let action=if saved{"key"}else{"api"};
        let label=if saved{s.id}else{s.env};
        let model=s.model.unwrap_or("Web search");
        settings_command_item(format!("{model} · {}",s.id),label,format!("Enable {} for OPPi and workers. Requests use a separate API balance. Your chat model stays selected.",s.role()),false,format!("/login {action} {}",s.id))
    }).collect()
}

fn named(label: impl Into<String>, value: &str, detail: &str, command: &str) -> SettingsPanelItem {
    SettingsPanelItem {
        label: label.into(),
        value: value.into(),
        detail: detail.into(),
        current: false,
        action: SettingsPanelAction::EditValue {
            prefix: format!("/login {command} "),
            initial: String::new(),
        },
    }
}

pub(super) fn name_key(item: &SettingsPanelItem) -> Option<SettingsPanelItem> {
    let SettingsPanelAction::Command(command) = &item.action else {
        return None;
    };
    let cmd = command.strip_prefix("/login key ")?;
    Some(named(
        "Name this key",
        &item.value,
        "Choose a public profile label such as work. OPPi asks for the private key next. Reusing the label replaces that key.",
        &format!("key {cmd} --name"),
    ))
}

pub(super) fn subscription(
    provider: &ProviderConfig,
    client: BridgeClient,
) -> Vec<SettingsPanelItem> {
    let (id, plan, name, detail) = match client {
        BridgeClient::Claude => (
            "claude",
            "Claude.ai plan",
            "Claude Code",
            "Use your installed Claude Code login with OPPi tools, memory and permissions. Check Claude extra usage.",
        ),
        BridgeClient::Google => (
            "google",
            "Google AI plan",
            "Antigravity",
            "Antigravity runs the task with your personal plan. OPPi handles project tools and approvals. AI credit overages off.",
        ),
        BridgeClient::Muse => (
            "meta",
            "Meta · Muse Code",
            "Muse Code",
            "Use a separate sign-in. Contributor mode stays off for OPPi requests, which can reduce your allowance.",
        ),
        BridgeClient::Kimi => (
            "kimi",
            "Kimi Code · Global",
            "Device code",
            "Sign in at kimi.ai through Kimi Code CLI. OPPi controls tools. Kimi keeps separate sessions.",
        ),
        BridgeClient::KimiChina => (
            "kimi-cn",
            "Kimi Code · China",
            "Device code",
            "Sign in at kimi.com through Kimi Code CLI. OPPi controls tools. Kimi keeps separate sessions.",
        ),
        BridgeClient::Grok => (
            "grok",
            "Grok plan",
            "Grok Build",
            "Grok can use extra requests to name sessions. Check additional usage credits. OPPi controls tools.",
        ),
        BridgeClient::Kiro => (
            "kiro",
            "Kiro account",
            "Kiro CLI",
            "Kiro runs the task through ACP. OPPi controls project tools. Check credit overages in Kiro.",
        ),
        BridgeClient::GitLab => (
            "gitlab",
            "GitLab Duo",
            "GitLab CLI",
            "Use the GitLab.com account in glab. Your organization controls Duo access and credits. OPPi runs the tools.",
        ),
        BridgeClient::Vibe => (
            "vibe",
            "Vibe account",
            "Mistral",
            "Select browser sign-in in Vibe. API keys are separate. Check workspace usage and pay-as-you-go settings.",
        ),
        BridgeClient::Copilot => (
            "copilot-cli",
            "Copilot plan",
            "Copilot CLI",
            "Use the standalone Copilot CLI and its official GitHub login. OPPi handles tools. Check paid usage on GitHub.",
        ),
    };
    vec![
        settings_command_item(
            plan,
            name,
            detail,
            provider.bridge() == Some(client) && provider.auth_source() == &AuthSource::Bridge,
            format!("/login subscription {id}"),
        ),
        settings_command_item(
            if client == BridgeClient::Copilot {
                "Sign in with a device code"
            } else {
                "Sign in or switch"
            },
            name,
            if client == BridgeClient::Copilot {
                "Authorize a device code in GitHub to switch the active Copilot CLI account. Cancel any offer to store the token in plain text."
            } else if client == BridgeClient::GitLab {
                "This changes the shared glab login. Check your OS keyring first. If unavailable, glab may save the token in plain text."
            } else {
                "Use the official client's browser login. Your credentials stay with the client."
            },
            false,
            format!("/login subscription {id} login"),
        ),
        settings_command_item(
            "Check sign-in",
            name,
            "Check the account without sending a prompt or showing personal details.",
            false,
            format!("/login subscription {id} status"),
        ),
    ]
}

fn claude_plans(provider: &ProviderConfig) -> impl Iterator<Item = SettingsPanelItem> + '_ {
    oppi_core::bridge::claude_plan_profiles().into_iter().map(|name| {
        let active=matches!(provider.auth_source(),AuthSource::BridgeProfile(id) if id==&name);
        settings_command_item(
            "Claude.ai plan",
            format!("@{name}"),
            format!("Connect this Claude Code profile. For a different account here, use /login subscription claude login --name {name}."),
            active,
            format!("/login subscription claude --name {name}"),
        )
    })
}

pub(super) fn claude(provider: &ProviderConfig) -> Vec<SettingsPanelItem> {
    let active = |source: &AuthSource| matches!(provider,ProviderConfig::OpenAiCompatible(c) if c.flavor.id()=="anthropic" && &c.auth_source==source);
    let mut items = subscription(provider, BridgeClient::Claude);
    items.extend(claude_plans(provider));
    if provider.bridge() == Some(BridgeClient::Claude) {
        let (profile, suffix) = match provider.auth_source() {
            AuthSource::BridgeProfile(name) => (format!("@{name}"), format!(" --name {name}")),
            _ => ("default".into(), String::new()),
        };
        items.push(settings_confirm_item(
            &format!("Sign out {profile}"),
            &format!("Sign out of Claude Code in all sessions using {profile}. To disconnect only here, use /logout."),
            &format!("/logout subscription claude{suffix} --sign-out --yes"),
        ));
    }
    if cfg!(windows) {
        items.push(settings_command_item(
            "Check Claude file", "Local check", "Check the publisher, recognize an Any Buddy pet or review a changed file. This does not start Claude Code.",
            false, "/login claude check",
        ));
    }
    items.push(settings_command_item(
        "Organization sign-in", "Claude SSO", "Use your organization’s sign-in for the default Claude.ai profile. For a separate profile, use /login subscription claude login --sso --name work.",
        false, "/login subscription claude login --sso",
    ));
    items.push(named(
        "Add Claude.ai profile",
        "Separate sign-in",
        "Choose a public lowercase name like work. Claude Code keeps this plan separate from your usual account. Existing names reconnect.",
        "subscription claude --name",
    ));
    items.extend(accounts::claude_profiles().into_iter().map(|name| {
        let target =
            accounts::claude_profile_target(&name).unwrap_or_else(|| "Check profile".into());
        settings_command_item(
            "Claude Console",
            &name,
            format!("{target} · Anthropic API billing. Use this profile with OPPi tools."),
            active(&AuthSource::Account(name.clone())),
            format!("/login account anthropic {name}"),
        )
    }));
    let browser = named(
        "Sign in to Console",
        "Browser via ant",
        "Enter a new profile name. The official ant CLI saves it separately for OPPi. Anthropic API billing applies.",
        "account anthropic --browser",
    );
    let ready = configured_env("OPPI_ANTHROPIC_CLI").is_some();
    if ready {
        items.push(browser);
        items.push(named(
            "Sign in by code",
            "Other device",
            "Open the Console link on another device. Paste the code in OPPi's private field. Anthropic API billing applies.",
            "account anthropic --no-browser",
        ));
    }
    if let Ok(saved) = accounts::saved_sources() {
        for (id, source, _) in saved {
            if id != "anthropic" {
                continue;
            }
            let (label, command) = match &source {
                AuthSource::KeyProfile(name) => {
                    (format!("@{name}"), format!("/login saved anthropic {name}"))
                }
                AuthSource::SavedKey => ("Default".into(), "/login saved anthropic".to_owned()),
                _ => continue,
            };
            let target = accounts::billing_target(&id, &source)
                .unwrap_or_else(|| "Claude API billing".into());
            items.push(settings_command_item(
                "Saved key",
                label,
                format!("{target} · Select this developer key."),
                active(&source),
                command,
            ));
        }
    }
    items.extend([
        settings_command_item("Get an API key","Console → key","Open Console, then paste the key privately. API charges can apply.",false,"/login key anthropic browser"),
        settings_command_item("Enter a key","Private entry","Use a developer API key with OPPi tools and memory.",false,"/login key anthropic"),
        settings_command_item("Organization key","Choose workspace","Enter a workspace ID, then an organization-scoped developer key. Admin keys can’t send messages.",false,"/login key anthropic workspace"),
        settings_command_item("Environment key","ANTHROPIC_API_KEY","Uses ANTHROPIC_API_KEY and the optional ANTHROPIC_WORKSPACE_ID in your terminal.",active(&AuthSource::Environment),"/login api anthropic"),
        settings_command_item("Developer token","ANTHROPIC_AUTH_TOKEN","Use a short-lived Console API token. Renew outside OPPi. For a Claude.ai plan choose Claude Code above.",active(&AuthSource::Token),"/login token anthropic"),
        settings_command_item("Workload identity","Claude Console","Exchange a projected identity token for short-lived Claude API access. Billed to your organization.",active(&AuthSource::Cloud),"/login cloud anthropic"),
        named("Link a profile","By name","Choose a Claude Console developer profile on this computer. Uses API billing.","account anthropic"),
    ]);
    if !ready {
        items.push(named(
            "Sign in to Console",
            "Setup needed",
            "Set OPPI_ANTHROPIC_CLI to the official ant executable to sign in by browser or code. API billing applies.",
            "account anthropic --browser",
        ));
    }
    items.push(settings_panel_link_item(
        "Cloud deployments",
        "Azure · AWS · Google",
        "Use an existing cloud workspace for Claude. Your cloud account pays for requests.",
        SettingsSubpanel::LoginClaudeCloud,
        false,
    ));
    items.push(settings_panel_link_item(
        "Separate clients",
        "Advanced",
        "Open Claude Code on its own or manage an optional Meridian server.",
        SettingsSubpanel::LoginClaudeExternal,
        false,
    ));
    items
}

pub(super) fn claude_cloud() -> Vec<SettingsPanelItem> {
    vec![
        settings_command_item(
            "Microsoft Foundry",
            "Azure key",
            "Save a Foundry resource and key. Uses Azure Marketplace billing.",
            false,
            "/login key anthropic-foundry",
        ),
        settings_command_item(
            "Microsoft Foundry",
            "Entra ID",
            "Request a device code for the configured Foundry resource. Requires OPPI_AZURE_CLIENT_ID.",
            false,
            "/login account anthropic-foundry",
        ),
        settings_command_item(
            "Claude on AWS",
            "AWS API key",
            "Save a Claude Platform on AWS key with its region and workspace. AWS Marketplace billing applies.",
            false,
            "/login key anthropic-aws",
        ),
        settings_command_item(
            "Claude on AWS",
            "IAM",
            "Use the AWS credential chain with AWS_REGION and ANTHROPIC_AWS_WORKSPACE_ID.",
            false,
            "/login cloud anthropic-aws",
        ),
        named(
            "Claude on AWS",
            "SDK profile",
            "Enter the AWS SDK profile, region and Claude workspace to charge.",
            "cloud anthropic-aws",
        ),
        settings_command_item(
            "Claude on Google Cloud",
            "Google ADC",
            "Use a Google Cloud project, an Anthropic-managed workspace and application default credentials.",
            false,
            "/login cloud anthropic-google",
        ),
        settings_command_item(
            "Claude on Google Cloud",
            "Browser",
            "Google Desktop OAuth and a Claude workspace with the Cloud API enabled. Billed to Google Cloud.",
            false,
            "/login account anthropic-google",
        ),
        settings_command_item(
            "Claude on Google Cloud",
            "Access token",
            "Use ANTHROPIC_GOOGLE_CLOUD_ACCESS_TOKEN. Renew the Google token outside OPPi.",
            false,
            "/login token anthropic-google",
        ),
        named(
            "Claude on Google Cloud",
            "ADC profile",
            "Link a local Google credentials file to a project and Claude workspace.",
            "cloud anthropic-google",
        ),
        settings_panel_link_item(
            "Other cloud identities",
            "Bedrock · Vertex · Entra",
            "Set up AWS Bedrock, Vertex AI or an Entra app, then pick an enabled Claude deployment with /model.",
            SettingsSubpanel::LoginCloud,
            false,
        ),
    ]
}

pub(super) fn copilot(provider: &ProviderConfig) -> Vec<SettingsPanelItem> {
    let mut rows = vec![
        settings_command_item(
            "Save a GitHub token",
            "Private entry",
            key_billing("github-copilot"),
            false,
            "/login key github-copilot",
        ),
        settings_command_item(
            "Environment token",
            "COPILOT_GITHUB_TOKEN",
            "Fine-grained or app token. Installation tokens bill the organization. Renew externally.",
            false,
            "/login token github-copilot",
        ),
    ];
    let ready = configured_env("OPPI_GITHUB_CLIENT_ID").is_some();
    rows.insert(if ready{0}else{2},settings_command_item("Sign in on GitHub",if ready{"Device code"}else{"Client ID required"},
        "Use an OAuth app registered for OPPi. Set OPPI_GITHUB_CLIENT_ID and enable device authorization.",false,"/login account github-copilot"));
    rows.push(named(
        "Save an enterprise profile",
        if ready {"@work"} else {"Client ID required"},
        "Enter company.ghe.com for a separate work profile. Requires OPPI_GITHUB_CLIENT_ID with device authorization enabled.",
        "account github-copilot --enterprise",
    ));
    rows.splice(0..0, subscription(provider, BridgeClient::Copilot).into_iter().chain([
        settings_command_item("Sign in with a browser","Copilot CLI","Switch the active Copilot CLI account with browser approval. Cancel if the client suggests plain text token storage.",false,"/login subscription copilot-cli login --browser"),
        named("Enterprise sign-in","Copilot CLI","Enter company.ghe.com to switch the active Copilot CLI account. Uses GitHub's device code. No OPPi client ID required.","subscription copilot-cli login --enterprise"),
    ]));
    if github_copilot_auth_present_at(&github_copilot_auth_store_path()) {
        rows.insert(
            0,
            settings_command_item(
                "Use existing sign-in",
                "Pi or OPPi",
                "Select the existing GitHub Copilot login.",
                false,
                "/login subscription copilot",
            ),
        );
    }
    rows
}

pub(super) fn gemini(provider: &ProviderConfig) -> Vec<SettingsPanelItem> {
    let mut items = subscription(provider, BridgeClient::Google);
    items.push(settings_command_item(
        "Use another device","Manual sign-in","Antigravity prints a sign-in URL. Choose your personal plan, then enter the code in the official client.",
        false,"/login subscription google login --no-browser",
    ));
    items.extend([
        settings_command_item(
            "Create an API key",
            "AI Studio",
            "Open Google AI Studio and enter the key privately. Gemini API charges may apply.",
            false,
            "/login key google browser",
        ),
        settings_command_item(
            "Enter a key",
            "Private entry",
            key_billing("google"),
            false,
            "/login key google",
        ),
        settings_command_item(
            "Environment key",
            "GEMINI_API_KEY",
            "Use GEMINI_API_KEY or GOOGLE_API_KEY with the Gemini API.",
            false,
            "/login api gemini",
        ),
        settings_command_item(
            "Google Cloud login",
            if configured_env("OPPI_GOOGLE_CLIENT_ID").is_some() {
                "Browser"
            } else {
                "OAuth app required"
            },
            "Set OPPI_GOOGLE_CLIENT_ID, OPPI_GOOGLE_CLIENT_SECRET and GOOGLE_CLOUD_PROJECT. Uses Cloud billing.",
            false,
            "/login account google",
        ),
        settings_command_item(
            "Cloud credentials",
            "Google ADC",
            "Use service account, user or federated ADC with your Cloud billing project.",
            false,
            "/login cloud google",
        ),
        settings_command_item(
            "Open Antigravity",
            "Separate agent",
            "Switch to Antigravity with its own tools, permissions and billing.",
            false,
            "/login subscription google open",
        ),
    ]);
    items
}

pub(super) fn opencode() -> Vec<SettingsPanelItem> {
    let mut rows = vec![];
    for (id, name) in [("opencode-go", "Go"), ("opencode", "Zen")] {
        for (label, cmd) in [
            ("Open Console", format!("/login key {id} browser")),
            ("Private entry", format!("/login key {id}")),
            ("OPENCODE_API_KEY", format!("/login api {id}")),
        ] {
            rows.push(settings_command_item(
                format!("OpenCode {name}"),
                label,
                key_billing(id),
                false,
                cmd,
            ));
        }
    }
    rows
}

pub(super) fn named_accounts() -> Vec<SettingsPanelItem> {
    let mut providers = std::collections::BTreeSet::from(["anthropic"]);
    providers.extend(accounts::BROWSER_ACCOUNTS);
    providers.extend(accounts::DEVICE_ACCOUNTS);
    let mut rows = Vec::new();
    for id in providers {
        let detail = if id == "anthropic" {
            "Enter the existing Console profile name. Uses API billing."
        } else {
            "Choose a local name such as work. Existing names reuse that connection. Never enter a token."
        };
        rows.push(named(
            pretty_provider(id),
            id,
            detail,
            &format!("account {id}"),
        ));
        if accounts::BROWSER_ACCOUNTS.contains(&id) {
            let response = if id == "openrouter" {
                "one-time code"
            } else {
                "full redirect URL"
            };
            rows.push(named(format!("{} · manual",pretty_provider(id)), "Other device",
                &format!("Name the profile. Open the link yourself and paste the {response} into the private field."),
                &format!("account {id} --no-browser")));
        }
    }
    rows
}

pub(super) fn cloud() -> Vec<SettingsPanelItem> {
    let mut rows = vec![];
    for id in accounts::CLOUD_PROVIDERS {
        let (source, detail) = match *id {
            "anthropic" => (
                "Workload identity",
                "Use an organization-issued JWT for Claude Console API access.",
            ),
            "azure" | "anthropic-foundry" => (
                "Entra app",
                "Use an Entra app secret or projected identity file. Azure API billing applies.",
            ),
            "google" | "google-vertex" | "anthropic-google" => (
                "Google ADC",
                "Use service account, user or federated ADC with your Cloud billing project.",
            ),
            _ => (
                "AWS IAM",
                "Use AWS credentials or an SDK profile. Billed to the selected AWS account.",
            ),
        };
        rows.push(settings_command_item(
            format!("{} · cloud", pretty_provider(id)),
            source,
            detail,
            false,
            format!("/login cloud {id}"),
        ));
        if !accounts::cloud_fields(id).is_empty() {
            let detail = if source == "AWS IAM" {
                "Enter your AWS SDK profile name, its region and any requested workspace ID."
            } else {
                "Name a profile, then choose the project and a trusted local Google credentials file."
            };
            rows.push(named(
                format!("{} · profile", pretty_provider(id)),
                "Link by name",
                detail,
                &format!("cloud {id}"),
            ));
        }
    }
    rows
}

pub(super) fn accounts(provider: &ProviderConfig) -> Vec<SettingsPanelItem> {
    let mut rows = vec![
        settings_command_item(
            "ChatGPT",
            "Browser",
            "Use your ChatGPT plan. Sign in with an OPPi profile.",
            false,
            "/login account openai",
        ),
        settings_panel_link_item(
            "Claude · Anthropic",
            "Plan or API",
            "Use a Claude.ai plan, Console profile, API key or workload identity.",
            SettingsSubpanel::LoginClaude,
            false,
        ),
        settings_panel_link_item(
            "GitHub Copilot",
            "Plan or token",
            "Choose GitHub Copilot CLI, a token, existing login or registered OAuth app.",
            SettingsSubpanel::LoginCopilot,
            provider.bridge() == Some(BridgeClient::Copilot),
        ),
        settings_panel_link_item(
            "Google Gemini",
            "Plan or API",
            "Use Antigravity with a Google AI plan, an AI Studio key or a Google Cloud account.",
            SettingsSubpanel::LoginGemini,
            false,
        ),
        settings_command_item(
            "OpenRouter",
            "Browser · credits",
            "Authorize an OpenRouter key with a spending limit.",
            false,
            "/login account openrouter",
        ),
        named(
            "OpenRouter by code",
            "Other device",
            "Give the profile a name. Approve a spending limit on a trusted device and enter the returned code privately.",
            "account openrouter --no-browser",
        ),
        settings_panel_link_item(
            "OpenCode Go & Zen",
            "Plan or credits",
            "Connect to Go or Zen with a Console key. Check your overage settings.",
            SettingsSubpanel::LoginOpenCode,
            false,
        ),
        settings_command_item(
            "Radius",
            "Browser",
            "Connect to Radius. Use /login account radius --device for a device code.",
            false,
            "/login account radius",
        ),
        settings_panel_link_item(
            "Add another profile",
            "Name a connection",
            "Choose the provider and a new name, such as work.",
            SettingsSubpanel::LoginAdd,
            false,
        ),
        settings_panel_link_item(
            "Meta · Muse Code",
            "Subscription",
            "Use your Muse Code subscription with OPPi tools and Contributor mode off.",
            SettingsSubpanel::LoginPlan(BridgeClient::Muse),
            provider.bridge() == Some(BridgeClient::Muse),
        ),
        settings_panel_link_item(
            "Kimi Code · Global",
            "Subscription",
            "Use the official client for model requests. OPPi handles tools, memory and permissions.",
            SettingsSubpanel::LoginPlan(BridgeClient::Kimi),
            provider.bridge() == Some(BridgeClient::Kimi),
        ),
        settings_panel_link_item(
            "Kimi Code · China",
            "Subscription",
            "Use the official client for model requests. OPPi handles tools, memory and permissions.",
            SettingsSubpanel::LoginPlan(BridgeClient::KimiChina),
            provider.bridge() == Some(BridgeClient::KimiChina),
        ),
        settings_panel_link_item(
            "xAI · Grok Build",
            "Subscription",
            "Use the official client for model requests. OPPi handles tools, memory and permissions.",
            SettingsSubpanel::LoginPlan(BridgeClient::Grok),
            provider.bridge() == Some(BridgeClient::Grok),
        ),
        settings_panel_link_item(
            "Mistral · Vibe",
            "Account",
            "Browser sign-in with Vibe. Check your workspace's pay-as-you-go settings.",
            SettingsSubpanel::LoginPlan(BridgeClient::Vibe),
            provider.bridge() == Some(BridgeClient::Vibe),
        ),
        settings_panel_link_item(
            "Kiro CLI",
            "Credits",
            "Connect through Kiro’s agent with OPPi tools. Check paid overages in Kiro.",
            SettingsSubpanel::LoginPlan(BridgeClient::Kiro),
            provider.bridge() == Some(BridgeClient::Kiro),
        ),
        settings_panel_link_item(
            "GitLab Duo",
            "GitLab CLI",
            "Connect the GitLab.com account in glab. OPPi sends model requests directly to GitLab.",
            SettingsSubpanel::LoginPlan(BridgeClient::GitLab),
            provider.bridge() == Some(BridgeClient::GitLab),
        ),
        settings_command_item(
            "Meta",
            "Model API key",
            key_billing("meta"),
            false,
            "/login key meta browser",
        ),
        settings_command_item(
            "xAI · environment",
            "Access token",
            "Use XAI_OAUTH_TOKEN. Refresh this token outside OPPi.",
            false,
            "/login token xai",
        ),
        settings_command_item(
            "Qwen Portal",
            "Access token",
            "Use QWEN_OAUTH_TOKEN. Requires an active plan. Renew externally.",
            false,
            "/login token qwen-portal",
        ),
    ];
    let mut seen = std::collections::BTreeSet::from([
        "openai",
        "openrouter",
        "radius",
        "github-copilot",
        "google",
    ]);
    for id in accounts::BROWSER_ACCOUNTS
        .iter()
        .chain(accounts::DEVICE_ACCOUNTS)
    {
        if !seen.insert(*id) {
            continue;
        }
        let flow = if accounts::BROWSER_ACCOUNTS.contains(id) {
            "Browser"
        } else {
            "Device code"
        };
        let (value,detail)=match accounts::registration(id){
            _ if *id=="otari"=>("Browser · if enabled","Approve a workspace and spending limit. Requires an open-app gateway or OPPI_OTARI_CLIENT_ID. Set OTARI_REGION for EU.".into()),
            _ if *id=="kilo"=>("Browser","Allow OPPi to use the Kilo Gateway. Uses your Kilo balance.".into()),
            Some(key) if configured_env(key).is_none()=>("Client ID required",format!("Set {key} to a registered client ID for OPPi before signing in.")),
            _ if *id=="gitlab-duo"=>("Browser","GitLab requests API scope. Your organization must enable Duo.".into()),
            _ if matches!(*id,"google"|"google-vertex"|"anthropic-google")=>("Cloud API","Use your Google Cloud billing project with a Desktop OAuth app. This grants Cloud access.".into()),
            _ if *id=="anthropic-foundry"=>("Entra ID","Activate a device code for the selected Foundry resource. Azure Marketplace billing applies.".into()),
            _=>(flow,format!("Connect {id} in this session. Use /login account {id} work for a separate profile."))
        };
        rows.push(settings_command_item(
            pretty_provider(id),
            value,
            detail,
            false,
            format!("/login account {id}"),
        ));
        if *id == "kilo" {
            rows.push(settings_command_item(
                "Kilo · with balance",
                "Browser",
                "Authorize model calls and profile access. /usage shows the personal or organization balance in credits.",
                false,
                "/login account kilo --usage",
            ));
        }
    }
    if configured_env("OPPI_CODEX_CLIENT_ID").is_some() {
        rows.push(settings_command_item(
            "Codex · device code",
            "Registered app",
            "Sign in on a second device. Replaces the existing Codex login after approval.",
            false,
            "/login subscription codex --device",
        ));
    }
    rows.push(settings_command_item(
        "ChatGPT · Codex",
        "Existing login",
        "Use the existing Pi/OPPi Codex account.",
        false,
        "/login subscription codex",
    ));
    rows
}

pub(super) fn searchable(panel: SettingsSubpanel) -> bool {
    matches!(
        panel,
        SettingsSubpanel::Login
            | SettingsSubpanel::LoginLocal
            | SettingsSubpanel::LoginKey
            | SettingsSubpanel::LoginApi
            | SettingsSubpanel::LoginSubscription
            | SettingsSubpanel::LoginPlan(_)
            | SettingsSubpanel::LoginAdd
            | SettingsSubpanel::LoginManage
            | SettingsSubpanel::LoginClaude
            | SettingsSubpanel::LoginClaudeCloud
            | SettingsSubpanel::LoginGemini
            | SettingsSubpanel::LoginCopilot
            | SettingsSubpanel::LoginOpenCode
            | SettingsSubpanel::LoginCloud
    )
}
pub(super) fn filter(panel: SettingsSubpanel, query: &str, items: &mut Vec<SettingsPanelItem>) {
    if query.is_empty() || !searchable(panel) {
        return;
    }
    let lower = query.to_lowercase();
    items.retain(|row| {
        let id = match &row.action {
            SettingsPanelAction::Command(cmd) => cmd.split_whitespace().nth(2).unwrap_or_default(),
            _ => "",
        };
        let text = format!("{} {} {id}", row.label, row.value).to_lowercase();
        lower.split_whitespace().all(|word| text.contains(word))
    });
    let profile = query.trim().trim_start_matches('@');
    items.sort_by_key(|row| {
        !row.value
            .split_whitespace()
            .any(|s| s.trim_start_matches('@').eq_ignore_ascii_case(profile))
    });
}
