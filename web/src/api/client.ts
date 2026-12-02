import { logFrontend } from "@/lib/logger";
import type {
  AgentSummary,
  ApprovalRequestDto,
  EvidenceEventDto,
  MessageDto,
  TicketDetailBundle,
  TicketDto,
} from "@/types";

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const method = init?.method ?? "GET";
  const started = performance.now();
  try {
    const res = await fetch(path, {
      headers: { "Content-Type": "application/json", ...(init?.headers ?? {}) },
      ...init,
    });
    const json = await res.json();
    const durationMs = Math.round(performance.now() - started);
    if (!res.ok || json.error) {
      const msg = json.error?.message ?? `Request failed (${res.status})`;
      logFrontend("ERROR", "api", `${method} ${path} failed`, {
        status: res.status,
        durationMs,
        error: msg,
      });
      throw new Error(msg);
    }
    logFrontend("DEBUG", "api", `${method} ${path} ok`, { status: res.status, durationMs });
    return json.data as T;
  } catch (err) {
    if (err instanceof TypeError) {
      logFrontend("ERROR", "api", `${method} ${path} network error`, {
        error: err.message,
      });
    }
    throw err;
  }
}

export const api = {
  bootstrap: () =>
    request<{
      agents: AgentSummary[];
      tickets: TicketDto[];
      recent_messages: MessageDto[];
      pending_approvals: ApprovalRequestDto[];
      latest_seq: number;
    }>("/api/bootstrap"),

  listMessages: (beforeId?: number, limit = 50) =>
    request<{ messages: MessageDto[]; has_more: boolean }>(
      `/api/messages?limit=${limit}${beforeId ? `&before_id=${beforeId}` : ""}`,
    ),

  sendMessage: (payload: {
    raw_text: string;
    abstract?: string;
    ticket_id?: number;
    reply_to_id?: number;
    attachments?: string[];
    priority?: string;
  }) =>
    request<{ kind: string; message?: MessageDto; delivered?: boolean; reason?: string }>(
      "/api/messages",
      {
        method: "POST",
        body: JSON.stringify(payload),
      },
    ),

  editMessage: (id: number, payload: { abstract?: string; body?: string; priority?: string }) =>
    request<{ message: MessageDto }>(`/api/messages/${id}`, {
      method: "PATCH",
      body: JSON.stringify(payload),
    }),

  retractMessage: (id: number) =>
    request<{ message: MessageDto }>(`/api/messages/${id}/retract`, {
      method: "POST",
      body: "{}",
    }),

  clearMessages: () =>
    request<{ deleted: number }>("/api/messages/clear", {
      method: "POST",
      body: "{}",
    }),

  listInjections: (agent?: string) =>
    request<{
      injections: {
        id: number;
        target_agent_name: string | null;
        injected_text: string;
        delivered: boolean;
        rejection_reason: string | null;
        created_at: string;
      }[];
    }>(`/api/injections${agent ? `?agent=${encodeURIComponent(agent)}` : ""}`),

  uploadMedia: async (file: File) => {
    const form = new FormData();
    form.append("file", file);
    const res = await fetch("/api/media", { method: "POST", body: form });
    const json = await res.json();
    if (!res.ok || json.error) {
      const msg = json.error?.message ?? "Upload failed";
      logFrontend("ERROR", "api", "POST /api/media failed", { name: file.name, error: msg });
      throw new Error(msg);
    }
    logFrontend("INFO", "api", "POST /api/media ok", {
      name: file.name,
      size: file.size,
      attachment_id: json.data?.attachment_id,
    });
    return json.data as {
      attachment_id: string;
      original_filename: string;
      mime_type: string;
      size_bytes: number;
      url: string;
    };
  },

  listAgents: () => request<{ agents: AgentSummary[] }>("/api/agents"),

  listTmuxPanes: () =>
    request<{
      panes: {
        pane_id: string;
        session_name: string;
        window_index: string;
        pane_index: string;
        tmux_target: string;
        current_command: string;
        pane_active: boolean;
        registered_agent_name: string | null;
      }[];
    }>("/api/tmux/panes"),

  registerAgent: (payload: {
    name: string;
    role?: string;
    tier?: string;
    cli_type?: string;
    pane_id: string;
  }) =>
    request<{ agent_id: string; name: string; tmux_target: string; auth_token: string }>(
      "/api/agents/register",
      {
        method: "POST",
        body: JSON.stringify(payload),
      },
    ),

  spawnAgent: (payload: {
    name: string;
    role?: string;
    tier?: string;
    cli_type?: string;
    session_name?: string;
    command?: string;
  }) =>
    request<{ agent_id: string; name: string; tmux_target: string; auth_token: string }>(
      "/api/agents/spawn",
      {
        method: "POST",
        body: JSON.stringify(payload),
      },
    ),

  unregisterAgent: (name: string, remove = false) =>
    request<{ removed: boolean }>(`/api/agents/${encodeURIComponent(name)}/unregister`, {
      method: "POST",
      body: JSON.stringify({ remove }),
    }),

  getAgentDetail: (name: string) =>
    request<{
      agent: AgentSummary;
      subagents: {
        id: string;
        name: string;
        role: string;
        status: string;
        started_at: string;
        ended_at: string | null;
      }[];
      active_assignment: number | null;
    }>(`/api/agents/${encodeURIComponent(name)}`),

  listAgentMessages: (name: string, view: "inbox" | "outbox" | "all") =>
    request<{ messages: MessageDto[]; has_more: boolean }>(
      `/api/agents/${encodeURIComponent(name)}/messages?view=${view}`,
    ),

  getTerminalSnapshot: (name: string) =>
    request<{ snapshot: string; runtime_state: string; can_inject: boolean; tmux_target: string }>(
      `/api/agents/${encodeURIComponent(name)}/terminal`,
    ),

  sendTerminalInput: (name: string, text: string) =>
    request<{ delivered: boolean; reason?: string }>(
      `/api/agents/${encodeURIComponent(name)}/terminal/input`,
      {
        method: "POST",
        body: JSON.stringify({ text, confirm_unlocked: true }),
      },
    ),

  notifyAgent: (name: string) =>
    request<{ queued: boolean }>(`/api/agents/${encodeURIComponent(name)}/notify`, {
      method: "POST",
      body: "{}",
    }),

  listTickets: () => request<{ tickets: TicketDto[] }>("/api/tickets"),

  createTicket: (payload: {
    title: string;
    description: string;
    priority?: string;
    acceptance_criteria?: string[];
  }) =>
    request<{ ticket: TicketDto }>("/api/tickets", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  getTicketFull: (id: number) => request<TicketDetailBundle>(`/api/tickets/${id}`),

  patchTicket: (
    id: number,
    payload: {
      status?: string;
      priority?: string;
      acceptance_criteria?: { id: string; text: string; done: boolean }[];
    },
  ) =>
    request<TicketDetailBundle>(`/api/tickets/${id}`, {
      method: "PATCH",
      body: JSON.stringify(payload),
    }),

  addTicketComment: (id: number, body: string) =>
    request<{ comment_id: number }>(`/api/tickets/${id}/comments`, {
      method: "POST",
      body: JSON.stringify({ body }),
    }),

  approveInvestigation: (ticketId: number, taskId: number, scope_prompt?: string) =>
    request<{ task_id: number; status: string }>(
      `/api/tickets/${ticketId}/investigations/${taskId}/approve`,
      { method: "POST", body: JSON.stringify({ scope_prompt }) },
    ),

  verdictInvestigation: (
    ticketId: number,
    taskId: number,
    payload: { verdict: string; reasoning: string },
  ) =>
    request<{ ticket_status: string }>(
      `/api/tickets/${ticketId}/investigations/${taskId}/verdict`,
      { method: "POST", body: JSON.stringify(payload) },
    ),

  savePlanDraft: (id: number, markdown_body: string) =>
    request<{ plan_id: number; version: number; status: string }>(
      `/api/tickets/${id}/plan/draft`,
      { method: "PUT", body: JSON.stringify({ markdown_body }) },
    ),

  submitPlan: (id: number) =>
    request<{ approval_request: ApprovalRequestDto; ticket_status: string }>(
      `/api/tickets/${id}/plan/submit`,
      { method: "POST", body: "{}" },
    ),

  addPlanComment: (
    id: number,
    payload: { plan_version_id: number; section_key?: string; line_number?: number; comment_text: string },
  ) =>
    request<{ comment_id: number }>(`/api/tickets/${id}/plan/comments`, {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  forwardPlan: (id: number, payload: { receivers: string[]; note: string; version: number }) =>
    request<{ kind: string }>(`/api/tickets/${id}/plan/forward`, {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  diffPlan: (id: number, from: number, to: number) =>
    request<{ from_version: number; to_version: number; from_markdown: string; to_markdown: string }>(
      `/api/tickets/${id}/plan/diff?from=${from}&to=${to}`,
    ),

  createAssignment: (id: number, payload: { agent_name: string; subtask_title: string; prompt: string }) =>
    request<{ assignment_id: number; status: string }>(`/api/tickets/${id}/assignments`, {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  retryAssignment: (assignmentId: number, prompt_override?: string) =>
    request<{ run_id: number; attempt_num: number }>(`/api/assignments/${assignmentId}/retry`, {
      method: "POST",
      body: JSON.stringify({ prompt_override }),
    }),

  getAssignmentDiff: (assignmentId: number) =>
    request<{ branch: string; base_commit: string; files: string[]; unified_diff: string }>(
      `/api/assignments/${assignmentId}/diff`,
    ),

  submitReview: (
    id: number,
    payload: { assignment_id?: number; decision: "approved" | "changes_requested" | "rejected"; reasoning: string },
  ) =>
    request<{ review_id: number }>(`/api/tickets/${id}/reviews`, {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  decideApproval: (id: number, decision: "approved" | "rejected", note?: string) =>
    request<{ updated_request: ApprovalRequestDto }>(`/api/approvals/${id}/decide`, {
      method: "POST",
      body: JSON.stringify({ decision, note }),
    }),

  listEvidence: (ticketId?: number, eventType?: string) => {
    const params = new URLSearchParams();
    if (ticketId) params.set("ticket_id", String(ticketId));
    if (eventType) params.set("event_type", eventType);
    const qs = params.toString();
    return request<{ events: EvidenceEventDto[]; has_more: boolean }>(
      `/api/evidence${qs ? `?${qs}` : ""}`,
    );
  },
};
