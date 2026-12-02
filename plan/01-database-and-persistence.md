# RAVEN — Database Schema, Persistence & Media Store

## 1. SQLite Runtime Configuration & Access Pattern

- **Database file:** `.raven/raven.db` (single-project store).
- **Connection pragmas** (applied on every opened connection):
  - `PRAGMA journal_mode = WAL;`
  - `PRAGMA foreign_keys = ON;`
  - `PRAGMA busy_timeout = 5000;`
  - `PRAGMA synchronous = NORMAL;`
- **Concurrency model (`DbHandle`):**
  - Use a dedicated single-writer / bounded-reader pattern around `rusqlite`:
    - One **writer connection** owned by a dedicated `std::thread` (or `tokio::sync::Mutex<rusqlite::Connection>` dispatched via `tokio::task::spawn_blocking`) so all multi-step transactions serialize cleanly with zero `SQLITE_BUSY` lock contention.
    - Optional read-only connection pool (opened with `SQLITE_OPEN_READ_ONLY`) for concurrent HTTP `GET` queries under WAL.
  - Every state mutation that triggers an external side effect (wake-up, WS broadcast, worktree action) MUST write both the domain row(s), the `pending_events` row(s) (if external side effect needed), and the `stream_events` row (for WebSocket live/resync feed) inside **one atomic SQLite transaction**.
- **Migrations:**
  - Track applied versions in `schema_migrations(version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at TEXT NOT NULL)`.
  - Store ordered SQL files in `src/storage/migrations/` embedded via `include_str!`.

---

## 2. Complete SQLite Schema Specification

All timestamps are RFC3339 UTC strings (`TEXT`). All booleans are `INTEGER` (`0` or `1`).

### 2.1 Project & Agent Tables

> **SQLite Migration Table Order:** Create tables in strict dependency order (`project_meta` -> `agent_profiles` -> `agents` -> `runtime_sessions` -> `tickets` -> `investigation_tasks` -> `subagent_nodes` -> `plans` -> `plan_versions` -> `assignments` -> ...) so `PRAGMA foreign_keys = ON` never hits missing forward references. Never add circular foreign keys (`agents.current_assignment_id` omits a DDL `REFERENCES assignments(id)` clause and is maintained transactionally by `ExecutionService`).

#### `project_meta`
- `key TEXT PRIMARY KEY` (`'project_name'`, `'project_root'`, `'created_at'`)
- `value TEXT NOT NULL`
- `updated_at TEXT NOT NULL`

#### `agent_profiles`
Reusable role/capability templates (e.g., `ticketChecker`, `planner`, `coder`, `reviewer`, `vision`, `ticketInvestigator`, `ticketWorker`).
- `name TEXT PRIMARY KEY`
- `role TEXT NOT NULL`
- `tier TEXT NOT NULL CHECK (tier IN ('light', 'medium', 'heavy'))`
- `cli_type TEXT NOT NULL DEFAULT 'custom'` (`'opencode' | 'claude' | 'agy' | 'custom'`)
- `requires_approval INTEGER NOT NULL DEFAULT 0` (if `1`, other agents cannot send instructions without human approval)
- `can_notify_peers INTEGER NOT NULL DEFAULT 1`
- `can_create_tickets INTEGER NOT NULL DEFAULT 1`
- `can_manage_worktrees INTEGER NOT NULL DEFAULT 0` (typically `1` for `ticketChecker` / main worker)
- `prompt_pattern TEXT` (optional per-profile regex override)
- `created_at TEXT NOT NULL`

#### `agents`
Registered worker identities (survive daemon and tmux restarts).
- `id TEXT PRIMARY KEY` (UUID v4)
- `name TEXT NOT NULL UNIQUE` (lowercase handle used in `@name` and `#name`, regex `^[a-zA-Z0-9][a-zA-Z0-9_-]{0,31}$`)
- `profile_name TEXT REFERENCES agent_profiles(name)`
- `role TEXT NOT NULL`
- `tier TEXT NOT NULL CHECK (tier IN ('light', 'medium', 'heavy'))`
- `requires_approval INTEGER NOT NULL DEFAULT 0` (inherited from profile or `--heavy` flag)
- `availability TEXT NOT NULL DEFAULT 'offline' CHECK (availability IN ('available', 'busy', 'offline', 'disabled'))`
- `current_assignment_id INTEGER` (maintained transactionally by `ExecutionService`; cleared when run ends)
- `auth_token TEXT NOT NULL` (per-agent secret for IPC/MCP identity verification)
- `last_seen_at TEXT`
- `created_at TEXT NOT NULL`
- `updated_at TEXT NOT NULL`

#### `runtime_sessions`
Active or reconciled tmux pane bindings (1:1 active binding per agent, keeping history or upserting on `--here`).
- `id TEXT PRIMARY KEY` (UUID v4)
- `agent_id TEXT NOT NULL UNIQUE REFERENCES agents(id) ON DELETE CASCADE`
- `backend TEXT NOT NULL DEFAULT 'tmux'`
- `tmux_session TEXT NOT NULL`
- `tmux_window TEXT NOT NULL`
- `tmux_pane TEXT NOT NULL`
- `tmux_pane_id TEXT NOT NULL` (immutable `%N` ID from `$TMUX_PANE`)
- `tmux_target TEXT NOT NULL` (formatted `<session>:<window>.<pane>`)
- `pane_pid INTEGER`
- `current_command TEXT`
- `runtime_state TEXT NOT NULL DEFAULT 'unknown' CHECK (runtime_state IN ('starting', 'idle', 'working', 'waiting', 'stopping', 'stopped', 'failed', 'unknown', 'disconnected'))`
- `last_state_source TEXT NOT NULL DEFAULT 'probe'` (`'hook' | 'probe' | 'explicit'`)
- `last_activity_at TEXT NOT NULL`
- `reconciled_at TEXT NOT NULL`

#### `subagent_nodes`
Tracks parent-child subagent runs observed via hooks (`SubagentStop` / `SessionStart`) or investigation spawning, powering the UI Investigation Tree and Sidebar subagent counts.
- `id TEXT PRIMARY KEY` (external session/subagent run ID or generated UUID)
- `parent_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE`
- `ticket_id INTEGER REFERENCES tickets(id) ON DELETE SET NULL`
- `investigation_task_id INTEGER REFERENCES investigation_tasks(id) ON DELETE SET NULL`
- `name TEXT NOT NULL` (e.g., `ticketInvestigator`, `Investigator A`)
- `role TEXT NOT NULL`
- `status TEXT NOT NULL DEFAULT 'running' CHECK (status IN ('running', 'completed', 'failed', 'stopped'))`
- `started_at TEXT NOT NULL`
- `ended_at TEXT`
- Index: `idx_subagent_nodes_parent(parent_agent_id, status)`.

---

### 2.2 Communication & Media Tables

#### `messages`
Stores `plain` and `mention` messages ONLY. **`#agent` direct terminal injections are NEVER stored here.**
- `id INTEGER PRIMARY KEY AUTOINCREMENT` (monotonic stream ID)
- `routing_type TEXT NOT NULL CHECK (routing_type IN ('plain', 'mention'))`
- `sender_type TEXT NOT NULL CHECK (sender_type IN ('human', 'agent', 'system'))`
- `sender_name TEXT NOT NULL` (`'human'`, `'system'`, or `agents.name`)
- `abstract TEXT NOT NULL` (short summary/preview)
- `body TEXT NOT NULL`
- `priority TEXT NOT NULL DEFAULT 'normal' CHECK (priority IN ('normal', 'high', 'override'))`
- `reply_to_id INTEGER REFERENCES messages(id) ON DELETE SET NULL`
- `ticket_id INTEGER REFERENCES tickets(id) ON DELETE SET NULL` (optional link to ticket without merging stores)
- `status TEXT NOT NULL DEFAULT 'created' CHECK (status IN ('created', 'routed', 'updated', 'retracted'))`
- `created_at TEXT NOT NULL`
- `updated_at TEXT NOT NULL`
- Indexes: `idx_messages_routing_id(routing_type, id)`, `idx_messages_ticket(ticket_id, id)`, `idx_messages_sender(sender_name, id)`.

#### `message_recipients`
Normalized recipient rows (no JSON arrays for queryable relationships). For `plain`, no rows are required (addressed to `*`), or a single wildcard marker is avoided by querying `routing_type = 'plain'`. For `mention`, one row per targeted agent.
- `message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE`
- `agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE`
- `delivery_state TEXT NOT NULL DEFAULT 'pending' CHECK (delivery_state IN ('pending', 'delivered', 'gated_approval', 'acked', 'rejected'))`
- `seen_at TEXT`
- `acked_at TEXT`
- `PRIMARY KEY (message_id, agent_id)`
- Index: `idx_msg_recip_inbox(agent_id, delivery_state, message_id)`.

#### `agent_cursors`
Independent reading position per agent in the `plain` stream.
- `agent_id TEXT PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE`
- `last_seen_plain_id INTEGER NOT NULL DEFAULT 0`
- `updated_at TEXT NOT NULL`

#### `attachments`
Metadata for files stored in `.raven/media/`.
- `id TEXT PRIMARY KEY` (`sha256:<64-hex>` or UUID referencing content hash)
- `sha256 TEXT NOT NULL`
- `original_filename TEXT NOT NULL`
- `mime_type TEXT NOT NULL`
- `extension TEXT NOT NULL`
- `size_bytes INTEGER NOT NULL`
- `storage_rel_path TEXT NOT NULL` (e.g., `media/<sha256>.png`)
- `uploaded_by TEXT NOT NULL`
- `created_at TEXT NOT NULL`
- Index: `idx_attachments_sha256(sha256)`.

#### `message_attachments`
- `message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE`
- `attachment_id TEXT NOT NULL REFERENCES attachments(id) ON DELETE CASCADE`
- `PRIMARY KEY (message_id, attachment_id)`

#### `notification_requests`
Explicit wake requests created by `notify()` or `@mention` routing; coalesced per target agent.
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `target_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE`
- `requested_by TEXT NOT NULL`
- `source_type TEXT NOT NULL CHECK (source_type IN ('mention', 'explicit_notify', 'assignment'))`
- `source_ref_id TEXT` (message ID or assignment ID)
- `priority TEXT NOT NULL DEFAULT 'normal' CHECK (priority IN ('normal', 'high', 'override'))`
- `status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'dispatched', 'coalesced', 'failed', 'cancelled'))`
- `attempt_count INTEGER NOT NULL DEFAULT 0`
- `last_error TEXT`
- `created_at TEXT NOT NULL`
- `dispatched_at TEXT`
- Index: `idx_notif_pending(target_agent_id, status, created_at)`.

#### `terminal_injections_audit`
Operator-only audit trail for `#agent` direct terminal injections (separate from `messages`).
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `target_agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE`
- `operator_name TEXT NOT NULL DEFAULT 'human'`
- `injected_text TEXT NOT NULL`
- `tmux_target TEXT NOT NULL`
- `delivered INTEGER NOT NULL` (`1` delivered, `0` rejected because busy/offline)
- `rejection_reason TEXT`
- `created_at TEXT NOT NULL`

---

### 2.3 Ticketing, Investigation, Planning & Execution Tables

#### `tickets`
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `title TEXT NOT NULL`
- `description TEXT NOT NULL`
- `acceptance_criteria_json TEXT NOT NULL DEFAULT '[]'` (JSON array of `{ id, text, done }`)
- `labels_json TEXT NOT NULL DEFAULT '[]'`
- `priority TEXT NOT NULL DEFAULT 'normal' CHECK (priority IN ('low', 'normal', 'high', 'critical'))`
- `complexity TEXT CHECK (complexity IN ('low', 'medium', 'high'))`
- `status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'triage', 'awaiting_investigation_approval', 'investigating', 'layer_review', 'planning', 'awaiting_plan_approval', 'ready', 'executing', 'review', 'completed', 'blocked', 'cancelled'))`
- `previous_status TEXT` (restored when unblocking)
- `owner_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL`
- `created_by TEXT NOT NULL`
- `initial_statement TEXT` (`ticketChecker`'s initial risks, suspects, involved files)
- `investigation_plan_json TEXT` (editable list of planned layers/tasks)
- `current_layer INTEGER NOT NULL DEFAULT 0`
- `deadline_at TEXT`
- `created_at TEXT NOT NULL`
- `updated_at TEXT NOT NULL`
- Index: `idx_tickets_status(status, priority, updated_at)`.

#### `ticket_dependencies`
- `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
- `depends_on_ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
- `PRIMARY KEY (ticket_id, depends_on_ticket_id)`
- `CHECK (ticket_id != depends_on_ticket_id)`

#### `ticket_comments`
Ticket-scoped discussion (distinct from global Team Chat).
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
- `author_name TEXT NOT NULL`
- `body TEXT NOT NULL`
- `created_at TEXT NOT NULL`

#### `ticket_history`
Immutable state transition & activity log per ticket.
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
- `actor_name TEXT NOT NULL`
- `event_type TEXT NOT NULL` (`'status_changed' | 'triage_submitted' | 'layer_started' | 'plan_approved' | ...`)
- `from_value TEXT`
- `to_value TEXT`
- `metadata_json TEXT NOT NULL DEFAULT '{}'`
- `created_at TEXT NOT NULL`

#### `investigation_tasks`
Supports both layered investigation (`layer_num = 1, 2, 3...`) and parallel independent investigation tasks.
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
- `layer_num INTEGER NOT NULL DEFAULT 1`
- `title TEXT NOT NULL`
- `scope_prompt TEXT NOT NULL`
- `assigned_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL`
- `depends_on_task_id INTEGER REFERENCES investigation_tasks(id) ON DELETE SET NULL`
- `status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'running', 'awaiting_review', 'approved_complete', 'needs_deeper_layer', 'failed'))`
- `created_at TEXT NOT NULL`
- `updated_at TEXT NOT NULL`
- Index: `idx_inv_tasks_ticket(ticket_id, layer_num)`.

#### `investigation_reports`
Preserves report & checker verdict history per investigation task.
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `task_id INTEGER NOT NULL REFERENCES investigation_tasks(id) ON DELETE CASCADE`
- `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
- `author_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL`
- `report_markdown TEXT NOT NULL`
- `verdict TEXT CHECK (verdict IN ('continue', 'sufficient', 'needs_deeper_layer', 'escalate_planner', 'rejected'))`
- `checker_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL`
- `checker_reasoning TEXT`
- `failed_criteria_json TEXT NOT NULL DEFAULT '[]'`
- `evidence_refs_json TEXT NOT NULL DEFAULT '[]'` (list of `evidence_events.id`)
- `created_at TEXT NOT NULL`
- `reviewed_at TEXT`

#### `plans` & `plan_versions`
- `plans`:
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `ticket_id INTEGER NOT NULL UNIQUE REFERENCES tickets(id) ON DELETE CASCADE`
  - `active_version INTEGER NOT NULL DEFAULT 1`
  - `approved_version INTEGER` (null until human approves)
  - `created_at TEXT NOT NULL`
- `plan_versions`:
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `plan_id INTEGER NOT NULL REFERENCES plans(id) ON DELETE CASCADE`
  - `version INTEGER NOT NULL`
  - `author_name TEXT NOT NULL`
  - `markdown_body TEXT NOT NULL` (used by Vim editor)
  - `structured_json TEXT NOT NULL` (tasks, dependencies, agent assignments, affected areas, testing requirements, risks)
  - `status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'submitted', 'approved', 'rejected', 'superseded'))`
  - `created_at TEXT NOT NULL`
  - `UNIQUE (plan_id, version)`

#### `plan_comments`
Inline comments/corrections attached to specific plan versions & sections/lines.
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `plan_version_id INTEGER NOT NULL REFERENCES plan_versions(id) ON DELETE CASCADE`
- `author_name TEXT NOT NULL`
- `section_key TEXT` (e.g., `'approach'`, `'tasks'`, `'risks'`)
- `line_number INTEGER`
- `comment_text TEXT NOT NULL`
- `resolved INTEGER NOT NULL DEFAULT 0`
- `created_at TEXT NOT NULL`

#### `assignments` & `assignment_dependencies`
- `assignments`:
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
  - `plan_version_id INTEGER REFERENCES plan_versions(id) ON DELETE SET NULL`
  - `agent_id TEXT NOT NULL REFERENCES agents(id)`
  - `subtask_title TEXT NOT NULL`
  - `prompt TEXT NOT NULL`
  - `status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'blocked_by_dep', 'awaiting_approval', 'ready', 'running', 'review', 'completed', 'failed', 'cancelled'))`
  - `created_at TEXT NOT NULL`
  - `updated_at TEXT NOT NULL`
  - Index: `idx_assignments_agent_status(agent_id, status)`.
- `assignment_dependencies`:
  - `assignment_id INTEGER NOT NULL REFERENCES assignments(id) ON DELETE CASCADE`
  - `depends_on_assignment_id INTEGER NOT NULL REFERENCES assignments(id) ON DELETE CASCADE`
  - `PRIMARY KEY (assignment_id, depends_on_assignment_id)`

#### `execution_runs`
Each attempt to execute an assignment (retries append new rows; history is never overwritten).
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `assignment_id INTEGER NOT NULL REFERENCES assignments(id) ON DELETE CASCADE`
- `agent_id TEXT NOT NULL REFERENCES agents(id)`
- `attempt_num INTEGER NOT NULL`
- `status TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'running', 'succeeded', 'failed', 'cancelled'))`
- `result_summary TEXT`
- `error_message TEXT`
- `started_at TEXT NOT NULL`
- `ended_at TEXT`
- `UNIQUE (assignment_id, attempt_num)`

#### `workspaces` & `workspace_history`
- `workspaces`:
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
  - `assignment_id INTEGER NOT NULL UNIQUE REFERENCES assignments(id) ON DELETE CASCADE`
  - `agent_id TEXT NOT NULL REFERENCES agents(id)`
  - `path TEXT NOT NULL` (e.g., `.raven/worktrees/12/assignment-31`)
  - `git_branch TEXT NOT NULL` (e.g., `raven/t12/a31`)
  - `base_commit TEXT NOT NULL`
  - `head_commit TEXT`
  - `lifecycle_state TEXT NOT NULL DEFAULT 'provisioning' CHECK (lifecycle_state IN ('provisioning', 'active', 'awaiting_review', 'merged', 'cleaned', 'failed'))`
  - `created_at TEXT NOT NULL`
  - `updated_at TEXT NOT NULL`
  - Index: `idx_workspaces_ticket(ticket_id, lifecycle_state)`.
- `workspace_history`:
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE`
  - `event TEXT NOT NULL` (`'created' | 'commit_detected' | 'conflict_warning' | 'merged' | 'cleaned'`)
  - `details_json TEXT NOT NULL DEFAULT '{}'`
  - `created_at TEXT NOT NULL`

#### `evidence_events`, `test_results`, `review_records`
- `evidence_events` (append-only hook telemetry):
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `dedup_key TEXT NOT NULL UNIQUE`
  - `event_type TEXT NOT NULL` (`'PostToolUse' | 'SubagentStop' | 'TaskCompleted' | 'SessionStart' | 'SessionEnd'`)
  - `agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL`
  - `subagent_node_id TEXT REFERENCES subagent_nodes(id) ON DELETE SET NULL`
  - `ticket_id INTEGER REFERENCES tickets(id) ON DELETE SET NULL`
  - `investigation_task_id INTEGER REFERENCES investigation_tasks(id) ON DELETE SET NULL`
  - `assignment_id INTEGER REFERENCES assignments(id) ON DELETE SET NULL`
  - `execution_run_id INTEGER REFERENCES execution_runs(id) ON DELETE SET NULL`
  - `tool_name TEXT`
  - `args_redacted_json TEXT NOT NULL DEFAULT '{}'`
  - `result_summary TEXT`
  - `observed_at TEXT NOT NULL`
  - `ingested_at TEXT NOT NULL`
  - Indexes: `idx_evidence_ticket(ticket_id, id)`, `idx_evidence_agent(agent_id, id)`, `idx_evidence_task(investigation_task_id, id)`.
- `test_results`:
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
  - `assignment_id INTEGER REFERENCES assignments(id) ON DELETE SET NULL`
  - `execution_run_id INTEGER REFERENCES execution_runs(id) ON DELETE SET NULL`
  - `command TEXT NOT NULL`
  - `exit_code INTEGER NOT NULL`
  - `passed INTEGER NOT NULL`
  - `output_excerpt TEXT NOT NULL`
  - `recorded_at TEXT NOT NULL`
- `review_records`:
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE`
  - `assignment_id INTEGER REFERENCES assignments(id) ON DELETE SET NULL`
  - `reviewer_name TEXT NOT NULL` (`agents.name` or `'human'`)
  - `decision TEXT NOT NULL CHECK (decision IN ('approved', 'changes_requested', 'rejected'))`
  - `reasoning TEXT NOT NULL`
  - `failed_criteria_json TEXT NOT NULL DEFAULT '[]'`
  - `evidence_refs_json TEXT NOT NULL DEFAULT '[]'`
  - `created_at TEXT NOT NULL`

---

### 2.4 Approvals, Outbox & Real-time Streaming Tables

#### `approval_requests` & `approval_decisions`
- `approval_requests`:
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `operation_type TEXT NOT NULL CHECK (operation_type IN ('plan_execution', 'heavy_agent_instruction', 'assignment_start', 'merge_integration', 'restricted_action'))`
  - `target_entity_type TEXT NOT NULL` (`'plan_version' | 'message' | 'assignment' | 'workspace'`)
  - `target_entity_id TEXT NOT NULL`
  - `target_version INTEGER` (used for plan version pinning)
  - `requested_by TEXT NOT NULL`
  - `summary TEXT NOT NULL`
  - `payload_snapshot_json TEXT NOT NULL` (exact operation details at request time)
  - `status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected', 'superseded'))`
  - `created_at TEXT NOT NULL`
  - Index: `idx_approvals_status(status, created_at)`.
- `approval_decisions` (immutable):
  - `id INTEGER PRIMARY KEY AUTOINCREMENT`
  - `request_id INTEGER NOT NULL UNIQUE REFERENCES approval_requests(id) ON DELETE CASCADE`
  - `decision TEXT NOT NULL CHECK (decision IN ('approved', 'rejected'))`
  - `decided_by TEXT NOT NULL DEFAULT 'human'`
  - `note TEXT`
  - `decided_at TEXT NOT NULL`

#### `pending_events` (Transactional Outbox for Recoverable Side Effects)
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `event_kind TEXT NOT NULL` (`'dispatch_wake' | 'deliver_assignment' | 'provision_worktree' | 'cleanup_worktree'`)
- `coalesce_key TEXT` (e.g., `wake:<agent_id>` so duplicate pending wakes merge)
- `payload_json TEXT NOT NULL`
- `status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'processing', 'done', 'dead_letter'))`
- `attempts INTEGER NOT NULL DEFAULT 0`
- `next_attempt_at TEXT NOT NULL`
- `last_error TEXT`
- `created_at TEXT NOT NULL`
- Index: `idx_pending_events_due(status, next_attempt_at)`.

#### `stream_events` (Monotonic Sequence Log for WebSocket Resync)
- `seq INTEGER PRIMARY KEY AUTOINCREMENT`
- `event_type TEXT NOT NULL`
- `entity_type TEXT NOT NULL`
- `entity_id TEXT NOT NULL`
- `payload_json TEXT NOT NULL`
- `created_at TEXT NOT NULL`

#### `audit_events`
- `id INTEGER PRIMARY KEY AUTOINCREMENT`
- `actor TEXT NOT NULL`
- `action TEXT NOT NULL`
- `target_type TEXT`
- `target_id TEXT`
- `details_json TEXT NOT NULL DEFAULT '{}'`
- `created_at TEXT NOT NULL`

---

## 3. Media Storage Specification (`.raven/media/`)

- **Upload flow:**
  1. Receive bytes + `original_filename` + `mime_type` via HTTP `POST /api/media` (multipart or raw binary).
  2. Validate size `<= config.media.max_file_bytes` and extension in `config.media.allowed_extensions` (infer safe extension from MIME type if filename missing).
  3. Compute `sha256` hex digest.
  4. Write atomically to `.raven/media/<sha256>.<ext>` (write `.tmp` then `rename` if not already present; deduplicate by hash).
  5. Insert or fetch existing row in `attachments` with `id = "sha256:" + <sha256>`.
- **Retrieval flow:**
  - HTTP `GET /api/media/{id}` streams the file with `Content-Type` and `Cache-Control: public, max-age=31536000, immutable`.
  - MCP `get_attachment(attachment_id)` validates caller is a registered agent, checks `attachments`, and returns `{ attachment_id, abs_path, rel_path, mime_type, size_bytes, original_filename }` so vision agents can inspect the local file directly without embedding base64 blobs in chat messages.
