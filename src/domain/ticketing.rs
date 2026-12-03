//! Ticketing, investigation, planning, assignment, and review domain types.

use serde::{Deserialize, Serialize};

use crate::domain::DomainError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketStatus {
    Open,
    Triage,
    AwaitingInvestigationApproval,
    Investigating,
    LayerReview,
    Planning,
    AwaitingPlanApproval,
    Ready,
    Executing,
    Review,
    Completed,
    Blocked,
    Cancelled,
}

impl TicketStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Triage => "triage",
            Self::AwaitingInvestigationApproval => "awaiting_investigation_approval",
            Self::Investigating => "investigating",
            Self::LayerReview => "layer_review",
            Self::Planning => "planning",
            Self::AwaitingPlanApproval => "awaiting_plan_approval",
            Self::Ready => "ready",
            Self::Executing => "executing",
            Self::Review => "review",
            Self::Completed => "completed",
            Self::Blocked => "blocked",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "triage" => Some(Self::Triage),
            "awaiting_investigation_approval" => Some(Self::AwaitingInvestigationApproval),
            "investigating" => Some(Self::Investigating),
            "layer_review" => Some(Self::LayerReview),
            "planning" => Some(Self::Planning),
            "awaiting_plan_approval" => Some(Self::AwaitingPlanApproval),
            "ready" => Some(Self::Ready),
            "executing" => Some(Self::Executing),
            "review" => Some(Self::Review),
            "completed" => Some(Self::Completed),
            "blocked" => Some(Self::Blocked),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }
}

/// Validates ticket state machine transitions per `04-ticketing-investigation-and-approvals.md`.
pub fn validate_ticket_transition(
    from: TicketStatus,
    to: TicketStatus,
    actor_role: &str,
) -> Result<(), DomainError> {
    if from == to {
        return Ok(());
    }

    let is_human = actor_role == "human";
    let is_checker = actor_role == "ticketChecker";
    let is_planner = actor_role == "planner";
    let is_reviewer = actor_role == "reviewer";
    let is_system = actor_role == "system";

    let allowed = match (from, to) {
        (TicketStatus::Open, TicketStatus::Triage) => is_human || is_checker,
        (TicketStatus::Triage, TicketStatus::AwaitingInvestigationApproval) => {
            is_human || is_checker
        }
        (TicketStatus::Triage, TicketStatus::Planning) => is_human || is_checker,
        (TicketStatus::AwaitingInvestigationApproval, TicketStatus::Investigating) => is_human,
        (TicketStatus::Investigating, TicketStatus::LayerReview) => {
            is_human || is_checker || actor_role == "ticketInvestigator"
        }
        (TicketStatus::LayerReview, TicketStatus::Investigating) => is_human || is_checker,
        (TicketStatus::LayerReview, TicketStatus::Planning) => is_human || is_checker,
        (TicketStatus::Planning, TicketStatus::AwaitingPlanApproval) => {
            is_human || is_checker || is_planner
        }
        (TicketStatus::AwaitingPlanApproval, TicketStatus::Planning) => is_human || is_planner,
        (TicketStatus::AwaitingPlanApproval, TicketStatus::Ready) => is_human || is_system,
        (TicketStatus::Ready, TicketStatus::Executing) => is_human || is_checker || is_system,
        (TicketStatus::Executing, TicketStatus::Review) => {
            is_human || is_reviewer || actor_role == "coder" || is_system
        }
        (TicketStatus::Review, TicketStatus::Executing) => is_human || is_checker || is_reviewer,
        (TicketStatus::Review, TicketStatus::Completed) => is_human,
        (f, TicketStatus::Blocked) if !f.is_terminal() => {
            is_human || is_checker || is_planner || is_reviewer
        }
        (TicketStatus::Blocked, _) => is_human || is_checker,
        (f, TicketStatus::Cancelled) if f != TicketStatus::Completed => is_human,
        (TicketStatus::Completed | TicketStatus::Cancelled, TicketStatus::Open) => is_human,
        _ => false,
    };

    if allowed {
        Ok(())
    } else {
        Err(DomainError::InvalidTransition {
            from: from.as_str().to_string(),
            to: to.as_str().to_string(),
            reason: format!("actor role `{actor_role}` cannot perform this transition"),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptanceCriterion {
    pub id: String,
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ticket {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub acceptance_criteria_json: String,
    pub labels_json: String,
    pub priority: String,
    pub complexity: Option<String>,
    pub status: String,
    pub previous_status: Option<String>,
    pub owner_agent_id: Option<String>,
    pub created_by: String,
    pub initial_statement: Option<String>,
    pub investigation_plan_json: Option<String>,
    pub current_layer: i64,
    pub deadline_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_transition_guards_enforce_roles() {
        assert!(
            validate_ticket_transition(TicketStatus::Open, TicketStatus::Triage, "ticketChecker")
                .is_ok()
        );
        assert!(
            validate_ticket_transition(TicketStatus::Review, TicketStatus::Completed, "coder")
                .is_err()
        );
        assert!(
            validate_ticket_transition(TicketStatus::Review, TicketStatus::Completed, "human")
                .is_ok()
        );
        assert!(
            validate_ticket_transition(TicketStatus::Open, TicketStatus::Completed, "human")
                .is_err()
        );
    }
}
