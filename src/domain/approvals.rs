//! Operation-specific approval request and immutable decision types.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalOperation {
    PlanExecution,
    HeavyAgentInstruction,
    AssignmentStart,
    MergeIntegration,
    RestrictedAction,
}

impl ApprovalOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlanExecution => "plan_execution",
            Self::HeavyAgentInstruction => "heavy_agent_instruction",
            Self::AssignmentStart => "assignment_start",
            Self::MergeIntegration => "merge_integration",
            Self::RestrictedAction => "restricted_action",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: i64,
    pub operation_type: String,
    pub target_entity_type: String,
    pub target_entity_id: String,
    pub target_version: Option<i64>,
    pub requested_by: String,
    pub summary: String,
    pub payload_snapshot_json: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalDecision {
    pub id: i64,
    pub request_id: i64,
    pub decision: String,
    pub decided_by: String,
    pub note: Option<String>,
    pub decided_at: String,
}
