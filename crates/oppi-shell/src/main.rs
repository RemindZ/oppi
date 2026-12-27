use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use oppi_protocol::{
    AgentDefinition, AgentListResult, AgentRun, AgentRunPollResult, AgentRunStatus, AgentSource,
    ApprovalRequest, ArtifactMetadata, AskUserAnswer, AskUserRequest, AskUserSettings,
    DEFAULT_ASK_USER_TIMEOUT_MS, Diagnostic, Event, EventKind, FilesystemPolicy,
    GuardianReviewSettings, ItemKind, MemoryConsolidateResult, MemoryRecallResult, MemoryRecord,
    MemoryRememberResult, MemoryStatus, ModelRef, ModelRegistryListResult, NetworkPolicy,
    PermissionMode, ResolvedAgent, ResolvedSkill, RuntimeListResult, SkillSource,
    SuggestedNextMessage, Thread, ThreadGoal, ThreadGoalStatus, ThreadItemBranch, ThreadItemEntry,
    ThreadItemLabelsResult, ThreadItemsResult, ThreadStatus, TodoClientAction,
    TodoClientActionResult, TodoListResult, TodoState, ToolCall, ToolResultStatus,
};
#[path = "shell_parts/external_agent.rs"]
mod external_agent;
use external_agent::ExternalAgent;
#[path = "shell_parts/auth_settings.rs"]
mod auth_settings;
#[path = "shell_parts/commands.rs"]
mod commands;
#[path = "shell_parts/fast_usage.rs"]
mod fast_usage;
#[path = "shell_parts/interactive.rs"]
mod interactive;
#[path = "shell_parts/model_modes.rs"]
mod model_modes;
#[path = "shell_parts/models_and_memory.rs"]
mod models_and_memory;
#[path = "shell_parts/provider_ui.rs"]
mod provider_ui;
mod ratatui_ui;
#[path = "shell_parts/rendering.rs"]
mod rendering;
#[path = "shell_parts/session.rs"]
mod session;
#[cfg(test)]
#[path = "shell_parts/tests.rs"]
mod shell_tests;
#[path = "shell_parts/slash_palette.rs"]
mod slash_palette;
mod tui;
#[path = "shell_parts/turn_usage.rs"]
mod turn_usage;
mod workspace;

use auth_settings::*;
use commands::*;
use crossterm::event::{self, Event as CrosstermEvent, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal;
use fast_usage::FastRates;
#[cfg(test)]
use interactive::RawInputParser;
use interactive::{
    CREDENTIAL_NOTICE, EditorAction, EditorInput, LineEditor, interactive_loop,
    looks_like_login_secret, maybe_offer_hoppi_install_on_startup, maybe_run_hoppi_exit_sync,
    maybe_run_hoppi_lifecycle_sync, maybe_run_hoppi_startup_sync,
};
use model_modes::*;
use models_and_memory::*;
use provider_ui::*;
use rendering::*;
use serde_json::{Value, json};
use session::*;
use slash_palette::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const POLL_INTERVAL: Duration = Duration::from_millis(40);
const TURN_TIMEOUT: Duration = Duration::from_secs(180);
const TURN_NO_PROGRESS_WARNING_AFTER: Duration = Duration::from_secs(8);
const TURN_NO_PROGRESS_REPEAT_AFTER: Duration = Duration::from_secs(30);
const EXIT_COMMAND_ECHO_TEXT: &str = "› /exit";
const EXIT_REQUESTED_TEXT: &str = "exit requested (/exit)";
const STARTER_AGENT_INSTRUCTIONS: &str = "You are a focused OPPi subagent.\n\nReplace this prompt with specific instructions for the delegated work this agent should handle.";
const MERIDIAN_DEFAULT_BASE_URL: &str = "http://127.0.0.1:3456";
const MERIDIAN_PACKAGE_NAME: &str = "@rynfar/meridian";
const HOPPI_PACKAGE_NAME: &str = "@oppiai/hoppi-memory";
const HOPPI_LEGACY_PACKAGE_NAME: &str = "hoppi-memory";
const HOPPI_BRIDGE_TIMEOUT: Duration = Duration::from_secs(120);
const HOPPI_MEMORY_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
const HOPPI_MEMORY_DRAIN_POLL: Duration = Duration::from_millis(100);
const GPT_MAIN_DEFAULT_MODEL: &str = "gpt-5.5";
const GPT_CODING_SUBAGENT_DEFAULT_MODEL: &str = "gpt-5.3-codex";
const CLAUDE_MAIN_DEFAULT_MODEL: &str = "claude-opus-4-6";
const CLAUDE_CODING_SUBAGENT_DEFAULT_MODEL: &str = "claude-sonnet-4-6";
const MERIDIAN_DEFAULT_MODEL: &str = CLAUDE_MAIN_DEFAULT_MODEL;
const MERIDIAN_API_KEY_ENV: &str = "OPPI_MERIDIAN_API_KEY";
const OPENAI_CODEX_PROVIDER_ID: &str = "openai-codex";
const OPENAI_CODEX_AUTHORIZE_URL: &str = "https://auth.openai.com/oauth/authorize";
const OPENAI_CODEX_REDIRECT_URI: &str = "http://localhost:1455/auth/callback";
const OPENAI_CODEX_SCOPE: &str = "openid profile email offline_access";
const OPENAI_CODEX_DEFAULT_BASE_URL: &str = "https://chatgpt.com/backend-api";
const USAGE_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const USAGE_FETCH_TIMEOUT: Duration = Duration::from_secs(4);
const DEFAULT_PERMISSION_REVIEW_TIMEOUT_MS: u64 = 45_000;
const ASK_USER_ALLOWED_TIMEOUT_MINUTES: [u64; 5] = [0, 1, 2, 5, 10];
const VALID_IDLE_COMPACT_MINUTES: [u64; 3] = [2, 5, 10];
const VALID_IDLE_COMPACT_THRESHOLDS: [u64; 4] = [50, 60, 70, 80];
const VALID_SMART_COMPACT_THRESHOLDS: [u64; 6] = [50, 55, 60, 65, 70, 75];
const VALID_IMAGE_WIDTH_CELLS: [u64; 3] = [60, 80, 120];
const IMAGE_PREVIEW_PROTOCOL_VALUES_LABEL: &str = "auto|kitty|wezterm|iterm2|sixel|off";
const ITERM2_INLINE_IMAGE_MAX_BYTES: u64 = 4 * 1024 * 1024;
const SIXEL_INLINE_IMAGE_MAX_BYTES: u64 = 4 * 1024 * 1024;
const VALID_MEMORY_AGENT_MODELS: [&str; 3] = ["auto", "claude", "gpt"];
const VALID_DEEP_MEMORY_MODELS: [&str; 3] = ["auto", "sonnet", "gpt-5.5"];
const VALID_HOPPI_INSTALL_OFFERS: [&str; 2] = ["ask", "dismissed"];
const DEFAULT_SYNC_PASSPHRASE_ENV: &str = "OPPI_HOPPI_SYNC_PASSPHRASE";
const VALID_SYNC_BACKGROUND: [&str; 4] = ["off", "15m", "30m", "60m"];
const VALID_SYNC_CONFLICT_MODES: [&str; 3] = ["keep-both", "keep-local", "overwrite-local"];
const DEFAULT_SESSION_TITLE: &str = "OPPi shell";
const DEFAULT_TURN_PROTECTED_PATTERNS: &[&str] = &[
    ".env*",
    ".ssh/",
    "*.pem",
    "*.key",
    ".git/config",
    ".git/hooks/",
    ".npmrc",
    ".pypirc",
    ".mcp.json",
    ".claude.json",
    "oppi-accounts.dat",
    "application_default_credentials.json",
];
const OPENAI_DIRECT_DEFAULT_MODEL: &str = GPT_MAIN_DEFAULT_MODEL;
const OPENAI_CODEX_DEFAULT_MODEL: &str = OPENAI_CODEX_MODEL_CATALOG[0];
const GITHUB_COPILOT_PROVIDER_ID: &str = "github-copilot";
const GOAL_CONTINUATION_INPUT: &str = "Continue working toward the active thread goal.";
const GOAL_CONTINUATION_SYSTEM_HEADING: &str = "OPPi goal continuation";
const GOAL_CONTINUATION_CAP: u32 = 8;
const HOPPI_MEMORY_CONTEXT_MAX_BYTES: usize = 12_000;
const HOPPI_MEMORY_QUERY_MAX_CHARS: usize = 4_000;
const HOPPI_IDLE_CONSOLIDATE_AFTER: Duration = Duration::from_secs(90);
const HOPPI_IDLE_CONSOLIDATE_BUDGET: u64 = 1_500;
const HOPPI_MEMORY_SYSTEM_HEADING: &str = "OPPi Hoppi memory";
const DEFAULT_NATIVE_OPPI_SYSTEM_PROMPT: &str =
    include_str!("../../../systemprompts/main/oppi-native-system.md");
const OPPI_FEATURE_ROUTING_SYSTEM_APPEND: &str =
    include_str!("../../../systemprompts/main/oppi-feature-routing-system-append.md");
const OPPI_FEATURE_ROUTING_VARIANT_A_APPEND: &str = include_str!(
    "../../../systemprompts/experiments/promptname_a/oppi-feature-routing-system-append.md"
);
const OPPI_FEATURE_ROUTING_VARIANT_B_APPEND: &str = include_str!(
    "../../../systemprompts/experiments/promptname_b/oppi-feature-routing-system-append.md"
);
const GITHUB_COPILOT_DEFAULT_MODEL: &str = GITHUB_COPILOT_MODEL_CATALOG[0];
const DISCONNECTED: &str = "Disconnected. Use /login to connect before sending a message.";
const MOCK_PROVIDER_DISPLAY_LABEL: &str = "local test provider";
const MOCK_MODEL_ID: &str = "local-test";
const MOCK_MODEL_DISPLAY_LABEL: &str = "local-test";

// Use the signed-in account catalog when available. API keys have a separate model list.
const OPENAI_DIRECT_MODEL_CATALOG: &[&str] = &[
    "gpt-5.5",
    "gpt-5.4",
    "gpt-5.4-mini",
    "gpt-5.4-nano",
    "gpt-5.4-pro",
    "gpt-5.3-codex",
    "gpt-5.3-codex-spark",
];
use oppi_core::bridge::{Client as BridgeClient, LoginMethod as BridgeLoginMethod};
use oppi_core::{
    GEMINI_BASE_URL, GEMINI_KEY_NAMES, GEMINI_MODEL_CATALOG, GITHUB_COPILOT_MODEL_CATALOG,
    gemini_api_key_env, github_copilot_auth_path as github_copilot_auth_store_path,
    github_copilot_auth_present_at,
};
use oppi_protocol::OPENAI_CODEX_MODEL_CATALOG;
const MERIDIAN_MODEL_CATALOG: &[&str] =
    &["claude-opus-4-6", "claude-sonnet-4-6", "claude-haiku-4-5"];

#[derive(Debug, Clone, PartialEq)]
struct ShellCommand {
    initial_prompt: Option<String>,
    server: Option<PathBuf>,
    resume_thread: Option<String>,
    list_sessions: bool,
    json: bool,
    interactive: bool,
    raw: bool,
    ratatui: bool,
    model_explicit: bool,
    reasoning_effort_explicit: bool,
    provider: ProviderConfig,
}

fn install_hoppi_package() -> Result<String, String> {
    let root = ensure_managed_packages_root()?;
    let spec = hoppi_package_spec();
    let output = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
        .args([
            "install",
            spec.as_str(),
            "--save-exact",
            "--no-audit",
            "--no-fund",
        ])
        .current_dir(&root)
        .output()
        .map_err(|error| format!("spawn npm install: {error}"))?;
    if output.status.success() && managed_hoppi_module_path().exists() {
        Ok(format!(
            "Installed Hoppi backend {} into {}. Next: run `/memory status`, `/memory dashboard`, or configure sync from the Hoppi dashboard.",
            spec,
            format_path_for_display(&root)
        ))
    } else {
        let tail = compact_process_output(&[output.stdout, output.stderr].concat());
        Err(format!(
            "Hoppi install failed with status {}{}{}",
            output.status,
            if tail.is_empty() { "" } else { ": " },
            tail
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NewThreadMode {
    New,
    Clear,
}

#[derive(Debug, Clone, PartialEq)]
enum ProviderConfig {
    Disconnected,
    Mock,
    OpenAiCompatible(OpenAiCompatibleConfig),
}

use oppi_protocol::{AuthSource, DirectModelProviderKind as DirectProviderFlavor, PiProvider};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ThinkingLevel {
    Off,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
    Persistent,
}

const ALL_THINKING_LEVELS: [ThinkingLevel; 6] = [
    ThinkingLevel::Off,
    ThinkingLevel::Minimal,
    ThinkingLevel::Low,
    ThinkingLevel::Medium,
    ThinkingLevel::High,
    ThinkingLevel::XHigh,
];

impl ThinkingLevel {
    fn as_str(self) -> &'static str {
        match self {
            ThinkingLevel::Off => "off",
            ThinkingLevel::Minimal => "minimal",
            ThinkingLevel::Low => "low",
            ThinkingLevel::Medium => "medium",
            ThinkingLevel::High => "high",
            ThinkingLevel::XHigh => "xhigh",
            ThinkingLevel::Max => "max",
            ThinkingLevel::Persistent => "persistent",
        }
    }

    fn label(self) -> &'static str {
        match self {
            ThinkingLevel::Off => "Off",
            ThinkingLevel::Minimal => "Minimal",
            ThinkingLevel::Low => "Low",
            ThinkingLevel::Medium => "Medium",
            ThinkingLevel::High => "High",
            ThinkingLevel::XHigh => "XHigh",
            ThinkingLevel::Max => "Max",
            ThinkingLevel::Persistent => "Persistent",
        }
    }

    fn description(self) -> &'static str {
        match self {
            ThinkingLevel::Off => "No explicit reasoning effort.",
            ThinkingLevel::Minimal => "Fastest reasoning-capable setting.",
            ThinkingLevel::Low => "Light reasoning for simple edits and quick answers.",
            ThinkingLevel::Medium => "Balanced reasoning for normal coding work.",
            ThinkingLevel::High => {
                "Deep reasoning for complex debugging, architecture, and multi-step work."
            }
            ThinkingLevel::XHigh => "Extra reasoning for demanding tasks.",
            ThinkingLevel::Max => "Maximum fixed reasoning effort. Can use more tokens.",
            ThinkingLevel::Persistent => {
                "Long-running work with a deadline. Can use substantially more of your allowance."
            }
        }
    }
}

fn display_model_id(model: &str) -> &str {
    if model == MOCK_MODEL_ID {
        MOCK_MODEL_DISPLAY_LABEL
    } else {
        model
    }
}

#[derive(Debug, Clone, PartialEq)]
struct OpenAiCompatibleConfig {
    flavor: DirectProviderFlavor,
    provider_id: Option<String>,
    model: String,
    base_url: Option<String>,
    api_key_env: Option<String>,
    auth_source: AuthSource,
    system_prompt: Option<String>,
    temperature: Option<f32>,
    reasoning_effort: Option<String>,
    modes: ModelModes,
    max_output_tokens: Option<u32>,
    stream: bool,
}

impl OpenAiCompatibleConfig {
    fn bridge(&self) -> Option<BridgeClient> {
        if self.auth_source.is_bridge() {
            BridgeClient::for_id(self.flavor.id())
        } else {
            None
        }
    }
}

impl ProviderConfig {
    fn bridge(&self) -> Option<BridgeClient> {
        match self {
            Self::OpenAiCompatible(config) => config.bridge(),
            _ => None,
        }
    }

    fn auth_source(&self) -> &AuthSource {
        match self {
            Self::OpenAiCompatible(c) => &c.auth_source,
            Self::Mock | Self::Disconnected => &AuthSource::Environment,
        }
    }

    fn connection_label(&self) -> String {
        if let Some(client) = self.bridge() {
            return format!("{} · OPPi tools", client.account_label(self.auth_source()));
        }
        let name = pretty_provider(display_provider_id(self));
        match self {
            Self::Mock | Self::Disconnected => name.to_string(),
            Self::OpenAiCompatible(c) if c.auth_source.is_environment() => match c.flavor {
                DirectProviderFlavor::OpenAiCodex | DirectProviderFlavor::GitHubCopilot => {
                    format!("{name} · existing login")
                }
                DirectProviderFlavor::OpenAiCompatible => name.to_string(),
                _ => format!("{name} · {}", provider_api_key_env(c)),
            },
            _ => format!("{name} · {}", self.auth_source().display_label()),
        }
    }

    fn catalog_provider(&self) -> Option<PiProvider> {
        match self {
            Self::OpenAiCompatible(config) => match config.flavor {
                DirectProviderFlavor::Catalog(p) => Some(p),
                _ => None,
            },
            _ => None,
        }
    }

    fn label(&self) -> &'static str {
        if let Some(client) = self.bridge() {
            return client.label();
        }
        match self {
            Self::Disconnected => "Disconnected",
            Self::Mock => MOCK_PROVIDER_DISPLAY_LABEL,
            Self::OpenAiCompatible(config) => match config.flavor {
                DirectProviderFlavor::OpenAiCompatible => "OpenAI-compatible direct provider",
                DirectProviderFlavor::OpenAiCodex => "ChatGPT/Codex subscription provider",
                DirectProviderFlavor::GitHubCopilot => "GitHub Copilot subscription provider",
                DirectProviderFlavor::Google => "Google Gemini API",
                DirectProviderFlavor::Kiro => "Kiro CLI",
                DirectProviderFlavor::Catalog(p) => &p.spec().name,
            },
        }
    }
}

const ROLE_NAMES: [&str; 6] = [
    "planner",
    "thinking",
    "reviewer",
    "orchestrator",
    "executor",
    "subagent",
];

fn main() {
    if let Err(error) = run(env::args().skip(1).collect()) {
        eprintln!("oppi-shell: {error}");
        std::process::exit(1);
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    // The npm launchers may prefix --server <bin>. Local installation is a
    // standalone command and must not create a conversation or touch login.
    let management = match args.as_slice() {
        [flag, _, rest @ ..] if flag == "--server" => rest,
        other => other,
    };
    if let Some(result) = workspace::hindsight_service::standalone(management) {
        return result;
    }
    if let Some(result) = external_agent::standalone(management) {
        return result;
    }
    let command = parse_args(args)?;
    if command.list_sessions {
        return list_sessions_command(
            command.server.clone().unwrap_or_else(default_server_path),
            command.json,
        );
    }

    let mut provider = command.provider.clone();
    let mut session = ShellSession::connect(
        command.server.clone().unwrap_or_else(default_server_path),
        command.resume_thread.clone(),
    )?;
    apply_saved_reasoning_effort(
        &mut provider,
        &session.role_profile_path,
        command.reasoning_effort_explicit,
    );
    let terminal_ui = command.interactive
        && command.raw
        && !command.json
        && io::stdin().is_terminal()
        && io::stdout().is_terminal();
    session.uses_ratatui = terminal_ui && command.ratatui;
    session.intro_requested = session.uses_ratatui
        && command.resume_thread.is_none()
        && command.initial_prompt.is_none()
        && !session.quiet_startup
        && session.startup_animation
        && !session.has_pending_pause()
        && std::env::var_os("OPPI_NO_ANIMATION").is_none_or(|v| v.is_empty() || v == "0");
    session.first_run_setup = terminal_ui
        && !session.quiet_startup
        && !session.has_pending_pause()
        && tui::first_run_setup(
            &command,
            terminal_ui,
            provider_setup_advice(&provider).is_none()
                || github_copilot_auth_present_at(&github_copilot_auth_store_path()),
            &session.role_profile_path,
        );
    session.model_explicit = command.model_explicit;
    session.effort_explicit = command.reasoning_effort_explicit;
    // An explicit --fast is a launch requirement. Resolve the catalog before
    // accepting the flag, even with an explicit --model.
    let require_fast = matches!(&command.provider, ProviderConfig::OpenAiCompatible(initial) if initial.modes.fast == Some(true));
    session.prepare_provider(&mut provider, terminal_ui && !require_fast)?;
    if require_fast && !fast_status(&provider).0 {
        return Err(
            "Fast mode is unavailable for this model. Choose another model or omit --fast.".into(),
        );
    }
    if !command.raw && should_print_startup_banner(command.json, session.quiet_startup) {
        println!(
            "OPPi Rust shell ready ({}). Type a prompt, /help, /exit, or Ctrl+C twice in native/raw mode to stop.",
            provider.label()
        );
    }

    if command.interactive && !command.json {
        if terminal_ui {
            if !session.first_run_setup
                && command.initial_prompt.is_none()
                && !session.has_pending_pause()
                && let Some(advice) = provider_setup_advice(&provider)
            {
                session.ui.push_transcript(advice);
            }
            if !workspace::hindsight::selected()
                && !session.first_run_setup
                && !session.quiet_startup
                && should_offer_hoppi_first_start_install(
                    &session.memory_settings,
                    memory_backend_available(),
                )
            {
                session.status_notice = Some((
                    "Optional memory · /memory install-hoppi".to_string(),
                    Instant::now(),
                ));
            }
        } else if !session.quiet_startup {
            maybe_offer_hoppi_install_on_startup(&mut session)?;
        }
    }
    maybe_run_hoppi_startup_sync(&mut session, command.json)?;

    if let Some(prompt) = command.initial_prompt.as_deref() {
        if session.loading_catalog() {
            session.queue_follow_up(prompt, false)?;
        } else if terminal_ui {
            if let Err(message) =
                session.start_turn_for_role(prompt, &provider, false, Some("executor"))
            {
                session.ui.push_transcript(message);
            }
        } else {
            let outcome =
                session.run_turn_for_role(prompt, &provider, command.json, Some("executor"))?;
            if !command.interactive {
                session.shutdown();
                return outcome.into_result();
            }
        }
    }

    if command.interactive {
        let result = interactive_loop(
            &mut session,
            &mut provider,
            command.json,
            terminal_ui,
            command.ratatui,
        );
        workspace::hindsight_service::finish(&mut session)?;
        result?;
        session.maybe_remember_hoppi_exit_recap();
        session.maybe_drain_memory_jobs(command.json)?;
        maybe_run_hoppi_exit_sync(&mut session, command.json)?;
    }

    session.shutdown();
    Ok(())
}

fn should_print_startup_banner(json_output: bool, quiet_startup: bool) -> bool {
    !json_output && !quiet_startup
}
