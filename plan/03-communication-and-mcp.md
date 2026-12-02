# RAVEN — Communication System & MCP Server (`raven mcp`)

## 1. Three-Mode Communication Contract

| Mode | Trigger | Persistence | Visibility | Notification |
| --- | --- | --- | --- | --- |
| `plain` | Human text without leading `#` or valid `@handle`, OR MCP `send_message(receivers=["*"])` | `messages` (`routing_type='plain'`) | Global Chat + every agent's bottom `global_plain` feed via cursor | None (passive context) |
| `@mention` | Message containing valid `@agent` reference(s), OR MCP `send_message(receivers=["@a", ...])` | `messages` (`routing_type='mention'`) + `message_recipients` rows | Global Chat (human UI) + **only** addressed agents' `top_mentions` inbox | Coalesced `notify` wake via `pending_events` (gated if target is `heavy` & sender is non-human) |
| `#inject` | Leading `#agent_name <text>` in human web composer ONLY | `terminal_injections_audit` ONLY (**never** `messages`) | Operator terminal/audit log ONLY; invisible to MCP `read_messages` | Direct `tmux send-keys` if pane is safe/idle; rejected if busy |
| `notify()` | MCP `notify(agent_name)` | `notification_requests` + `pending_events` | Sidebar/activity status | Coalesced wake injection (`"wakey wakey, check if you got some notifications"`) |

---

## 2. Deterministic Message Parser & Validation (`src/domain/messaging.rs`)

Applies when parsing human composer text (and validating `receivers` from MCP):

1. **Rule 1 — Leading `#inject` check (human composer only):**
   - If trimmed input starts with `#` followed by handle token `([A-Za-z0-9][A-Za-z0-9_-]{0,31})` and whitespace (or end-of-line):
     - Extract `target_handle` and `remainder = text_after_handle.trim_start()`.
     - Verify `target_handle` exists in `agents`; if unknown, return `INVALID_INPUT` (`"Unknown agent '#<handle>'"`).
     - Reject empty `remainder`.
     - Route to `MessageService::inject_terminal(...)` — **do not** insert into `messages`.
2. **Rule 2 — `@mention` extraction:**
   - Scan text for `@([A-Za-z0-9][A-Za-z0-9_-]{0,31})` ONLY when preceded by start-of-string, whitespace, or opening punctuation `(`, `[`, `"` and followed by whitespace, punctuation `,`, `.`, `:`, `;`, `)`, `]`, or end-of-string.
   - This prevents false triggers inside email addresses (`user@example.com`), Rust attributes, or paths.
   - Look up every extracted handle in `agents`:
     - If **any** extracted `@handle` does not match a registered agent, return `INVALID_INPUT` (`"Unknown agent '@<handle>'"`) rather than silently degrading to `plain`.
   - If >= 1 valid `@handle` found -> `routing_type = 'mention'`, deduplicated `receivers`.
   - If 0 `@handle`s found -> `routing_type = 'plain'`, `receivers = ["*"]`.
3. **Rule 3 — MCP `receivers` validation:**
   - Reject empty `receivers` or coerce empty to `["*"]`? Choose explicit rule: `["*"]` means `plain`; `["@a", "@b"]` (or `["a", "b"]` normalized by stripping optional leading `@`) means `mention`.
   - **Reject ambiguous mixing** such as `["*", "@coder-1"]` with `INVALID_INPUT` (`"Cannot mix wildcard '*' with targeted recipients"`).

---

## 3. Messaging Service Operations (`src/services/message_service.rs`)

### 3.1 `send_message`
1. Validate sender identity (authenticated `agent_name` or `'human'`), `body` (non-empty unless `attachments` is non-empty, in which case default `body = "[Attachment]"`), `abstract` (optional on human composer `POST /api/messages` — auto-derived from first non-empty line of `body` truncated to 120 chars; required on MCP `send_message`, max 240 chars), `priority` (`normal | high | override`), optional `reply_to_id`, optional `ticket_id`, and `attachments` (all IDs must exist in `attachments`).
2. Inside one SQLite transaction:
   - Insert row into `messages` (`status = 'created'`, then `'routed'`).
   - Insert `message_attachments` rows.
   - If `routing_type == 'mention'`:
     - For each target `agent`:
       - Check `heavy` gating policy: if `target.requires_approval == 1` AND `sender_type == 'agent'` AND `config.security.heavy_roles_require_approval`:
         - Insert `message_recipients` with `delivery_state = 'gated_approval'`.
         - Insert `approval_requests` (`operation_type = 'heavy_agent_instruction'`, `target_entity_type = 'message'`, `target_entity_id = msg_id`, `summary = "Allow @<sender> to instruct heavy agent @<target>"`).
         - Emit `stream_events('approval.requested', ...)` — do **not** wake target yet.
       - Else:
         - Insert `message_recipients` with `delivery_state = 'pending'`.
         - Insert `notification_requests` (`source_type = 'mention'`).
         - Enqueue coalesced `pending_events` (`dispatch_wake`, `coalesce_key = "wake:<target_id>"`).
   - Insert `stream_events('message.created', ...)` with serialized message + recipients + attachments.
3. Trigger dispatcher wake signal and broadcast `stream_event` to WebSocket subscribers.

### 3.2 `read_messages`
Parameters: `scope: "inbox" | "global"` (default `"inbox"`), `limit: u32` (default `50`, max `200`), `before_plain_id: Option<i64>` (pagination cursor).
- **`scope = "inbox"`:**
  1. `top_mentions`: query `messages m JOIN message_recipients mr ON mr.message_id = m.id` where:
     - `mr.agent_id = caller.id`
     - `m.routing_type = 'mention'`
     - `m.status != 'retracted'`
     - `mr.delivery_state IN ('pending', 'delivered')` (excludes `'acked'` and `'gated_approval'`)
     - Order by `CASE m.priority WHEN 'override' THEN 0 WHEN 'high' THEN 1 ELSE 2 END, m.id ASC`.
     - Mark returned `pending` rows `seen_at = now`, `delivery_state = 'delivered'` (note: **still NOT `'acked'`**!).
  2. `global_plain`: query `messages` where:
     - `routing_type = 'plain'`
     - `status != 'retracted'`
     - `id > caller_cursor.last_seen_plain_id`
     - Order by `id ASC` `LIMIT :limit`.
  3. Advance `agent_cursors.last_seen_plain_id` to `MAX(id)` of returned `global_plain` rows (if any returned). Set `has_more_plain = true` if count == limit.
- **`scope = "global"`:**
  - Return recent `plain` messages (`ORDER BY id DESC LIMIT :limit`, reversed to chronological order, supporting `before_plain_id` pagination) without hiding messages already past cursor, plus `top_mentions` still shown so urgent mentions are never missed.

### 3.3 `ack_message`
1. Input: `message_ids: Vec<i64>`.
2. Validate every `message_id` has a `message_recipients` row for `caller.id` (reject with `FORBIDDEN` if an agent attempts to ack a message not addressed to it).
3. Update `delivery_state = 'acked'`, `acked_at = now`.
4. Emit `stream_events('message.acked', { message_ids, agent_name })` so UI receipt badges flip from `✓` (seen/delivered) to `✓✓` (acked).

### 3.4 `edit_message` & `retract_message` (Human / Authorized Sender)
- **`edit_message(id, abstract, body, attachments, priority)`:**
  - Update `messages` fields, set `status = 'updated'`, `updated_at = now`.
  - Reset `message_recipients` where `delivery_state = 'acked'` back to `'pending'` (`acked_at = NULL`) so recipients re-ingest the revised instruction in `top_mentions`.
  - Queue coalesced `dispatch_wake` for targets and emit `stream_events('message.updated')`.
- **`retract_message(id)`:**
  - Set `messages.status = 'retracted'`, `updated_at = now`.
  - Cancel pending `notification_requests` for this message.
  - Emit `stream_events('message.retracted')`. Un-acked mentions immediately disappear from `read_messages`.

### 3.5 Virtual Per-Agent Message Filters (UI & HTTP API)
Derived directly from `messages` + `message_recipients` (zero duplicate tables):
- **Agent Inbox:** `WHERE (routing_type = 'plain' OR (routing_type = 'mention' AND mr.agent_id = :agent_id AND mr.delivery_state != 'gated_approval')) AND status != 'retracted'`, sorted with un-acked mentions pinned first (optional) or chronologically.
- **Agent Outbox:** `WHERE sender_name = :agent_name AND status != 'retracted'`.
- **Agent Messages (Combined):** Union of Inbox + Outbox sorted chronologically by `id`.

---

## 4. MCP Server Specification (`raven mcp`)

### 4.1 Transport & Startup
- Command: `raven mcp [--agent <name>]`
- Reads `agent_name` from `--agent` or `RAVEN_AGENT_NAME`; reads `auth_token` from `RAVEN_AGENT_TOKEN` or `.raven/tokens/<name>.token`.
- Connects persistently to `.raven/ipc/daemon.sock`.
- Speaks **MCP JSON-RPC 2.0 over stdin/stdout** (one JSON line per message, logging exclusively to `.raven/logs/mcp-<name>.log` or stderr — **never** write non-JSON text to stdout).
- Implements standard MCP lifecycle methods:
  - `initialize` -> returns `protocolVersion: "2024-11-05"`, `capabilities: { tools: {} }`, `serverInfo: { name: "raven-mcp", version: "0.1.0" }`.
  - `notifications/initialized` -> no-op ack.
  - `tools/list` -> returns the complete tool definitions below.
  - `tools/call` -> forwards `{ name, arguments }` over `daemon.sock` with `auth`, formats result as MCP `{ content: [{ type: "text", text: JSON.stringify(result) }], isError: bool }`.

### 4.2 Messaging MCP Tools

1. **`read_messages`**
   - Input: `{ scope?: "inbox" | "global", limit?: integer (1..200, default 50), before_plain_id?: integer }`
   - Output: `{ top_mentions: MessageDto[], global_plain: MessageDto[], cursor: { last_seen_plain_id: i64, has_more_plain: bool } }`

2. **`send_message`**
   - Input: `{ abstract: string (required), body: string (required), receivers?: string[] (default ["*"]), attachments?: string[], priority?: "normal" | "high" | "override", reply_to?: integer, ticket_id?: integer }`
   - Output: `{ message_id: i64, routing_type: "plain" | "mention", status: "routed", gated_recipients: string[] }`

3. **`ack_message`**
   - Input: `{ message_ids: integer[] (non-empty, required) }`
   - Output: `{ acked_ids: integer[], acked_at: string }`

4. **`notify`**
   - Input: `{ agent_name: string (required) }`
   - Checks `caller.profile.can_notify_peers` and target existence. Schedules coalesced `dispatch_wake`.
   - Output: `{ queued: bool, target_agent: string, current_runtime_state: string }`

5. **`list_agents`**
   - Input: `{ include_offline?: boolean (default true) }`
   - Output: `{ agents: [{ name, role, tier, availability, runtime_state, requires_approval, current_assignment_id, active_subagents }] }`

6. **`get_attachment`**
   - Input: `{ attachment_id: string (required, e.g., "sha256:...") }`
   - Output: `{ attachment_id, abs_path, rel_path, original_filename, mime_type, size_bytes }`

### 4.3 Ticketing & Work MCP Tools

7. **`create_ticket`**
   - Input: `{ title: string, description: string, priority?: "low" | "normal" | "high" | "critical", acceptance_criteria?: string[], labels?: string[] }`
   - Output: `{ ticket_id: i64, status: "open" }`

8. **`get_ticket`**
   - Input: `{ ticket_id: integer }`
   - Output: Full ticket summary + investigation tasks + active plan version metadata + assignments.

9. **`list_tickets`**
   - Input: `{ status?: string, assigned_to?: string, limit?: integer }`
   - Output: `{ tickets: TicketSummaryDto[] }`

10. **`update_ticket`**
    - Input: `{ ticket_id: integer, status?: string, complexity?: "low" | "medium" | "high", initial_statement?: string, investigation_plan?: object[], note?: string }`
    - Validates transition rules in `TicketService`; updates `ticket_history`.

11. **`create_investigation_task`**
    - Input: `{ ticket_id: integer, layer_num: integer, title: string, scope_prompt: string, assigned_agent?: string, depends_on_task_id?: integer }`
    - Output: `{ task_id: i64, status: "pending" }`

12. **`submit_layer_report`**
    - Input: `{ ticket_id: integer, task_id?: integer, layer_num: integer, report: string, verdict?: "continue" | "sufficient" | "needs_deeper_layer" | "escalate_planner", evidence_refs?: integer[] }`
    - Persists `investigation_reports`, associates recent `evidence_events` from caller if `evidence_refs` omitted, and notifies `ticketChecker` / transitions task to `awaiting_review`.

13. **`submit_plan`**
    - Input: `{ ticket_id: integer, markdown_body: string, structured_plan: { overview: string, approach: string, tasks: PlanTaskDto[], affected_areas: string[], testing_requirements: string[], risks: string[] } }`
    - Creates next `plan_versions` row (`status = 'submitted'`), creates `approval_requests(operation_type='plan_execution')`, transitions ticket to `awaiting_plan_approval`.

14. **`assign_worker`**
    - Input: `{ ticket_id: integer, agent_name: string, subtask_title: string, prompt: string, depends_on_assignment_ids?: integer[], provision_worktree?: boolean }`
    - Verifies ticket has an approved plan (or `low`/`medium` checker plan approved by human). Creates `assignments` row and queues worktree provisioning if ready.

15. **`submit_assignment_result`**
    - Input: `{ assignment_id: integer, status: "succeeded" | "failed", summary: string, test_results?: [{ command, exit_code, passed, output_excerpt }] }`
    - Updates `execution_runs`, records `test_results`, transitions assignment to `review` (on success) or `failed`, and unlocks downstream dependent assignments if applicable.

16. **`submit_review`**
    - Input: `{ ticket_id: integer, assignment_id?: integer, decision: "approved" | "changes_requested" | "rejected", reasoning: string, failed_criteria?: string[], evidence_refs?: integer[] }`
    - Persists `review_records` and updates ticket/assignment state accordingly.

17. **`submit_investigation_verdict`**
    - Input: `{ ticket_id: integer, task_id: integer, report_id?: integer, verdict: "sufficient" | "needs_deeper_layer" | "escalate_planner" | "rejected", reasoning: string, failed_criteria?: string[], next_layer?: { title: string, scope_prompt: string, assigned_agent?: string } }`
    - Used by `ticketChecker` after reviewing a layer report and its `evidence_events`. Updates `investigation_reports` and transitions the ticket (`planning` or `investigating` with pending Layer N+1 task).

18. **`get_evidence`**
    - Input: `{ ticket_id?: integer, task_id?: integer, assignment_id?: integer, agent_name?: string, event_type?: string, limit?: integer (default 100) }`
    - Output: `{ events: EvidenceEventDto[] }` — lets `ticketChecker` and `reviewer` inspect observed `PostToolUse` / `SubagentStop` traces directly via MCP.

> **Deferred tools NOT in this list:** `get_repo_skeleton` and `find_references` are explicitly omitted per scope rules.
