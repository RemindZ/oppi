//! Hindsight owns these credentials and its model selection. No OPPi provider
//! tokens, prompts or project paths are used to set up the service.
use super::*;

const PROVIDERS: &[(&str, &str)] = &[
    ("chatgpt", "gpt-6-luna"),
    ("openai", "gpt-6-luna"),
    ("anthropic", "claude-haiku-5-5"),
    ("gemini", "gemini-3.1-flash-lite"),
    ("github-copilot", "gpt-6-luna"),
    ("ollama", "gemma3:12b"),
];
const USAGE: &str = "Use /memory model <provider> [model-id] or /memory model off. Never paste credentials into a command.";
const LOGIN: &str =
    "Sign in separately with uvx --from hindsight-api-slim==1.3.2 hindsight-admin chatgpt login";
pub(super) const DEST: &str = "/home/hindsight/.hindsight/chatgpt";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Model {
    pub provider: &'static str,
    pub id: String,
}

pub(super) fn parse(args: &[&str]) -> Result<Option<Model>, String> {
    if args == ["off"] {
        return Ok(None);
    }
    let [name, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let name = if *name == "copilot" {
        "github-copilot"
    } else {
        *name
    };
    let &(provider, default) = PROVIDERS.iter().find(|p| p.0 == name).ok_or(USAGE)?;
    let id = match rest {
        [] => default,
        [id] => *id,
        _ => return Err(USAGE.into()),
    };
    if id.len() > 96
        || !id.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b))
        || id.contains("..")
        || id.contains("//")
        || oppi_core::contains_provider_credential(id)
        || ["sk-", "ghp_", "gho_", "github_pat_", "AIza", "eyJ"]
            .iter()
            .any(|prefix| id.starts_with(prefix))
    {
        return Err(USAGE.into());
    }
    Ok(Some(Model {
        provider,
        id: id.into(),
    }))
}

pub(super) fn copilot_pick(catalog: &[&str]) -> Option<&'static str> {
    [
        "gpt-6-luna",
        "claude-haiku-5.5",
        "gpt-5.4-mini",
        "claude-haiku-4.5",
        "gpt-5-mini",
    ]
    .into_iter()
    .find(|m| catalog.contains(m))
}

pub(crate) fn suggestions<'a>(
    provider: &str,
    models: impl Iterator<Item = &'a str>,
) -> Vec<(Model, bool)> {
    let pick = match provider {
        "openai-codex" | "chatgpt" => "chatgpt",
        "github-copilot" | "copilot" => "github-copilot",
        "google" | "google-ai-ultra" | "google-gemini-cli" => "gemini",
        "ollama" | "anthropic" | "gemini" | "openai" => provider,
        _ => "",
    };
    let catalog: Vec<_> = models.collect();
    let mut choices = Vec::new();
    for &(name, default) in PROVIDERS {
        let mut id = default;
        if name == "github-copilot" && pick == name && !catalog.is_empty() {
            if let Some(found) = copilot_pick(&catalog) {
                id = found;
            } else {
                continue;
            }
        }
        choices.push((
            Model {
                provider: name,
                id: id.into(),
            },
            name == pick,
        ));
    }
    choices
}

pub(crate) fn guide<'a>(provider: &str, models: impl Iterator<Item = &'a str>) -> String {
    let mut text = String::from(
        "Hindsight · optional model for facts\nText and local embeddings work without a model. Choose a provider for a setup preview.",
    );
    for (Model { provider: name, id }, suggested) in suggestions(provider, models) {
        let marker = if suggested { "  ← suggested" } else { "" };
        let label = if name == "github-copilot" {
            "copilot"
        } else {
            name
        };
        text.push_str(&format!("\n/memory model {label} {id}{marker}"));
    }
    text.push_str("\nUse a model ID available to your account. Hindsight needs its own login, key or local Ollama. External services can use allowance or bill you. /memory model off removes the active service model.");
    if !hindsight::managed_endpoint() {
        text.push_str("\nConfigure the provider on your external Hindsight host.");
    }
    text.push_str("\nThen review /memory extraction facts for this project.");
    text
}

pub(super) fn login_dir() -> Result<PathBuf, String> {
    let dir = home_dir().ok_or(LOGIN)?.join(".hindsight").join("chatgpt");
    if !dir.is_absolute()
        || dir
            .to_str()
            .is_none_or(|s| s.contains([',', '"', '\r', '\n']))
    {
        return Err("The Hindsight login folder cannot be mounted safely.".into());
    }
    Ok(dir)
}

// Only the variable name is visible in the Docker command line. Separate
// inputs prevent an API key being sent to a different provider on a switch.
fn key(provider: &str) -> Option<(&'static str, &'static str)> {
    let target = "HINDSIGHT_API_LLM_API_KEY";
    match provider {
        "openai" => Some(("OPPI_HINDSIGHT_OPENAI_KEY", target)),
        "anthropic" => Some(("OPPI_HINDSIGHT_ANTHROPIC_KEY", target)),
        "gemini" => Some(("OPPI_HINDSIGHT_GEMINI_KEY", target)),
        "github-copilot" => Some(("OPPI_HINDSIGHT_COPILOT_TOKEN", "COPILOT_GITHUB_TOKEN")),
        _ => None,
    }
}

pub(super) fn preview(model: Option<&Model>) -> String {
    let mut text = String::from("Shared local Hindsight · 127.0.0.1:8888\n");
    let choice = if let Some(m) = model {
        let name = format!("{} {}", m.provider, m.id);
        text.push_str(&format!("Use {name} for every project already using facts. Saved notes and turn capture can reach this provider and spend allowance or incur charges.\n"));
        if let Some((source, _)) = key(m.provider) {
            text.push_str(&format!("Set {source} privately before launching OPPi. Docker administrators can read credentials in active and saved containers."));
        } else if m.provider == "chatgpt" {
            text.push_str(&format!(
                "{LOGIN}\nDocker needs write access to ~/.hindsight/chatgpt for token refresh."
            ));
        } else {
            text.push_str("Make the model available to Docker at host.docker.internal:11434. Check whether your Ollama model runs locally.");
        }
        name
    } else {
        text.push_str("Switch projects that use facts to /memory extraction chunks first. Otherwise their next save may fail. Credentials in saved containers remain until removed.");
        "off".into()
    };
    format!(
        "{text}\nPause other sessions. Docker will copy the database for rollback, or install Hindsight (several GB). Project extraction settings stay unchanged. Startup test prompts are disabled.\nRun /memory model {choice} --yes to apply."
    )
}

pub(crate) fn requirement(provider: &str) -> String {
    if let Some((source, _)) = key(provider) {
        format!("Set {source} privately. Docker admins can read this key. Usage may cost extra.")
    } else if provider == "chatgpt" {
        format!("{LOGIN}. Docker needs write access to this login. Uses plan allowance.")
    } else {
        "Run Ollama on host.docker.internal:11434. Make sure the model runs locally.".into()
    }
}

pub(crate) fn check(model: &Model) -> Result<(), String> {
    if let Some((source, _)) = key(model.provider) {
        if !env::var(source).is_ok_and(|v| !v.trim().is_empty()) {
            return Err(format!(
                "Set {source} privately, restart OPPi and try again. Never put a key in chat."
            ));
        }
    } else if model.provider == "chatgpt" {
        let dir = login_dir()?;
        let file = dir.join("credentials.json");
        if !dir.is_dir()
            || !file.is_file()
            || [dir.parent().unwrap(), &dir, &file]
                .iter()
                .any(|p| p.is_symlink())
        {
            return Err(LOGIN.into());
        }
    }
    Ok(())
}

pub(super) fn configure(command: &mut Command, args: &[&str]) {
    if let Some((source, target)) = args
        .iter()
        .find_map(|s| s.strip_prefix("HINDSIGHT_API_LLM_PROVIDER=").and_then(key))
    {
        command.env_remove(target);
        if let Some(value) = env::var_os(source) {
            command.env(target, value);
        }
    }
}

pub(super) fn docker_args(model: Option<&Model>) -> Result<Vec<String>, String> {
    let Some(m) = model else {
        return Ok(vec!["-e".into(), "HINDSIGHT_API_LLM_PROVIDER=none".into()]);
    };
    let mut args = vec![
        "--label".into(),
        format!("ai.oppi.model={} {}", m.provider, m.id),
        "-e".into(),
        format!("HINDSIGHT_API_LLM_PROVIDER={}", m.provider),
        "-e".into(),
        format!("HINDSIGHT_API_LLM_MODEL={}", m.id),
        "-e".into(),
        "HINDSIGHT_API_SKIP_LLM_VERIFICATION=true".into(),
    ];
    if let Some((_, target)) = key(m.provider) {
        args.extend(["-e".into(), target.into()]);
    } else if m.provider == "chatgpt" {
        args.extend([
            "--mount".into(),
            format!("type=bind,source={},target={DEST}", login_dir()?.display()),
        ]);
    } else {
        args.extend([
            "-e".into(),
            "HINDSIGHT_API_LLM_BASE_URL=http://host.docker.internal:11434/v1".into(),
        ]);
        #[cfg(target_os = "linux")]
        args.push("--add-host=host.docker.internal:host-gateway".into());
    }
    Ok(args)
}
