# [R.A.V.E.N] project rules

## 1. Agent coordination (read first)

This workspace currently uses a temporary tmux-based bootstrap for agent coordination. This is not the target architecture; we will build a basic prototype communication pipeline and use it to build a better one later. Do not treat tmux as the long-term communication contract.

Current tmux session: `[RAVEN]` (session name may change; verify with `tmux display-message -p '#S'`). The session uses `base-index=1` and `pane-base-index=1`, and `session.sh` recreates windows in a fixed order on launch:

| Agent | Window | Numeric target | Name target | Voicy slot |
| --- | --- | --- | --- | --- |
| This session (OpenCode) | `agent` | `[RAVEN]:2.1` | `[RAVEN]:agent` | primary |
| Dummy agent (OpenCode) | `dumE_gent` | `[RAVEN]:3.1` | `[RAVEN]:dumE_gent` | 8 |
| Planning agent (agy) | `Planning_agent` | `[RAVEN]:4.1` | `[RAVEN]:Planning_agent` | 9 |

### Conversation IDs

| Agent | Conversation ID |
| --- | --- |
| This OpenCode session | ses_dce343585ffeuMADf5Fp3m0pXo |
| dumE_gent (OpenCode) | ses_dce35c63bffe98zB2e8XepddQ8 |
| Planning_agent (agy) | 0b402560-fcfc-4464-aebf-9e66bfb0e6e7 |

Temporary tmux bootstrap commands (use only for current coordination):

```sh
tmux send-keys -t '[RAVEN]:dumE_gent' -l -- 'message text'
tmux send-keys -t '[RAVEN]:dumE_gent' Enter

tmux send-keys -t '[RAVEN]:Planning_agent' -l -- 'message text'
tmux send-keys -t '[RAVEN]:Planning_agent' Enter
```

Rules:

- Prefer name targets over numeric indices. Quote targets if the session name contains special characters.
- Always pass message body with `-l --` and send `Enter` separately; keep messages single-line.
- Never send keys to this session's own pane.
- Do not kill, respawn, rename, or reorder other agent windows while a task is running.
- Read another agent's screen with `tmux capture-pane -p -t '[RAVEN]:dumE_gent' -S -40`.
- Refresh the map with `tmux list-panes -a -F '#{session_name}:#{window_index}.#{pane_index} #{window_name}'`.

## 2. Project

Rules for building the agent-to-agent communication pipeline go here.

## 3. Agent roles and permissions

### This session (OpenCode, `[RAVEN]:agent`)
- **Role**: Lead/builder agent. Designs and implements the agent communication pipeline.
- **Permissions**: Full project access as needed for development; may edit files, run commands, and coordinate other agents.
- **Responsibilities**: Plan/implement pipeline, maintain `session.sh` and `AGENTS.md`, instruct test agents, verify their acknowledgements.

### dumE_gent (OpenCode, `[RAVEN]:dumE_gent`)
- **Role**: Test agent only. Not involved in building.
- **Permissions**: Highly restricted. No independent codebase exploration or unrelated activity. Only follow instructions explicitly given by the lead agent and verified/approved by the user.
- **Responsibilities**: Stay idle until instructed; perform only the specific testing task requested; report/ack as instructed.

### Planning_agent (agy, `[RAVEN]:Planning_agent`)
- **Role**: Test agent only (powerful model, but restricted to testing in this project). Not involved in building unless explicitly instructed and user-verified.
- **Permissions**: Highly restricted. No independent codebase exploration or unrelated activity. Only follow instructions explicitly given by the lead agent and verified/approved by the user.
- **Responsibilities**: Stay idle until instructed; perform only the specific testing task requested; report/ack as instructed.

## 4. TTS response rule

- After calling any TTS MCP tool (e.g. `voicy-tts.speak`), never return an empty response, whitespace-only response, or no text. Always return at least a single-line plain-text summary of what was done; empty/blank responses break the harness.

## 5. Subagent TTS policy (sparse, distinct voices)

- Subagents speak **sparingly**, never per tool call and never as running commentary. Spoken updates are limited to:
  1. task start (one line: task ID and scope),
  2. real milestones (dependencies resolved, first green build/test run, commit created),
  3. blockers or failures that need attention,
  4. final report (one or two lines).
- Hard cap: 3 spoken updates per task unless the task is blocked. Everything else stays text-only.
- Each subagent is assigned exactly one of these voices, in launch order, cycling: **Marcos**, **Toby**, **Aldo**. Pass it explicitly: `voicy-tts.speak({ voice: "Marcos", text: "..." })`. The assignment must be stated in the task prompt and in the subagent's final report.
- If two subagents run in parallel, they must have different voices from that set.
- The lead keeps its own default voice and announces only milestones, not every action.
- No TTS tools other than `voicy-tts` unless the user asks.
- Rationale: the user must hear progress and identify which subagent is speaking, without the engine being flooded.

## 6. Build ownership (CPU protection)

- All dependencies are prebuilt once into `/mnt/sda4/projects/raven/.target-shared`. Every worktree's `target/` is a symlink to that directory, so incremental builds only recompile the `raven` crate.
- Subagents **may** run incremental, non-destructive `cargo check`, `cargo test`, `cargo clippy`, and `cargo fmt` inside their own worktree. Anything they run must reuse the shared target through the symlink.
- Subagents must **never** run full `cargo clean` (the only allowed form is `cargo clean -p raven`, which clears stale artifacts of the local crate and leaves dependencies untouched), `cargo update`, `cargo add`, `cargo install`, `cargo build --release`, `cargo vendor`, `npm install`, or `npm run build`; they must never delete or replace `target/`, and never run commands that fetch or compile the dependency graph from scratch.
- Because several worktrees share one target dir, run `cargo clean -p raven` before `cargo test` if a build reports suspiciously stale results (for example 0 tests).
- The lead approves the command set in each task prompt. Subagents stay inside that allowlist and report every command they ran.
- The lead still runs the full `fmt`/`check`/`test`/`clippy` gate on every task branch before merging.
- Rationale: several worktrees compiling the same dependency graph at once floods the CPU and disk.

## 7. Task branches and worktrees

- `master` is release/stable and must never be touched.
- Integration branch: `prototype` (cut from `development`).
- Every task gets one worktree under `.worktrees/<task-id>/` and one branch `proto/<stage>/<task-id>` cut from `prototype`.
- Subagents commit only on their own branch. They never merge, never rebase, never switch branches, never edit another worktree.
- The lead reviews diff and tests, then merges into `prototype` with `--no-ff`.
- A stage merges into `development` only after its full verification gate passes.

## 8. Binary installation (`install.sh`)

- Agents must **never** execute `./install.sh` (or install/replace `raven` in `~/.local/bin` or on `PATH`) without explicit user permission.
