//! A plan is reconstructed from the same events as the conversation. The marker
//! only stores the decision, so requests and answers do not need a second log.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanStage {
    #[default]
    Idle,
    Drafting,
    Review,
    Interrupted,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadPlan {
    pub stage: PlanStage,
    pub turn_id: String,
    pub request: String,
    pub revision: String,
    pub proposal: String,
}

impl ThreadPlan {
    pub fn active(&self) -> bool {
        self.stage != PlanStage::Idle
    }

    pub fn decision(event: &Event) -> Option<&str> {
        let EventKind::Diagnostic { diagnostic } = &event.kind else {
            return None;
        };
        if diagnostic.metadata.get("component")?.as_str() != "oppi.plan" {
            return None;
        }
        diagnostic.metadata.get("decision").map(String::as_str)
    }

    pub fn observe(&mut self, event: &Event) {
        match Self::decision(event) {
            Some("draft") => {
                self.revision.clear();
                self.proposal.clear();
                self.turn_id = event.turn_id.clone().unwrap_or_default();
                self.stage = PlanStage::Drafting;
            }
            Some("implement" | "cancel") => *self = Self::default(),
            _ if self.stage == PlanStage::Drafting
                && event.turn_id.as_deref() == Some(&self.turn_id) =>
            {
                match &event.kind {
                    EventKind::ItemCompleted { item } => match &item.kind {
                        ItemKind::UserMessage { text, .. } if self.request.is_empty() => {
                            self.request = text.clone()
                        }
                        ItemKind::UserMessage { text, .. } => self.revision = text.clone(),
                        ItemKind::AssistantMessage { text } if !text.trim().is_empty() => {
                            self.proposal = text.clone()
                        }
                        _ => {}
                    },
                    EventKind::TurnCompleted { .. } if !self.proposal.trim().is_empty() => {
                        self.stage = PlanStage::Review
                    }
                    EventKind::TurnCompleted { .. }
                    | EventKind::TurnInterrupted { .. }
                    | EventKind::TurnAborted { .. } => {
                        self.stage = PlanStage::Interrupted;
                        self.proposal.clear();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanDecisionParams {
    pub thread_id: String,
    pub plan_turn_id: String,
}
