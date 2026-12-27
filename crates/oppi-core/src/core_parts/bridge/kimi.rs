//! Kimi Code ACP. Only the CLI reads or renews the managed OAuth credential.
use super::*;

const PLAN: &str = "Use Kimi Code's managed account for the selected region. Custom providers, keys and hooks are disabled in this profile.";
// ACP ignores --agent-file. A profile-level override actually removes the built-in tools.
const AGENT: &str = "---\nname: agent\ndescription: OPPi\noverride: true\ntools: []\n---\nYou are the model in OPPi. Follow the enclosed instructions and conversation. Only OPPi can execute tools.\n";

pub(super) fn isolate(
    cmd: &mut Command,
    client: Client,
    project: Option<&str>,
) -> Result<(), String> {
    let home = process::profile(cmd, client.id(), project)?;
    process::reject_custom(
        &home,
        &[
            "hooks",
            "mcp.json",
            "AGENTS.md",
            "SYSTEM.md",
            "skills",
            ".agents",
            "config.d",
        ],
    )?;
    let config = home.join("config.toml");
    if config.try_exists().map_err(|_| PLAN)? {
        let info = config.symlink_metadata().map_err(|_| PLAN)?;
        if crate::checkpoints::link(&info) || !info.is_file() || info.len() > 1024 * 1024 {
            return Err(PLAN.into());
        }
        let settings = fs::read_to_string(config).map_err(|_| PLAN)?;
        if settings
            .lines()
            .map(str::trim)
            .filter(|s| !s.starts_with('#'))
            .any(|s| {
                [
                    "hooks",
                    "extra_agent_dirs",
                    "extra_skill_dirs",
                    "mcp_servers",
                    "api_key_env",
                    "custom_headers",
                ]
                .iter()
                .any(|key| s.contains(key))
                    || (s.starts_with("api_key")
                        && s.split_once('=').is_none_or(|(_, v)| v.trim() != "\"\""))
            })
        {
            return Err(PLAN.into());
        }
    }
    cmd.env("KIMI_CODE_HOME", home);
    Ok(())
}

fn install_agent(home: &Path) -> Result<(), String> {
    let dir = home.join("agents");
    let file = dir.join("agent.md");
    if !dir.try_exists().map_err(|_| PLAN)? {
        fs::create_dir_all(&dir).map_err(|_| PLAN)?;
    }
    if !dir
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !crate::checkpoints::link(&m))
    {
        return Err(PLAN.into());
    }
    if !file.try_exists().map_err(|_| PLAN)? {
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&file)
            .map_err(|_| PLAN)?;
        f.write_all(AGENT.as_bytes()).map_err(|_| PLAN)?;
    }
    if !file
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == AGENT.len() as u64)
        || fs::read_to_string(file).map_err(|_| PLAN)? != AGENT
    {
        return Err(PLAN.into());
    }
    Ok(())
}

fn catalog(client: Client, v: &Value) -> Result<BTreeMap<String, String>, String> {
    let providers = v["providers"].as_object().ok_or(PLAN)?;
    let mut ids = BTreeMap::new();
    if providers.is_empty() {
        return Ok(ids);
    }
    let (id, provider) = providers.iter().next().ok_or(PLAN)?;
    let endpoint = if client == Client::Kimi {
        "https://api.kimi.ai/coding/v1"
    } else {
        "https://api.kimi.com/coding/v1"
    };
    if providers.len() != 1
        || provider["type"] != "kimi"
        || provider["baseUrl"]
            .as_str()
            .is_none_or(|url| url.trim_end_matches('/') != endpoint)
        || provider["oauth"]["key"]
            .as_str()
            .is_none_or(|s| s.is_empty())
        || [
            "apiKey",
            "apiKeyEnv",
            "api_key",
            "api_key_env",
            "env",
            "customHeaders",
            "headers",
        ]
        .iter()
        .any(|k| {
            provider.get(k).is_some_and(|x| {
                !x.is_null() && x != "" && !x.as_object().is_some_and(serde_json::Map::is_empty)
            })
        })
    {
        return Err(PLAN.into());
    }
    for (alias, m) in v["models"].as_object().ok_or(PLAN)? {
        let Some(model) = m["model"].as_str() else {
            continue;
        };
        if m["provider"] == id.as_str()
            && client.validate_model(model).is_ok()
            && alias.len() <= 160
            && alias
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/_:.-".contains(&b))
        {
            ids.entry(model.to_owned()).or_insert_with(|| alias.clone());
        }
    }
    if ids.is_empty() {
        return Err(PLAN.into());
    }
    Ok(ids)
}

pub(super) fn models(run: &Run<'_>) -> Result<BTreeMap<String, String>, String> {
    // Only the private profile is queried. Do not retain, log or forward its raw config.
    let (code, raw) = run.probe(&["provider", "list", "--json"])?;
    if !code.success() {
        return Err(PLAN.into());
    }
    catalog(run.client, &serde_json::from_slice(&raw).map_err(|_| PLAN)?)
}

// ACP usage_update is context occupancy. Only the session's own usage.record
// provides fresh, cached and generated tokens. Never estimate from context.
pub(super) fn receipt(home: &Path, session: &str) -> Option<ProviderTokenUsage> {
    let root = home.join("sessions");
    if !root.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    for entry in fs::read_dir(&root).ok()?.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir())
            || !entry.file_name().to_string_lossy().starts_with("wd_")
        {
            continue;
        }
        let path = entry.path().join(session).join("agents/main/wire.jsonl");
        if !path.is_file() {
            continue;
        }
        if !path
            .canonicalize()
            .ok()?
            .starts_with(root.canonicalize().ok()?)
        {
            return None;
        }
        let file = fs::File::open(path).ok()?;
        let mut data = BufReader::new(std::io::Read::take(file, 24 * 1024 * 1024));
        let mut line = Vec::new();
        let mut result = None;
        while data.read_until(b'\n', &mut line).ok()? > 0 {
            if line.len() > 8 * 1024 * 1024 || !line.ends_with(b"\n") {
                return None;
            }
            let item: Value = serde_json::from_slice(&line).ok()?;
            if item["type"] == "usage.record"
                && item["agentId"] == "main"
                && item["usageScope"] == "turn"
            {
                if result.is_some() {
                    return None;
                }
                let number = |k: &str| item["usage"][k].as_i64().filter(|n| *n >= 0);
                let cached = number("inputCacheRead");
                let written = number("inputCacheCreation");
                let input = number("inputOther")?
                    .checked_add(cached.unwrap_or(0))?
                    .checked_add(written.unwrap_or(0))?;
                result = Some(ProviderTokenUsage {
                    input_tokens: Some(input),
                    output_tokens: number("output"),
                    cached,
                    written,
                    ..Default::default()
                });
            }
            line.clear();
        }
        return result;
    }
    None
}

pub(super) fn prepare(run: &Run<'_>, model: &str) -> Result<String, RuntimeError> {
    let home = process::profile_path(run.client.id()).map_err(failed)?;
    let mut models = models(run).map_err(failed)?;
    if models.is_empty() {
        return Err(failed(run.client.reconnect()));
    }
    let alias = models
        .remove(model)
        .ok_or_else(|| failed("Choose an available Kimi Code model with /model."))?;
    install_agent(&home).map_err(failed)?;
    Ok(alias)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn managed_oauth_only_and_region_pinned() {
        let mut v = json!({"providers":{"account":{"type":"kimi","baseUrl":"https://api.kimi.ai/coding/v1","oauth":{"key":"profile"}}},"models":{"account/k3":{"model":"k3","provider":"account"}}});
        assert_eq!(catalog(Client::Kimi, &v).unwrap()["k3"], "account/k3");
        assert!(catalog(Client::KimiChina, &v).is_err());
        v["providers"]["account"]["apiKey"] = json!("fake");
        assert!(catalog(Client::Kimi, &v).is_err());
        v["providers"]["account"]["oauth"] = Value::Null;
        assert!(catalog(Client::Kimi, &v).is_err());
    }
}
