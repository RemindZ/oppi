use super::*;
use oppi_protocol::PlanStage;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    Normal,
    Draft,
    Implement,
}

pub(crate) fn plan_hint(stage: &PlanStage) -> &'static str {
    match stage {
        PlanStage::Idle => "Use /plan <task> to prepare a read-only proposal.",
        PlanStage::Drafting => "Planning · read-only · Ctrl+C to stop",
        PlanStage::Review => {
            "Plan ready · Type changes to revise · /plan approve to start · /plan cancel"
        }
        PlanStage::Interrupted => "No complete proposal · Type a revision or use /plan cancel",
    }
}

pub(super) fn command(
    session: &mut ShellSession,
    provider: &ProviderConfig,
    args: &str,
    json: bool,
) -> Result<(), String> {
    let (verb, tail) = split(args);
    if matches!(verb, "" | "status" | "show") && tail.is_empty() {
        let p = &session.plan;
        if json {
            return session.print_value("plan", json!(p), true);
        }
        let mut lines = vec![];
        if p.active() {
            lines.push(format!(
                "Plan · {} · {}",
                p.turn_id,
                excerpt(&p.request, 120)
            ));
            if !p.revision.is_empty() {
                lines.push(format!("Revision · {}", excerpt(&p.revision, 120)));
            }
            if !p.proposal.is_empty() {
                lines.push(clean_text(&p.proposal));
            }
        }
        lines.push(plan_hint(&p.stage).to_owned());
        return session.print_text(&lines.join("\n"), false);
    }
    if session.is_turn_running() || session.has_pending_pause() {
        return Err("Finish or interrupt the active turn before changing a plan.".into());
    }
    if !session.follow_up_queue.is_empty() || !session.steering_queue.is_empty() {
        return Err("Finish queued messages before changing a plan.".into());
    }
    if matches!(verb, "approve" | "cancel") && !tail.is_empty() {
        return Err("Use /plan approve or /plan cancel without extra text.".into());
    }
    let (intent, prompt) = match verb {
        "cancel" => {
            if !session.plan.active() {
                return Err("No active plan to cancel.".into());
            }
            session.rpc.request(
                "plan/cancel",
                json!({"threadId":session.thread_id,"planTurnId":session.plan.turn_id}),
            )?;
            session.plan = Default::default();
            session.sync_ui_docks();
            return session.print_text("Plan cancelled. Nothing was implemented.", json);
        }
        "approve" => {
            if session.plan.stage != PlanStage::Review {
                return Err("No complete plan to approve. Start with /plan <task>.".into());
            }
            if session.permission_mode == PermissionMode::ReadOnly {
                return Err("This session is read-only. Choose an editing mode in /permissions before approving.".into());
            }
            (Start::Implement, "Implement the approved plan.")
        }
        "revise" if !session.plan.active() || tail.is_empty() => {
            return Err("Use /plan revise <changes> with a pending proposal.".into());
        }
        "revise" => (Start::Draft, tail),
        _ => (Start::Draft, args),
    };
    session.start_intent(prompt, provider, json, Some("executor"), None, intent, &[])?;
    if !session.terminal_ui_active {
        session.poll_until_turn_boundary(json)?;
    }
    Ok(())
}
