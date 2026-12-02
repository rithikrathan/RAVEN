export type RuntimeState =
  | "starting"
  | "idle"
  | "working"
  | "waiting"
  | "stopping"
  | "stopped"
  | "failed"
  | "unknown"
  | "disconnected";

export interface AgentSummary {
  id: string;
  name: string;
  role: string;
  tier: "light" | "medium" | "heavy";
  requires_approval: boolean;
  availability: string;
  current_assignment_id: number | null;
  runtime_state: RuntimeState;
  tmux_target: string | null;
  last_activity_at?: string | null;
  active_subagents?: number;
  pending_inbox?: number;
}

export interface MessageDto {
  id: number;
  routing_type: "plain" | "mention";
  sender_type: "human" | "agent" | "system";
  sender_name: string;
  abstract_text: string;
  body: string;
  priority: "normal" | "high" | "override";
  reply_to_id: number | null;
  ticket_id: number | null;
  status: "created" | "routed" | "updated" | "retracted";
  created_at: string;
  updated_at: string;
}

export interface TicketDto {
  id: number;
  title: string;
  description: string;
  acceptance_criteria_json: string;
  labels_json: string;
  priority: "low" | "normal" | "high" | "critical";
  complexity: "low" | "medium" | "high" | null;
  status: string;
  owner_agent_id: string | null;
  created_by: string;
  initial_statement: string | null;
  current_layer: number;
  deadline_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface ApprovalRequestDto {
  id: number;
  operation_type: string;
  target_entity_type: string;
  target_entity_id: string;
  target_version: number | null;
  requested_by: string;
  summary: string;
  status: "pending" | "approved" | "rejected" | "superseded";
  created_at: string;
}

export interface EvidenceEventDto {
  id: number;
  event_type: string;
  agent_id: string | null;
  ticket_id: number | null;
  assignment_id: number | null;
  tool_name: string | null;
  args_redacted_json: string;
  result_summary: string | null;
  observed_at: string;
  ingested_at: string;
}

export interface WsEvent {
  seq: number;
  event_type: string;
  timestamp: string;
  data: Record<string, unknown>;
}

export interface TicketDetailBundle {
  ticket: TicketDto;
  history: {
    id: number;
    actor_name: string;
    event_type: string;
    from_value: string | null;
    to_value: string | null;
    metadata_json: string;
    created_at: string;
  }[];
  comments: { id: number; author_name: string; body: string; created_at: string }[];
  investigations: {
    id: number;
    layer_num: number;
    title: string;
    scope_prompt: string;
    status: string;
    created_at: string;
  }[];
  reports: {
    id: number;
    task_id: number;
    report_markdown: string;
    verdict: string | null;
    checker_reasoning: string | null;
    created_at: string;
  }[];
  plan: {
    id: number;
    active_version: number;
    approved_version: number | null;
    versions: {
      id: number;
      version: number;
      author_name: string;
      markdown_body: string;
      status: string;
      created_at: string;
    }[];
    comments: {
      id: number;
      plan_version_id: number;
      author_name: string;
      section_key: string | null;
      line_number: number | null;
      comment_text: string;
      resolved: boolean;
      created_at: string;
    }[];
  } | null;
  assignments: {
    id: number;
    agent_name: string;
    subtask_title: string;
    prompt: string;
    status: string;
    created_at: string;
  }[];
  workspaces: {
    id: number;
    assignment_id: number;
    path: string;
    git_branch: string;
    base_commit: string;
    lifecycle_state: string;
  }[];
  reviews: {
    id: number;
    assignment_id: number | null;
    reviewer_name: string;
    decision: string;
    reasoning: string;
    created_at: string;
  }[];
  evidence_count: number;
}
