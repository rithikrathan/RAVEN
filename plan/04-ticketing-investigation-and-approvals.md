# RAVEN — Ticketing, Layered Investigation, Planning, Telemetry & Approvals

## 1. Domain Entity Separation

RAVEN strictly separates six concerns so progress, retries, and audits never overwrite each other:
1. **`Ticket`** — The overall goal/problem (`#142 Fix encoder signal parsing`).
2. **`InvestigationTask` & `InvestigationReport`** — Scoped exploration tasks (layered or parallel) and checker verdicts.
3. **`Plan` & `PlanVersion`** — Versioned, editable, human-approved execution blueprints.
4. **`Assignment`** — A scoped unit of implementation work assigned to a specific agent, with optional dependency edges.
5. **`ExecutionRun`** — A single attempt (`attempt_num = 1, 2, ...`) to execute an assignment; retries append new runs.
6. **`Workspace`** — An isolated Git worktree (`.raven/worktrees/<ticket_id>/assignment-<id>`) bound 1:1 to an `Assignment`.

---

## 2. Ticket State Machine (`src/domain/ticketing.rs`)

### 2.1 Allowed Status Values
`open`, `triage`, `awaiting_investigation_approval`, `investigating`, `layer_review`, `planning`, `awaiting_plan_approval`, `ready`, `executing`, `review`, `completed`, `blocked`, `cancelled`.

### 2.2 Validated Transition Table
| From | To | Permitted Actors | Guard / Side Effect |
| --- | --- | --- | --- |
| `open` | `triage` | `human`, `ticketChecker` | Assigns `owner_agent_id` if unset |
| `triage` | `awaiting_investigation_approval` | `human`, `ticketChecker` | Requires non-empty `initial_statement` & `investigation_plan_json` |
| `triage` | `planning` | `human`, `ticketChecker` | Allowed when `complexity == 'low'` and no investigation needed |
| `awaiting_investigation_approval` | `investigating` | `human` | Approval decision recorded; unlocks Layer 1 `investigation_tasks` |
| `investigating` | `layer_review` | `ticketInvestigator`, `ticketChecker`, `human` | At least one layer report submitted |
| `layer_review` | `investigating` | `ticketChecker`, `human` | Checker verdict is `needs_deeper_layer` and Layer N+1 task approved |
| `layer_review` | `planning` | `ticketChecker`, `human` | Checker verdict is `sufficient` or `escalate_planner` |
| `planning` | `awaiting_plan_approval` | `planner`, `ticketChecker`, `human` | Creates `plan_versions` (`status = 'submitted'`) + `approval_requests` |
| `awaiting_plan_approval` | `planning` | `human`, `planner` | Plan rejected or edited (`new_version` created, approval reset) |
| `awaiting_plan_approval` | `ready` | `human` (via approval decision) | Immutable `approval_decisions('approved')` recorded for `active_version` |
| `ready` | `executing` | `system`, `ticketChecker`, `human` | At least one assignment dispatched/running |
| `executing` | `review` | `system`, `coder`, `reviewer`, `human` | All active assignments in `review` or `completed` |
| `review` | `executing` | `reviewer`, `ticketChecker`, `human` | Changes requested; creates new run / reopens assignment |
| `review` | `completed` | `human` | Requires explicit human merge/completion approval |
| Any non-terminal | `blocked` | `human`, `ticketChecker`, `planner`, `reviewer` | Saves `previous_status` |
| `blocked` | `<previous_status>` | `human`, `ticketChecker` | Unblocks back to saved `previous_status` |
| Any non-completed | `cancelled` | `human` | Prevents further assignment dispatch; keeps history |
| `completed` / `cancelled` | `open` | `human` | Explicit reopen action |

All transitions append a row to `ticket_history` and emit `stream_events('ticket.updated')`. Invalid transitions return `INVALID_TRANSITION`.

---

## 3. Layered Investigation Lifecycle

1. **Initial Triage (`ticketChecker`):**
   - `ticketChecker` inspects context, ranks `complexity` (`low | medium | high`), writes `initial_statement` (risks, failure modes, primary suspects, involved files), and populates `investigation_plan_json` (Layer 1: surface/entry points, Layer 2: state/data flow, Layer 3: edge cases/dependencies).
   - Creates Layer 1 `investigation_tasks` (`status = 'pending'`) and transitions ticket to `awaiting_investigation_approval`.
2. **Human Optimization Gate:**
   - Operator inspects the ticket's **Investigation** tab, edits/trims layers or `scope_prompt`s to save tokens, and clicks **Approve Investigation**.
   - Approved tasks transition to `'approved'`, ticket moves to `'investigating'`, and targeted `@` mention (or subagent spawn instruction) dispatches Layer 1 to `ticketInvestigator` (or parent coordinator).
3. **Layer Execution & Hook Telemetry:**
   - Investigator runs strictly scoped to Layer N (`1 Subagent Run = 1 Investigation Layer`).
   - While running, CLI hooks (`PostToolUse` / `SubagentStop`) stream observed tool calls into `evidence_events` via `telemetry.sock`.
   - Investigator submits findings via `submit_layer_report`, creating `investigation_reports` and moving task to `awaiting_review`.
4. **Checker Verdict & Next-Layer Gate:**
   - `ticketChecker` reads the report **and** the actual `evidence_events` trace (preventing shallow skimming) and emits a verdict:
     - `sufficient` -> transitions ticket to `planning` (or `ticketChecker` drafts plan directly for `low`/`medium`).
     - `needs_deeper_layer` -> appends Layer N+1 task with narrowed file targets; human reviews Layer N report + trace + Layer N+1 prompt and approves next layer.
     - `escalate_planner` -> assigns `planner` agent for high-complexity planning.

---

## 4. Plan Versioning, Vim Editor Sync & Diffs

- **`plans` & `plan_versions`:**
  - Each ticket has 1 `plans` record and N immutable-once-submitted `plan_versions` (`v1`, `v2`, ...).
  - Saving a draft in the React Vim Plan Editor (`PUT /api/tickets/:id/plan/draft`) upserts `plans` + `plan_versions(version = 1, status = 'draft')` if none exists yet, or updates the current `draft` version **without** sending anything to agents or creating an approval request.
  - Editing an already `submitted` or `approved` plan automatically forks a new `plan_versions` row (`version = max + 1`, `status = 'draft'`), marks prior `approved` version `superseded` once submitted, and clears `plans.approved_version` (forcing explicit re-approval of the new version).
- **Inline Comments (`plan_comments`):**
  - Human can attach comments to `{ plan_version_id, section_key, line_number, comment_text }`.
  - Forwarding edited content + unresolved comments to `@planner` or `@coder-1` explicitly sends a targeted `@mention` message referencing `ticket_id` and `plan_version` ONLY when the operator clicks **Forward to Agents**.
- **Version Diffs:**
  - HTTP endpoint `GET /api/tickets/:id/plan/diff?from=1&to=2` (or client-side `diff` lib over `markdown_body`) displays line-by-line additions/removals.

---

## 5. Assignments, Dependency DAG, Runs & Worktrees

1. **Creating Assignments (`assign_worker`):**
   - Guard: ticket must be `ready` or `executing` (with `plans.approved_version IS NOT NULL`, unless operator explicitly overrides on a `low` ticket).
   - Creates `assignments` row + `assignment_dependencies` rows.
   - Evaluates dependencies:
     - If any `depends_on_assignment_id` has `status != 'completed'`, set `assignments.status = 'blocked_by_dep'`.
     - Else if target agent has `requires_approval == 1` (`heavy`) and caller is non-human, set `assignments.status = 'awaiting_approval'` and create `approval_requests('assignment_start')`.
     - Else set `assignments.status = 'ready'`.
2. **Dispatching & Worktree Provisioning:**
   - Worktrees are provisioned when an assignment enters `ready` (coordinated by `ticketChecker` / main worker or daemon outbox `provision_worktree`):
     - `GitWorktreeAdapter::create_worktree(ticket_id, assignment_id, base_ref)` creates `.raven/worktrees/<ticket_id>/assignment-<assignment_id>` on branch `raven/t<ticket_id>/a<assignment_id>`.
     - Creates `execution_runs` (`attempt_num = 1`, `status = 'running'`), sets `assignments.status = 'running'`, sets `agents.current_assignment_id = assignment_id`, and dispatches targeted `@agent` message containing `{ ticket_id, assignment_id, run_id, worktree_path, git_branch, prompt }`.
3. **Completion & Downstream Unlock:**
   - When agent calls `submit_assignment_result(assignment_id, status, summary, test_results)`:
     - Updates current `execution_runs` row (`ended_at`, `status`, `result_summary`), saves `test_results`, sets `agents.current_assignment_id = NULL`.
     - On `succeeded`: sets `assignments.status = 'review'`, `workspaces.lifecycle_state = 'awaiting_review'`.
     - On `failed`: sets `assignments.status = 'failed'` (human/checker can trigger **Retry**, which keeps old run and creates `attempt_num + 1`).
   - Once an assignment is marked `completed` (after review approval), `ExecutionService::unlock_dependents(assignment_id)` checks all `blocked_by_dep` assignments depending on it and promotes those whose dependencies are now all `completed`.
4. **Controlled Integration & Cleanup:**
   - `GitWorktreeAdapter::detect_overlapping_files(ticket_id)` flags potential merge conflicts between sibling worktrees.
   - Final merge / completion requires `approval_requests('merge_integration')` approved by human before transitioning ticket to `completed` and marking worktrees eligible for `cleanup_worktree`.

---

## 6. Hook Telemetry & Evidence Ingestion (`raven hook`)

### 6.1 CLI Invocation
Agent CLIs (Claude Code, OpenCode, etc.) configure hooks to run:
`raven hook <event_type> --agent <agent_name>` (or omit `--agent` to resolve via `$TMUX_PANE` in `runtime_sessions`).

### 6.2 Normalization & Redaction (`src/domain/telemetry.rs`)
Incoming stdin JSON varies across CLIs. `TelemetryService` normalizes into:
```text
NormalizedEvidence {
  dedup_key: sha256(agent_id + event_type + tool_name + observed_at + canonical_args),
  event_type: "PostToolUse" | "SubagentStop" | "TaskCompleted" | "SessionStart" | "SessionEnd",
  agent_id: AgentId,
  subagent_node_id: Option<String>,
  tool_name: Option<String>,
  args_redacted: JsonValue,
  result_summary: Option<String>,
  observed_at: DateTimeUtc
}
```
- **Redaction:** Recursively traverse `args` JSON; for any key matching `config.security.redact_keys` (case-insensitive substring match: `token`, `secret`, `password`, `api_key`, `authorization`) or values matching bearer/API-key patterns, replace value with `"[REDACTED]"`. Truncate huge string values (> 2048 chars) with `"...[truncated N bytes]"`.
- **Association:** Resolve active `agents.current_assignment_id`, latest running `execution_runs.id`, and active `investigation_tasks.id` for that agent/subagent so evidence automatically links to the right ticket and layer.
- **Runtime State Side Effects:**
  - `PostToolUse` / `SessionStart` -> updates `runtime_sessions.runtime_state = 'working'`, `last_state_source = 'hook'`, `last_activity_at = now`.
  - `SubagentStop` -> marks `subagent_nodes.status = 'completed'`, `ended_at = now`, emits `stream_events('evidence.appended')`.
- **Deduplication:** `INSERT OR IGNORE INTO evidence_events` on `dedup_key` ensures hook retries never create duplicate trace rows.

---

## 7. Approval & Permission Engine (`src/services/approval_service.rs`)

### 7.1 Approval-Gated Operations
1. `plan_execution`: Triggered by `submit_plan`. Approving updates `plan_versions.status = 'approved'`, sets `plans.approved_version = version`, transitions ticket to `ready`.
2. `heavy_agent_instruction`: Triggered when a non-human agent `@mention`s an agent with `requires_approval = 1`. Approving flips `message_recipients.delivery_state` from `'gated_approval'` to `'pending'`, creates `notification_requests`, and queues `dispatch_wake`. Rejecting sets `delivery_state = 'rejected'` so it never reaches the heavy agent's inbox and displays clearly as rejected in the UI.
3. `assignment_start`: Triggered when assigning work to a `requires_approval = 1` agent from a non-human actor. Approving sets `assignments.status = 'ready'` and triggers worktree/dispatch.
4. `merge_integration`: Triggered before merging worktree branch or marking ticket `completed`.
5. `restricted_action`: Extensible gate for custom protected operations.

### 7.2 Immutability Rule
- `approval_decisions` is insert-only (`UNIQUE(request_id)`).
- Once a request is `approved` or `rejected`, it can never be mutated; modifying the target plan or message creates a brand-new `approval_requests` row for the new version/ID and marks any pending prior request `'superseded'`.
