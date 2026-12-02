# RAVEN — System Overview, Scope & Project Scaffolding

## 1. Product Identity & Scope Boundaries

**RAVEN** (`raven` CLI, `ravend` background daemon, `.raven/` project store, `raven.db` SQLite database) is a persistent, local-first coordination server for managing a team of AI agents and a human operator working on a single project repository.

> **Naming note:** Early draft notes in `docs/plan/` used `COMS` / `comsd` / `.coms/`. This implementation plan standardizes all binaries, directories, config keys, environment variables, and database paths on **RAVEN** (`raven`, `ravend`, `.raven/`, `raven.db`).

### 1.1 Strictly In Scope
1. **Single-project / single-session daemon (`ravend`):** One daemon per project root managing one `.raven/` workspace.
2. **SQLite persistence (`raven.db`):** Authoritative state store with WAL mode, versioned migrations, and a transactional outbox (`pending_events`).
3. **Dynamic tmux agent runtime & worktree isolation:** Registering existing tmux panes (`raven register --here`), pane-bound idle detection, safe two-step `tmux send-keys` wakeups, `#agent` direct terminal injection, terminal snapshot/streaming, and Git worktree management.
4. **Communication system & MCP stdio server (`raven mcp`):** `plain` broadcasts, `@agent` targeted mentions, `#agent` direct human-only terminal injections, `notify()` wakeups, explicit `ack_message`, content-addressed media attachments, and virtual per-agent Inbox/Outbox views.
5. **Ticketing, Layered Investigation, Planning & Approvals:** Separate lifecycles for tickets, investigation tasks/layers, versioned plans with inline comments, assignments, execution runs, hook-based tool telemetry (`raven hook`), and immutable human approval gates.
6. **HTTP/WebSocket API + React Web Frontend (`web/`):** Browser UI for Team Chat, Agent Inspector (including xterm.js live terminal), Tickets Board & Detail tabs, and Activity/Approvals.

### 1.2 Explicitly Deferred (DO NOT IMPLEMENT)
Workers must **not** create modules, stubs, CLI flags, or UI controls for any of the following:
- **OpenTUI / Terminal UI (`opentui` / `crossterm`):** Keep existing entries in `Cargo.toml` untouched or unused, but do not build TUI views, mini-Vim TUI inputs, or TUI event loops.
- **Multi-session / multi-project daemon multiplexing:** No global `~/.raven` multi-project registry or `/sessions` switcher; one daemon binds to one project root.
- **Efficient code search / reading optimizations:** No Tree-sitter repo maps, no PageRank symbol ranking, no LSP `find_references`, no `get_repo_skeleton` MCP tool, and no Chain-of-Draft prompting layer.
- **Non-tmux runtime backends:** Only `TmuxAdapter` implements the `RuntimeAdapter` trait in this phase.
- **Web-launched agents:** The web UI is an observer and coordinator, never an agent process spawner (no "New Agent" or "Start Agent" buttons; agents launch externally via `session.sh` or terminal and call `raven register --here`).

---

## 2. Non-Negotiable Architectural Invariants

1. **Daemon owns coordination state:** Neither `raven mcp`, `raven hook`, nor the React browser app mutates `raven.db` directly; all mutations flow through `ravend` services.
2. **SQLite is the source of truth:** All durable domain state lives in `.raven/raven.db`.
3. **Separate identities:** `agent_profiles`, `agents` (registered worker identities), `runtime_sessions` (tmux pane bindings), and `execution_runs` (work attempts) are distinct tables and concepts.
4. **Three strict communication paths:** `plain` (shared DB message), `@agent` (targeted DB message + notification), and `#agent` (direct human-only tmux injection) have separate handlers; `#agent` **never** enters `messages` or MCP history.
5. **Read does not ack:** Calling `read_messages` advances `last_seen_plain_id` for `plain` messages, but **never** acknowledges `@mention` messages; agents must call `ack_message`.
6. **Notification vs. message decoupling:** `notify()` signals a pane without creating a message; `@agent` creates a message and schedules a notification in `pending_events`.
7. **Separate work lifecycles:** `tickets`, `investigation_tasks`, `plans`/`plan_versions`, `assignments`, `execution_runs`, and `workspaces` transition independently under validated guards.
8. **Worktrees belong to assignments:** Stored under `.raven/worktrees/<ticket_id>/assignment-<assignment_id>/` and protected from cleanup while active or in review.
9. **Hook telemetry is append-only evidence:** `PostToolUse` and `SubagentStop` events append to `evidence_events` after secret redaction and deduplication.
10. **Operation-specific immutable approvals:** Approving a plan version or a `heavy`-agent instruction creates an immutable `approval_decisions` record tied to that exact entity and version; editing resets approval.
11. **Recoverable side effects:** Creating a message/assignment/wake and scheduling its external delivery happen in a single SQLite transaction via `pending_events`.
12. **Single application core:** MCP, HTTP/WS, and CLI adapters all invoke the same Rust `services::*` layer.

---

## 3. Dependency Plan (`Cargo.toml` & `web/package.json`)

### 3.1 Rust Dependencies (`Cargo.toml`)
Existing crates in `Cargo.toml` to **use actively**:
- `tokio` (`full`), `tokio-stream`, `futures` — async runtime, tasks, channels, timers.
- `rusqlite` (`0.43.0`, `bundled`) — SQLite persistence (wrapped in a dedicated DB actor/thread or `spawn_blocking` connection manager; see `01-database-and-persistence.md`).
- `serde` (`derive`), `serde_json` — JSON serialization for IPC, MCP JSON-RPC, HTTP/WS, and JSON payload columns.
- `interprocess` (`2.4.11`) or `tokio::net::UnixListener`/`UnixStream` — local Unix domain socket IPC (prefer `tokio::net::UnixListener` / `UnixStream` on Linux for clean async framing; keep `interprocess` only if cross-platform abstraction is desired).
- `dashmap`, `parking_lot` — concurrent in-memory runtime caches (terminal ring buffers, active WS sequence broadcasters, pane state cache).
- `anyhow`, `thiserror` — application & typed domain errors.
- `tracing`, `tracing-subscriber` — structured logging to `.raven/logs/ravend.log` and stderr.
- `uuid` (`v4` feature needed — add `features = ["v4"]`) — correlation IDs, launch tokens, event IDs.
- `bytes` — byte buffers for terminal streaming and socket framing.

Existing crates in `Cargo.toml` to **leave unused / deferred**:
- `opentui`, `crossterm`, `sled`, `tungstenite` (Axum provides server WebSockets via `axum::extract::ws`; `tokio-tungstenite` may be used solely in `[dev-dependencies]` / WebSocket integration tests).

New crates to **add to `Cargo.toml`**:
- `clap` (`features = ["derive"]`) — CLI subcommand parsing (`raven init`, `daemon`, `register`, `mcp`, `hook`, etc.).
- `axum` (`features = ["ws", "multipart"]`) — HTTP REST API, WebSocket upgrades, multipart media upload, static frontend serving.
- `tower-http` (`features = ["cors", "fs", "trace"]`) — dev CORS headers and SPA fallback serving.
- `toml` — parsing `.raven/config.toml`.
- `chrono` (`features = ["serde"]`) — RFC3339 UTC timestamps.
- `sha2` and `hex` — SHA-256 hashing for content-addressed media files in `.raven/media/`.
- `regex` — deterministic `@mention` / `#inject` tokenization and secret redaction patterns.
- `[dev-dependencies]`: `tempfile`, `tower` (`features = ["util"]`), `http-body-util` — isolated SQLite/Git/Axum router tests.

### 3.2 Frontend Dependencies (`web/package.json`)
- Core: `react`, `react-dom`, `typescript`, `vite`, `@vitejs/plugin-react`, `tailwindcss`, `clsx`, `tailwind-merge`.
- Local Typography (never use Inter/Roboto/Space Grotesk or external Google Fonts): `@fontsource/bricolage-grotesque`, `@fontsource/ibm-plex-sans`, `@fontsource/jetbrains-mono`.
- State & icons: `zustand`, `lucide-react`.
- Terminal emulator: `@xterm/xterm`, `@xterm/addon-fit`.
- Embedded Vim Editor & diffs (shared across chat, messages, agent prompts & plans): `codemirror`, `@codemirror/view`, `@codemirror/state`, `@codemirror/lang-markdown`, `@codemirror/autocomplete`, `@replit/codemirror-vim`, `diff`.
- Testing: `vitest`, `@testing-library/react`.

---

## 4. Target Repository & Runtime Directory Layout

### 4.1 Runtime Project Store (`.raven/`)
Created by `raven init` or `raven daemon start` at the project root (already gitignored):
- `.raven/config.toml` — project configuration (server ports, prompt regexes, redaction rules, timeouts).
- `.raven/raven.db` — SQLite database (+ `-wal` and `-shm` sidecar files).
- `.raven/daemon.pid` — PID + startup metadata JSON of the running `ravend` instance.
- `.raven/media/` — content-addressed attachments (`<sha256>.<ext>`).
- `.raven/worktrees/` — Git worktrees organized as `.raven/worktrees/<ticket_id>/assignment-<assignment_id>/`.
- `.raven/logs/` — rotating daemon logs (`ravend.log`).
- `.raven/tokens/` — per-agent auth token files (`<agent_name>.token`, `0600` permissions, dir `0700`) read by `raven mcp`.
- `.raven/ipc/daemon.sock` — main authenticated IPC Unix socket (used by `raven mcp`, `raven register`, `raven status`, etc.).
- `.raven/ipc/telemetry.sock` — dedicated fast-path IPC Unix socket for `raven hook` telemetry ingestion.

### 4.2 Rust Backend Source Tree (`src/`)
- `src/main.rs` — CLI entry point dispatching subcommands via `clap`.
- `src/cli/`
  - `mod.rs` — subcommand definitions and dispatch.
  - `init.rs` — initializes `.raven/` and default `config.toml`.
  - `daemon_cmd.rs` — `daemon start|stop|status` (foreground or background spawn).
  - `register.rs` — `register --here`, `unregister`, `agents list`.
  - `mcp_cmd.rs` — runs the stdio JSON-RPC 2.0 MCP server bridged to `daemon.sock`.
  - `hook_cmd.rs` — reads hook JSON from stdin and forwards to `telemetry.sock`.
- `src/config/`
  - `mod.rs` — `RavenConfig` struct, defaults, loader/validator for `.raven/config.toml`.
- `src/storage/`
  - `mod.rs` — `DbHandle` (dedicated writer/reader connection manager + transaction helper).
  - `migrations.rs` — embedded SQL migrations (`0001_initial.sql`, etc.) and `schema_migrations` runner.
  - `media.rs` — `.raven/media/` content-addressed file writer, MIME/extension validation, path resolver.
  - `repos/` — typed SQLite repository functions grouped by domain (`agents_repo.rs`, `sessions_repo.rs`, `messages_repo.rs`, `tickets_repo.rs`, `investigations_repo.rs`, `plans_repo.rs`, `assignments_repo.rs`, `approvals_repo.rs`, `evidence_repo.rs`, `events_repo.rs`).
- `src/domain/`
  - `mod.rs` — shared domain types (`AgentId`, `TicketId`, `MessageId`, `DomainError`).
  - `agents.rs` — `AgentProfile`, `Agent`, `AgentRole`, `AgentTier`, `RuntimeState`.
  - `messaging.rs` — `RoutingType`, `Priority`, `MessageStatus`, deterministic `@`/`#` parser.
  - `ticketing.rs` — `TicketStatus` state machine & transition validator, `Complexity`, `InvestigationTask`, `PlanVersion`, `Assignment`, `ExecutionRun`.
  - `approvals.rs` — `ApprovalOperation`, `ApprovalStatus`, `ApprovalDecision`.
  - `telemetry.rs` — `HookEvent`, secret redaction rules, dedup key builder.
- `src/services/`
  - `mod.rs` — `AppContext` holding `DbHandle`, `EventBus` (broadcast channel), `RuntimeAdapter`, `GitWorktreeAdapter`, `RavenConfig`.
  - `agent_service.rs` — registration, profile assignment, runtime reconciliation, status updates.
  - `message_service.rs` — send (`plain`/`@`), edit, retract, read (`top_mentions` + `global_plain`), ack, virtual inbox/outbox queries, `#inject` dispatch & audit.
  - `notification_service.rs` — coalesced wake scheduling (`notify()` + `@mention` triggers) and `heavy`-agent approval checks.
  - `ticket_service.rs` — ticket CRUD, validated status transitions, comments, dependency checks.
  - `investigation_service.rs` — triage statement, layer/task creation, report submission, checker verdicts.
  - `plan_service.rs` — versioned plans, draft saves, inline comments, diff computation, submission & approval reset.
  - `execution_service.rs` — assignment dispatch, dependency readiness, worktree provisioning, run lifecycle & retries, review submission & merge control.
  - `approval_service.rs` — creating requests, recording immutable decisions, resuming gated operations on approval.
  - `telemetry_service.rs` — ingesting hook events, associating active agent/assignment/run, appending `evidence_events`.
- `src/adapters/`
  - `mod.rs`
  - `runtime.rs` — `RuntimeAdapter` async trait + `TmuxAdapter` implementation (pane resolution, idle detection, two-step `send-keys`, `capture-pane` streaming).
  - `git.rs` — `GitWorktreeAdapter` (create/inspect/diff/merge-check/cleanup worktrees).
  - `ipc_server.rs` — Unix socket servers for `daemon.sock` and `telemetry.sock`.
  - `ipc_client.rs` — Unix socket client used by `raven mcp`, `raven register`, `raven hook`, `raven daemon status`.
  - `mcp/` — JSON-RPC 2.0 stdio transport (`stdio.rs`), tool registry (`tools.rs`), input/output schemas.
  - `web/` — Axum HTTP server (`router.rs`), REST handlers (`handlers/*.rs`), WebSocket stream & resync (`ws.rs`).
- `src/app/`
  - `daemon.rs` — daemon bootstrap, socket startup, HTTP server startup, signal handling.
  - `dispatcher.rs` — background `pending_events` outbox worker (wakeups, retries, terminal polling).
  - `reconciler.rs` — startup tmux reconciliation + periodic pane state monitor.

### 4.3 Frontend Source Tree (`web/`, following `vite-react-tailwind` + `ui` skill preset)
- `web/DESIGN.md` — materialized Crimson Night design contract & component inventory (see `07-ui-design-system-and-anti-slop.md`).
- `web/package.json`, `web/tsconfig.json`, `web/vite.config.ts`, `web/tailwind.config.ts`, `web/index.html`
- `web/src/main.tsx`, `web/src/App.tsx`
- `web/src/styles/globals.css` — Crimson Night CSS custom properties + `@fontsource` imports + `prefers-reduced-motion`.
- `web/src/lib/utils.ts` — `cn()` helper (`clsx` + `tailwind-merge`).
- `web/src/hooks/` — `useReducedMotion.ts`, `useWebSocket.ts`, `useKeyboardShortcuts.ts`.
- `web/src/types/` — TypeScript interfaces mirroring backend REST & WS DTOs.
- `web/src/api/` — typed HTTP client (`client.ts`), WebSocket manager with `after_seq` resync (`ws.ts`).
- `web/src/stores/` — Zustand stores (`useAppStore.ts`, `useChatStore.ts`, `useAgentStore.ts`, `useTicketStore.ts`).
- `web/src/components/ui/` — strict token primitives (`Button.tsx`, `Badge.tsx`, `Input.tsx`, `Tabs.tsx`, `EmptyState.tsx`, `Skeleton.tsx`, `Modal.tsx`).
- `web/src/components/editor/` — shared `VimEditor.tsx` (CodeMirror 6 + `@replit/codemirror-vim` + `@codemirror/autocomplete`) used across chat, message edits, prompts, comments, and plans.
- `web/src/components/layout/` — `AppShell.tsx`, `Topbar.tsx`, `Sidebar.tsx`, `RightInspector.tsx`.
- `web/src/components/features/` — chat (`ChatComposer.tsx`, `MessageBubble.tsx`, `AttachmentDropzone.tsx`), agent (`TerminalPanel.tsx`, `AgentTabs.tsx`), ticket (`TicketDetail.tsx`, `InvestigationTab.tsx`, `PlanEditorTab.tsx`, `ExecutionTab.tsx`, `ReviewTab.tsx`, `ActivityTab.tsx`), approvals (`ApprovalsDrawer.tsx`).
- `web/src/pages/` — `TeamChatPage.tsx`, `AgentsPage.tsx`, `TicketsPage.tsx`, `ActivityPage.tsx`, `SettingsPage.tsx`.

---

## 5. Configuration Schema (`.raven/config.toml`)

Provide complete defaults so `raven init` writes a working file without manual editing:

```toml
[project]
name = "raven"                      # Derived from project root directory name

[server]
http_host = "127.0.0.1"
http_port = 7337
serve_static_dir = "web/dist"       # Optional; serves built React bundle when present

[daemon]
pane_poll_interval_ms = 1000        # Tmux runtime state poll interval
terminal_stream_interval_ms = 250   # Capture-pane diff interval for active terminal viewers
dispatcher_poll_interval_ms = 500   # Outbox poll interval (augmented by instant notify channel)
wake_retry_max_attempts = 10
wake_coalesce_window_ms = 400
wake_message = "wakey wakey, check if you got some notifications"

[tmux]
shell_commands = ["bash", "zsh", "fish", "sh"]
# Ordered CLI prompt heuristics checked against last non-empty lines of capture-pane
prompt_patterns = [
  { cli = "opencode", regex = "(?m)^\\s*(>|❯)\\s*$" },
  { cli = "claude",   regex = "(?m)^\\s*(>|❯|Claude.*:)\\s*$" },
  { cli = "agy",      regex = "(?m)^\\s*(>|❯)\\s*$" }
]
capture_scrollback_lines = 500

[media]
max_file_bytes = 20971520           # 20 MiB
allowed_extensions = ["png", "jpg", "jpeg", "webp", "gif", "svg", "txt", "log", "json"]

[security]
redact_keys = ["token", "secret", "password", "api_key", "authorization"]
heavy_roles_require_approval = true
```

---

## 6. CLI Command Specification (`raven`)

| Command | Purpose | Key Flags / Behavior |
| --- | --- | --- |
| `raven init` | Initialize `.raven/` in current repo | Creates `.raven/{media,worktrees,logs,ipc}`, default `config.toml`, empty `raven.db` with migrations |
| `raven daemon start` | Start `ravend` for current project | `--foreground` (stay attached) or daemonize; writes `.raven/daemon.pid`; binds `daemon.sock`, `telemetry.sock`, HTTP `:7337` |
| `raven daemon stop` | Gracefully stop `ravend` | Sends `SIGTERM` via PID file or `daemon.shutdown` IPC; does **not** kill tmux agent panes |
| `raven daemon status` | Query daemon health & summary | Connects to `daemon.sock`, prints PID, uptime, registered agents, open tickets |
| `raven register --here` | Bind current tmux pane to an agent | `-n/--name <name>` (required), `-r/--role <role>`, `--tier <light\|medium\|heavy>`, `--heavy` (alias for requiring approval), `--cli <opencode\|claude\|agy\|custom>`; reads `$TMUX_PANE` |
| `raven unregister` | Unregister or mark pane offline | `-n/--name <name>`, `--remove` (optional hard delete if no history, else sets offline/unassigned) |
| `raven agents` | List registered agents & pane states | Queries `daemon.sock` and prints table of name, role, tier, state, pane target, pending inbox |
| `raven mcp` | Run MCP stdio server for an agent | `--agent <name>` (or `RAVEN_AGENT_NAME` + `RAVEN_AGENT_TOKEN` env); bridges JSON-RPC stdio to `daemon.sock` |
| `raven hook <event>` | Ingest CLI lifecycle/tool hook | Reads JSON payload from `stdin`, attaches `--agent` / `$TMUX_PANE`, sends to `telemetry.sock`, exits 0 fast |
| `raven web` | Print or open the web UI URL | Prints `http://127.0.0.1:7337` (or Vite dev URL if configured) |
