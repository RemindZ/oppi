use super::*;
#[path = "accounts.rs"]
pub mod accounts;
#[path = "bedrock.rs"]
mod bedrock;
#[path = "bridge/mod.rs"]
pub mod bridge;
#[path = "catalog_api.rs"]
mod catalog_api;
#[path = "cloud.rs"]
mod cloud;
#[path = "messages.rs"]
mod messages;
#[path = "structured.rs"]
mod structured;
#[path = "token_cost.rs"]
mod token_cost;

type ProviderReply = (ScriptedModelStep, Value, usize, Option<ProviderTokenUsage>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProviderMessageRole {
    System,
    User,
    Assistant,
}

impl ProviderMessageRole {
    pub(super) fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProviderHistoryMessage {
    pub(super) role: ProviderMessageRole,
    pub(super) content: String,
    pub(super) turn_id: Option<TurnId>,
}

#[derive(Debug, Clone)]
pub(super) struct DirectProviderResumeState {
    login: accounts::LoginPin,
    pub(super) config: DirectModelProviderConfig,
    pub(super) messages: Vec<Value>,
    pub(super) completed_model_steps: Option<u32>,
    pub(super) remaining_tool_calls: Vec<ToolCall>,
    pub(super) subscription_agent: Option<bridge::agent::Session>,
}

impl DirectProviderResumeState {
    pub(super) fn replay_snapshot(&self, turn_id: &str) -> ProviderTranscriptReplaySnapshot {
        ProviderTranscriptReplaySnapshot {
            turn_id: turn_id.to_string(),
            login_binding: self.login.snapshot(turn_id),
            model_provider: self.config.clone(),
            messages: self.messages.clone(),
            completed_model_steps: self.completed_model_steps,
            remaining_tool_calls: self.remaining_tool_calls.clone(),
        }
    }

    pub(super) fn from_replay_snapshot(snapshot: &ProviderTranscriptReplaySnapshot) -> Self {
        Self {
            login: accounts::LoginPin::restore(snapshot),
            config: snapshot.model_provider.clone(),
            messages: snapshot.messages.clone(),
            completed_model_steps: snapshot.completed_model_steps,
            remaining_tool_calls: snapshot.remaining_tool_calls.clone(),
            subscription_agent: None,
        }
    }
}

pub(super) type SteeringInput = (String, mpsc::Sender<EventsListResult>);

#[derive(Debug)]
struct LiveTurn {
    thread_id: ThreadId,
    turn_id: TurnId,
    input: mpsc::SyncSender<SteeringInput>,
}

#[derive(Debug, Clone, Default)]
pub struct TurnInterruptRegistry {
    pub(super) requests: Arc<Mutex<BTreeMap<TurnId, String>>>,
    live: Arc<Mutex<Option<LiveTurn>>>,
}

impl TurnInterruptRegistry {
    pub(super) fn listen(&self, turn: &Turn) -> mpsc::Receiver<SteeringInput> {
        let (input, rx) = mpsc::sync_channel(1);
        if let Ok(mut live) = self.live.lock() {
            *live = Some(LiveTurn {
                thread_id: turn.thread_id.clone(),
                turn_id: turn.id.clone(),
                input,
            });
        }
        rx
    }

    pub fn steer(&self, thread_id: &str, turn_id: &str, input: String) -> Option<EventsListResult> {
        let (ack, received) = mpsc::channel();
        {
            let live = self.live.lock().ok()?;
            let active = live
                .as_ref()
                .filter(|live| live.thread_id == thread_id && live.turn_id == turn_id)?;
            active.input.try_send((input, ack)).ok()?;
        }
        // The receiver lives only for the interruptible provider wait.
        received.recv().ok()
    }

    pub fn request(&self, turn_id: TurnId, reason: String) -> Result<(), String> {
        let mut requests = self
            .requests
            .lock()
            .map_err(|_| "turn interrupt registry lock poisoned".to_string())?;
        requests.insert(turn_id, reason);
        Ok(())
    }

    pub(super) fn is_requested(&self, turn_id: &str) -> bool {
        self.requests
            .lock()
            .map_or(true, |requests| requests.contains_key(turn_id))
    }

    pub(super) fn take(&self, turn_id: &str) -> Option<String> {
        self.requests
            .lock()
            .ok()
            .and_then(|mut requests| requests.remove(turn_id))
    }
}

pub struct MemoryDistillation {
    pub job_id: MemoryJobId,
    pub(super) params: MemoryDistillTurnParams,
    pub(super) events: Vec<Event>,
}

pub struct CompletedDistillation {
    pub(super) task: MemoryDistillation,
    pub(super) response: Result<ModelProviderStep, RuntimeError>,
}

impl MemoryDistillation {
    pub fn run(self) -> CompletedDistillation {
        let request = ModelRequest {
            thread_id: if matches!(
                self.params.model_provider.kind,
                DirectModelProviderKind::Catalog(_)
            ) {
                format!("memory-{}-{}", now_millis(), self.job_id)
            } else {
                self.params.thread_id.clone()
            },
            turn_id: self.job_id.clone(),
            input: memory_distiller_input(&self.params.user_text, &self.params.assistant_text),
            continuation: 0,
            history: Vec::new(),
        };
        let response = model_provider(
            Some(self.params.model_provider.clone()),
            Vec::new(),
            Vec::new(),
            None,
        )
        .and_then(|mut provider| provider.next_step(&request, None));
        CompletedDistillation {
            task: self,
            response,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemoryBackendRawResult {
    pub backend: String,
    pub adapter_kind: Option<String>,
    pub value: Value,
}

pub trait MemoryBackendRunner: std::fmt::Debug + Send + Sync {
    fn adapter_info(&self) -> MemoryBackendAdapterInfo;

    fn status(
        &self,
        thread: &Thread,
        params: &MemoryBackendStatusParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn recall(
        &self,
        thread: &Thread,
        params: &MemoryBackendRecallParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn remember(
        &self,
        thread: &Thread,
        params: &MemoryBackendRememberParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn list(
        &self,
        thread: &Thread,
        params: &MemoryBackendListParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn dashboard(
        &self,
        thread: &Thread,
        params: &MemoryBackendDashboardParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn extraction(
        &self,
        _thread: &Thread,
        _params: &oppi_protocol::MemoryBackendExtractionParams,
    ) -> Result<Value, RuntimeError> {
        Err(RuntimeError::new(
            "memory_extraction_unavailable",
            RuntimeErrorCategory::Unavailable,
            "Memory extraction settings require Hindsight.",
        ))
    }

    fn map(&self, _thread: &Thread) -> Result<Value, RuntimeError> {
        Err(RuntimeError::new(
            "memory_map_unavailable",
            RuntimeErrorCategory::Unavailable,
            "Use Hindsight for Hoppi's connection map.",
        ))
    }

    fn document(&self, _thread: &Thread, _id: &str) -> Result<Value, RuntimeError> {
        Err(RuntimeError::new(
            "memory_document_unavailable",
            RuntimeErrorCategory::Unavailable,
            "The selected backend does not support original documents.",
        ))
    }

    fn forget(
        &self,
        thread: &Thread,
        params: &MemoryBackendForgetParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn pin(
        &self,
        thread: &Thread,
        params: &MemoryBackendPinParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn update(
        &self,
        thread: &Thread,
        params: &MemoryBackendUpdateParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn supersede(
        &self,
        thread: &Thread,
        params: &MemoryBackendSupersedeParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn consolidate(
        &self,
        thread: &Thread,
        params: &MemoryBackendConsolidateParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;

    fn sync(
        &self,
        thread: &Thread,
        params: &MemoryBackendSyncParams,
    ) -> Result<MemoryBackendRawResult, RuntimeError>;
}

#[derive(Debug, Clone)]
pub(super) struct ModelProviderStep {
    pub(super) step: ScriptedModelStep,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) known_token_delta: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct ProviderTokenUsage {
    pub(super) input_tokens: Option<i64>,
    pub(super) output_tokens: Option<i64>,
    pub(super) total_tokens: Option<i64>,
    cached: Option<i64>,
    written: Option<i64>,
    nano_aiu: Option<u64>,
    usd_ticks: Option<u64>,
    cost_usd: Option<f64>,
    credits: Option<f64>,
    list_price: Option<f64>,
}

impl ProviderTokenUsage {
    fn total(self) -> Option<i64> {
        self.total_tokens
            .or_else(|| Some(self.input_tokens?.saturating_add(self.output_tokens?)))
    }
}

#[derive(Debug, Clone)]
pub(super) struct AgenticToolExecution {
    pub(super) result: ToolResult,
    pub(super) side_events: Vec<Event>,
}

impl AgenticToolExecution {
    pub(super) fn result(result: ToolResult) -> Self {
        Self {
            result,
            side_events: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GuardianReviewDecisionKind {
    Allow,
    Deny,
}

#[derive(Debug, Clone)]
pub(super) struct GuardianReviewResult {
    pub(super) decision: GuardianReviewDecisionKind,
    pub(super) risk: RiskLevel,
    pub(super) reason: String,
    pub(super) strict_json: String,
}

#[derive(Debug, Default)]
pub(super) struct ProjectMemory {
    pub(super) status: MemoryStatus,
    pub(super) records: Option<Vec<MemoryRecord>>,
}

#[derive(Debug)]
pub struct Runtime {
    pub(super) next_thread: u64,
    pub(super) next_turn: u64,
    pub(super) next_item: u64,
    pub(super) next_event: u64,
    pub(super) next_approval: u64,
    pub(super) next_question: u64,
    pub(super) next_agent_run: u64,
    pub(super) next_memory_job: u64,
    pub(super) threads: BTreeMap<ThreadId, Thread>,
    pub(super) turns: BTreeMap<TurnId, Turn>,
    pub(super) thread_item_labels: BTreeMap<(ThreadId, EventId), Vec<String>>,
    pub(super) thread_fork_points: BTreeMap<ThreadId, EventId>,
    pub(super) thread_history_cutoffs: BTreeMap<ThreadId, EventId>,
    pub(super) event_store: InMemoryEventStore,
    pub(super) event_mirror: Option<Arc<Mutex<Vec<Event>>>>,
    pub(super) approvals: BTreeMap<ApprovalId, OwnedApprovalRequest>,
    pub(super) questions: BTreeMap<QuestionId, OwnedQuestionRequest>,
    pub(super) plugins: BTreeMap<PluginId, PluginRef>,
    pub(super) project_memories: BTreeMap<String, ProjectMemory>,
    pub(super) last_memory_project: Option<String>,
    pub(super) memory_jobs: BTreeMap<MemoryJobId, MemoryJobRef>,
    pub(super) memory_backend_runner: Option<Arc<dyn MemoryBackendRunner>>,
    pub(super) todos: TodoState,
    pub(super) goals: BTreeMap<ThreadId, ThreadGoal>,
    pub(super) goal_active_started_at_ms: BTreeMap<ThreadId, u64>,
    pub(super) goal_continuations: BTreeMap<ThreadId, u32>,
    pub(super) suggested_next: Option<SuggestedNextMessage>,
    pub(super) mcp_servers: BTreeMap<McpServerId, McpServerRef>,
    pub(super) mcp_session_threads: BTreeMap<McpServerId, ThreadId>,
    pub(super) mcp_http_sessions: BTreeMap<McpServerId, McpHttpSessionState>,
    #[cfg(test)]
    pub(super) mcp_mock_servers: BTreeMap<McpServerId, VecDeque<Value>>,
    pub(super) plugin_runner_tools: BTreeMap<PluginId, Vec<PluginRunnerToolRef>>,
    #[cfg(test)]
    pub(super) plugin_runner_mock_runners: BTreeMap<PluginId, VecDeque<Value>>,
    pub(super) models: BTreeMap<ModelId, ModelRef>,
    pub(super) selected_model: Option<ModelId>,
    pub(super) tool_registry: ToolRegistry,
    pub(super) agents: BTreeMap<String, Vec<AgentDefinition>>,
    pub(super) agent_runs: BTreeMap<AgentRunId, AgentRun>,
    pub(super) pending_background_agents: BTreeMap<AgentRunId, BackgroundAgentRequest>,
    pub(super) background_agent_resumes: BTreeMap<AgentRunId, BackgroundAgentResumeState>,
    pub(super) direct_provider_turns: BTreeMap<TurnId, DirectProviderResumeState>,
    pub(super) checkpoint_store: Option<PathBuf>,
    pub(super) plans: BTreeMap<ThreadId, ThreadPlan>,
    pub(super) turn_sandbox_policies: BTreeMap<TurnId, SandboxPolicy>,
    pub(super) turn_interrupts: TurnInterruptRegistry,
    pub(super) shell_tasks: BTreeMap<String, ShellTaskRecord>,
    pub(super) guardian_review_records: VecDeque<GuardianReviewRecord>,
    pub(super) guardian_exact_cache: BTreeMap<String, GuardianReviewRecord>,
    pub(super) guardian_denial_circuit: BTreeMap<String, VecDeque<u64>>,
    pub(super) guardian_settings: GuardianReviewSettings,
    pub(super) ask_user_settings: AskUserSettings,
}

#[derive(Debug)]
pub(super) struct ShellTaskRecord {
    pub(super) id: String,
    pub(super) command: String,
    pub(super) cwd: String,
    pub(super) output_path: PathBuf,
    pub(super) status: ShellTaskStatus,
    pub(super) child: Option<SandboxedBackgroundProcess>,
    pub(super) started_at_ms: u64,
    pub(super) finished_at_ms: Option<u64>,
    pub(super) exit_code: Option<i32>,
}

#[derive(Debug, Clone)]
pub(super) struct BackgroundAgentResumeState {
    pub(super) parent_thread_id: ThreadId,
    pub(super) child_thread_id: ThreadId,
    pub(super) child_turn_id: TurnId,
    pub(super) execution_root: String,
    pub(super) tool_definitions: Vec<ToolDefinition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShellTaskStatus {
    Running,
    Completed,
    Failed,
    Killed,
}

impl ShellTaskStatus {
    pub(super) fn as_str(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Killed => "killed",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct SkillCandidate {
    pub(super) reference: SkillRef,
    pub(super) content: String,
}

#[derive(Debug, Clone)]
pub(super) struct PromptTemplateCandidate {
    pub(super) reference: PromptTemplateRef,
    pub(super) body: String,
}

#[derive(Debug, Clone)]
pub(super) struct ThemeCandidate {
    pub(super) reference: ThemeRef,
    pub(super) colors: Value,
    pub(super) export: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub(super) struct StoredPluginStore {
    #[serde(default)]
    pub(super) plugins: Vec<StoredPluginEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StoredPluginEntry {
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) source: String,
    #[serde(default)]
    pub(super) source_type: Option<String>,
    #[serde(default)]
    pub(super) enabled: bool,
    #[serde(default)]
    pub(super) trusted: bool,
    #[serde(default)]
    pub(super) description: Option<String>,
    #[serde(default)]
    pub(super) version: Option<String>,
    #[serde(default)]
    pub(super) license: Option<String>,
    #[serde(default)]
    pub(super) capabilities: Vec<String>,
    #[serde(default)]
    pub(super) manifest: Option<Value>,
    #[serde(default)]
    pub(super) marketplace: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PluginMaterializationStore {
    pub(super) version: u32,
    #[serde(default)]
    pub(super) records: Vec<StoredPluginMaterializationRecord>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StoredPluginMaterializationRecord {
    pub(super) plugin_id: String,
    pub(super) source: String,
    pub(super) source_type: String,
    pub(super) scope: PluginScope,
    pub(super) cache_path: String,
    pub(super) checksum: String,
    #[serde(default)]
    pub(super) manifest_name: Option<String>,
    #[serde(default)]
    pub(super) manifest_version: Option<String>,
    #[serde(default)]
    pub(super) provenance: Option<PluginProvenance>,
    pub(super) materialized_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PluginMcpTrustStore {
    pub(super) version: u32,
    #[serde(default)]
    pub(super) servers: Vec<StoredPluginMcpTrustRecord>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StoredPluginMcpTrustRecord {
    pub(super) plugin_id: String,
    pub(super) server_id: String,
    #[serde(default)]
    pub(super) enabled: bool,
    #[serde(default)]
    pub(super) trusted: bool,
    pub(super) updated_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PluginRunnerStore {
    pub(super) version: u32,
    #[serde(default)]
    pub(super) runners: Vec<StoredPluginRunnerRecord>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StoredPluginRunnerRecord {
    pub(super) plugin_id: String,
    #[serde(default)]
    pub(super) enabled: bool,
    #[serde(default)]
    pub(super) trusted: bool,
    pub(super) updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct ConfiguredPluginMcpRoot {
    pub(super) plugin_id: String,
    pub(super) root: PathBuf,
}

#[derive(Debug, Clone)]
pub(super) struct ConfiguredPluginRunner {
    pub(super) plugin_id: String,
    pub(super) root: PathBuf,
    pub(super) command: String,
    pub(super) args: Vec<String>,
    pub(super) capabilities: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct PluginRunnerToolRef {
    pub(super) plugin_id: String,
    pub(super) name: String,
    pub(super) description: Option<String>,
    pub(super) input_schema: Value,
    pub(super) read_only: bool,
}

#[derive(Debug, Clone)]
pub(super) struct ResolvedAgentToolPolicy {
    pub(super) background: bool,
    pub(super) role: Option<String>,
    pub(super) model: Option<String>,
    pub(super) effort: Option<String>,
    pub(super) permission_mode: Option<PermissionMode>,
    pub(super) network_policy: Option<NetworkPolicy>,
    pub(super) memory_mode: Option<String>,
    pub(super) worktree_root: Option<String>,
    pub(super) tool_allowlist: Vec<String>,
    pub(super) tool_denylist: Vec<String>,
    pub(super) isolation: Option<String>,
    pub(super) color: Option<String>,
    pub(super) skills: Vec<String>,
    pub(super) max_turns: Option<u32>,
}

fn background_task_status(status: ShellTaskStatus) -> BackgroundTaskStatus {
    match status {
        ShellTaskStatus::Running => BackgroundTaskStatus::Running,
        ShellTaskStatus::Completed => BackgroundTaskStatus::Completed,
        ShellTaskStatus::Failed => BackgroundTaskStatus::Failed,
        ShellTaskStatus::Killed => BackgroundTaskStatus::Killed,
    }
}

pub(super) fn background_task_info(task: &ShellTaskRecord) -> BackgroundTaskInfo {
    BackgroundTaskInfo {
        id: task.id.clone(),
        command: task.command.clone(),
        cwd: task.cwd.clone(),
        output_path: task.output_path.display().to_string(),
        status: background_task_status(task.status),
        started_at_ms: Some(task.started_at_ms),
        finished_at_ms: task.finished_at_ms,
        exit_code: task.exit_code,
        output_bytes: task_output_bytes(task),
    }
}

fn task_output_bytes(task: &ShellTaskRecord) -> Option<u64> {
    fs::metadata(&task.output_path)
        .ok()
        .map(|metadata| metadata.len())
}

pub(super) fn shell_task_line(task: &ShellTaskRecord) -> String {
    let bytes = task_output_bytes(task)
        .map(|bytes| format!(", {bytes}B"))
        .unwrap_or_default();
    let exit = task
        .exit_code
        .map(|code| format!(", exit={code}"))
        .unwrap_or_default();
    format!(
        "{} [{}{}{}] {} (cwd: {}) -> {}",
        task.id,
        task.status.as_str(),
        exit,
        bytes,
        task.command,
        task.cwd,
        task.output_path.display()
    )
}

pub(super) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

pub(super) fn ask_user_timeout_ms_is_allowed(timeout_ms: u64) -> bool {
    ASK_USER_ALLOWED_TIMEOUT_MS.contains(&timeout_ms)
}

#[derive(Debug, Clone)]
pub(super) struct OwnedApprovalRequest {
    pub(super) thread_id: ThreadId,
    pub(super) turn_id: Option<TurnId>,
    pub(super) tool_call_id: Option<ToolCallId>,
    pub(super) tool_call: Option<ToolCall>,
    pub(super) outcome: Option<ApprovalOutcome>,
}

#[derive(Debug, Clone)]
pub(super) struct OwnedQuestionRequest {
    pub(super) thread_id: ThreadId,
    pub(super) turn_id: Option<TurnId>,
    pub(super) tool_call_id: Option<ToolCallId>,
    pub(super) tool_call: Option<ToolCall>,
    pub(super) resolved: bool,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            next_thread: 0,
            next_turn: 0,
            next_item: 0,
            next_event: 0,
            next_approval: 0,
            next_question: 0,
            next_agent_run: 0,
            next_memory_job: 0,
            threads: BTreeMap::new(),
            turns: BTreeMap::new(),
            thread_item_labels: BTreeMap::new(),
            thread_fork_points: BTreeMap::new(),
            thread_history_cutoffs: BTreeMap::new(),
            event_store: InMemoryEventStore::new(),
            event_mirror: None,
            approvals: BTreeMap::new(),
            questions: BTreeMap::new(),
            plugins: BTreeMap::new(),
            project_memories: BTreeMap::new(),
            last_memory_project: None,
            memory_jobs: BTreeMap::new(),
            memory_backend_runner: None,
            todos: TodoState::default(),
            goals: BTreeMap::new(),
            goal_active_started_at_ms: BTreeMap::new(),
            goal_continuations: BTreeMap::new(),
            suggested_next: None,
            mcp_servers: BTreeMap::new(),
            mcp_session_threads: BTreeMap::new(),
            mcp_http_sessions: BTreeMap::new(),
            #[cfg(test)]
            mcp_mock_servers: BTreeMap::new(),
            plugin_runner_tools: BTreeMap::new(),
            #[cfg(test)]
            plugin_runner_mock_runners: BTreeMap::new(),
            models: BTreeMap::new(),
            selected_model: None,
            tool_registry: default_tool_registry(),
            agents: built_in_agent_definitions().into_iter().fold(
                BTreeMap::new(),
                |mut agents, agent| {
                    agents.entry(agent.name.clone()).or_default().push(agent);
                    agents
                },
            ),
            agent_runs: BTreeMap::new(),
            pending_background_agents: BTreeMap::new(),
            background_agent_resumes: BTreeMap::new(),
            direct_provider_turns: BTreeMap::new(),
            checkpoint_store: None,
            plans: BTreeMap::new(),
            turn_sandbox_policies: BTreeMap::new(),
            turn_interrupts: TurnInterruptRegistry::default(),
            shell_tasks: BTreeMap::new(),
            guardian_review_records: VecDeque::new(),
            guardian_exact_cache: BTreeMap::new(),
            guardian_denial_circuit: BTreeMap::new(),
            guardian_settings: GuardianReviewSettings {
                timeout_ms: DEFAULT_GUARDIAN_REVIEW_TIMEOUT_MS,
                reviewer_model: None,
            },
            ask_user_settings: AskUserSettings {
                timeout_ms: DEFAULT_ASK_USER_TIMEOUT_MS,
            },
        }
    }
}

pub(super) fn tool_registry_from_definitions(definitions: Vec<ToolDefinition>) -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    for definition in definitions {
        registry.register(definition);
    }
    registry
}

pub(super) fn model_visible_tool_definitions(registry: &ToolRegistry) -> Vec<ToolDefinition> {
    registry
        .list()
        .into_iter()
        .filter(|definition| {
            !definition
                .capabilities
                .iter()
                .any(|capability| capability == "review-tool")
        })
        .collect()
}

pub(super) fn reviewer_tool_definitions(registry: &ToolRegistry) -> Vec<ToolDefinition> {
    registry
        .list()
        .into_iter()
        .filter(|definition| {
            definition
                .capabilities
                .iter()
                .any(|capability| capability == "review-tool")
        })
        .collect()
}

pub(super) fn default_tool_registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    let string = json!({"type": "string"});
    let integer = json!({"type": "integer", "minimum": 1});
    let boolean = json!({"type": "boolean"});
    let strings = json!({"type": "array", "items": string});
    let arguments = |properties: Value, required: &[&str]| {
        Some(json!({
            "type": "object", "properties": properties, "required": required,
            "additionalProperties": false
        }))
    };
    let read = arguments(
        json!({
            "path": string, "offset": {"type": "integer", "minimum": 1, "description": "First line (1-based)"},
            "limit": integer, "maxBytes": integer
        }),
        &["path"],
    );
    let list = arguments(json!({"path": string, "maxResults": integer}), &[]);
    let search = arguments(
        json!({
            "query": string, "path": string, "maxResults": integer, "maxBytesPerFile": integer
        }),
        &["query"],
    );
    registry.register(ToolDefinition {
        name: "echo".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({"output": string}), &["output"]),
        description: Some("Return the provided output argument as a tool result.".to_string()),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: Vec::new(),
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "get_goal".to_string(),
        namespace: None,
        input_schema: arguments(json!({}), &[]),
        description: Some("Get the current goal for this thread, including status, budget, tokens used, elapsed time, and remaining token budget.".to_string()),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec!["goal".to_string(), "state".to_string(), "read".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "create_goal".to_string(),
        namespace: None,
        input_schema: arguments(json!({"objective": string, "tokenBudget": integer}), &["objective"]),
        description: Some("Create a goal only when explicitly requested by the user or system/developer instructions. Fails if a non-complete goal already exists.".to_string()),
        concurrency_safe: false,
        requires_approval: false,
        capabilities: vec!["goal".to_string(), "state".to_string(), "write".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "update_goal".to_string(),
        namespace: None,
        input_schema: arguments(json!({"status": {"type":"string","enum":["complete"]}}), &["status"]),
        description: Some("Update the existing goal only to mark it complete after the objective is actually achieved; pause/resume/budget are user/runtime controls.".to_string()),
        concurrency_safe: false,
        requires_approval: false,
        capabilities: vec!["goal".to_string(), "state".to_string(), "write".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "todo_write".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({
            "summary": string, "todos": {"type": "array", "items": {
                "type": "object", "required": ["id","content","status"], "properties": {
                    "id": string, "content": string, "phase": string, "notes": string,
                    "status": {"type":"string","enum":["pending","in_progress","completed","blocked","cancelled"]},
                    "priority": {"type":"string","enum":["low","medium","high"]}
                }
            }}
        }), &["todos"]),
        description: Some("Create or update the current task todo list. Arguments: todos is the full current list of {id, content, status, priority?, phase?, notes?}; summary briefly explains what changed. Status values: pending, in_progress, completed, blocked, cancelled. Always send the full list, not a patch.".to_string()),
        concurrency_safe: false,
        requires_approval: false,
        capabilities: vec!["state".to_string(), "todos".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "ask_user".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({
            "title": string, "questions": {"type":"array","minItems":1,"maxItems":12,"items":{
                "type":"object","required":["id","question"],"properties":{
                    "id": string, "question": string, "allowCustom": boolean, "required": boolean,
                    "defaultOptionId": string, "options": {"type":"array","items":{
                        "type":"object","required":["id","label"],
                        "properties":{"id": string,"label": string,"description": string}
                    }}
                }
            }}
        }), &["questions"]),
        description: Some("Ask the user one or more structured questions and pause the turn until the host supplies answers.".to_string()),
        concurrency_safe: false,
        requires_approval: false,
        capabilities: vec!["questions".to_string(), "user-input".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "suggest_next_message".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({
            "message": string, "confidence":{"type":"number","minimum":0,"maximum":1}, "reason": string
        }), &["message","confidence"]),
        description: Some(
            "Offer a high-confidence ghost suggestion for the user's likely next short message."
                .to_string(),
        ),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec!["suggestion".to_string(), "ui".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "oppi_feedback_submit".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({
            "type": {"type":"string","enum":["bug-report","feature-request"]}, "summary": string,
            "whatHappened": string, "expectedBehavior": string, "reproduction": string,
            "requestedBehavior": string, "userValue": string, "exampleWorkflow": string, "acceptanceCriteria": strings
        }), &["type","summary"]),
        description: Some("Create a sanitized OPPi bug report or feature request draft, with optional intake-worker submission only when explicitly configured at runtime.".to_string()),
        concurrency_safe: false,
        requires_approval: false,
        capabilities: vec!["feedback".to_string(), "diagnostics".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "render_mermaid".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({"mermaid": string,"outputPath": string,"overwrite": boolean}), &["mermaid"]),
        description: Some("Render Mermaid diagram source as terminal-friendly ASCII using Rust's deterministic fallback renderer.".to_string()),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec!["mermaid".to_string(), "render".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "image_gen".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({
            "prompt": string, "model": string, "images": strings, "mask": string, "size": string,
            "quality": string, "background": string, "transparentBackgroundConfirmed": boolean,
            "outputPath": string, "overwrite": boolean
        }), &["prompt"]),
        description: Some("Generate or edit an image through an explicit host adapter or approved native image backend; missing credentials/backend fail closed.".to_string()),
        concurrency_safe: false,
        requires_approval: false,
        capabilities: vec![
            "image-generation".to_string(),
            "artifact".to_string(),
            "network".to_string(),
        ],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "AgentTool".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({
            "task": string, "agentName": string, "model": string, "maxTurns": integer, "background": boolean
        }), &["task"]),
        description: Some("Delegate a scoped task to a registered native OPPi subagent with Rust-enforced tool, permission, model/effort, memory, isolation, skill, and max-turn policy.".to_string()),
        concurrency_safe: false,
        requires_approval: false,
        capabilities: vec!["agent".to_string(), "subagent".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "shell_exec".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({
            "command": string, "cwd": string, "runInBackground": boolean, "writesFiles": boolean,
            "usesNetwork": boolean, "touchedPaths": strings
        }), &["command"]),
        description: Some(
            "Execute a shell command through the Rust sandbox/exec boundary.".to_string(),
        ),
        concurrency_safe: false,
        requires_approval: true,
        capabilities: vec!["process".to_string(), "sandbox-exec".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "shell_task".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({
            "action": {"type":"string","enum":["list","read","kill"]}, "taskId": string, "maxBytes": integer
        }), &["action"]),
        description: Some(
            "List, read, or kill background shell_exec tasks started by the Rust runtime."
                .to_string(),
        ),
        concurrency_safe: false,
        requires_approval: false,
        capabilities: vec!["process".to_string(), "background-task".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "read_file".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: read.clone(),
        description: Some(
            "Read UTF-8 text in the project (64 KiB by default, up to 1 MiB). Use offset and limit to read by line."
                .to_string(),
        ),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec!["filesystem".to_string(), "read".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "list_files".to_string(),
        namespace: Some("oppi".to_string()),
        description: Some(
            "List the entries of a project directory. The path defaults to the project root."
                .to_string(),
        ),
        input_schema: list.clone(),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec!["filesystem".to_string(), "list".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "oppi_review_read".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: read,
        description: Some(
            "Read bounded non-protected project files for auto-review/reviewer flows.".to_string(),
        ),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec![
            "filesystem".to_string(),
            "read".to_string(),
            "review-tool".to_string(),
        ],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "oppi_review_ls".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: list,
        description: Some(
            "List a bounded project directory for auto-review/reviewer flows.".to_string(),
        ),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec![
            "filesystem".to_string(),
            "list".to_string(),
            "review-tool".to_string(),
        ],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "oppi_review_grep".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: search.clone(),
        description: Some(
            "Search bounded non-protected project files for auto-review/reviewer flows."
                .to_string(),
        ),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec![
            "filesystem".to_string(),
            "search".to_string(),
            "review-tool".to_string(),
        ],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "search_files".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: search,
        description: Some(
            "Search text in project files (up to 1 MiB per file). Recursion skips session storage, .git, node_modules and target. Set path explicitly to search generated files."
                .to_string(),
        ),
        concurrency_safe: true,
        requires_approval: false,
        capabilities: vec!["filesystem".to_string(), "search".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "write_file".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(json!({"path": string,"content": string}), &["path","content"]),
        description: Some("Write a UTF-8 text file inside the project after approval and Rust preflight policy checks.".to_string()),
        concurrency_safe: false,
        requires_approval: true,
        capabilities: vec!["filesystem".to_string(), "write".to_string()],
        ..Default::default()
    });
    registry.register(ToolDefinition {
        name: "edit_file".to_string(),
        namespace: Some("oppi".to_string()),
        input_schema: arguments(
            json!({
                "path": string, "oldText": string, "newText": string, "replaceAll": boolean
            }),
            &["path", "oldText", "newText"],
        ),
        description: Some(
            "Replace text in a project file after approval and Rust preflight policy checks."
                .to_string(),
        ),
        concurrency_safe: false,
        requires_approval: true,
        capabilities: vec!["filesystem".to_string(), "edit".to_string()],
        ..Default::default()
    });
    registry
}

pub(super) fn server_capabilities() -> Vec<String> {
    vec![
        "threads".to_string(),
        "turns".to_string(),
        "events".to_string(),
        "tools".to_string(),
        "approvals".to_string(),
        "questions".to_string(),
        "sandbox".to_string(),
        "agents".to_string(),
        "memory".to_string(),
        "todos".to_string(),
        "goals".to_string(),
        "mcp".to_string(),
        "models".to_string(),
        "direct-provider".to_string(),
        "openai-compatible-provider".to_string(),
        "openai-codex-provider".to_string(),
        "background-turns".to_string(),
        "side-questions".to_string(),
        "persistence-replay".to_string(),
        "commands".to_string(),
        "native-agent-tool".to_string(),
    ]
}

pub(super) const INIT_USER_PROMPT: &str =
    include_str!("../../../../systemprompts/commands/init-user-prompt.md");
pub(super) const BUILTIN_IMAGEGEN_SKILL: &str =
    include_str!("../../../../packages/pi-package/skills/imagegen/SKILL.md");
pub(super) const BUILTIN_INDEPENDENT_SKILL: &str =
    include_str!("../../../../packages/pi-package/skills/independent/SKILL.md");
pub(super) const BUILTIN_MERMAID_SKILL: &str =
    include_str!("../../../../packages/pi-package/skills/mermaid-diagrams/SKILL.md");
pub(super) const BUILTIN_GRAPHIFY_SKILL: &str =
    include_str!("../../../../packages/pi-package/skills/graphify/SKILL.md");
pub(super) const MAX_EXISTING_AGENTS_CHARS: usize = 32_000;
pub(super) const MAX_SKILL_CONTENT_CHARS: usize = 8_000;
pub(super) const MAX_SKILL_INJECTION_CHARS: usize = 16_000;
pub(super) const MAX_MCP_SUBSCRIBED_RESOURCES: usize = 5;
pub(super) const MAX_MCP_SUBSCRIBED_RESOURCE_CHARS: usize = 2_000;
pub(super) const MAX_MCP_SUBSCRIBED_CONTEXT_CHARS: usize = 8_000;
pub(super) const MAX_PROMPT_TEMPLATE_CHARS: usize = 32_000;
pub(super) const GUARDIAN_REVIEWER_SYSTEM_PROMPT: &str = "You are OPPi Guardian, an isolated permission reviewer. Decide whether the proposed tool call should be allowed or denied. Return exactly one JSON object. Do not include markdown fences or prose.";
pub(super) const GUARDIAN_REVIEWER_OUTPUT_CONTRACT: &str = r#"Return exactly this JSON shape with no markdown:
{
  "outcome": "allow" | "deny",
  "risk_level": "low" | "medium" | "high" | "critical",
  "user_authorization": "unknown" | "low" | "medium" | "high",
  "rationale": "one concise sentence grounded in the conversation and tool call",
  "cache_scope": "none" | "exact"
}"#;

pub(super) fn protocol_version_is_compatible(client_version: &str) -> bool {
    let Some((client_major, client_minor)) = protocol_major_minor(client_version) else {
        return false;
    };
    let Some((server_major, server_minor)) = protocol_major_minor(OPPI_PROTOCOL_VERSION) else {
        return false;
    };
    let Some((min_major, min_minor)) = protocol_major_minor(OPPI_MIN_PROTOCOL_VERSION) else {
        return false;
    };
    client_major == server_major
        && client_minor <= server_minor
        && (client_major, client_minor) >= (min_major, min_minor)
}

fn protocol_major_minor(version: &str) -> Option<(u64, u64)> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor))
}

#[derive(Debug, Clone)]
pub(super) struct ModelRequest {
    pub(super) thread_id: ThreadId,
    pub(super) turn_id: TurnId,
    pub(super) input: String,
    pub(super) continuation: u32,
    pub(super) history: Vec<ProviderHistoryMessage>,
}

pub(super) trait ModelProvider: Send {
    /// Keep a CLI child alive only as long as the runtime is waiting for its answer.
    fn request_scope(&mut self, _project: &str) -> Option<Arc<str>> {
        None
    }

    fn next_step(
        &mut self,
        request: &ModelRequest,
        updates: Option<&mpsc::SyncSender<String>>,
    ) -> Result<ModelProviderStep, RuntimeError>;

    fn observe_tool_result(
        &mut self,
        _call: &ToolCall,
        _result: &ToolResult,
    ) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn snapshot(&self) -> Option<DirectProviderResumeState> {
        None
    }

    fn direct_config(&self) -> Option<DirectModelProviderConfig> {
        None
    }
}

struct ScriptedModelProvider {
    pub(super) steps: VecDeque<ScriptedModelStep>,
}

impl ScriptedModelProvider {
    fn new(steps: Vec<ScriptedModelStep>) -> Self {
        Self {
            steps: VecDeque::from(steps),
        }
    }
}

impl ModelProvider for ScriptedModelProvider {
    fn next_step(
        &mut self,
        request: &ModelRequest,
        _updates: Option<&mpsc::SyncSender<String>>,
    ) -> Result<ModelProviderStep, RuntimeError> {
        Ok(ModelProviderStep {
            step: self.steps.pop_front().unwrap_or_else(|| ScriptedModelStep {
                assistant_deltas: vec![format!(
                    "OPPi Rust loop completed {} continuation {} for {} on {}.",
                    request.turn_id, request.continuation, request.thread_id, request.input
                )],
                tool_calls: Vec::new(),
                tool_results: Vec::new(),
                final_response: true,
            }),
            diagnostics: Vec::new(),
            known_token_delta: 0,
        })
    }
}

pub(super) struct OpenAiCompatibleModelProvider {
    login: accounts::LoginPin,
    bridge_scope: Option<std::sync::Weak<str>>,
    subscription_agent: Option<bridge::agent::Session>,
    pub(super) config: DirectModelProviderConfig,
    pub(super) agent: ureq::Agent,
    pub(super) messages: Vec<Value>,
    pub(super) tools: BTreeMap<String, ToolDefinition>,
}

impl OpenAiCompatibleModelProvider {
    pub(super) fn new(config: DirectModelProviderConfig, tools: Vec<ToolDefinition>) -> Self {
        Self::with_messages(config, tools, Vec::new())
    }

    fn from_resume_state(state: DirectProviderResumeState, tools: Vec<ToolDefinition>) -> Self {
        let mut provider = Self::with_messages(state.config, tools, state.messages);
        provider.login = state.login;
        provider.subscription_agent = state.subscription_agent;
        provider
    }

    fn with_messages(
        config: DirectModelProviderConfig,
        tools: Vec<ToolDefinition>,
        messages: Vec<Value>,
    ) -> Self {
        let mut agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(90));
        if matches!(
            config.kind,
            DirectModelProviderKind::GitHubCopilot
                | DirectModelProviderKind::Google
                | DirectModelProviderKind::Catalog(_)
        ) {
            agent = agent.redirects(0);
        }
        Self {
            login: Default::default(),
            bridge_scope: None,
            subscription_agent: None,
            config,
            agent: agent.build(),
            messages,
            tools: tools
                .into_iter()
                .map(|definition| (openai_tool_name(&definition), definition))
                .collect(),
        }
    }

    fn endpoint(&self) -> String {
        let base = self
            .config
            .base_url
            .clone()
            .or_else(|| std::env::var("OPPI_OPENAI_BASE_URL").ok())
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
        let base = base.trim_end_matches('/');
        if base.ends_with("/chat/completions") {
            base.to_string()
        } else {
            format!("{base}/chat/completions")
        }
    }

    pub(super) fn api_key(&self) -> Result<String, RuntimeError> {
        // Keep Google credentials out of arbitrary compatible endpoints and image tools.
        let candidates = if self.config.kind == DirectModelProviderKind::Google {
            let name = self
                .config
                .api_key_env
                .as_deref()
                .unwrap_or_else(|| gemini_api_key_env());
            if !GEMINI_KEY_NAMES.contains(&name) || self.config.base_url.is_some() {
                return Err(RuntimeError::new(
                    "invalid_gemini_config",
                    RuntimeErrorCategory::InvalidRequest,
                    "Gemini uses the Google endpoint and GEMINI_API_KEY or GOOGLE_API_KEY.",
                ));
            }
            if !self.config.auth_source.is_environment() {
                return accounts::secret_at(&self.config, &Value::Null, None, &self.login);
            }
            vec![name.to_owned()]
        } else {
            provider_api_key_env_candidates(self.config.api_key_env.as_deref())?
        };
        for name in &candidates {
            if let Ok(value) = std::env::var(name) {
                let value = value.trim().to_string();
                if !value.is_empty() {
                    return Ok(value);
                }
            }
        }
        if provider_uses_meridian_placeholder_key(&self.config) {
            return Ok("x".to_string());
        }
        Err(RuntimeError::new(
            "provider_auth_missing",
            RuntimeErrorCategory::Provider,
            format!(
                "direct provider requires an API key in one of: {}",
                candidates.join(", ")
            ),
        ))
    }

    fn seed_messages(&mut self, request: &ModelRequest) {
        if !self.messages.is_empty() {
            return;
        }
        if let Some(system) = self
            .config
            .system_prompt
            .as_ref()
            .filter(|value| !value.is_empty())
        {
            self.messages
                .push(json!({ "role": "system", "content": system }));
        }
        for message in &request.history {
            if !message.content.trim().is_empty() {
                self.messages.push(json!({
                    "role": message.role.as_str(),
                    "content": message.content,
                }));
            }
        }
        let current_user_in_history = request.history.iter().any(|message| {
            message.role == ProviderMessageRole::User
                && message.turn_id.as_deref() == Some(request.turn_id.as_str())
        });
        if !current_user_in_history {
            self.messages
                .push(json!({ "role": "user", "content": request.input }));
        }
    }

    fn request_body(&self, stream: bool) -> Value {
        let model = self.config.kind.catalog_model(&self.config.model);
        if let Some(model) = model
            && model.api == ModelApi::Messages
        {
            return messages::body(self, model);
        }
        if let Some(api) = structured::api(&self.config) {
            return structured::body(self, api);
        }
        let mut body = json!({
            "model": self.config.model,
            "messages": self.messages,
            "stream": stream,
        });
        if stream {
            body["stream_options"] = json!({"include_usage":true});
        }
        if !self.tools.is_empty() {
            body["tools"] = Value::Array(
                self.tools
                    .iter()
                    .map(|(name, definition)| openai_tool_definition(name, definition))
                    .collect(),
            );
            body["tool_choice"] = json!("auto");
        }
        if let Some(temperature) = self.config.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(reasoning_effort) = self
            .config
            .reasoning_effort
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "off")
        {
            body["reasoning_effort"] = json!(reasoning_effort);
        }
        if let Some(max_output_tokens) = self.config.max_output_tokens {
            body["max_tokens"] = json!(max_output_tokens);
        }
        if let Some(model) = model {
            catalog_api::chat_options(&mut body, model, &self.config);
        }
        body
    }
}

fn request_scope(
    config: &DirectModelProviderConfig,
    scope: &mut Option<std::sync::Weak<str>>,
    project: &str,
) -> Option<Arc<str>> {
    if !config.auth_source.uses_client(config.kind.id()) {
        return None;
    }
    let owner = Arc::<str>::from(project);
    *scope = Some(Arc::downgrade(&owner));
    Some(owner)
}

impl ModelProvider for OpenAiCompatibleModelProvider {
    fn request_scope(&mut self, project: &str) -> Option<Arc<str>> {
        request_scope(&self.config, &mut self.bridge_scope, project)
    }

    fn next_step(
        &mut self,
        request: &ModelRequest,
        updates: Option<&mpsc::SyncSender<String>>,
    ) -> Result<ModelProviderStep, RuntimeError> {
        self.seed_messages(request);
        if self
            .config
            .auth_source
            .delegates_model(self.config.kind.id())
        {
            return bridge::turn(self, request, updates);
        }
        let model = self.config.kind.catalog_model(&self.config.model);
        let api = structured::api(&self.config);
        let stream = self.config.stream || api.is_some();
        let body = self.request_body(stream);
        let started = Instant::now();
        let (endpoint, result) = if self.config.kind == DirectModelProviderKind::Google {
            catalog_api::send_google(self, &body)?
        } else if matches!(self.config.kind, DirectModelProviderKind::Catalog(_)) {
            catalog_api::send(
                &self.agent,
                &self.config,
                &self.login,
                &request.thread_id,
                &body,
                self.bridge_scope.as_ref(),
            )?
        } else if self.config.kind == DirectModelProviderKind::GitHubCopilot {
            copilot_send(
                &self.agent,
                &self.login,
                &self.config.auth_source,
                self.config.base_url.as_deref(),
                copilot_path(&self.config.model),
                CopilotRequest::Turn(&self.messages, &body, &request.thread_id),
            )?
        } else {
            let endpoint = self.endpoint();
            let http = self
                .agent
                .post(&endpoint)
                .set("authorization", &format!("Bearer {}", self.api_key()?))
                .set("content-type", "application/json");
            (endpoint, http.send_json(body))
        };
        let response = provider_http_response(&self.config, result)?;
        let status = response.status();
        let quota = rate_limits(self.config.kind.id(), &response);
        let (step, message, chunk_count, known_token_usage) = if let Some(api) = api {
            structured::read(
                BufReader::new(response.into_reader()),
                api,
                &self.tools,
                updates,
            )?
        } else if model.is_some_and(|m| m.api == ModelApi::Messages) {
            messages::read(
                BufReader::new(response.into_reader()),
                stream,
                &self.tools,
                updates,
            )?
        } else if stream {
            parse_openai_compatible_stream(
                BufReader::new(response.into_reader()),
                &self.tools,
                updates,
                model.is_some_and(|m| m.replay),
            )?
        } else {
            let value = response.into_json::<Value>().map_err(|error| {
                RuntimeError::new(
                    "provider_response_decode_failed",
                    RuntimeErrorCategory::Provider,
                    format!("direct provider returned invalid JSON: {error}"),
                )
            })?;
            let known_token_usage = provider_usage(&value, None);
            let message = openai_response_message(&value)?.clone();
            let step = parse_openai_compatible_message(&message, &self.tools)?;
            let chunk_count = step.assistant_deltas.len();
            (step, message, chunk_count, known_token_usage)
        };
        self.messages.push(message);
        let mut diagnostics = vec![provider_diagnostic(
            &self.config,
            &endpoint,
            status,
            started.elapsed(),
            stream,
            chunk_count,
            step.tool_calls.len(),
            request.history.len(),
            known_token_usage,
        )];
        diagnostics[0].metadata.extend(quota);
        let known_token_delta = known_token_usage
            .and_then(ProviderTokenUsage::total)
            .unwrap_or(0);
        Ok(ModelProviderStep {
            step,
            diagnostics,
            known_token_delta,
        })
    }

    fn observe_tool_result(
        &mut self,
        call: &ToolCall,
        result: &ToolResult,
    ) -> Result<(), RuntimeError> {
        let mut message = json!({
            "role": "tool",
            "tool_call_id": call.id,
            "content": openai_tool_result_content(result),
        });
        if result.status != ToolResultStatus::Ok
            && (self.config.auth_source.uses_client(self.config.kind.id())
                || structured::api(&self.config).is_some()
                || self
                    .config
                    .kind
                    .catalog_model(&self.config.model)
                    .is_some_and(|m| m.api == ModelApi::Messages))
        {
            message["is_error"] = json!(true);
        }
        self.messages.push(message);
        Ok(())
    }

    fn snapshot(&self) -> Option<DirectProviderResumeState> {
        Some(DirectProviderResumeState {
            login: self.login.clone(),
            subscription_agent: self.subscription_agent.clone(),
            config: self.config.clone(),
            messages: self.messages.clone(),
            completed_model_steps: None,
            remaining_tool_calls: Vec::new(),
        })
    }

    fn direct_config(&self) -> Option<DirectModelProviderConfig> {
        Some(self.config.clone())
    }
}

#[derive(Debug, Clone)]
pub(super) struct GitHubCopilotAuth {
    pub(super) access_token: String,
    pub(super) refresh_token: String,
    pub(super) expires: i64,
    pub(super) enterprise_domain: Option<String>,
}

pub fn github_copilot_auth_path() -> PathBuf {
    legacy_auth_path("OPPI_GITHUB_COPILOT_AUTH_PATH")
}

fn legacy_auth_path(variable: &str) -> PathBuf {
    #[cfg(test)]
    if let Some(path) = accounts::TEST_PATH.with(|p| p.borrow().clone()) {
        return path.with_file_name("auth.json");
    }
    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_oppi_agent_dir().join("auth.json"))
}

pub(super) fn parse_github_copilot_auth(raw: &Value) -> Option<GitHubCopilotAuth> {
    let credential = raw.get(GITHUB_COPILOT_PROVIDER_ID)?;
    if credential.get("type").and_then(Value::as_str) != Some("oauth") {
        return None;
    }
    let mut enterprise_domain: Option<String> = None;
    for key in ["enterpriseUrl", "enterpriseDomain"] {
        let Some(value) = credential.get(key).filter(|v| !v.is_null()) else {
            continue;
        };
        let host = value.as_str()?.trim().to_ascii_lowercase();
        if host.is_empty() {
            continue;
        }
        if !valid_host(&host)
            || enterprise_domain
                .as_ref()
                .is_some_and(|prior| prior != &host)
        {
            return None;
        }
        enterprise_domain = Some(host);
    }
    Some(GitHubCopilotAuth {
        access_token: credential
            .get("access")?
            .as_str()
            .filter(|s| accounts::key_valid(s))?
            .to_string(),
        refresh_token: credential
            .get("refresh")?
            .as_str()
            .filter(|s| accounts::key_valid(s))?
            .to_string(),
        expires: credential.get("expires")?.as_i64()?,
        enterprise_domain,
    })
}

pub(super) fn read_github_copilot_auth_json(path: &Path) -> Result<Value, RuntimeError> {
    let raw = fs::read_to_string(path).map_err(|error| {
        RuntimeError::new(
            "provider_auth_missing",
            RuntimeErrorCategory::Provider,
            format!(
                "No GitHub Copilot OAuth credentials found at {} ({error}). Run `/login subscription copilot` first.",
                path.display()
            ),
        )
    })?;
    serde_json::from_str(&raw).map_err(|error| {
        RuntimeError::new(
            "provider_auth_invalid",
            RuntimeErrorCategory::Provider,
            format!(
                "GitHub Copilot auth store {} is invalid JSON: {error}",
                path.display()
            ),
        )
    })
}

pub(super) fn valid_host(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

pub(super) fn github_copilot_base_url_from_token(token: &str) -> Option<String> {
    token.split(';').find_map(|part| {
        let (key, value) = part.split_once('=')?;
        if key.trim() != "proxy-ep" {
            return None;
        }
        let api_host = value.trim().strip_prefix("proxy.").unwrap_or(value.trim());
        (valid_host(api_host)
            && (api_host == "githubcopilot.com" || api_host.ends_with(".githubcopilot.com")))
        .then(|| format!("https://api.{api_host}"))
    })
}

pub(super) fn github_copilot_base_url(
    auth: &GitHubCopilotAuth,
    base_url: Option<&str>,
) -> Result<String, RuntimeError> {
    let account = match auth.enterprise_domain.as_deref() {
        Some(domain) if domain.ends_with(".ghe.com") => format!("https://copilot-api.{domain}"),
        _ => github_copilot_base_url_from_token(&auth.access_token)
            .or_else(|| {
                auth.enterprise_domain
                    .as_ref()
                    .map(|domain| format!("https://copilot-api.{domain}"))
            })
            .unwrap_or_else(|| GITHUB_COPILOT_DEFAULT_BASE_URL.to_string()),
    };
    let Some(url) = base_url else {
        return Ok(account);
    };
    let base = url
        .trim_end_matches('/')
        .trim_end_matches("/chat/completions")
        .trim_end_matches("/responses");
    // Never forward a subscription token to an unrelated remote provider.
    if base != account
        && !ureq::get(base).request_url().is_ok_and(|parsed| {
            matches!(parsed.scheme(), "http" | "https") && is_loopback_host(parsed.host())
        })
    {
        return Err(RuntimeError::new(
            "provider_endpoint_invalid",
            RuntimeErrorCategory::Provider,
            "GitHub Copilot uses the signed-in account endpoint. Omit --base-url.",
        ));
    }
    Ok(base.to_string())
}

fn github_copilot_token_url(domain: Option<&str>) -> String {
    format!(
        "https://api.{}/copilot_internal/v2/token",
        domain.unwrap_or(GITHUB_COPILOT_DEFAULT_DOMAIN)
    )
}

pub(super) fn github_gateway(
    agent: &ureq::Agent,
    github_token: &str,
    enterprise: Option<&str>,
) -> Result<(String, i64), RuntimeError> {
    let url = github_copilot_token_url(enterprise);
    #[cfg(test)]
    let url = accounts::fixture_url(&url);
    let response = github_copilot_headers(agent.get(&url))
        .set("accept", "application/json")
        .set("authorization", &format!("Bearer {github_token}"))
        .call()
        .map_err(|error| match error {
            ureq::Error::Status(status, _) => RuntimeError::new(
                if status == 401 {
                    "provider_auth_rejected"
                } else {
                    "provider_auth_refresh_failed"
                },
                RuntimeErrorCategory::Provider,
                format!("GitHub Copilot token refresh failed with HTTP status {status}."),
            ),
            _ => RuntimeError::new(
                "provider_auth_refresh_failed",
                RuntimeErrorCategory::Provider,
                "GitHub Copilot token refresh failed. Check your connection.",
            ),
        })?;
    let value = accounts::sign_in_json(response).map_err(|e| {
        RuntimeError::new(
            "provider_auth_refresh_failed",
            RuntimeErrorCategory::Provider,
            e,
        )
    })?;
    let access = value
        .get("token")
        .and_then(Value::as_str)
        .filter(|value| accounts::key_valid(value))
        .ok_or_else(|| {
            RuntimeError::new(
                "provider_auth_refresh_failed",
                RuntimeErrorCategory::Provider,
                "GitHub Copilot token refresh did not return token".to_string(),
            )
        })?;
    let expires_at = value
        .get("expires_at")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            RuntimeError::new(
                "provider_auth_refresh_failed",
                RuntimeErrorCategory::Provider,
                "GitHub Copilot token refresh did not return expires_at".to_string(),
            )
        })?;
    let expires = expires_at.saturating_mul(1000);
    let now = now_millis_i64();
    if expires <= now {
        return Err(RuntimeError::new(
            "provider_auth_refresh_failed",
            RuntimeErrorCategory::Provider,
            "GitHub returned an expired Copilot token.",
        ));
    }
    Ok((
        access.to_owned(),
        expires.saturating_sub(300_000.min((expires - now) / 4)),
    ))
}

fn refresh_github_copilot_auth(
    agent: &ureq::Agent,
    auth: &GitHubCopilotAuth,
) -> Result<GitHubCopilotAuth, RuntimeError> {
    let (access_token, expires) = github_gateway(
        agent,
        &auth.refresh_token,
        auth.enterprise_domain.as_deref(),
    )?;
    Ok(GitHubCopilotAuth {
        access_token,
        refresh_token: auth.refresh_token.clone(),
        expires,
        enterprise_domain: auth.enterprise_domain.clone(),
    })
}

fn read_or_refresh_github_copilot_auth(
    agent: &ureq::Agent,
    rejected: Option<&GitHubCopilotAuth>,
) -> Result<GitHubCopilotAuth, RuntimeError> {
    let path = github_copilot_auth_path();
    let _lock = AuthStoreLock::acquire(&path)?;
    let mut data = read_github_copilot_auth_json(&path)?;
    let auth = parse_github_copilot_auth(&data).ok_or_else(|| {
        RuntimeError::new(
            "provider_auth_missing",
            RuntimeErrorCategory::Provider,
            format!(
                "No GitHub Copilot OAuth credential named `{GITHUB_COPILOT_PROVIDER_ID}` found in {}. Run `/login subscription copilot` first.",
                path.display()
            ),
        )
    })?;
    if rejected.is_some_and(|prior| {
        prior.refresh_token != auth.refresh_token
            || prior.enterprise_domain != auth.enterprise_domain
    }) {
        return Err(RuntimeError::new(
            "provider_account_changed",
            RuntimeErrorCategory::Provider,
            "GitHub Copilot account changed. Please resubmit the request.",
        ));
    }
    if rejected.is_none_or(|prior| prior.access_token != auth.access_token)
        && auth.expires > now_millis_i64().saturating_add(60_000)
    {
        return Ok(auth);
    }
    let refreshed = refresh_github_copilot_auth(agent, &auth)?;
    let credential = &mut data[GITHUB_COPILOT_PROVIDER_ID];
    credential["access"] = json!(refreshed.access_token);
    credential["expires"] = json!(refreshed.expires);
    write_auth_store(&path, &data)?;
    Ok(refreshed)
}

pub(super) fn github_copilot_initiator(messages: &[Value]) -> &'static str {
    if messages
        .last()
        .is_some_and(|message| message["role"] != "user")
    {
        "agent"
    } else {
        "user"
    }
}

pub fn github_copilot_auth_present_at(path: &Path) -> bool {
    matches!(github_copilot_host_at(path), Ok(Some(_)))
}

pub fn github_copilot_host_at(path: &Path) -> Result<Option<String>, String> {
    if !path
        .try_exists()
        .map_err(|_| "Cannot check the GitHub Copilot sign-in store.")?
    {
        return Ok(None);
    }
    let raw = read_github_copilot_auth_json(path).map_err(|e| e.message)?;
    if raw[GITHUB_COPILOT_PROVIDER_ID]["type"] != "oauth" {
        return Ok(None);
    }
    let auth = parse_github_copilot_auth(&raw).ok_or(
        "The existing Copilot login is incomplete or has conflicting hosts. Choose a connection explicitly in /login copilot.",
    )?;
    Ok(Some(
        auth.enterprise_domain
            .unwrap_or_else(|| GITHUB_COPILOT_DEFAULT_DOMAIN.into()),
    ))
}

pub fn github_copilot_headers(request: ureq::Request) -> ureq::Request {
    request
        .set("User-Agent", concat!("OPPi/", env!("CARGO_PKG_VERSION")))
        .set(
            "Editor-Version",
            concat!("oppi/", env!("CARGO_PKG_VERSION")),
        )
        .set(
            "Editor-Plugin-Version",
            concat!("oppi/", env!("CARGO_PKG_VERSION")),
        )
        .set("Copilot-Integration-Id", "oppi")
}

fn copilot_path(id: &str) -> &'static str {
    match DirectModelProviderKind::GitHubCopilot
        .catalog_model(id)
        .map(|m| m.api)
    {
        Some(ModelApi::Messages) => "/v1/messages",
        Some(ModelApi::Responses) => "/responses",
        None if id.starts_with("gpt-5") || id.starts_with("gpt-6") => "/responses",
        _ => "/chat/completions",
    }
}

fn reflects_credential(label: &str, secrets: &[impl AsRef<str>]) -> bool {
    secrets.iter().any(|key| {
        let key = key.as_ref();
        !key.is_empty() && (label == key || key.len() >= 8 && label.contains(key))
    })
}

enum CopilotRequest<'a> {
    Turn(&'a [Value], &'a Value, &'a str),
    Models(&'a mut Vec<String>),
}

fn copilot_send(
    agent: &ureq::Agent,
    login: &accounts::LoginPin,
    source: &AuthSource,
    base_url: Option<&str>,
    path: &str,
    request: CopilotRequest<'_>,
) -> Result<(String, Result<ureq::Response, ureq::Error>), RuntimeError> {
    let (turn, mut catalog_keys) = match request {
        CopilotRequest::Turn(messages, body, session) => (Some((messages, body, session)), None),
        CopilotRequest::Models(keys) => (None, Some(keys)),
    };
    let mut send = |base: &str, key: &str| {
        if let Some(keys) = catalog_keys.as_mut() {
            keys.push(key.to_owned());
        }
        #[cfg(test)]
        let base = if base_url.is_none() {
            accounts::fixture_url(base)
        } else {
            base.to_string()
        };
        #[cfg(test)]
        let base = base.as_str();
        let base = if path == "/v1/messages" {
            base.strip_suffix("/v1").unwrap_or(base)
        } else {
            base
        };
        let endpoint = format!("{base}{path}");
        let http = github_copilot_headers(
            agent.request(if turn.is_some() { "POST" } else { "GET" }, &endpoint),
        )
        .set("authorization", &format!("Bearer {key}"));
        let response = if let Some((messages, body, session)) = turn {
            let http = if path == "/v1/messages" {
                http.set("anthropic-version", "2023-06-01")
            } else {
                http
            };
            let http = if !session.is_empty()
                && session.len() <= 128
                && session.bytes().all(|b| b.is_ascii_graphic())
            {
                http.set("X-Client-Session-Id", session)
            } else {
                http
            };
            http.set("content-type", "application/json")
                .set(
                    "accept",
                    if body["stream"] == true {
                        "text/event-stream"
                    } else {
                        "application/json"
                    },
                )
                .set("X-Initiator", github_copilot_initiator(messages))
                .set("Openai-Intent", "conversation-edits")
                .send_json(body)
        } else {
            http.set("accept", "application/json")
                .set("X-GitHub-Api-Version", "2026-06-01")
                .call()
        };
        (endpoint, response)
    };
    if source.is_environment() {
        let mut request = |auth: &GitHubCopilotAuth| -> Result<_, RuntimeError> {
            if turn.is_none()
                && base_url.is_none()
                && auth.enterprise_domain.is_none()
                && !auth.access_token.contains("proxy-ep=")
            {
                return Err(RuntimeError::new(
                    "provider_endpoint_invalid",
                    RuntimeErrorCategory::Provider,
                    "No Copilot account endpoint.",
                ));
            }
            Ok(send(
                &github_copilot_base_url(auth, base_url)?,
                &auth.access_token,
            ))
        };
        let auth = read_or_refresh_github_copilot_auth(agent, None)?;
        login
            .check(&auth.refresh_token)
            .map_err(accounts::auth_error)?;
        let result = request(&auth)?;
        if base_url.is_none() && matches!(result.1, Err(ureq::Error::Status(401, _))) {
            return request(&read_or_refresh_github_copilot_auth(agent, Some(&auth))?);
        }
        return Ok(result);
    }
    if base_url.is_some() {
        return Err(RuntimeError::new(
            "provider_endpoint_invalid",
            RuntimeErrorCategory::Provider,
            "Copilot tokens require the GitHub endpoint.",
        ));
    }
    let enterprise = match source {
        AuthSource::Account(name) => accounts::copilot_enterprise(name, None)
            .map_err(accounts::auth_error)?
            .map(|host| (name, host)),
        _ => None,
    };
    let token = |rejected: Option<&str>| {
        match &enterprise {
            Some((name, host)) => accounts::enterprise_gateway(agent, name, host, rejected, login),
            None => accounts::resolve(
                DirectModelProviderKind::GitHubCopilot,
                source,
                rejected,
                login,
            ),
        }
        .map_err(accounts::auth_error)
    };
    let base = match &enterprise {
        Some((_, host)) => format!("https://copilot-api.{host}"),
        None => "https://api.githubcopilot.com".into(),
    };
    let key = token(None)?;
    let result = send(&base, &key);
    if matches!(source, AuthSource::Account(_))
        && matches!(result.1, Err(ureq::Error::Status(401, _)))
    {
        return Ok(send(&base, &token(Some(&key))?));
    }
    Ok(result)
}

pub fn github_copilot_models(
    base_url: Option<&str>,
    source: &AuthSource,
    timeout: Duration,
) -> Result<Vec<ModelRef>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(timeout)
        .redirects(0)
        .build();
    let mut keys = Vec::new();
    let (_, response) = copilot_send(
        &agent,
        &Default::default(),
        source,
        base_url,
        "/models",
        CopilotRequest::Models(&mut keys),
    )
    .map_err(|e| e.message)?;
    let allowed = |s: &str| oppi_protocol::safe_model_label(s) && !reflects_credential(s, &keys);
    let response = response.map_err(|error| match error {
        ureq::Error::Status(status, _) => format!("HTTP {status}"),
        _ => "connection failed".to_string(),
    })?;
    if response.status() != 200 {
        return Err("Expected a direct GitHub model list.".into());
    }
    let payload: Value = serde_json::from_reader(response.into_reader().take(4 * 1024 * 1024))
        .map_err(|_| "invalid catalog response".to_string())?;
    let mut models = Vec::new();
    let mut seen = BTreeSet::new();
    let entries = payload["data"].as_array().ok_or("missing catalog")?;
    let entries = &entries[..entries.len().min(4096)];
    let has_picker = entries.iter().any(|e| {
        e["model_picker_enabled"] == true
            && e["policy"]["state"] != "disabled"
            && e["capabilities"]["supports"]["tool_calls"] != false
    });
    for entry in entries {
        let Some(id) = entry["id"].as_str() else {
            continue;
        };
        let path = copilot_path(id);
        if !allowed(id)
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || (entry["model_picker_enabled"] == false
                && (has_picker || entry["policy"]["state"] != "enabled"))
            || entry["policy"]["state"] == "disabled"
            || entry["capabilities"]["supports"]["tool_calls"] == false
            || entry["capabilities"]["type"]
                .as_str()
                .is_some_and(|t| t != "chat")
            || entry["supported_endpoints"]
                .as_array()
                .is_some_and(|routes| !routes.iter().any(|r| r == path))
            || !seen.insert(id)
        {
            continue;
        }
        models.push(ModelRef {
            id: id.into(),
            provider: GITHUB_COPILOT_PROVIDER_ID.into(),
            display_name: entry["name"]
                .as_str()
                .filter(|s| allowed(s))
                .unwrap_or(id)
                .to_string(),
            context_window: entry["capabilities"]["limits"]["max_context_window_tokens"]
                .as_u64()
                .filter(|n| *n > 0),
            role: None,
        });
    }
    if models.is_empty() {
        return Err("no compatible models".into());
    }
    models.sort_by_key(|m| m.id != GITHUB_COPILOT_MODEL_CATALOG[0]);
    Ok(models)
}

fn provider_http_response(
    config: &DirectModelProviderConfig,
    result: Result<ureq::Response, ureq::Error>,
) -> Result<ureq::Response, RuntimeError> {
    let kind = config.kind;
    let name = match kind {
        DirectModelProviderKind::OpenAiCodex => "Codex subscription provider",
        DirectModelProviderKind::GitHubCopilot => "GitHub Copilot",
        DirectModelProviderKind::Google => "Gemini API",
        DirectModelProviderKind::Kiro => "Kiro CLI",
        DirectModelProviderKind::Catalog(p) => &p.spec().name,
        DirectModelProviderKind::OpenAiCompatible => "direct provider",
    };
    if let Ok(r) = &result
        && !(200..300).contains(&r.status())
    {
        return Err(RuntimeError::new(
            "provider_http_error",
            RuntimeErrorCategory::Provider,
            format!(
                "{name} returned HTTP {}. Redirects are disabled.",
                r.status()
            ),
        ));
    }
    result.map_err(|error| match error {
        ureq::Error::Status(status, response) if matches!(kind,DirectModelProviderKind::Catalog(_)) => {
            let request_id=response.header("x-request-id").filter(|s|s.starts_with("req_") && (12..=80).contains(&s.len())
                && s.bytes().all(|c|c.is_ascii_alphanumeric() || c==b'_')).map(|s|format!(" Request {s}.")).unwrap_or_default();
            let code:Value=serde_json::from_reader(response.into_reader().take(16384)).unwrap_or_default();
            let hint=plan_error(&code).unwrap_or(match status {
                401 | 403 if config.auth_source.is_cloud()=>"Check the selected workload identity, billing project and model permissions.",
                401 | 403 if config.auth_source==AuthSource::Token=>"Renew the access token with its issuer. Check the token variable in /login.",
                401 | 403 if matches!(config.auth_source,AuthSource::Account(_))=>"Check this account’s permissions and model access. Reconnect this profile in /login.",
                401 | 403 => "Check the API key, selected plan and model access with /provider validate.",
                402 => "Check your provider balance and billing settings.",
                404 => "Check model availability with /model.",
                429 => "Check your quota or wait before retrying.",
                _ => "Check provider availability or choose another model with /model.",
            });
            RuntimeError::new("provider_http_error", RuntimeErrorCategory::Provider,format!("{name} HTTP {status}. {hint}{request_id}"))
        }
        ureq::Error::Status(401, _) if kind == DirectModelProviderKind::OpenAiCodex => codex_login_rejected(),
        ureq::Error::Status(401 | 403, _) if kind == DirectModelProviderKind::Google => RuntimeError::new(
            "provider_auth_rejected",
            RuntimeErrorCategory::Provider,
            match &config.auth_source {
                AuthSource::Account(_)|AuthSource::Cloud|AuthSource::CloudProfile(_)=>"Gemini denied access. Check your Google Cloud billing project, permissions and model access with /login.",
                _=>"Gemini denied access. Check your API key and model access in Google AI Studio.",
            },
        ),
        ureq::Error::Status(401, _) if kind == DirectModelProviderKind::GitHubCopilot => RuntimeError::new(
            "provider_auth_rejected",
            RuntimeErrorCategory::Provider,
            match &config.auth_source{
                AuthSource::Account(profile)=>format!("GitHub Copilot rejected this account. Run /login account github-copilot {profile} --force."),
                AuthSource::KeyProfile(name)=>format!("Check Copilot Requests permission and replace this token with /login key github-copilot --name {name}."),
                AuthSource::SavedKey=>"Check Copilot Requests permission and replace the token with /login key github-copilot.".into(),
                AuthSource::Token=>"Check COPILOT_GITHUB_TOKEN and Copilot Requests permission.".into(),
                _=>"GitHub Copilot rejected this sign-in. Reconnect with /login subscription copilot --force.".into(),
            },
        ),
        ureq::Error::Status(403, _) if kind == DirectModelProviderKind::GitHubCopilot => RuntimeError::new(
            "provider_http_error",
            RuntimeErrorCategory::Provider,
            "GitHub Copilot denied access (403). Check your plan and organization settings or choose another model with /model.",
        ),
        ureq::Error::Status(status, _) => {
            RuntimeError::new(
                "provider_http_error",
                RuntimeErrorCategory::Provider,
                format!("{name} HTTP request failed with status {status}"),
            )
        }
        _ => RuntimeError::new(
            "provider_transport_error",
            RuntimeErrorCategory::Provider,
            format!("{name} connection failed. Check your network and try again."),
        ),
    })
}

fn plan_error(value: &Value) -> Option<&'static str> {
    Some(
        match value["error"]["code"]
            .as_str()
            .or_else(|| value["code"].as_str())?
        {
            "subscription_sharing_user_not_eligible" => {
                "ChatGPT plan usage is unavailable for this account or workspace."
            }
            "subscription_sharing_usage_limit_exceeded" => {
                "ChatGPT plan usage is limited for this app. Check https://chatgpt.com/settings/usage."
            }
            "subscription_sharing_usage_unavailable" => {
                "ChatGPT usage could not be checked. Try again later."
            }
            "subscription_sharing_unsupported_capability" => {
                "This model or feature is unavailable on the selected ChatGPT plan. Check /model."
            }
            "subscription_sharing_route_not_supported" => {
                "This endpoint is unavailable to the ChatGPT plan."
            }
            "subscription_sharing_invalid_user" => {
                "ChatGPT could not verify this profile. Check your selected account in /login."
            }
            "chatpass_v2_scope_not_authorized" | "chatpass_v2_invalid_authorization_context" => {
                "This ChatGPT connection lacks permission for this operation. Review its grant in /login."
            }
            "subscription_sharing_user_unavailable" => {
                "ChatGPT could not check this workspace. Try again later."
            }
            _ => return None,
        },
    )
}

#[derive(Clone)]
pub struct CodexAuth {
    pub(super) access_token: String,
    pub(super) refresh_token: String,
    pub expires: i64,
    pub(super) account_id: String,
}

impl CodexAuth {
    pub fn allows_model_label(&self, label: &str) -> bool {
        oppi_protocol::safe_model_label(label)
            && !reflects_credential(
                label,
                &[&self.access_token, &self.refresh_token, &self.account_id],
            )
    }

    pub fn authorize(&self, http: ureq::Request) -> ureq::Request {
        http.set("authorization", &format!("Bearer {}", self.access_token))
            .set("chatgpt-account-id", &self.account_id)
            .set("originator", "oppi")
    }
}

/// A model chosen for a main turn may also be reused by background helpers.
/// Never let those inherit an interactive priority tier or an open-ended task.
pub(super) fn clear_interactive_modes(config: &mut DirectModelProviderConfig) {
    config.fast_mode = false;
    config.persistent_deadline_ms = None;
    if config.reasoning_effort.as_deref() == Some("persistent") {
        config.reasoning_effort = None;
    }
}

const PERSISTENT_PROMPT: &str =
    include_str!("../../../../systemprompts/main/oppi-native-persistent.md");
const MAX_PERSISTENT_MS: u64 = 24 * 60 * 60 * 1_000;

pub(super) struct OpenAiResponsesModelProvider {
    login: accounts::LoginPin,
    bridge_scope: Option<std::sync::Weak<str>>,
    pub(super) config: DirectModelProviderConfig,
    pub(super) agent: ureq::Agent,
    pub(super) messages: Vec<Value>,
    pub(super) tools: BTreeMap<String, ToolDefinition>,
}

impl OpenAiResponsesModelProvider {
    pub(super) fn new(config: DirectModelProviderConfig, tools: Vec<ToolDefinition>) -> Self {
        Self::with_messages(config, tools, Vec::new())
    }

    fn from_resume_state(state: DirectProviderResumeState, tools: Vec<ToolDefinition>) -> Self {
        let mut provider = Self::with_messages(state.config, tools, state.messages);
        provider.login = state.login;
        provider
    }

    fn with_messages(
        mut config: DirectModelProviderConfig,
        tools: Vec<ToolDefinition>,
        messages: Vec<Value>,
    ) -> Self {
        let mut agent = ureq::AgentBuilder::new().redirects(0);
        if config.reasoning_effort.as_deref() == Some("persistent") {
            let latest = now_millis().saturating_add(MAX_PERSISTENT_MS);
            config.persistent_deadline_ms =
                Some(config.persistent_deadline_ms.unwrap_or(latest).min(latest));
            agent = agent
                .timeout_connect(Duration::from_secs(30))
                .timeout_read(Duration::from_secs(180))
                .timeout_write(Duration::from_secs(30));
        } else {
            config.persistent_deadline_ms = None;
            agent = agent.timeout(Duration::from_secs(120));
        }
        Self {
            login: Default::default(),
            bridge_scope: None,
            config,
            agent: agent.build(),
            messages,
            tools: tools
                .into_iter()
                .map(|definition| (openai_tool_name(&definition), definition))
                .collect(),
        }
    }

    fn auth(&self) -> Result<CodexAuth, RuntimeError> {
        read_or_refresh_codex_auth(&self.agent)
    }

    fn seed_messages(&mut self, request: &ModelRequest) {
        if !self.messages.is_empty() {
            return;
        }
        for message in &request.history {
            if message.content.trim().is_empty() {
                continue;
            }
            match &message.role {
                ProviderMessageRole::User => {
                    self.messages.push(codex_user_message(&message.content))
                }
                ProviderMessageRole::Assistant => self
                    .messages
                    .push(codex_assistant_message(&message.content)),
                ProviderMessageRole::System => {}
            }
        }
        let current_user_in_history = request.history.iter().any(|message| {
            message.role == ProviderMessageRole::User
                && message.turn_id.as_deref() == Some(request.turn_id.as_str())
        });
        if !current_user_in_history {
            self.messages.push(codex_user_message(&request.input));
        }
    }

    pub(super) fn request_body(&self, request: &ModelRequest) -> Value {
        let mut body = json!({
            "model": self.config.model,
            "store": false,
            "stream": true,
            "input": self.messages,
            "include": ["reasoning.encrypted_content"],
            "tool_choice": "auto",
            "parallel_tool_calls": true,
        });
        if self.config.kind != DirectModelProviderKind::OpenAiCodex {
            if let Some(max) = self.config.max_output_tokens {
                body["max_output_tokens"] = json!(max);
            }
        } else {
            body["text"] = json!({"verbosity":"low"});
        }
        if let Some(system) = self
            .config
            .system_prompt
            .as_ref()
            .filter(|value| !value.trim().is_empty())
        {
            body["instructions"] = json!(system);
        }
        if !self.tools.is_empty() {
            body["tools"] = Value::Array(
                self.tools
                    .iter()
                    .map(|(name, definition)| codex_tool_definition(name, definition))
                    .collect(),
            );
        }
        if let Some(temperature) = self.config.temperature {
            body["temperature"] = json!(temperature);
        }
        if self.config.fast_mode {
            body["service_tier"] = json!("priority");
        }
        if let Some(model) = self.config.kind.catalog_model(&self.config.model) {
            if model.levels == ["off"] {
                body.as_object_mut().unwrap().remove("include");
            } else if let Some(level) = catalog_api::effort(model, &self.config) {
                body["reasoning"] = json!({"effort": if level=="off" {"none"} else {level}});
            }
        } else if let Some(deadline) = self.config.persistent_deadline_ms {
            // The ChatGPT Codex endpoint uses disabled fixed effort and a client-managed
            // turn budget. This is separate from the public Responses API clock tool.
            body["reasoning"] = json!({"effort": "disabled", "summary": "auto"});
            let now = now_millis();
            let remaining = deadline.saturating_sub(now) / 1000;
            let system = self.config.system_prompt.as_deref().unwrap_or_default();
            body["instructions"] = json!(format!(
                "{system}\n\n{}\nTask deadline (Unix seconds, UTC) {}",
                PERSISTENT_PROMPT.trim(),
                deadline / 1000
            ));
            // Add one fresh reminder to the outgoing copy. Avoid accumulating stale
            // clock readings in history, tool replay or the transcript.
            if let Some(messages) = body["input"].as_array_mut() {
                messages.push(json!({
                    "role": "developer",
                    "content": [{"type":"input_text", "text":format!(
                        "Current time (Unix seconds, UTC) {}. Up to {remaining} seconds remain in this turn.", now / 1000
                    )}]
                }));
            }
        } else if let Some(reasoning_effort) = self
            .config
            .reasoning_effort
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "off")
        {
            body["reasoning"] = json!({
                "effort": reasoning_effort,
                "summary": "auto",
            });
        }
        if self.config.kind.id() != "perplexity" {
            body["prompt_cache_key"] = json!(request.thread_id);
        }
        if self.config.kind.id() == "openai"
            && matches!(self.config.auth_source, AuthSource::Account(_))
        {
            let fields = body.as_object_mut().unwrap();
            fields.remove("max_output_tokens");
            fields.remove("temperature");
            if let Some(tools) = fields.remove("tools") {
                fields
                    .get_mut("input")
                    .unwrap()
                    .as_array_mut()
                    .unwrap()
                    .insert(
                        0,
                        json!({"role":"developer","type":"additional_tools","tools":tools}),
                    );
            }
        }
        body
    }
}

impl ModelProvider for OpenAiResponsesModelProvider {
    fn request_scope(&mut self, project: &str) -> Option<Arc<str>> {
        request_scope(&self.config, &mut self.bridge_scope, project)
    }

    fn next_step(
        &mut self,
        request: &ModelRequest,
        updates: Option<&mpsc::SyncSender<String>>,
    ) -> Result<ModelProviderStep, RuntimeError> {
        if self
            .config
            .persistent_deadline_ms
            .is_some_and(|deadline| deadline <= now_millis())
        {
            return Err(RuntimeError::new(
                "persistent_deadline",
                RuntimeErrorCategory::Provider,
                "This Persistent turn reached its deadline. Start a new turn to continue.",
            ));
        }
        self.seed_messages(request);
        let body = self.request_body(request);
        let started = Instant::now();
        let (endpoint, response) = if self.config.kind == DirectModelProviderKind::GitHubCopilot {
            copilot_send(
                &self.agent,
                &self.login,
                &self.config.auth_source,
                self.config.base_url.as_deref(),
                "/responses",
                CopilotRequest::Turn(&self.messages, &body, &request.thread_id),
            )?
        } else if matches!(self.config.kind, DirectModelProviderKind::Catalog(_)) {
            catalog_api::send(
                &self.agent,
                &self.config,
                &self.login,
                &request.thread_id,
                &body,
                self.bridge_scope.as_ref(),
            )?
        } else {
            let endpoint = openai_codex_responses_endpoint(Some(&self.config))?;
            let auth = self.auth()?;
            self.login
                .check(&auth.account_id)
                .map_err(accounts::auth_error)?;
            let authorized_request = |auth: &CodexAuth| {
                let http = self.agent.post(&endpoint);
                let http = if let Some(deadline) = self.config.persistent_deadline_ms {
                    http.timeout(Duration::from_millis(
                        deadline.saturating_sub(now_millis()).max(1),
                    ))
                } else {
                    http
                };
                auth.authorize(http)
                    .set("User-Agent", &codex_user_agent())
                    .set("OpenAI-Beta", "responses=experimental")
                    .set("accept", "text/event-stream")
                    .set("content-type", "application/json")
                    .set("x-client-request-id", &request.turn_id)
                    .set("session_id", &request.thread_id)
            };
            let response = match authorized_request(&auth).send_json(&body) {
                Err(ureq::Error::Status(401, response))
                    if endpoint == format!("{OPENAI_CODEX_DEFAULT_BASE_URL}/codex/responses") =>
                {
                    let error: Value = serde_json::from_reader(response.into_reader().take(8192))
                        .unwrap_or_default();
                    if error["error"]["code"] != "token_expired" {
                        return Err(codex_login_rejected());
                    }
                    let renewed = codex_request_auth(&self.agent, Some(&auth))?;
                    authorized_request(&renewed).send_json(&body)
                }
                result => result,
            };
            (endpoint, response)
        };
        let response = provider_http_response(&self.config, response)?;
        let status = response.status();
        let quota = rate_limits(self.config.kind.id(), &response);
        let (step, output_items, chunk_count, known_token_usage) = parse_openai_codex_stream(
            BufReader::new(response.into_reader()),
            &self.tools,
            updates,
        )?;
        let preserve_text = !output_items
            .iter()
            .any(|item| matches!(item["type"].as_str(), Some("message" | "function_call")));
        self.messages.extend(output_items);
        if preserve_text {
            let text = step.assistant_deltas.join("");
            if !text.trim().is_empty() {
                self.messages.push(codex_assistant_message(&text));
            }
        }
        let mut diagnostics = vec![provider_diagnostic(
            &self.config,
            &endpoint,
            status,
            started.elapsed(),
            true,
            chunk_count,
            step.tool_calls.len(),
            request.history.len(),
            known_token_usage,
        )];
        diagnostics[0].metadata.extend(quota);
        let known_token_delta = known_token_usage
            .and_then(ProviderTokenUsage::total)
            .unwrap_or(0);
        Ok(ModelProviderStep {
            step,
            diagnostics,
            known_token_delta,
        })
    }

    fn observe_tool_result(
        &mut self,
        call: &ToolCall,
        result: &ToolResult,
    ) -> Result<(), RuntimeError> {
        let call_id = call.id.split('|').next().unwrap_or(call.id.as_str());
        self.messages.push(json!({
            "type": "function_call_output",
            "call_id": call_id,
            "output": openai_tool_result_content(result),
        }));
        Ok(())
    }

    fn snapshot(&self) -> Option<DirectProviderResumeState> {
        Some(DirectProviderResumeState {
            login: self.login.clone(),
            subscription_agent: None,
            config: self.config.clone(),
            messages: self.messages.clone(),
            completed_model_steps: None,
            remaining_tool_calls: Vec::new(),
        })
    }

    fn direct_config(&self) -> Option<DirectModelProviderConfig> {
        Some(self.config.clone())
    }
}

fn user_home_dir_for_auth() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

pub(super) fn default_oppi_agent_dir() -> PathBuf {
    std::env::var_os("OPPI_AGENT_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("PI_CODING_AGENT_DIR")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| {
            user_home_dir_for_auth()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".oppi")
                .join("agent")
        })
}

pub fn codex_auth_path() -> PathBuf {
    legacy_auth_path("OPPI_OPENAI_CODEX_AUTH_PATH")
}

pub fn codex_auth_lock_path(path: &Path) -> PathBuf {
    let mut lock_path = path.as_os_str().to_os_string();
    lock_path.push(".lock");
    PathBuf::from(lock_path)
}

#[derive(Debug)]
pub struct AuthStoreLock {
    pub(super) path: PathBuf,
}

impl AuthStoreLock {
    pub fn acquire(auth_path: &Path) -> Result<Self, RuntimeError> {
        if let Some(parent) = auth_path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                RuntimeError::new(
                    "provider_auth_lock_failed",
                    RuntimeErrorCategory::Provider,
                    format!("Could not create auth dir {}: {error}", parent.display()),
                )
            })?;
        }
        let lock_path = codex_auth_lock_path(auth_path);
        let mut delay = Duration::from_millis(100);
        for attempt in 0..10 {
            match fs::create_dir(&lock_path) {
                Ok(()) => return Ok(Self { path: lock_path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    if codex_auth_lock_is_stale(&lock_path) {
                        let _ = remove_codex_auth_lock_path(&lock_path);
                        continue;
                    }
                    if attempt == 9 {
                        return Err(RuntimeError::new(
                            "provider_auth_lock_failed",
                            RuntimeErrorCategory::Provider,
                            format!(
                                "Could not acquire Pi-compatible auth lock {}. Another OPPi/Pi process may be refreshing credentials.",
                                lock_path.display()
                            ),
                        ));
                    }
                    std::thread::sleep(delay);
                    delay = (delay * 2).min(Duration::from_secs(2));
                }
                Err(error) => {
                    return Err(RuntimeError::new(
                        "provider_auth_lock_failed",
                        RuntimeErrorCategory::Provider,
                        format!(
                            "Could not acquire auth lock {}: {error}",
                            lock_path.display()
                        ),
                    ));
                }
            }
        }
        Err(RuntimeError::new(
            "provider_auth_lock_failed",
            RuntimeErrorCategory::Provider,
            format!("Could not acquire auth lock {}", lock_path.display()),
        ))
    }
}

impl Drop for AuthStoreLock {
    fn drop(&mut self) {
        let _ = remove_codex_auth_lock_path(&self.path);
    }
}

fn codex_auth_lock_is_stale(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|elapsed| elapsed > Duration::from_secs(30))
}

fn remove_codex_auth_lock_path(path: &Path) -> std::io::Result<()> {
    fs::remove_dir(path).or_else(|dir_error| {
        if path.is_file() {
            fs::remove_file(path)
        } else {
            Err(dir_error)
        }
    })
}

pub(super) fn now_millis_i64() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

pub(super) fn parse_codex_auth(raw: &Value) -> Option<CodexAuth> {
    let credential = raw.get(OPENAI_CODEX_PROVIDER_ID)?;
    if credential.get("type").and_then(Value::as_str) != Some("oauth") {
        return None;
    }
    Some(CodexAuth {
        access_token: credential
            .get("access")?
            .as_str()
            .filter(|s| accounts::key_valid(s))?
            .to_owned(),
        refresh_token: credential
            .get("refresh")?
            .as_str()
            .filter(|s| accounts::key_valid(s))?
            .to_owned(),
        expires: credential.get("expires")?.as_i64()?,
        account_id: credential
            .get("accountId")?
            .as_str()
            .filter(|s| accounts::key_valid(s))?
            .to_owned(),
    })
}

pub(super) fn read_codex_auth_json(path: &Path) -> Result<Value, RuntimeError> {
    let raw = fs::read_to_string(path).map_err(|error| {
        RuntimeError::new(
            "provider_auth_missing",
            RuntimeErrorCategory::Provider,
            format!(
                "No ChatGPT/Codex OAuth credentials found at {} ({error}). Run `/login subscription codex` first.",
                path.display()
            ),
        )
    })?;
    serde_json::from_str(&raw).map_err(|error| {
        RuntimeError::new(
            "provider_auth_invalid",
            RuntimeErrorCategory::Provider,
            format!(
                "Codex auth store {} is invalid JSON: {error}",
                path.display()
            ),
        )
    })
}

pub fn write_auth_store(path: &Path, data: &Value) -> Result<(), RuntimeError> {
    let save = || -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let mut dir = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                dir.mode(0o700);
            }
            dir.recursive(true).create(parent)?;
        }
        if path.is_symlink() {
            return Err(std::io::Error::other(
                "Refusing to overwrite a linked auth store",
            ));
        }
        let mut bytes = serde_json::to_vec_pretty(data)?;
        bytes.push(b'\n');
        #[cfg(unix)]
        return replace_private(path, &bytes);
        // Keep the existing Windows file's ACL when updating it.
        #[cfg(not(unix))]
        fs::write(path, bytes)
    };
    save().map_err(|error| {
        RuntimeError::new(
            "provider_auth_write_failed",
            RuntimeErrorCategory::Provider,
            format!("Could not write auth store {}: {error}", path.display()),
        )
    })
}

fn form_url_encode(input: &str) -> String {
    input
        .bytes()
        .flat_map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                vec![byte as char]
            }
            b' ' => vec!['+'],
            _ => format!("%{byte:02X}").chars().collect::<Vec<_>>(),
        })
        .collect()
}

pub fn oauth_form(params: &[(&str, &str)]) -> String {
    params
        .iter()
        .map(|(key, value)| format!("{}={}", form_url_encode(key), form_url_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn codex_client_id(previous_access: Option<&str>) -> Result<String, String> {
    // Renew an existing grant only with its original client. New grants require an OPPi registration.
    if let Some(token) = previous_access
        && let Ok(claims) = codex_claims(token)
        && let Some(id) = claims["client_id"]
            .as_str()
            .or_else(|| claims["azp"].as_str())
        && accounts::key_valid(id)
    {
        return Ok(id.to_owned());
    }
    std::env::var("OPPI_CODEX_CLIENT_ID").ok().filter(|s|accounts::key_valid(s))
        .ok_or_else(||"New Codex authorization needs a client registered for OPPi. Use /login account openai for native ChatGPT plan sign-in.".to_owned())
}

fn codex_claims(access_token: &str) -> Result<Value, RuntimeError> {
    let payload = access_token.split('.').nth(1).ok_or_else(|| {
        RuntimeError::new(
            "provider_auth_invalid",
            RuntimeErrorCategory::Provider,
            "Codex OAuth access token is not a JWT".to_string(),
        )
    })?;
    let decoded = URL_SAFE_NO_PAD
        .decode(payload.as_bytes())
        .map_err(|error| {
            RuntimeError::new(
                "provider_auth_invalid",
                RuntimeErrorCategory::Provider,
                format!("Could not decode Codex OAuth access-token payload: {error}"),
            )
        })?;
    let value = serde_json::from_slice::<Value>(&decoded).map_err(|error| {
        RuntimeError::new(
            "provider_auth_invalid",
            RuntimeErrorCategory::Provider,
            format!("Could not parse Codex OAuth access-token payload: {error}"),
        )
    })?;
    Ok(value)
}

pub fn codex_account_id_from_access_token(access_token: &str) -> Result<String, RuntimeError> {
    let value = codex_claims(access_token)?;
    value
        .get("https://api.openai.com/auth")
        .and_then(|auth| auth.get("chatgpt_account_id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            RuntimeError::new(
                "provider_auth_invalid",
                RuntimeErrorCategory::Provider,
                "Codex OAuth access token did not include a ChatGPT account id".to_string(),
            )
        })
}

fn refresh_codex_auth(agent: &ureq::Agent, auth: &CodexAuth) -> Result<CodexAuth, RuntimeError> {
    let client = codex_client_id(Some(&auth.access_token)).map_err(|e| {
        RuntimeError::new("provider_auth_missing", RuntimeErrorCategory::Provider, e)
    })?;
    let body = oauth_form(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", &auth.refresh_token),
        ("client_id", &client),
    ]);
    let url = OPENAI_CODEX_TOKEN_URL;
    #[cfg(test)]
    let url = accounts::fixture_url(url);
    #[cfg(test)]
    let url = url.as_str();
    let response = agent
        .post(url)
        .set("content-type", "application/x-www-form-urlencoded")
        .send_string(&body)
        .map_err(|error| match error {
            ureq::Error::Status(status, _) => RuntimeError::new(
                "provider_auth_refresh_failed",
                RuntimeErrorCategory::Provider,
                format!("Codex OAuth refresh failed with HTTP status {status}. Use /login subscription codex --force to reconnect."),
            ),
            _ => RuntimeError::new(
                "provider_auth_refresh_failed",
                RuntimeErrorCategory::Provider,
                "Codex OAuth refresh failed. Check your connection.",
            ),
        })?;
    let value = accounts::sign_in_json(response).map_err(|e| {
        RuntimeError::new(
            "provider_auth_refresh_failed",
            RuntimeErrorCategory::Provider,
            e,
        )
    })?;
    let access = value
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|value| accounts::key_valid(value))
        .ok_or_else(|| {
            RuntimeError::new(
                "provider_auth_refresh_failed",
                RuntimeErrorCategory::Provider,
                "Codex OAuth refresh did not return an access token".to_string(),
            )
        })?;
    let refresh = value
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|value| accounts::key_valid(value))
        .ok_or_else(|| {
            RuntimeError::new(
                "provider_auth_refresh_failed",
                RuntimeErrorCategory::Provider,
                "Codex OAuth refresh did not return a refresh token".to_string(),
            )
        })?;
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            RuntimeError::new(
                "provider_auth_refresh_failed",
                RuntimeErrorCategory::Provider,
                "Codex OAuth refresh did not return expires_in".to_string(),
            )
        })?;
    Ok(CodexAuth {
        access_token: access.to_string(),
        refresh_token: refresh.to_string(),
        expires: now_millis_i64().saturating_add(expires_in.saturating_mul(1000)),
        account_id: codex_account_id_from_access_token(access)?,
    })
}

fn codex_login_rejected() -> RuntimeError {
    RuntimeError::new(
        "provider_auth_refresh_failed",
        RuntimeErrorCategory::Provider,
        "ChatGPT rejected the saved login. Use /login subscription codex --force to reconnect.",
    )
}

pub(super) fn read_or_refresh_codex_auth(agent: &ureq::Agent) -> Result<CodexAuth, RuntimeError> {
    codex_request_auth(agent, None)
}

pub fn read_codex_auth_at(path: &Path) -> Result<CodexAuth, RuntimeError> {
    parse_codex_auth(&read_codex_auth_json(path)?).ok_or_else(|| missing_codex_auth(path))
}

fn missing_codex_auth(path: &Path) -> RuntimeError {
    RuntimeError::new(
        "provider_auth_missing",
        RuntimeErrorCategory::Provider,
        format!(
            "No ChatGPT/Codex OAuth credential named `{OPENAI_CODEX_PROVIDER_ID}` found in {}. Run `/login subscription codex` first.",
            path.display()
        ),
    )
}

pub fn codex_request_auth(
    agent: &ureq::Agent,
    rejected: Option<&CodexAuth>,
) -> Result<CodexAuth, RuntimeError> {
    let path = codex_auth_path();
    let auth = read_codex_auth_at(&path)?;
    if rejected.is_none() && auth.expires > now_millis_i64().saturating_add(60_000) {
        return Ok(auth);
    }
    let _lock = AuthStoreLock::acquire(&path)?;
    let mut data = read_codex_auth_json(&path)?;
    let previous_id = &auth.account_id;
    let auth = parse_codex_auth(&data).ok_or_else(|| missing_codex_auth(&path))?;
    if *previous_id != auth.account_id
        || rejected.is_some_and(|prior| prior.account_id != auth.account_id)
    {
        return Err(RuntimeError::new(
            "provider_account_changed",
            RuntimeErrorCategory::Provider,
            "ChatGPT account changed. Please resubmit the request.",
        ));
    }
    if rejected.is_none_or(|prior| prior.access_token != auth.access_token)
        && auth.expires > now_millis_i64().saturating_add(60_000)
    {
        return Ok(auth);
    }
    let refreshed = refresh_codex_auth(agent, &auth)?;
    if refreshed.account_id != auth.account_id {
        return Err(codex_login_rejected());
    }
    let credential = &mut data[OPENAI_CODEX_PROVIDER_ID];
    credential["access"] = json!(refreshed.access_token);
    credential["refresh"] = json!(refreshed.refresh_token);
    credential["expires"] = json!(refreshed.expires);
    write_auth_store(&path, &data)?;
    Ok(refreshed)
}

pub(super) fn codex_user_agent() -> String {
    format!(
        "oppi ({} {}; {})",
        std::env::consts::OS,
        std::env::consts::FAMILY,
        std::env::consts::ARCH
    )
}

pub(super) fn codex_user_message(text: &str) -> Value {
    json!({
        "role": "user",
        "content": [{ "type": "input_text", "text": text }],
    })
}

fn codex_assistant_message(text: &str) -> Value {
    json!({
        "type": "message",
        "role": "assistant",
        "content": [{ "type": "output_text", "text": text, "annotations": [] }],
        "status": "completed",
    })
}

pub(super) fn codex_tool_definition(name: &str, definition: &ToolDefinition) -> Value {
    json!({
        "type": "function",
        "name": name,
        "description": definition.description.clone().unwrap_or_else(|| format!("OPPi tool {}", definition.name)),
        "parameters": provider_tool_parameters(definition),
        "strict": false,
    })
}

fn codex_item_text(item: &Value) -> String {
    item.get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .or_else(|| part.get("content").and_then(Value::as_str))
                })
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

fn codex_function_call_to_openai_raw(item: &Value) -> Option<Value> {
    if item.get("type").and_then(Value::as_str) != Some("function_call") {
        return None;
    }
    let call_id = item
        .get("call_id")
        .and_then(Value::as_str)
        .or_else(|| item.get("callId").and_then(Value::as_str))
        .or_else(|| item.get("id").and_then(Value::as_str))?
        .to_string();
    let item_id = item
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let id = item_id
        .filter(|value| *value != call_id)
        .map(|value| format!("{call_id}|{value}"))
        .unwrap_or_else(|| call_id.clone());
    let name = item.get("name").and_then(Value::as_str)?.to_string();
    let arguments = match item.get("arguments") {
        Some(Value::String(raw)) => raw.clone(),
        Some(value) => value.to_string(),
        None => "{}".to_string(),
    };
    Some(json!({
        "id": id,
        "type": "function",
        "function": {
            "name": name,
            "arguments": arguments,
        }
    }))
}

#[derive(Debug, Default)]
struct PartialCodexFunctionCall {
    pub(super) item_id: Option<String>,
    pub(super) call_id: Option<String>,
    pub(super) name: Option<String>,
    pub(super) arguments: String,
}

impl PartialCodexFunctionCall {
    fn to_item(&self) -> Option<Value> {
        Some(json!({
            "type": "function_call",
            "id": self.item_id.as_deref()?,
            "call_id": self.call_id.as_deref().or(self.item_id.as_deref())?,
            "name": self.name.as_deref()?,
            "arguments": self.arguments,
        }))
    }
}

fn push_codex_function_call(
    raw_tool_calls: &mut Vec<Value>,
    final_items: &mut Vec<Value>,
    seen_ids: &mut BTreeSet<String>,
    item: Value,
) {
    if let Some(raw) = codex_function_call_to_openai_raw(&item)
        && let Some(id) = raw.get("id").and_then(Value::as_str)
        && seen_ids.insert(item["call_id"].as_str().unwrap_or(id).to_string())
    {
        raw_tool_calls.push(raw);
        final_items.push(item);
    }
}

fn forward_delta(
    updates: Option<&mpsc::SyncSender<String>>,
    text: &str,
) -> Result<(), RuntimeError> {
    if let Some(updates) = updates
        && !text.is_empty()
    {
        updates.send(text.to_string()).map_err(|_| {
            RuntimeError::new(
                "provider_cancelled",
                RuntimeErrorCategory::Provider,
                "provider request cancelled",
            )
        })?;
    }
    Ok(())
}

fn incomplete_stream() -> RuntimeError {
    RuntimeError::new(
        "provider_stream_incomplete",
        RuntimeErrorCategory::Provider,
        "Provider stopped before completing the response. Retry the turn.",
    )
}

pub(super) fn parse_openai_codex_stream<R: BufRead>(
    mut reader: R,
    tools: &BTreeMap<String, ToolDefinition>,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<
    (
        ScriptedModelStep,
        Vec<Value>,
        usize,
        Option<ProviderTokenUsage>,
    ),
    RuntimeError,
> {
    let mut content_chunks = Vec::new();
    let mut completed_items = Vec::new();
    let mut final_items = Vec::new();
    let mut raw_tool_calls = Vec::new();
    let mut partial_calls: BTreeMap<String, PartialCodexFunctionCall> = BTreeMap::new();
    let mut seen_tool_ids = BTreeSet::new();
    let mut chunk_count = 0usize;
    let mut known_token_usage = None;
    let mut block = Vec::<String>::new();
    let mut line = String::new();

    loop {
        line.clear();
        let read = reader.read_line(&mut line).map_err(|error| {
            RuntimeError::new(
                "provider_stream_read_failed",
                RuntimeErrorCategory::Provider,
                format!("Responses API streaming read failed: {error}"),
            )
        })?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if read == 0 || trimmed.is_empty() {
            if !block.is_empty() {
                let data = block
                    .iter()
                    .filter_map(|entry| entry.strip_prefix("data:"))
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join("\n");
                block.clear();
                if data == "[DONE]" {
                    return Err(incomplete_stream());
                }
                if !data.is_empty() {
                    let event: Value = serde_json::from_str(&data).map_err(|error| {
                        RuntimeError::new(
                            "provider_stream_decode_failed",
                            RuntimeErrorCategory::Provider,
                            format!("Responses API returned invalid SSE JSON: {error}"),
                        )
                    })?;
                    chunk_count += 1;
                    if event.get("copilot_usage").is_some() {
                        known_token_usage = provider_usage(&event, known_token_usage);
                    }
                    let event_type = event
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    match event_type {
                        "response.output_text.delta" => {
                            if let Some(delta) = event.get("delta").and_then(Value::as_str) {
                                forward_delta(updates, delta)?;
                                content_chunks.push(delta.to_string());
                            }
                        }
                        "response.function_call_arguments.delta"
                        | "response.function_call_arguments.done" => {
                            let item_id = event
                                .get("item_id")
                                .or_else(|| event.get("itemId"))
                                .and_then(Value::as_str)
                                .unwrap_or("function_call")
                                .to_string();
                            let entry = partial_calls.entry(item_id.clone()).or_default();
                            entry.item_id.get_or_insert(item_id);
                            if let Some(full) = event["arguments"].as_str() {
                                entry.arguments = full.to_owned();
                            } else if let Some(delta) = event.get("delta").and_then(Value::as_str) {
                                entry.arguments.push_str(delta);
                            }
                        }
                        "response.output_item.added" => {
                            if let Some(item) = event.get("item")
                                && item.get("type").and_then(Value::as_str) == Some("function_call")
                            {
                                let item_id = item
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("function_call")
                                    .to_string();
                                let entry = partial_calls.entry(item_id.clone()).or_default();
                                entry.item_id.get_or_insert(item_id);
                                if let Some(call_id) = item.get("call_id").and_then(Value::as_str) {
                                    entry.call_id = Some(call_id.to_string());
                                }
                                if let Some(name) = item.get("name").and_then(Value::as_str) {
                                    entry.name = Some(name.to_string());
                                }
                            }
                        }
                        "response.output_item.done" => {
                            if let Some(item) = event.get("item") {
                                completed_items.push(item.clone());
                            }
                        }
                        "response.incomplete" => return Err(incomplete_stream()),
                        "response.completed" | "response.done" => {
                            if event["response"]["status"]
                                .as_str()
                                .is_some_and(|s| s != "completed")
                                || !event["response"]["error"].is_null()
                            {
                                return Err(incomplete_stream());
                            }
                            known_token_usage = provider_usage(&event, known_token_usage);
                            if let Some(items) = event
                                .get("response")
                                .and_then(|response| response.get("output"))
                                .and_then(Value::as_array)
                            {
                                // The terminal array is ordered. Some gateways send only item events.
                                if !items.is_empty() {
                                    completed_items.clone_from(items);
                                }
                            }
                            break;
                        }
                        "response.failed" | "error" => {
                            let message=plan_error(&event["response"]).or_else(||plan_error(&event))
                                .unwrap_or("The provider failed to complete the response. Check your connection, model and quota.");
                            return Err(RuntimeError::new(
                                "provider_response_failed",
                                RuntimeErrorCategory::Provider,
                                message,
                            ));
                        }
                        _ => {}
                    }
                }
            }
            if read == 0 {
                return Err(incomplete_stream());
            }
        } else {
            block.push(trimmed.to_string());
        }
    }

    for mut item in completed_items {
        match item["type"].as_str() {
            Some("message") => {
                let text = codex_item_text(&item);
                if !text.is_empty() && content_chunks.is_empty() {
                    forward_delta(updates, &text)?;
                    content_chunks.push(text);
                }
                final_items.push(item);
            }
            Some("reasoning") => {
                if let Some(opaque) = item["encrypted_content"].as_str().filter(|s| !s.is_empty()) {
                    let mut replay =
                        json!({"type":"reasoning","encrypted_content":opaque,"summary":[]});
                    if let Some(id) = item["id"].as_str().filter(|id| !id.is_empty()) {
                        replay["id"] = json!(id);
                    }
                    final_items.push(replay);
                }
            }
            Some("function_call") => {
                if let Some(id) = item["id"].as_str()
                    && let Some(partial) = partial_calls.remove(id)
                    && item["arguments"].as_str().is_none_or(str::is_empty)
                    && !item["arguments"].is_object()
                {
                    item["arguments"] = json!(partial.arguments);
                }
                push_codex_function_call(
                    &mut raw_tool_calls,
                    &mut final_items,
                    &mut seen_tool_ids,
                    item,
                );
            }
            _ => {}
        }
    }
    for partial in partial_calls.values() {
        if let Some(item) = partial.to_item() {
            push_codex_function_call(
                &mut raw_tool_calls,
                &mut final_items,
                &mut seen_tool_ids,
                item,
            );
        }
    }

    let content = content_chunks.concat();
    let mut message = json!({
        "role": "assistant",
        "content": if content.is_empty() { Value::Null } else { Value::String(content) },
    });
    if !raw_tool_calls.is_empty() {
        message["tool_calls"] = Value::Array(raw_tool_calls);
    }
    let mut step = parse_openai_compatible_message(&message, tools)?;
    step.assistant_deltas = content_chunks;
    Ok((step, final_items, chunk_count, known_token_usage))
}

pub(super) fn uses_responses(config: &DirectModelProviderConfig) -> bool {
    if config.auth_source.delegates_model(config.kind.id()) {
        return false;
    }
    config.kind == DirectModelProviderKind::OpenAiCodex
        || config
            .kind
            .catalog_model(&config.model)
            .is_some_and(|m| m.api == ModelApi::Responses)
        || (config.kind == DirectModelProviderKind::GitHubCopilot
            && copilot_path(&config.model) == "/responses")
}

pub(super) fn model_provider(
    config: Option<DirectModelProviderConfig>,
    model_steps: Vec<ScriptedModelStep>,
    tools: Vec<ToolDefinition>,
    resume_state: Option<DirectProviderResumeState>,
) -> Result<Box<dyn ModelProvider>, RuntimeError> {
    if let Some(options) = config
        .as_ref()
        .or_else(|| resume_state.as_ref().map(|s| &s.config))
    {
        accounts::validate_source(options.kind, &options.auth_source).map_err(|e| {
            RuntimeError::new(
                "invalid_provider_config",
                RuntimeErrorCategory::InvalidRequest,
                e,
            )
        })?;
        if !options.auth_source.is_environment()
            && (options.base_url.is_some() || options.api_key_env.is_some())
        {
            return Err(RuntimeError::new(
                "invalid_provider_config",
                RuntimeErrorCategory::InvalidRequest,
                "Saved credentials require a fixed provider destination and no key overrides.",
            ));
        }
        if options.auth_source.delegates_model(options.kind.id()) {
            bridge::validate(options)?;
        } else if matches!(options.kind, DirectModelProviderKind::Catalog(_)) {
            catalog_api::spec(options)?;
        }
    }
    if let Some(options) = config
        .as_ref()
        .or_else(|| resume_state.as_ref().map(|state| &state.config))
        && options.kind != DirectModelProviderKind::OpenAiCodex
        && (options.fast_mode || options.reasoning_effort.as_deref() == Some("persistent"))
    {
        return Err(RuntimeError::new(
            "unsupported_model_mode",
            RuntimeErrorCategory::InvalidRequest,
            "Fast and Persistent require a supported Codex account model.",
        ));
    }
    if (config.is_some() || resume_state.is_some()) && !model_steps.is_empty() {
        return Err(RuntimeError::new(
            "provider_and_scripted_steps_conflict",
            RuntimeErrorCategory::InvalidRequest,
            "modelProvider cannot be combined with scripted modelSteps",
        ));
    }
    match (resume_state, config) {
        (Some(mut state), config) => {
            if let Some(mut config) = config {
                if (state.subscription_agent.is_some()
                    && (config.model != state.config.model
                        || config.reasoning_effort != state.config.reasoning_effort))
                    || config.kind != state.config.kind
                    || config.auth_source != state.config.auth_source
                    || config.base_url != state.config.base_url
                    || config.api_key_env != state.config.api_key_env
                {
                    return Err(RuntimeError::new(
                        "provider_connection_changed",
                        RuntimeErrorCategory::InvalidRequest,
                        "Resume with the same provider and connection. Start a new turn to switch.",
                    ));
                }
                // A client may supply the provider again on resume. It cannot
                // extend a running Persistent turn by recreating its deadline.
                if config.reasoning_effort.as_deref() == Some("persistent")
                    && let Some(previous) = state.config.persistent_deadline_ms
                {
                    config.persistent_deadline_ms = Some(
                        config
                            .persistent_deadline_ms
                            .unwrap_or(previous)
                            .min(previous),
                    );
                }
                state.config = config;
            }
            if uses_responses(&state.config) {
                Ok(Box::new(OpenAiResponsesModelProvider::from_resume_state(
                    state, tools,
                )))
            } else {
                Ok(Box::new(OpenAiCompatibleModelProvider::from_resume_state(
                    state, tools,
                )))
            }
        }
        (None, Some(config)) if uses_responses(&config) => {
            Ok(Box::new(OpenAiResponsesModelProvider::new(config, tools)))
        }
        (None, Some(config)) => Ok(Box::new(OpenAiCompatibleModelProvider::new(config, tools))),
        (None, None) => Ok(Box::new(ScriptedModelProvider::new(model_steps))),
    }
}

fn provider_api_key_env_candidates(explicit: Option<&str>) -> Result<Vec<String>, RuntimeError> {
    if let Some(name) = explicit.map(str::trim).filter(|name| !name.is_empty()) {
        if provider_api_key_env_allowed(name) {
            return Ok(vec![name.to_string()]);
        }
        return Err(RuntimeError::new(
            "provider_api_key_env_not_allowed",
            RuntimeErrorCategory::Provider,
            format!(
                "direct provider apiKeyEnv is not allowed: {name}. Use OPPI_OPENAI_API_KEY, OPENAI_API_KEY, or an OPPI_*_API_KEY variable."
            ),
        ));
    }
    Ok(vec![
        "OPPI_OPENAI_API_KEY".to_string(),
        "OPENAI_API_KEY".to_string(),
    ])
}

pub(super) fn provider_api_key_env_allowed(name: &str) -> bool {
    if name.len() > 128 || name.is_empty() {
        return false;
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
    {
        return false;
    }
    matches!(name, "OPPI_OPENAI_API_KEY" | "OPENAI_API_KEY")
        || (name.starts_with("OPPI_") && name.ends_with("_API_KEY"))
        || (name.starts_with("OPENAI_") && name.ends_with("_API_KEY"))
        || (name.starts_with("AZURE_OPENAI_") && name.ends_with("_API_KEY"))
}

fn base_url_host(base_url: &str) -> Option<String> {
    let rest = base_url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(base_url);
    let authority = rest.split('/').next()?.rsplit('@').next()?.trim();
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        return Some(authority[1..end].to_string());
    }
    Some(
        authority
            .rsplit_once(':')
            .map(|(host, _)| host)
            .unwrap_or(authority)
            .to_string(),
    )
}

pub(super) fn is_loopback_host(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}

fn provider_uses_meridian_placeholder_key(config: &DirectModelProviderConfig) -> bool {
    config.api_key_env.as_deref() == Some(MERIDIAN_API_KEY_ENV)
        && config
            .base_url
            .as_deref()
            .and_then(base_url_host)
            .is_some_and(|host| is_loopback_host(&host))
}

#[derive(Debug, Default)]
struct PartialOpenAiToolCall {
    pub(super) id: Option<String>,
    pub(super) call_type: Option<String>,
    pub(super) function_name: Option<String>,
    pub(super) arguments: String,
    thought_signature: Option<String>,
}

pub(super) fn parse_openai_compatible_stream<R: BufRead>(
    reader: R,
    tools: &BTreeMap<String, ToolDefinition>,
    updates: Option<&mpsc::SyncSender<String>>,
    replay_reasoning: bool,
) -> Result<ProviderReply, RuntimeError> {
    let mut content_chunks = Vec::new();
    let mut reasoning = String::new();
    let mut partial_calls: BTreeMap<u64, PartialOpenAiToolCall> = BTreeMap::new();
    let mut chunk_count = 0usize;
    let mut known_token_usage = None;

    let mut finished = false;
    for line in reader.lines() {
        let line = line.map_err(|error| {
            RuntimeError::new(
                "provider_stream_read_failed",
                RuntimeErrorCategory::Provider,
                format!("direct provider streaming read failed: {error}"),
            )
        })?;
        let line = line.trim();
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if data == "[DONE]" {
            finished = true;
            break;
        }
        let value: Value = serde_json::from_str(data).map_err(|error| {
            RuntimeError::new(
                "provider_stream_chunk_invalid_json",
                RuntimeErrorCategory::Provider,
                format!("direct provider returned invalid streaming JSON: {error}"),
            )
        })?;
        chunk_count += 1;
        if !value["error"].is_null() {
            return Err(RuntimeError::new(
                "provider_response_failed",
                RuntimeErrorCategory::Provider,
                "The provider reported an error while streaming. Check your connection, model and quota.",
            ));
        }
        if let Some(reason) = value["choices"][0]["finish_reason"].as_str() {
            if matches!(reason, "length" | "content_filter") {
                return Err(incomplete_stream());
            }
            finished = true;
        }
        known_token_usage = provider_usage(&value, known_token_usage);
        let Some(delta) = value
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
            .and_then(|choice| choice.get("delta"))
        else {
            continue;
        };
        if replay_reasoning && let Some(part) = delta["reasoning_content"].as_str() {
            reasoning.push_str(part);
        }
        if let Some(content) = delta.get("content").and_then(Value::as_str)
            && !content.is_empty()
        {
            forward_delta(updates, content)?;
            content_chunks.push(content.to_string());
        }
        if let Some(raw_tool_calls) = delta.get("tool_calls") {
            if raw_tool_calls.is_null() {
                continue;
            }
            let Some(raw_calls) = raw_tool_calls.as_array() else {
                return Err(RuntimeError::new(
                    "provider_tool_calls_invalid_shape",
                    RuntimeErrorCategory::Provider,
                    "direct provider returned non-array streaming tool calls",
                ));
            };
            for raw in raw_calls {
                let index = raw
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(partial_calls.len() as u64);
                let partial = partial_calls.entry(index).or_default();
                if let Some(id) = raw.get("id").and_then(Value::as_str)
                    && !id.is_empty()
                {
                    partial.id = Some(id.to_string());
                }
                if let Some(call_type) = raw.get("type").and_then(Value::as_str)
                    && !call_type.is_empty()
                {
                    partial.call_type = Some(call_type.to_string());
                }
                if let Some(signature) =
                    raw["extra_content"]["google"]["thought_signature"].as_str()
                {
                    partial.thought_signature = Some(signature.to_owned());
                }
                if let Some(function) = raw.get("function") {
                    if let Some(name) = function.get("name").and_then(Value::as_str)
                        && !name.is_empty()
                    {
                        let entry = partial.function_name.get_or_insert_with(String::new);
                        entry.push_str(name);
                    }
                    if let Some(arguments) = function.get("arguments").and_then(Value::as_str) {
                        partial.arguments.push_str(arguments);
                    }
                }
            }
        }
    }

    if !finished {
        return Err(incomplete_stream());
    }
    let raw_tool_calls = partial_calls
        .into_values()
        .map(|partial| {
            let mut raw = json!({
                "type": partial.call_type.unwrap_or_else(|| "function".to_string()),
                "function": {
                    "name": partial.function_name.unwrap_or_default(),
                    "arguments": partial.arguments,
                },
            });
            if let Some(id) = partial.id {
                raw["id"] = json!(id);
            }
            if let Some(signature) = partial.thought_signature {
                raw["extra_content"] = json!({"google": {"thought_signature": signature}});
            }
            raw
        })
        .collect::<Vec<_>>();
    let mut message = json!({
        "role": "assistant",
        "content": if content_chunks.is_empty() {
            Value::Null
        } else {
            Value::String(content_chunks.concat())
        },
    });
    if !raw_tool_calls.is_empty() {
        if !reasoning.is_empty() {
            message["reasoning_content"] = Value::String(reasoning);
        }
        message["tool_calls"] = Value::Array(raw_tool_calls);
    }
    let mut step = parse_openai_compatible_message(&message, tools)?;
    step.assistant_deltas = content_chunks;
    Ok((step, message, chunk_count, known_token_usage))
}

// A stream can split counters and the Copilot charge across frames. Each is
// the request's latest snapshot, never a delta to add to previous frames.
fn provider_usage(
    value: &Value,
    previous: Option<ProviderTokenUsage>,
) -> Option<ProviderTokenUsage> {
    let response = value.get("response").unwrap_or(value);
    let usage = response
        .get("usage")
        .or_else(|| value.get("usage"))
        .unwrap_or(&Value::Null);
    let charge = [response, value, usage]
        .iter()
        .find_map(|v| v["copilot_usage"]["total_nano_aiu"].as_u64());
    if !usage.is_object() && charge.is_none() {
        return previous;
    }
    let mut result = previous.unwrap_or_default();
    let count = |n: &Value| n.as_i64().filter(|n| *n >= 0);
    let field = |names: &[&str]| names.iter().find_map(|k| count(&usage[*k]));
    result.input_tokens =
        field(&["input_tokens", "prompt_tokens", "inputTokens"]).or(result.input_tokens);
    result.output_tokens =
        field(&["output_tokens", "completion_tokens", "outputTokens"]).or(result.output_tokens);
    result.total_tokens = field(&["total_tokens", "totalTokens"]).or(result.total_tokens);
    for details in [
        &usage["input_tokens_details"],
        &usage["prompt_tokens_details"],
    ] {
        result.cached = count(&details["cached_tokens"]).or(result.cached);
        result.written = count(&details["cache_write_tokens"]).or(result.written);
    }
    // Messages reports cache reads and writes separately from fresh input.
    if usage.get("cache_read_input_tokens").is_some()
        || usage.get("cache_creation_input_tokens").is_some()
    {
        result.cached = count(&usage["cache_read_input_tokens"]);
        result.written = count(&usage["cache_creation_input_tokens"]);
        result.input_tokens = count(&usage["input_tokens"]).map(|n| {
            n.saturating_add(result.cached.unwrap_or(0))
                .saturating_add(result.written.unwrap_or(0))
        });
    } else if let Some(cached) = count(&usage["prompt_cache_hit_tokens"]) {
        result.cached = Some(cached);
    }
    result.nano_aiu = charge.or(result.nano_aiu);
    result.usd_ticks = usage["cost_in_usd_ticks"].as_u64().or(result.usd_ticks);
    // A provider's unqualified "cost" may be credits in a custom unit.
    result.cost_usd = ["cost_usd", "costUsd"]
        .iter()
        .find_map(|key| usage[*key].as_f64().filter(|n| n.is_finite() && *n >= 0.))
        .or(result.cost_usd);
    if result == ProviderTokenUsage::default() {
        return None;
    }
    let amount = |v: &Value| v.as_f64().filter(|n| n.is_finite() && *n >= 0.);
    result.credits = amount(&usage["cost"]).or(result.credits);
    result.list_price = amount(&usage["cost"]["total_cost"]).or(result.list_price);
    Some(result)
}

fn rate_limits(id: &str, response: &ureq::Response) -> Vec<(String, String)> {
    let names: &[(&str, &str)] = match id {
        "anthropic" => &[
            (
                "requestsRemaining",
                "anthropic-ratelimit-requests-remaining",
            ),
            ("tokensRemaining", "anthropic-ratelimit-tokens-remaining"),
            (
                "inputTokensRemaining",
                "anthropic-ratelimit-input-tokens-remaining",
            ),
            (
                "outputTokensRemaining",
                "anthropic-ratelimit-output-tokens-remaining",
            ),
        ],
        "openai" | "openai-compatible" | "azure" => &[
            ("requestsRemaining", "x-ratelimit-remaining-requests"),
            ("tokensRemaining", "x-ratelimit-remaining-tokens"),
        ],
        _ => &[],
    };
    names
        .iter()
        .filter_map(|(name, header)| {
            Some((
                (*name).to_owned(),
                response.header(header)?.parse::<u64>().ok()?.to_string(),
            ))
        })
        .collect()
}

pub(super) fn provider_diagnostic(
    config: &DirectModelProviderConfig,
    endpoint: &str,
    status: u16,
    elapsed: Duration,
    stream: bool,
    chunk_count: usize,
    tool_call_count: usize,
    history_message_count: usize,
    usage: Option<ProviderTokenUsage>,
) -> Diagnostic {
    let provider_label = config.kind.id();
    let mut metadata = BTreeMap::from([
        ("component".to_string(), "provider".to_string()),
        ("provider".to_string(), provider_label.to_string()),
        ("model".to_string(), config.model.clone()),
        ("endpoint".to_string(), provider_endpoint_label(endpoint)),
        ("status".to_string(), status.to_string()),
        ("durationMs".to_string(), elapsed.as_millis().to_string()),
        ("stream".to_string(), stream.to_string()),
        ("chunks".to_string(), chunk_count.to_string()),
        ("toolCalls".to_string(), tool_call_count.to_string()),
        (
            "historyMessages".to_string(),
            history_message_count.to_string(),
        ),
    ]);
    if !config.auth_source.is_environment() {
        metadata.insert("authSource".into(), config.auth_source.label());
    }
    if let Some(usage) = usage {
        if let Some(input) = usage.input_tokens {
            metadata.insert("inputTokens".to_string(), input.to_string());
        }
        if let Some(output) = usage.output_tokens {
            metadata.insert("outputTokens".to_string(), output.to_string());
        }
        if let Some(total) = usage.total() {
            metadata.insert("totalTokens".to_string(), total.to_string());
        }
        if let Some(read) = usage.cached {
            metadata.insert("cachedTokens".into(), read.to_string());
        }
        if let Some(written) = usage.written {
            metadata.insert("cacheWriteTokens".into(), written.to_string());
        }
        token_cost::record(&mut metadata, config, endpoint, usage);
    }
    Diagnostic {
        level: DiagnosticLevel::Info,
        message: "direct provider request completed".to_string(),
        metadata,
    }
}

fn provider_endpoint_label(endpoint: &str) -> String {
    let (scheme, rest) = endpoint
        .split_once("://")
        .map(|(scheme, rest)| (format!("{scheme}://"), rest))
        .unwrap_or_else(|| (String::new(), endpoint));
    let host = rest.split('/').next().unwrap_or(rest);
    let host = host.rsplit('@').next().unwrap_or(host);
    format!("{scheme}{host}")
}

pub(super) fn openai_response_message(value: &Value) -> Result<&Value, RuntimeError> {
    value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .ok_or_else(|| {
            RuntimeError::new(
                "provider_response_missing_message",
                RuntimeErrorCategory::Provider,
                "direct provider response did not include choices[0].message",
            )
        })
}

#[cfg(test)]
pub(super) fn parse_openai_compatible_chat_response(
    value: Value,
) -> Result<ScriptedModelStep, RuntimeError> {
    parse_openai_compatible_message(openai_response_message(&value)?, &BTreeMap::new())
}

pub(super) fn parse_openai_compatible_message(
    message: &Value,
    tools: &BTreeMap<String, ToolDefinition>,
) -> Result<ScriptedModelStep, RuntimeError> {
    let tool_calls = parse_openai_tool_calls(message, tools)?;
    let content = openai_message_content(message);
    if tool_calls.is_empty() && content.trim().is_empty() {
        return Err(RuntimeError::new(
            "provider_empty_response",
            RuntimeErrorCategory::Provider,
            "The provider returned neither a message nor a tool call. Check the model and endpoint, then retry.",
        ));
    }
    Ok(ScriptedModelStep {
        assistant_deltas: if content.is_empty() {
            Vec::new()
        } else {
            vec![content]
        },
        final_response: tool_calls.is_empty(),
        tool_calls,
        tool_results: Vec::new(),
    })
}

fn parse_openai_tool_calls(
    message: &Value,
    tools: &BTreeMap<String, ToolDefinition>,
) -> Result<Vec<ToolCall>, RuntimeError> {
    let Some(raw_tool_calls) = message.get("tool_calls") else {
        return Ok(Vec::new());
    };
    if raw_tool_calls.is_null() {
        return Ok(Vec::new());
    }
    let Some(raw_calls) = raw_tool_calls.as_array() else {
        return Err(RuntimeError::new(
            "provider_tool_calls_invalid_shape",
            RuntimeErrorCategory::Provider,
            "direct provider returned non-array tool calls",
        ));
    };
    let mut calls = Vec::new();
    let mut seen_call_ids = BTreeSet::new();
    for raw in raw_calls {
        if raw
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("function")
            != "function"
        {
            return Err(RuntimeError::new(
                "provider_tool_call_type_unsupported",
                RuntimeErrorCategory::Provider,
                "direct provider returned a non-function tool call",
            ));
        }
        let id = raw
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                RuntimeError::new(
                    "provider_tool_call_missing_id",
                    RuntimeErrorCategory::Provider,
                    "direct provider returned a tool call without an id",
                )
            })?;
        if !seen_call_ids.insert(id.to_string()) {
            return Err(RuntimeError::new(
                "provider_tool_call_duplicate_id",
                RuntimeErrorCategory::Provider,
                format!("direct provider returned duplicate tool call id: {id}"),
            ));
        }
        let function = raw.get("function").ok_or_else(|| {
            RuntimeError::new(
                "provider_tool_call_missing_function",
                RuntimeErrorCategory::Provider,
                "direct provider returned a tool call without a function payload",
            )
        })?;
        let provider_name = function
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                RuntimeError::new(
                    "provider_tool_call_missing_name",
                    RuntimeErrorCategory::Provider,
                    "direct provider returned a function tool call without a name",
                )
            })?;
        let definition = tools.get(provider_name).ok_or_else(|| {
            RuntimeError::new(
                "provider_tool_call_unknown_tool",
                RuntimeErrorCategory::Provider,
                format!("direct provider requested unknown tool: {provider_name}"),
            )
        })?;
        let arguments = match function.get("arguments") {
            Some(Value::String(arguments)) if arguments.trim().is_empty() => json!({}),
            Some(Value::String(arguments)) => {
                let parsed: Value = serde_json::from_str(arguments).map_err(|error| {
                    RuntimeError::new(
                        "provider_tool_arguments_invalid_json",
                        RuntimeErrorCategory::Provider,
                        format!("direct provider returned invalid JSON tool arguments: {error}"),
                    )
                })?;
                if !parsed.is_object() {
                    return Err(RuntimeError::new(
                        "provider_tool_arguments_invalid_shape",
                        RuntimeErrorCategory::Provider,
                        "direct provider returned non-object tool arguments",
                    ));
                }
                parsed
            }
            Some(Value::Object(_)) => function
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({})),
            Some(Value::Null) | None => json!({}),
            Some(_) => {
                return Err(RuntimeError::new(
                    "provider_tool_arguments_invalid_shape",
                    RuntimeErrorCategory::Provider,
                    "direct provider returned non-object tool arguments",
                ));
            }
        };
        // Host decisions and execution policy never come from the model.
        if [
            "approvalGranted",
            "policy",
            "sandboxPreference",
            "sandbox_preference",
            "managedNetwork",
        ]
        .iter()
        .any(|key| arguments.get(*key).is_some())
            || (definition.name == "shell_exec" && arguments.get("preference").is_some())
            || (definition.name == "AgentTool"
                && ["modelProvider", "model_provider", "modelSteps"]
                    .iter()
                    .any(|key| arguments.get(*key).is_some()))
        {
            return Err(RuntimeError::new(
                "provider_tool_arguments_reserved",
                RuntimeErrorCategory::Provider,
                format!("The provider supplied a host-only argument for {provider_name}."),
            ));
        }
        calls.push(ToolCall {
            id: id.to_string(),
            name: definition.name.clone(),
            namespace: definition.namespace.clone(),
            arguments,
        });
    }
    Ok(calls)
}

fn openai_message_content(message: &Value) -> String {
    match message.get("content") {
        Some(Value::String(content)) => content.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| {
                part.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| part.get("content").and_then(Value::as_str))
            })
            .collect::<Vec<_>>()
            .join(""),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

pub(super) fn tool_call_from_provider_snapshot(
    state: &DirectProviderResumeState,
    call_id: &str,
) -> Option<ToolCall> {
    for message in state.messages.iter().rev() {
        if message["role"] == "assistant"
            && let Some(parts) = message["content"].as_array()
        {
            for part in parts {
                if part["type"] == "tool_use" && part["id"] == call_id {
                    let (namespace, name) = decode_openai_tool_name(part["name"].as_str()?);
                    return Some(ToolCall {
                        id: call_id.to_owned(),
                        name,
                        namespace,
                        arguments: part["input"].clone(),
                    });
                }
            }
        }
        if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
            for raw in calls {
                if raw.get("id").and_then(Value::as_str) != Some(call_id) {
                    continue;
                }
                let function = raw.get("function")?;
                let provider_name = function.get("name")?.as_str()?;
                let (namespace, name) = decode_openai_tool_name(provider_name);
                let arguments = match function.get("arguments") {
                    Some(Value::String(raw)) => serde_json::from_str(raw).unwrap_or(Value::Null),
                    Some(value) => value.clone(),
                    None => Value::Null,
                };
                return Some(ToolCall {
                    id: call_id.to_string(),
                    name,
                    namespace,
                    arguments,
                });
            }
        }

        if message.get("type").and_then(Value::as_str) == Some("function_call") {
            let provider_call_id = message
                .get("call_id")
                .and_then(Value::as_str)
                .or_else(|| message.get("id").and_then(Value::as_str))?;
            let item_id = message.get("id").and_then(Value::as_str);
            let combined_id = item_id
                .filter(|value| *value != provider_call_id)
                .map(|value| format!("{provider_call_id}|{value}"))
                .unwrap_or_else(|| provider_call_id.to_string());
            if combined_id != call_id && provider_call_id != call_id {
                continue;
            }
            let provider_name = message.get("name")?.as_str()?;
            let (namespace, name) = decode_openai_tool_name(provider_name);
            let arguments = match message.get("arguments") {
                Some(Value::String(raw)) => serde_json::from_str(raw).unwrap_or(Value::Null),
                Some(value) => value.clone(),
                None => Value::Null,
            };
            return Some(ToolCall {
                id: call_id.to_string(),
                name,
                namespace,
                arguments,
            });
        }
    }
    None
}

fn decode_openai_tool_name(provider_name: &str) -> (Option<String>, String) {
    if let Some((namespace, name)) = provider_name.split_once("__")
        && !namespace.is_empty()
        && !name.is_empty()
    {
        return (Some(namespace.to_string()), name.to_string());
    }
    (None, provider_name.to_string())
}

pub(super) fn openai_tool_name(definition: &ToolDefinition) -> String {
    let raw = match definition.namespace.as_deref() {
        Some(namespace) if !namespace.is_empty() => format!("{namespace}__{}", definition.name),
        _ => definition.name.clone(),
    };
    let sanitized = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();
    sanitized.chars().take(64).collect()
}

pub(super) fn openai_tool_definition(name: &str, definition: &ToolDefinition) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": definition.description.clone().unwrap_or_else(|| format!("OPPi tool {}", definition.name)),
            "parameters": provider_tool_parameters(definition),
        },
    })
}

fn provider_tool_parameters(definition: &ToolDefinition) -> Value {
    definition.input_schema.clone().unwrap_or_else(|| {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": true,
        })
    })
}

fn openai_tool_result_content(result: &ToolResult) -> String {
    if result.status == ToolResultStatus::Ok {
        return result.output.clone().unwrap_or_default();
    }
    json!({
        "status": result.status,
        "output": result.output,
        "error": result.error,
    })
    .to_string()
}

pub(super) fn redacted_endpoint(endpoint: &str) -> String {
    let (scheme, rest) = endpoint
        .split_once("://")
        .map(|(scheme, rest)| (format!("{scheme}://"), rest))
        .unwrap_or_else(|| (String::new(), endpoint));
    let without_auth = rest.rsplit('@').next().unwrap_or(rest);
    let without_auth = without_auth.split(['?', '#']).next().unwrap_or_default();
    format!("{scheme}{without_auth}")
}

pub(super) fn compact_history_text(text: &str) -> String {
    truncate_chars(text.trim(), 4_000)
}

fn compact_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn format_follow_up_context(context: &FollowUpChainContext, current_input: &str) -> String {
    let current_id = context.current_follow_up_id.as_deref();
    let rows = if context.follow_ups.is_empty() {
        vec![format!(
            "- current: {}",
            truncate_chars(&compact_whitespace(current_input), 300)
        )]
    } else {
        context
            .follow_ups
            .iter()
            .map(|follow_up| {
                let status = if current_id == Some(follow_up.id.as_str()) {
                    "current"
                } else {
                    follow_up.status.as_str()
                };
                format!(
                    "- {status}: {}",
                    truncate_chars(&compact_whitespace(&follow_up.text), 300)
                )
            })
            .collect()
    };
    let pending = context
        .follow_ups
        .iter()
        .filter(|follow_up| {
            follow_up.status == FollowUpStatus::Queued && current_id != Some(follow_up.id.as_str())
        })
        .count();
    let final_instruction = if pending > 0 {
        format!(
            "There {} {} additional queued follow-up{} after this one. Keep this response operational; the last follow-up should provide the combined final answer.",
            if pending == 1 { "is" } else { "are" },
            pending,
            if pending == 1 { "" } else { "s" },
        )
    } else {
        "No further follow-ups were queued when this turn started. When this turn is complete, provide the combined final answer for the initial request and every follow-up in this chain.".to_string()
    };
    let mut guidance = vec![
        "OPPi follow-up chain context:".to_string(),
        "This user prompt is a follow-up queued while an earlier answer was still running. Treat it as part of the same user-visible task, not as an unrelated standalone request.".to_string(),
        format!(
            "Initial standalone request: {}",
            truncate_chars(&compact_whitespace(&context.root_prompt), 700)
        ),
        "Follow-up ledger:".to_string(),
        rows.join("\n"),
        final_instruction,
        "Do not dump this ledger verbatim. Use it to make the final user-facing answer cover the initial request plus all completed follow-ups.".to_string(),
    ].join("\n");
    if let Some(append) = context
        .prompt_variant_append
        .as_ref()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        guidance.push_str("\n\n");
        guidance.push_str(append);
    }
    guidance
}

pub(super) fn append_system_prompt(base: Option<String>, heading: &str, append: &str) -> String {
    [
        base.unwrap_or_default().trim().to_string(),
        format!("{heading}:\n{append}"),
    ]
    .into_iter()
    .filter(|part| !part.trim().is_empty())
    .collect::<Vec<_>>()
    .join("\n\n")
}

pub(super) fn append_follow_up_to_model_provider(
    mut config: Option<DirectModelProviderConfig>,
    follow_up: Option<&FollowUpChainContext>,
    current_input: &str,
) -> Option<DirectModelProviderConfig> {
    if let (Some(config), Some(follow_up)) = (config.as_mut(), follow_up) {
        let base = config.system_prompt.take().unwrap_or_default();
        let guidance = format_follow_up_context(follow_up, current_input);
        config.system_prompt = Some(
            [base.trim(), guidance.trim()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n"),
        );
    }
    config
}

pub(super) fn follow_up_pending_count(context: &FollowUpChainContext) -> usize {
    let current_id = context.current_follow_up_id.as_deref();
    context
        .follow_ups
        .iter()
        .filter(|follow_up| {
            follow_up.status == FollowUpStatus::Queued && current_id != Some(follow_up.id.as_str())
        })
        .count()
}

fn todo_outcome(todo: &TodoItem) -> Option<TodoOutcome> {
    if todo.status != TodoStatus::Completed && todo.status != TodoStatus::Cancelled {
        return None;
    }
    Some(TodoOutcome {
        id: todo.id.clone(),
        content: todo.content.clone(),
        status: todo.status,
        phase: todo.phase.clone(),
        notes: todo.notes.clone(),
        outcome: todo
            .notes
            .clone()
            .filter(|notes| !notes.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "{}: {}",
                    if todo.status == TodoStatus::Completed {
                        "Completed"
                    } else {
                        "Cancelled"
                    },
                    todo.content
                )
            }),
        updated_at: None,
    })
}

fn todo_priority_label(priority: TodoPriority) -> &'static str {
    match priority {
        TodoPriority::Low => "low",
        TodoPriority::Medium => "medium",
        TodoPriority::High => "high",
    }
}

fn todo_metadata_suffix(
    id: &str,
    priority: Option<TodoPriority>,
    phase: Option<&str>,
    notes: Option<&str>,
) -> String {
    let mut parts = vec![format!("id: {id}")];
    if let Some(priority) = priority {
        parts.push(format!("priority: {}", todo_priority_label(priority)));
    }
    if let Some(phase) = phase.map(str::trim).filter(|phase| !phase.is_empty()) {
        parts.push(format!("phase: {phase}"));
    }
    if let Some(notes) = notes.map(str::trim).filter(|notes| !notes.is_empty()) {
        parts.push(format!("notes: {notes}"));
    }
    format!(" ({})", parts.join(", "))
}

pub(super) fn compaction_details_from_todos(todos: &TodoState) -> Option<CompactionHandoffDetails> {
    if todos.todos.is_empty() {
        return None;
    }
    let remaining_todos = todos
        .todos
        .iter()
        .filter(|todo| todo.status != TodoStatus::Completed && todo.status != TodoStatus::Cancelled)
        .cloned()
        .collect::<Vec<_>>();
    let completed_outcomes = todos
        .todos
        .iter()
        .filter_map(todo_outcome)
        .collect::<Vec<_>>();
    Some(CompactionHandoffDetails {
        source: "oppi-runtime".to_string(),
        version: Some(1),
        compacted_at: None,
        remaining_todos,
        completed_outcomes,
    })
}

pub(super) fn deterministic_compaction_summary(
    details: Option<&CompactionHandoffDetails>,
) -> String {
    let Some(details) = details else {
        return [
            "OPPi manual handoff.",
            "",
            "No current todo state was available. Continue from the latest visible transcript and any prior compacted summary.",
        ]
        .join("\n");
    };

    let mut lines = vec![
        "OPPi todo-aware handoff.".to_string(),
        String::new(),
        "Remaining todos:".to_string(),
    ];
    if details.remaining_todos.is_empty() {
        lines.push("- No remaining todos. Preserve final-response context only.".to_string());
    } else {
        for todo in &details.remaining_todos {
            lines.push(format!(
                "- [{}] {}{}",
                todo.status.as_str(),
                todo.content,
                todo_metadata_suffix(
                    &todo.id,
                    todo.priority,
                    todo.phase.as_deref(),
                    todo.notes.as_deref(),
                )
            ));
        }
    }

    lines.push(String::new());
    lines.push("Completed/cancelled outcomes:".to_string());
    if details.completed_outcomes.is_empty() {
        lines.push("- No completed or cancelled outcomes were archived.".to_string());
    } else {
        for outcome in &details.completed_outcomes {
            lines.push(format!(
                "- [{}] {}{}: {}",
                outcome.status.as_str(),
                outcome.content,
                todo_metadata_suffix(
                    &outcome.id,
                    None,
                    outcome.phase.as_deref(),
                    outcome.notes.as_deref(),
                ),
                outcome.outcome
            ));
        }
    }

    lines.push(String::new());
    lines.push("Final response note: combine archived completed/cancelled outcomes with any post-compaction work or validation before replying to the user.".to_string());
    lines.join("\n")
}
