//! Planning uses a closed registry of built-in read tools. A client cannot
//! extend it with a write, an agent, an approval flag, or an MCP operation.
use super::*;

const PLAN: &str = include_str!("../../../systemprompts/main/oppi-native-plan.md");
const IMPLEMENT: &str = include_str!("../../../systemprompts/main/oppi-native-implement.md");

#[derive(Debug, Default, PartialEq, Eq)]
pub enum TurnIntent {
    #[default]
    Normal,
    Plan,
    Implement(TurnId),
}

impl TurnIntent {
    pub fn from_rpc(method: &str, params: &Value) -> Self {
        match method {
            "turn/plan" => Self::Plan,
            "turn/implement-plan" => {
                Self::Implement(params["planTurnId"].as_str().unwrap_or_default().into())
            }
            _ => Self::Normal,
        }
    }
}

fn rejected(message: &str) -> RuntimeError {
    RuntimeError::new("plan_state", RuntimeErrorCategory::InvalidRequest, message)
}

impl Runtime {
    pub(super) fn observe_plan(&mut self, event: &Event) {
        if ThreadPlan::decision(event) == Some("draft") {
            self.plans.entry(event.thread_id.clone()).or_default();
        }
        if let Some(plan) = self.plans.get_mut(&event.thread_id) {
            plan.observe(event);
            if !plan.active() {
                self.plans.remove(&event.thread_id);
            }
        }
    }

    pub(super) fn plan_marker(&mut self, thread_id: &str, turn_id: &str, action: &str) -> Event {
        self.event(
            thread_id,
            Some(turn_id),
            EventKind::Diagnostic {
                diagnostic: Diagnostic {
                    level: DiagnosticLevel::Info,
                    message: match action {
                        "draft" => "Read-only planning",
                        "implement" => "Plan approved",
                        _ => "Plan cancelled",
                    }
                    .to_string(),
                    metadata: BTreeMap::from([
                        ("component".into(), "oppi.plan".into()),
                        ("decision".into(), action.to_string()),
                    ]),
                },
            },
        )
    }

    pub fn cancel_plan(&mut self, params: PlanDecisionParams) -> Result<Event, RuntimeError> {
        self.review_plan(&params.thread_id, &params.plan_turn_id)?;
        Ok(self.plan_marker(&params.thread_id, &params.plan_turn_id, "cancel"))
    }

    fn review_plan(&self, thread_id: &str, expected: &str) -> Result<&ThreadPlan, RuntimeError> {
        let plan = self
            .plans
            .get(thread_id)
            .ok_or_else(|| rejected("No active plan."))?;
        if plan.turn_id != expected || plan.stage == PlanStage::Drafting {
            return Err(rejected(
                "The plan changed or is still running. Reopen /plan.",
            ));
        }
        Ok(plan)
    }

    pub fn run_interactive_turn(
        &mut self,
        mut params: AgenticTurnParams,
        intent: TurnIntent,
    ) -> Result<AgenticTurnResult, RuntimeError> {
        let id = &params.thread_id;
        let (tools, decision) = match intent {
            TurnIntent::Normal if self.plans.contains_key(id) => {
                return Err(rejected(
                    "Review the pending plan or use /plan cancel before starting ordinary work.",
                ));
            }
            TurnIntent::Normal => (None, None),
            TurnIntent::Plan => {
                let cwd = &self.thread(id)?.project.cwd;
                let mut policy = params
                    .sandbox_policy
                    .unwrap_or_else(|| default_file_tool_policy(cwd, false));
                policy.permission_profile.mode = PermissionMode::ReadOnly;
                policy.permission_profile.writable_roots.clear();
                policy.filesystem = FilesystemPolicy::ReadOnly;
                policy.network = NetworkPolicy::Disabled;
                params.sandbox_policy = Some(policy);
                params.approved_tool_call_ids.clear();
                params.tool_definitions.clear();
                if let Some(p) = params.model_provider.as_mut() {
                    let mut instructions = PLAN.trim().to_owned();
                    if let Some(current) = self.plans.get(id) {
                        instructions.push_str(&format!(
                            "\n\nOriginal request\n{}\n\nPrevious draft\n{}",
                            current.request, current.proposal
                        ));
                    }
                    p.system_prompt = Some(append_system_prompt(
                        p.system_prompt.take(),
                        "Read-only planning",
                        &instructions,
                    ));
                }
                let allowed = default_tool_registry()
                    .list()
                    .into_iter()
                    .filter(|t| {
                        t.namespace.as_deref() == Some("oppi")
                            && matches!(
                                t.name.as_str(),
                                "read_file" | "list_files" | "search_files"
                            )
                    })
                    .collect();
                (Some(tool_registry_from_definitions(allowed)), Some("draft"))
            }
            TurnIntent::Implement(expected) => {
                let plan = self.review_plan(id, &expected)?;
                if plan.stage != PlanStage::Review || plan.proposal.trim().is_empty() {
                    return Err(rejected(
                        "There is no complete proposal to implement. Revise it first.",
                    ));
                }
                if params.sandbox_policy.as_ref().is_none_or(|p| {
                    p.permission_profile.mode == PermissionMode::ReadOnly
                        || p.filesystem == FilesystemPolicy::ReadOnly
                }) {
                    return Err(rejected(
                        "This session is read-only. Choose an editing mode in /permissions before approving.",
                    ));
                }
                if let Some(p) = params.model_provider.as_mut() {
                    let instructions = format!(
                        "{}\n\nOriginal request\n{}\n\nLatest revision\n{}\n\nApproved proposal\n{}",
                        IMPLEMENT.trim(),
                        plan.request,
                        plan.revision,
                        plan.proposal
                    );
                    p.system_prompt = Some(append_system_prompt(
                        p.system_prompt.take(),
                        "Approved plan",
                        &instructions,
                    ));
                }
                params.input = "Implement the approved plan.".into();
                params.approved_tool_call_ids.clear();
                (None, Some("implement"))
            }
        };
        self.run_agentic_turn_with_parent(params, None, tools, decision)
    }
}
