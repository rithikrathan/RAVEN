# RAVEN — Staged Implementation Roadmap & Verification Plan

## 1. Dependency-Ordered Implementation Stages

Each stage produces a runnable, testable increment before the next stage begins.

### Stage 1 — Crate & Directory Scaffolding + SQLite Persistence
**Deliverables:**
- Update `Cargo.toml` with required runtime dependencies (`clap`, `axum`, `tower-http`, `toml`, `chrono`, `sha2`, `hex`, `regex`, `uuid` `v4` feature) while leaving `opentui` unused.
- Create Rust module layout (`src/cli/`, `src/config/`, `src/domain/`, `src/storage/`, `src/services/`, `src/adapters/`, `src/app/`).
- Implement `RavenConfig` loader/serializer and `raven init` command creating `.raven/{media,worktrees,logs,ipc}` and `config.toml`.
- Implement `DbHandle` (WAL, `foreign_keys = ON`, atomic transaction helper) and SQL migration `0001_initial.sql` covering all tables and indexes from `01-database-and-persistence.md`.
- Implement `src/storage/media.rs` content-addressed file storage.
- Implement `src/storage/repos/*` typed CRUD & query functions.

**Verification Gate 1:**
- `cargo test` passes unit tests for migrations (fresh DB + idempotent re-run), foreign key enforcement, `agent_cursors`, `pending_events` outbox claiming/coalescing, and media SHA-256 deduplication against `tempfile::TempDir`.

### Stage 2 — Daemon Lifecycle, Local IPC & Tmux/Git Adapters
**Deliverables:**
- Implement `ravend` bootstrap (`raven daemon start|stop|status`), PID lockfile handling, and graceful `SIGINT`/`SIGTERM` shutdown.
- Implement NDJSON Unix socket servers (`daemon.sock` with `0600` permissions + `auth_token` verification; `telemetry.sock` fast-path queue) and `ipc_client.rs`.
- Implement `RuntimeAdapter` trait + `TmuxAdapter`: `resolve_pane_by_id`, `list_all_panes`, `inspect_pane_state` (hook-first + shell command + `capture-pane` prompt regex + copy-mode guard), `send_keys_two_step` (`-l --` then `Enter`), and `capture_pane`.
- Implement `raven register --here`, `raven unregister`, and `raven agents`.
- Implement `Reconciler` (startup pane reconciliation + periodic monitor) and `EventDispatcher` (`pending_events` retry/backoff/dead-letter).
- Implement `GitWorktreeAdapter` (create, diff inspect, file overlap detection, guarded cleanup).

**Verification Gate 2:**
- Unit tests with `MockRuntimeAdapter` verify idle detection states (`idle`, `working`, `waiting`, `disconnected`, `unknown`), startup reconciliation when panes move/disappear, and `EventDispatcher` exponential backoff + dead-lettering.
- Integration test spawns a temporary `git init` repo and verifies `GitWorktreeAdapter` creates, diffs, detects overlapping edits across 2 worktrees, refuses cleanup while active, and cleans up once marked merged.
- Live tmux smoke test inside `[RAVEN]` verifies `raven daemon start`, `raven register --here`, and `raven agents` without disturbing running agent panes.

### Stage 3 — Communication System & MCP Stdio Server (`raven mcp`)
**Deliverables:**
- Implement deterministic `plain` / `@mention` / `#inject` parser (`src/domain/messaging.rs`).
- Implement `MessageService` (`send_message`, `read_messages` with `top_mentions` + `global_plain` cursor, `ack_message`, `edit_message` with ack reset, `retract_message`, virtual `inbox`/`outbox`/`all` filters, and `#inject` audit path).
- Implement `NotificationService` (`notify()`, coalesced `dispatch_wake` outbox entries, and `heavy`-agent approval gating).
- Implement `raven mcp` JSON-RPC 2.0 stdio server (`initialize`, `tools/list`, `tools/call`) exposing Messaging tools (`read_messages`, `send_message`, `ack_message`, `notify`, `list_agents`, `get_attachment`).

**Verification Gate 3:**
- Parser unit tests verify email strings (`a@b.com`) and code tokens are ignored, unknown `@handles` fail with `INVALID_INPUT`, mixed `["*", "@a"]` fails, and leading `#agent` routes exclusively to terminal injection.
- Service integration tests verify: `read_messages` does NOT ack mentions; `ack_message` rejects unaddressed IDs; `edit_message` clears acks; `#inject` never appears in `messages` or `read_messages`; `heavy` agents hold non-human mentions in `gated_approval` until approved.
- Subprocess test spawns `raven mcp --agent test-bot` over piped stdin/stdout against a running test daemon socket and verifies JSON-RPC roundtrips.

### Stage 4 — Ticketing, Layered Investigation, Planning, Hooks & Approvals
**Deliverables:**
- Implement `TicketService` (validated state machine, `ticket_history`, dependencies, comments).
- Implement `InvestigationService` (`initial_statement`, `investigation_tasks`, `submit_layer_report`, checker verdicts).
- Implement `PlanService` (`plan_versions`, draft updates, auto-fork on editing approved/submitted plans, `plan_comments`, line diff helper).
- Implement `ExecutionService` (`assign_worker`, dependency DAG promotion, `execution_runs` attempts, worktree provisioning triggers, `submit_assignment_result`, `submit_review`).
- Implement `ApprovalService` (immutable `approval_decisions`, resuming `plan_execution`, `heavy_agent_instruction`, `assignment_start`, `merge_integration`).
- Implement `TelemetryService` + `raven hook <event>` CLI (redaction, dedup, agent/task/run association, `subagent_nodes` tracking).
- Expose all Ticketing/Work MCP tools (`create_ticket`, `get_ticket`, `list_tickets`, `update_ticket`, `create_investigation_task`, `submit_layer_report`, `submit_investigation_verdict`, `get_evidence`, `submit_plan`, `assign_worker`, `submit_assignment_result`, `submit_review`).

**Verification Gate 4:**
- State machine tests verify every allowed and rejected ticket transition.
- End-to-end test covers: `create_ticket` -> `triage` -> human approves investigation -> `raven hook PostToolUse` (verify secret key redaction + dedup) -> `submit_layer_report` -> checker verdict -> `submit_plan` -> edit plan forks `v2` and clears approval -> approve `v2` -> `assign_worker` with dependency edge -> complete dependency unlocks child assignment -> review approval.

### Stage 5 — HTTP/WebSocket API & React Web Frontend (`web/`)
**Deliverables:**
- Implement Axum HTTP REST router + multipart media upload/serve + WebSocket `/api/ws` with `after_seq` replay and ephemeral terminal streaming.
- Scaffold `web/` Vite + React + TypeScript + Tailwind project and initialize `web/DESIGN.md`, `web/src/styles/globals.css` (Crimson Night tokens + local `@fontsource` fonts), `web/tailwind.config.ts`, and `web/src/lib/utils.ts` per `07-ui-design-system-and-anti-slop.md`.
- Implement UI primitives (`web/src/components/ui/*` passing the 9-point quality floor) and shared `VimEditor` (`web/src/components/editor/VimEditor.tsx`) with custom Ex commands, `@`/`#` autocomplete, and `localStorage` draft persistence.
- Implement typed API client, WebSocket resync client, and Zustand stores (`useAppStore`, `useChatStore`, `useAgentStore`, `useTicketStore`).
- Implement App Shell + all 10 wireframe views (`08-ui-screens-tabs-and-wireframes.md`): `TeamChatPage`, `AgentsPage` (all 6 tabs including `xterm.js`), `TicketsPage` (5 list tabs + 6-tab `TicketDetail`), `ActivityPage` + Approvals Drawer, and `SettingsPage`.
- Configure production static serving from `web/dist` via `ravend` and Vite proxy `/api` -> `127.0.0.1:7337` for dev.

**Verification Gate 5:**
- Rust HTTP/WS integration tests (`tower::ServiceExt::oneshot` + `http_body_util::BodyExt` for REST routes, plus `tokio::net::TcpListener::bind("127.0.0.1:0")` + `tokio-tungstenite` for WebSocket `after_seq` replay) verify REST payloads, media upload/fetch, `#inject` vs `@mention` response shapes, and reconnect resync.
- Frontend checks: `npm run typecheck` (`tsc --noEmit`), `npm run build`, anti-slop grep checks (no `Inter`/`Roboto`/`Space Grotesk`, no `indigo-`/`violet-`, no hardcoded hex outside `globals.css`, no `transition: all`, no plain `<textarea>` authoring fields), and Vitest component tests (`VimEditor` mode switching & `Escape` modal isolation, composer mode detection `#` vs `@` vs plain, plan draft persistence without auto-send, WS sequence gap resync trigger).

---

## 2. Cross-Cutting Rules for Implementation Workers

1. **Zero direct SQL outside `src/storage/`:** Services call repository functions in `src/storage/repos/`; adapters (`mcp`, `web`, `ipc`) call `services::*` only.
2. **Never log to stdout in `raven mcp`:** Stdout is strictly reserved for JSON-RPC 2.0 responses; direct all `tracing` logs in `mcp` mode to `.raven/logs/` or stderr.
3. **Never write `#inject` payloads to `messages`:** Verify via assertions in both `MessageService` and HTTP tests.
4. **Never mutate `approval_decisions` or `evidence_events`:** Both are append-only/immutable records.
5. **Respect single-line tmux sends:** Always use `tmux send-keys -t <pane_id> -l -- <msg>` followed by `tmux send-keys -t <pane_id> Enter`.
6. **Keep deferred features out:** Do not create `src/tui/`, `get_repo_skeleton`, `find_references`, multi-session managers, or web-based agent process spawners.
