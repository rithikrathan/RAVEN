# RAVEN — Daemon Lifecycle, Local IPC, Dispatcher & Tmux/Git Runtime

## 1. Daemon Lifecycle (`ravend` / `raven daemon`)

One `ravend` process manages **one project root** (resolved by walking up from `cwd` to find `.raven/`, or using `--project <path>`).

### 1.1 Startup Sequence
1. Locate `.raven/` (or fail with clear error instructing `raven init`, unless `--auto-init` is passed).
2. Check `.raven/daemon.pid`:
   - If present, check whether the recorded PID is alive (`kill -0` / `/proc/<pid>`).
   - If alive and `daemon.sock` responds to `daemon.ping`, abort with `DaemonAlreadyRunning`.
   - If stale, remove stale `.raven/daemon.pid`, `.raven/ipc/daemon.sock`, and `.raven/ipc/telemetry.sock`.
3. Open `DbHandle` on `.raven/raven.db` and run pending migrations.
4. Load `.raven/config.toml` into `RavenConfig`.
5. Run **Startup Reconciliation** (`Reconciler::reconcile_on_boot()`):
   - Query live tmux panes via `TmuxAdapter::list_all_panes()`.
   - Match persisted `runtime_sessions` by `tmux_pane_id` (`%N`) first, then `tmux_target`.
   - Update `tmux_target` if a pane moved windows/indices; mark missing panes `disconnected` (never delete agent identities).
   - Reset any `pending_events` stuck in `processing` back to `pending` so interrupted side effects recover automatically.
6. Write `.raven/daemon.pid` (`{ pid, started_at, project_root, http_port }`) atomically.
7. Start subsystems concurrently on the Tokio runtime:
   - `IpcServer` on `.raven/ipc/daemon.sock` (permissions `0600`).
   - `TelemetryServer` on `.raven/ipc/telemetry.sock` (permissions `0600`).
   - `EventDispatcher` background task (consumes `pending_events`).
   - `RuntimeMonitor` background task (polls pane states & terminal stream subscribers).
   - Axum HTTP + WebSocket server on `config.server.http_host:http_port`.
8. On `SIGINT` / `SIGTERM` or `daemon.shutdown` IPC:
   - Stop accepting new connections, flush pending DB writes, close sockets, remove `.raven/daemon.pid`.
   - **Never kill tmux panes** on daemon shutdown.

---

## 2. Local IPC Protocol (`daemon.sock` & `telemetry.sock`)

### 2.1 Wire Framing
- Transport: Unix Domain Stream Socket (`tokio::net::UnixListener` / `UnixStream`).
- Framing: **Newline-delimited JSON (NDJSON)** — one UTF-8 JSON object terminated by `\n`, max line size `4 MiB` (`4_194_304` bytes).
- Requests and responses share a `req_id` string so one persistent connection (e.g., from `raven mcp`) can pipeline calls safely.

### 2.2 Envelope Pseudocode
```text
IpcRequest {
  req_id: String,
  auth: Option<{ agent_name: String, auth_token: String }>,
  method: String,
  params: JsonValue
}

IpcResponse {
  req_id: String,
  ok: bool,
  result: Option<JsonValue>,
  error: Option<{ code: String, message: String, details: Option<JsonValue> }>
}
```

### 2.3 Authentication & Identity Binding
- **Operator/CLI methods** (`daemon.ping`, `daemon.status`, `daemon.shutdown`, `agent.register`, `agent.unregister`, `agent.list`): permitted for local same-UID Unix socket callers (`SO_PEERCRED` matches daemon UID, enforced automatically by `0600` socket permissions).
- **Agent MCP methods** (`mcp.*`): require `auth = { agent_name, auth_token }`:
  - `raven register --here -n <name>` writes/returns the agent's `auth_token` (also persisted in `agents.auth_token` and optionally written to `.raven/tokens/<name>.token` with `0600` permissions so `raven mcp --agent <name>` can read it automatically without exposing it in git).
  - `ravend` validates `auth_token` against `agents.auth_token` in SQLite.
  - The authenticated `agent_id` is passed into `services::*` from the server session—tool arguments **never** override caller identity.

### 2.4 IPC Error Codes
| Code | Meaning |
| --- | --- |
| `UNAUTHORIZED` | Missing or invalid agent `auth_token` |
| `FORBIDDEN` | Agent role/policy prohibits operation or requires approval |
| `NOT_FOUND` | Agent, ticket, message, attachment, or pane not found |
| `INVALID_INPUT` | Validation failure, unknown `@handle`, malformed args |
| `INVALID_TRANSITION` | Ticket/assignment/plan state machine rejected transition |
| `AGENT_BUSY` | Direct `#` injection or unsafe wake blocked because pane is busy |
| `CONFLICT` | Duplicate registration/state conflict |
| `INTERNAL` | Unexpected SQLite, tmux, or git subprocess failure |

### 2.5 `telemetry.sock` Fast Path
- Accepts single NDJSON `HookEnvelope` per connection from `raven hook <event>`, validates basic fields, pushes onto an in-memory bounded `mpsc` channel (or returns `ok: true` immediately once queued/written), so CLI hooks exit in `< 20ms` without blocking the agent CLI.

---

## 3. Durable Event Dispatcher (`src/app/dispatcher.rs`)

### 3.1 Outbox Execution Loop
```text
loop {
  wait for wake_signal OR config.daemon.dispatcher_poll_interval_ms
  rows = db.claim_due_pending_events(limit = 32, now = utc_now())
  // claim sets status = 'processing' atomically in SQLite
  for event in rows {
    match dispatch_event(event).await {
      Ok(()) => db.mark_event_done(event.id),
      Err(Retryable(msg)) => {
        if event.attempts + 1 >= max_attempts {
          db.mark_event_dead_letter(event.id, msg)
          emit stream_event('system.event_failed', ...)
        } else {
          backoff = min(30s, 500ms * 2^attempts)
          db.reschedule_event(event.id, attempts + 1, now + backoff, msg)
        }
      }
      Err(Fatal(msg)) => db.mark_event_dead_letter(event.id, msg)
    }
  }
}
```

### 3.2 Supported `pending_events` Kinds
- `dispatch_wake` (`coalesce_key = "wake:<agent_id>"`):
  - Before inserting a new `dispatch_wake`, SQLite checks if an un-processed `dispatch_wake` already exists for that `coalesce_key`; if so, it keeps one pending row instead of flooding the pane.
  - On execution: inspect target pane idle state via `RuntimeAdapter`. If `idle` (`can_inject = true` and `in_shell = false`), run two-step wake injection and mark matching `notification_requests` as `dispatched`. If `working` / `starting` / `waiting`, return `Retryable("pane busy")` to retry after backoff without injecting mid-turn. If `stopped` (`in_shell = true`, agent CLI exited back to shell) or `disconnected`, do **not** inject `"wakey wakey..."` into a raw shell; mark pending or reschedule with `10s` backoff and emit a stream alert if dead-lettered.
- `provision_worktree`: creates Git worktree for an approved, dependency-satisfied assignment, then updates `workspaces.lifecycle_state = 'active'` and queues assignment notification.
- `cleanup_worktree`: removes worktree only after verifying `assignments.status IN ('completed', 'cancelled')` and `workspaces.lifecycle_state IN ('merged', 'cleaned')`.

---

## 4. `RuntimeAdapter` Trait & `TmuxAdapter`

Keep all tmux CLI calls behind an async `RuntimeAdapter` trait so unit tests can substitute a `MockRuntimeAdapter`:

```text
trait RuntimeAdapter {
  async fn resolve_pane_by_id(pane_id: &str) -> Result<PaneInfo>
  async fn list_all_panes() -> Result<Vec<PaneInfo>>
  async fn inspect_pane_state(pane_id: &str, cli_type: &str, custom_regex: Option<&str>) -> Result<PaneProbe>
  async fn send_keys_two_step(pane_id: &str, text: &str) -> Result<()>
  async fn capture_pane(pane_id: &str, scrollback_lines: usize) -> Result<String>
}
```

### 4.1 Dynamic Registration (`raven register --here`)
1. CLI reads `TMUX_PANE` from environment (fails with actionable message if not running inside tmux).
2. CLI sends `agent.register` to `daemon.sock` with `{ name, role, tier, cli_type, requires_approval, pane_id: $TMUX_PANE }`.
3. `TmuxAdapter::resolve_pane_by_id($TMUX_PANE)` executes:
   - `tmux display-message -p -t <pane_id> "#{session_name}\t#{window_index}\t#{pane_index}\t#{pane_id}\t#{pane_pid}\t#{pane_current_command}"`
4. Daemon upserts `agents` (preserving `id` and `auth_token` if agent name already exists, or generating new UUID + `auth_token`) and upserts `runtime_sessions` with fresh `tmux_target` and `tmux_pane_id`.
5. CLI prints registration summary and writes `.raven/tokens/<name>.token` (`0600`) so `raven mcp --agent <name>` authenticates seamlessly.

### 4.2 Pane-Bound Idle Detection (`inspect_pane_state`)
Never rely solely on terminal silence or a single generic regex:
1. Run `tmux list-panes -a -F "#{pane_id}\t#{pane_active}\t#{pane_in_mode}\t#{pane_pid}\t#{pane_current_command}"` (or filter by `pane_id`) and check if `pane_id` exists. If missing -> `RuntimeState::Disconnected`.
2. Check if recent lifecycle hooks (`PostToolUse` < 5s ago, or `SessionStart` without `SubagentStop`) or explicit agent status indicate `working` -> prefer hook signal when fresh (`last_state_source = 'hook'`).
3. If `pane_in_mode == 1` (user is in tmux copy-mode/scrollback) -> report `waiting` / unsafe to inject (`can_inject = false`) so keystrokes never corrupt copy-mode.
4. Check `pane_current_command`:
   - If in `config.tmux.shell_commands` (`bash`, `zsh`, `fish`, `sh`): pane dropped to raw shell (agent CLI not active) -> `RuntimeState::Stopped` (`in_shell = true`, `can_inject_wake = false` so `EventDispatcher` never executes wake strings in bash; operator `#inject` returns a clear warning unless explicit terminal interactive mode is unlocked).
5. Capture last 15 lines via `tmux capture-pane -p -t <pane_id> -S -15`:
   - Match trimmed trailing non-empty lines against the agent's `cli_type` regex from `config.toml` (or profile `prompt_pattern`) AND verify input line after prompt has no unsent typed operator draft text (empty prompt line).
   - If prompt matches empty input box -> `idle` (`can_inject = true`).
   - If streaming/spinner indicators or active child process without prompt -> `working` (`can_inject = false`).
   - Otherwise -> `unknown` (`can_inject = false`).

### 4.3 Two-Step Safe Keystroke Injection (`send_keys_two_step`)
Matches project rule in `AGENTS.md`:
1. Normalize input to single-line (reject or replace embedded `\r`/`\n` with spaces for wake messages; for `#inject`, validate safe single-line or explicit multi-line policy).
2. Step 1: `tmux send-keys -t <pane_id> -l -- <text>` (`-l` sends literal text, preventing tmux key-name interpretation).
3. Brief 30ms pause (lets TUI input boxes process literal buffer).
4. Step 2: `tmux send-keys -t <pane_id> Enter`.

### 4.4 Terminal Snapshot & Live Streaming
- On WebSocket subscription to `terminal:<agent_name>`, daemon immediately sends `terminal.snapshot` using `tmux capture-pane -p -e -t <pane_id> -S -<scrollback_lines>` (`-e` preserves ANSI colors for `xterm.js`).
- While >= 1 WebSocket client is watching `terminal:<agent_name>`, `RuntimeMonitor` captures pane output every `terminal_stream_interval_ms` (250ms), hashes/compares against previous snapshot in memory (`DashMap<AgentId, String>`), and broadcasts `terminal.output` only when content changes.

---

## 5. `GitWorktreeAdapter` Specification (`src/adapters/git.rs`)

Worktrees are assigned to execution assignments and coordinated by `ticketChecker` / main worker or daemon automation:
- **Path:** `.raven/worktrees/<ticket_id>/assignment-<assignment_id>`
- **Branch:** `raven/t<ticket_id>/a<assignment_id>`
- **Operations:**
  1. `create_worktree(ticket_id, assignment_id, base_ref)`:
     - Resolve `base_commit = git rev-parse <base_ref | HEAD>`.
     - Run `git worktree add -b raven/t<ticket_id>/a<assignment_id> <path> <base_commit>`.
     - Record `workspaces` row + `workspace_history('created')`.
  2. `inspect_diff(worktree_path, base_commit)`:
     - Return changed file stats (`git diff --numstat <base_commit>..HEAD` + `git status --porcelain`) and unified diff (`git diff <base_commit>..HEAD`) for the UI Review & Execution tabs.
  3. `detect_overlapping_files(ticket_id)`:
     - Compare modified file sets across all active `workspaces` for the same ticket (or across open assignments) and emit a `conflict_warning` in `workspace_history` + ticket activity if two parallel assignments edit the same path.
  4. `cleanup_worktree(worktree_path, branch_name)`:
     - Guard: refuse if `assignments.status` is `'running'` or `'review'` or `workspaces.lifecycle_state` is `'active'` or `'awaiting_review'`.
     - Run `git worktree remove <path>` (never `--force` unless explicitly requested by human operator on cancelled assignment).
