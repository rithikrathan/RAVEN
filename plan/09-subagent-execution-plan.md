# RAVEN — Subagent Execution Plan

This file is the authoritative execution board for implementation. The design
contract lives in `plan/00` through `plan/08`; this file only says who builds
what, in which branch, in what order, and with which voice.

## 1. Branch and worktree contract

- `master` is release/stable. Never touch it.
- `prototype` is the integration branch, cut from `development`.
- One task = one worktree under `.worktrees/<task-id>/` and one branch
  `proto/<stage>/<task-id>` cut from `prototype`.
- Subagents commit only on their own branch. They never merge, rebase, switch
  branches, or edit another worktree.
- The lead reviews the diff and test output, then merges with `--no-ff` into
  `prototype`.
- A stage merges into `development` only after its full verification gate in
  `plan/06` passes.
- `opentui` is an optional, off-by-default dependency. Never enable it, never
  add TUI code.
- Build ownership: dependencies are prebuilt once into
  `/mnt/sda4/projects/raven/.target-shared`, and every worktree's `target/` is a
  symlink to it. Subagents may run incremental `cargo check`/`test`/`clippy`/`fmt`
  inside their own worktree only. They must never run `cargo clean`, `update`,
  `add`, `install`, release builds, or `npm install`/`npm run build`. The lead
  runs the full gate before merging.

## 2. Voice rotation

Every task gets one voice so the user can identify the worker by ear. Rotation
continues in launch order across the whole plan: **Marcos → Toby → Aldo**.

| Task | Voice | Task | Voice |
| --- | --- | --- | --- |
| S0-01 | Marcos | S2-04 | Toby |
| S0-02 | Toby | S2-05 | Aldo |
| S0-03 | Aldo | S3-01 | Marcos |
| S0-04 | Marcos | S3-02 | Toby |
| S0-05 | Toby | S3-03 | Aldo |
| S0-06 | Aldo | S3-04 | Marcos |
| S0-07 | Marcos | S3-05 | Toby |
| S0-08 | Toby | S3-06 | Aldo |
| S1-01 | Aldo | S3-07 | Marcos |
| S1-02 | Marcos | S4-01 | Toby |
| S1-03 | Toby | S4-02 | Aldo |
| S1-04 | Aldo | S4-03 | Marcos |
| S1-05 | Marcos | S4-04 | Toby |
| S1-06 | Toby | S4-05 | Aldo |
| S1-07 | Aldo | S4-06 | Marcos |
| S2-01 | Marcos | S4-07 | Toby |
| S2-02 | Toby | S4-08 | Aldo |
| S2-03 | Aldo | S4-09 | Marcos |
| S5-01..S5-05 | rotate Marcos, Toby, Aldo | S4-10 | Toby |
| S5-06 | lead | | |

Speech budget per task: one line at start, one at a real milestone, one at the
end or on a blocker. Hard cap of three, unless blocked.

## 3. Task board

Status legend: `todo`, `running`, `review`, `merged`, `blocked`.

### Stage 0 — scaffolding and storage

| ID | Task | Depends | Status |
| --- | --- | --- | --- |
| S0-01 | Remaining deps, module skeleton, tracing bootstrap | First | merged (`277743e`) |
| S0-02 | `RavenConfig` loader + `raven init` directory/config creation | S0-01 | merged (`5ac8c63`) |
| S0-03 | `DbHandle`, WAL pragmas, transaction helper, migration runner | S0-01 | merged (`5ed5ada`) |
| S0-04 | `0001_initial.sql` full schema + indexes | S0-03 | merged (`9c92637`) |
| S0-05 | Content-addressed media store | S0-02 | merged (`bf8db97`) |
| S0-06 | Repos: agents, sessions, cursors, messages, attachments | S0-04 | todo |
| S0-07 | Repos: tickets, investigation, plans, assignments, runs, workspaces, evidence, events | S0-04 | todo |
| S0-08 | Test fixtures: temp DB, migrations, outbox, media dedup | S0-06, S0-07 | todo |

Wave order: S0-01 → (S0-02, S0-03) → (S0-04, S0-05) → (S0-06, S0-07) → S0-08.

### Stage 1 — daemon, IPC, tmux/git adapters

| ID | Task | Depends | Status |
| --- | --- | --- | --- |
| S1-01 | `clap` CLI scaffold + daemon lifecycle + PID/signals; wires `raven init` to config + DB | S0-02, S0-03 | todo |
| S1-02 | Unix socket framing, auth-token checks, IPC client/server | S1-01 | todo |
| S1-03 | `RuntimeAdapter` trait + mock adapter + state tests | S0-01 | todo |
| S1-04 | `TmuxAdapter`: pane resolution, idle detection, two-step send, capture | S1-03 | todo |
| S1-05 | `GitWorktreeAdapter`: create/diff/overlap/cleanup guards | S1-03 | todo |
| S1-06 | Reconciler + outbox `EventDispatcher` with retry/dead-letter | S1-02, S1-04 | todo |
| S1-07 | `register --here`, `unregister`, `agents` commands | S1-02, S1-04 | todo |

### Stage 2 — messaging and MCP

| ID | Task | Depends | Status |
| --- | --- | --- | --- |
| S2-01 | Deterministic `plain` / `@mention` / `#inject` parser | S0-06 | todo |
| S2-02 | `MessageService` send/read/ack/edit/retract/inbox/outbox | S2-01 | todo |
| S2-03 | `NotificationService`: coalesced wakes + heavy approval gating | S2-02 | todo |
| S2-04 | MCP stdio JSON-RPC transport and tool registry | S1-02 | todo |
| S2-05 | Messaging MCP tools + subprocess roundtrip tests | S2-02, S2-04 | todo |

### Stage 3 — tickets, investigation, planning, approvals, telemetry

| ID | Task | Depends | Status |
| --- | --- | --- | --- |
| S3-01 | `TicketService`, state machine, history, comments, dependencies | S0-07 | todo |
| S3-02 | `InvestigationService`, layers, reports, checker verdicts | S3-01 | todo |
| S3-03 | `PlanService`, versions, drafts, comments, fork-on-edit | S3-01 | todo |
| S3-04 | `ExecutionService`, assignments, runs, dependency promotion, worktrees | S3-01, S1-05 | todo |
| S3-05 | `ApprovalService`, immutable decisions, gated resume paths | S3-01 | todo |
| S3-06 | `TelemetryService` + `raven hook`, redaction, dedup, subagent nodes | S1-02 | todo |
| S3-07 | Work/ticket MCP tools | S3-02..S3-06, S2-04 | todo |

### Stage 4 — HTTP/WebSocket and React web

| ID | Task | Depends | Status |
| --- | --- | --- | --- |
| S4-01 | Axum REST router + media upload/serve | S2, S3 services | todo |
| S4-02 | WebSocket `/api/ws` + `after_seq` replay/resync | S4-01 | todo |
| S4-03 | `web/` scaffold, Tailwind, fonts, `DESIGN.md` tokens | Independent | todo |
| S4-04 | UI primitives + shared CodeMirror Vim editor | S4-03 | todo |
| S4-05 | Typed API client, WS client, Zustand stores | S4-01, S4-03 | todo |
| S4-06 | `TeamChatPage` + composer/messages/attachments | S4-04, S4-05 | todo |
| S4-07 | `AgentsPage` + xterm terminal + tabs | S4-04, S4-05 | todo |
| S4-08 | `TicketsPage` + 6-tab ticket detail | S4-04, S4-05 | todo |
| S4-09 | `ActivityPage`, approvals drawer, settings | S4-04, S4-05 | todo |
| S4-10 | Static serving, Vite proxy, production build wiring | S4-01, S4-06..S4-09 | todo |

### Stage 5 — verification

| ID | Task | Status |
| --- | --- | --- |
| S5-01 | Full migration/idempotency/foreign-key test gate | todo |
| S5-02 | IPC/daemon/tmux/git integration tests | todo |
| S5-03 | Messaging/MCP contract tests | todo |
| S5-04 | Ticket/plan/approval end-to-end tests | todo |
| S5-05 | HTTP/WS/frontend typecheck/build/anti-slop gate | todo |
| S5-06 | Final `prototype` review and merge to `development` | todo |

## 4. Subagent prompt contract

Every task prompt includes exactly these fields:

```text
Task ID:
Branch:
Worktree:
Voice:
Allowed write paths:
Plan files to read (sections only):
Dependencies already merged:
Required verification:
Forbidden:
- touch master, merge, rebase, switch branches, edit other worktrees
- edit plan/AGENTS/session.sh/.gitignore/docs/web unless in scope
- OpenTUI/TUI, tree-sitter repo map, LSP feature, sled, multi-project daemon
- direct SQL outside src/storage
- #inject payloads in messages
Deliverable:
- commits on your branch
- commands run with pass/fail
- files changed
- risks/blockers
```

## 5. Verification commands baseline

Run by the lead only, from the task worktree, with the shared target dir:

```sh
export CARGO_TARGET_DIR=/mnt/sda4/projects/raven/.target-shared
cargo fmt -- --check
cargo check --all-targets
cargo test
cargo clippy --all-targets
```

Frontend (from `web/`): `npm run typecheck`, `npm run build`, Vitest.

Subagents never run the compile commands above; they only write code and may
run `cargo fmt`.

## 6. Lead-owned tests (`testing` branch)

- Cross-cutting integration tests and the `src/lib.rs` library target live on the
  `testing` branch, not on `prototype`, so implementers always branch from a
  clean integration tip.
- Worktree: `.worktrees/testing`.
- Before running a stage gate, merge `prototype` into `testing` (never the other
  way round mid-stage), run the tests, and report results.
- `testing` merges into `prototype` only after a stage gate passes, or at the
  final S5-06 review.
- Subagents must not touch the `testing` worktree or branch.

## 7. Known deviations

- `opentui` is optional and disabled by default because `opentui-sys` requires
  a native library that is not installed; TUI work is deferred by `plan/00`.
  This keeps `cargo check`/`cargo test` runnable on a clean machine.
