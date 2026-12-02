# RAVEN — Complete UI Screens, Tabs, Wireframe Mapping & Interaction Spec

This document specifies **every screen, tab, panel, action, loading state, empty state, and API/WebSocket binding** derived from all 10 wireframe boards in `docs/plan/images/layout.svg` and `docs/plan/ui.md`, styled with the **Crimson Night** system (`07-ui-design-system-and-anti-slop.md`).

---

## 1. Persistent Application Shell (`src/components/layout/AppShell.tsx`)

Three-column responsive shell inside a fixed `100dvh` viewport (no outer body scroll; independent scrollable panes):

1. **Topbar (`44px` fixed height, `bg-bg-subtle`, bottom hairline `border-border`):**
   - Left: RAVEN wordmark (`font-display font-bold tracking-tight`, crimson emblem dot) + active project name (`project_name` from `/api/health`) + current route breadcrumb.
   - Right:
     - **Pending Approvals Trigger:** Pill button (`bg-crimson-deep text-accent-pink` when count > 0) showing count of pending `approval_requests`. Clicking opens the **Approvals Drawer**.
     - **WebSocket & Daemon Status Pill:** Live dot (`--color-success` when WS connected & daemon online, `--color-warning` when reconnecting, `--color-error` when daemon offline) + `"daemon online"` / `"reconnecting..."`.
     - Mobile/tablet toggle buttons for Left Sidebar (`< 1024px`) and Right Inspector (`< 1280px`).

2. **Left Sidebar (`240px` fixed width on `lg`, slide-over drawer on `sm`/`md`, `bg-bg-subtle`, right `border-border`):**
   - **WORKSPACE Section:**
     - `Team chat` (`/chat`)
     - `Agents` (`/agents`)
     - `Tickets` (`/tickets`)
     - `Activity` (`/activity`)
     - Active item styling: `bg-crimson-deep/60 text-text-primary border border-border-crimson/40` (no left-stripe borders!).
   - **AGENTS Section (live quick list):**
     - Lists every registered agent from `useAgentStore`: status dot (`idle` green, `working` info-blue, `waiting` warning-amber, `disconnected`/`stopped` muted-gray), `agent.name`, subagent count badge if `> 0` (e.g., `(2)`), and unread mention badge if `pending_mentions > 0`.
     - Clicking opens `/agents/<name>`.
     - **Explicitly NO "+ New Agent" or "Start Agent" buttons** (agents register via `raven register --here`).
   - **TICKETS Section (active quick list):**
     - Top active/non-completed tickets (`#142 Encoder`, `#143 Refactor`), status dot, clicking opens `/tickets/<id>`.
   - **Bottom Footer:** `Settings` link (`/settings`) + shortcut hint (`?` opens keyboard shortcuts modal).

3. **Main Content Column (`flex-1 min-w-0 bg-bg-base flex flex-col overflow-hidden`):**
   - Houses the active page header (`56px` height), tab strip (when applicable), and scrollable/split body.

4. **Contextual Right Inspector (`280px` width on `xl`, toggleable collapsible drawer on `<=1280px`, `bg-bg-subtle`, left `border-border`):**
   - Renders context-specific cards (never permanently dead space—collapses cleanly via topbar/header icon toggle and persists collapsed preference in `localStorage`).

---

## 2. Screen 01 — Team Chat (`/chat`)

Maps to wireframe `01 Team chat`:

### 2.1 Header & Filter Strip
- Title: `Team conversation` + subtitle `"Shared team stream & targeted @agent mentions"`.
- Controls:
  - Ticket link filter dropdown (`All` or specific `#ticket_id`).
  - Agent visibility chips: click to **Follow** (highlight/filter only this agent) or **Hide/Mute** specific agents from the stream (stored client-side).
  - Toggle button to show/hide retracted messages (collapsed subtle tombstone by default).

### 2.2 Conversation Stream (`ChatFeed.tsx`)
- Chronological virtualized/scrollable list loaded from `GET /api/messages` and updated live via WS (`message.created`, `message.updated`, `message.retracted`, `message.acked`).
- **Message Card Anatomy (`MessageBubble.tsx`):**
  - Header row: Sender badge (`human` in `--color-accent-pink-subtle`, agent name in `--color-bg-elevated` + role tag), routing pill (`→ Everyone` for `plain`, `→ @vision, @coder-1` in `--color-crimson-deep text-accent-pink` for `mention`), optional `reply_to` link snippet (clicking scrolls to parent), optional `#142` ticket link pill, priority badge (`HIGH` / `OVERRIDE` in `--color-warning` / `--color-error`), relative + exact timestamp (`font-mono`).
  - Content: Bold `abstract` line + rendered Markdown `body`.
  - Attachments row: Image thumbnails (`GET /api/media/:id`, click opens preview lightbox) or file chips (`sha256` filename + size).
  - Footer row:
    - Delivery receipts for `@mention` messages: `⏳ gated (needs approval)` | `✓ delivered` | `✓✓ acked by @agent` (with hover tooltip showing timestamps).
    - Actions on hover/focus: `Reply` (attaches `reply_to_id`), `Link Ticket`, `Edit` (for human/editable messages -> swaps body into inline `VimEditor` calling `PATCH /api/messages/:id`, which resets acks), `Retract` (confirmation inline -> `POST /api/messages/:id/retract`).
- **Loading & Empty States:** 5-row alternating-width `MessageListSkeleton`; EmptyState `"No team messages yet"` with `"Send a message or mention @agent below"` hint.

### 2.3 Embedded Vim Composer & Media Dropzone (`ChatComposer.tsx`)
- **Drop / Paste Media Zone:** Drag-and-drop anywhere over the composer or `Ctrl+V` clipboard image paste uploads immediately via `POST /api/media`, rendering removable attachment preview chips above the editor.
- **Reply / Ticket Context Banner:** Shows `"Replying to #42 (@planner)"` or `"Linked to Ticket #142"` with clear `×` dismiss buttons.
- **Embedded `VimEditor` (`modePreset="chat"`, `enableMentions=true`):**
  - Supports full Vim editing (`Normal`, `Insert`, `Visual`), `@agent` and `#agent` popup autocomplete, multi-line composition, and `localStorage` draft persistence (`raven:draft:chat`).
  - **Live Mode Detection Strip (above/inside composer footer, NEVER ambiguous):**
    - Default text -> `Badge(neutral)`: **`TEAM · plain`** (`"Visible to all agents as shared context; no wake interruption"`)
    - Valid `@agent` present -> `Badge(pink)`: **`MENTION · @agent`** (`"Targeted inbox delivery + wake notification"`)
    - Leading `#agent` present -> `Badge(warning)` + `--color-border-crimson` composer outline: **`# INJECT · @agent`** (`"Direct terminal send-keys — bypasses chat & SQLite messages"`)
    - Unknown `@handle` or `#handle` -> `Badge(error)` inline validation message; Send button disabled until resolved.
- **Controls Row:** Mode quick-insert buttons (`@ Mention`, `# Inject`, `Attach file`, `Priority: normal|high|override`) + `Send` button (`Ctrl+Enter` or `:send`).

### 2.4 Right Inspector (`Team Status`)
- **Online Agents Card:** Active vs total registered count + status breakdown.
- **Active Tickets Card:** Count by `executing` / `review` / `blocked` linking to `/tickets`.
- **Pending Approvals Card:** Count + quick link to open Approvals Drawer.
- **Recent Events Card:** Last 5 `stream_events` summary rows.

---

## 3. Screens 02 & 03 — Agents & Agent Inspector (`/agents`, `/agents/:name`)

Maps to wireframes `02 Agent communication` and `03 Agent runtime`:

### 3.1 Agent Directory (`/agents` when no agent selected, or top switcher)
- Grid/list of registered agents showing: Name, Role, Tier (`light|medium|heavy` + `approval-gated` pill if `requires_approval`), Runtime State, `tmux_target` (`[RAVEN]:3.1`), Active Subagent count, Current Assignment (`#ticket`), Pending Inbox count, Heartbeat age.
- Skeleton & EmptyState (`"No agents registered — run raven register --here inside an agent tmux pane"`).

### 3.2 Agent Inspector Header & All 6 Tabs (`/agents/:name`)
- **Header:** Agent Name, Role/Tier badges, Runtime State pill (`idle`, `working`, `waiting`, `disconnected`, `unknown`), `N subagents · Last activity Xs ago`, plus **"Wake Agent (`notify`)"** button (`POST /api/agents/:name/notify`).
- **6 Tabs (`Tabs` primitive, instant keyboard switch):**

1. **`Overview` Tab:**
   - Agent Profile & Capability matrix (`can_notify_peers`, `can_create_tickets`, `can_manage_worktrees`, `requires_approval`).
   - Current Assignment card (or `"No active assignment"` EmptyState) linking to `/tickets/:id`.
   - Subagent Hierarchy tree (expandable parent -> `subagent_nodes` showing status, started/ended times, linked ticket/layer).

2. **`Inbox` Tab (Virtual Filter `view=inbox`):**
   - Renders messages visible to this agent (`plain` + `@mention` addressed to it, excluding `gated_approval`).
   - **Top Zone:** Un-acked `@mentions` pinned in a distinct `bg-crimson-muted` section with `"Pending acknowledgement"` badge.
   - **Bottom Zone:** Chronological `plain` shared stream + already-acked mentions.
   - Inline **"Message `@agent`"** drawer/button using `VimEditor` (`modePreset="prompt"`).

3. **`Outbox` Tab (Virtual Filter `view=outbox`):**
   - Messages authored by this agent (`sender_name == agent.name`) with recipient ack indicators (`✓` / `✓✓`).

4. **`Messages` Tab (Virtual Filter `view=all`):**
   - Combined chronological stream of Inbox + Outbox for this agent, plus inline `VimEditor` composer defaulting to `@<agent_name> ` so operator can message the agent directly from its page.

5. **`Terminal` Tab (Wireframe `03 Agent runtime`):**
   - Live `@xterm/xterm` viewport (`bg-bg-base`, `JetBrains Mono`, Crimson Night ANSI palette) hydrated via `GET /api/agents/:name/terminal` and streamed via WS `terminal.snapshot` / `terminal.output`.
   - Toolbar above terminal: `tmux_target` pill, runtime state badge, `can_inject` safety indicator, Refresh Snapshot button, Scroll-to-bottom toggle.
   - **Explicit Interactive Control Bar (below terminal):**
     - Safety Lock toggle: defaults to **Locked (Read-Only)**. Operator must explicitly toggle **"Unlock Terminal Input"** to reveal/enable the direct input control.
     - Single-line terminal input (`POST /api/agents/:name/terminal/input`) + clear notice if agent is currently `working` (`"Blocked: pane busy — direct input rejected"`).
   - **Operator `#inject` Audit Log:** Collapsible list below input showing past `#agent` injections (`GET /api/injections?agent=<name>`) with delivered/rejected status and timestamps (never mixed into Inbox/Outbox).

6. **`Activity` Tab:**
   - Filtered `evidence_events` (`PostToolUse`, `SubagentStop`, `SessionStart`, `SessionEnd`) for this agent (`GET /api/evidence?agent=<name>`), showing tool name, redacted arguments JSON, linked ticket/assignment, and timestamps.

### 3.3 Right Inspector (`Agent` / `Runtime`)
- Status + Heartbeat + `last_state_source` (`hook` vs `probe`).
- Subagent Tree summary.
- Active Assignment / Ticket link.
- Recent Activity (last 5 tool events).
- Session Controls (`Wake via notify()`, Refresh Pane Probe).

---

## 4. Screen 04 — Tickets Directory (`/tickets`)

Maps to wireframe `04 Tickets`:

- **Header:** `Tickets` + `+ New Ticket` primary CTA button (opens `CreateTicketModal` with `Input` title, priority selector, acceptance criteria list builder, labels, and `VimEditor` for description!).
- **5 Filter Tabs:** `All`, `Assigned`, `Active` (`triage|investigating|planning|executing|review`), `Blocked`, `Completed` (each with live count badge).
- **Multi-Facet Filter Bar:** Search input (title/ID), Priority filter, Assignee filter, Label chips.
- **Dense Tabular Table:** Columns `ID / Title`, `Status` (semantic `Badge`), `Priority`, `Complexity`, `Assignee`, `Updated` (`font-mono tabular-nums`). Keyboard `j`/`k` row selection + `Enter` opens `/tickets/:id`.
- **Right Inspector (`Selected Ticket`):** Clicking/highlighting a row updates the right inspector with summary description, priority/status, assignees/labels, latest `ticket_history` line, and `"Open Ticket"` button.

---

## 5. Screens 05–09 — Ticket Detail Page (`/tickets/:id`) — All 6 Tabs

Maps to wireframes `05` through `09`:

- **Persistent Ticket Header:** `#142` badge, `Title` (inline editable), `Status` badge, `Priority` badge, `Complexity` badge, owner/assignees, labels.
- **6 Tabs:** `Overview`, `Investigation`, `Plan`, `Execution`, `Review`, `Activity`.

### 5.1 Tab 1: `Overview` (Wireframe `05`)
- **Description & Initial Context card** (editable via inline `VimEditor`).
- **Acceptance Criteria Checklist:** Interactive checkboxes toggling criteria completion via `PATCH /api/tickets/:id`.
- **Two-Column Split:**
  - Left: Linked Tickets & Dependencies (`depends_on_ticket_id` with status badges).
  - Right: Assignments Summary (progress bar + per-agent status pills).
- **Ticket Discussion (`ticket_comments`):** Chronological thread distinct from Team Chat, with embedded **`VimEditor`** (`modePreset="comment"`) to post comments (`POST /api/tickets/:id/comments`).
- **Right Inspector (`Ticket Controls`):** Dropdowns/pickers for Status (valid transitions only), Priority, Owner Assignee, Labels, Deadline, Dependencies, plus Cancel / Reopen buttons.

### 5.2 Tab 2: `Investigation` (Wireframe `06`)
- **Initial Triage Statement Banner:** `ticketChecker`'s initial risks, failure modes, and suspect file list.
- **3-Panel Interior Layout:**
  - **Left Column (`Investigation Tree`):** Hierarchical tree: Parent coordinator -> Layer 1/2/3 `investigation_tasks` (`Investigator A`, `Investigator B`) -> `ticketChecker`. Clicking a node selects it.
  - **Center Column (3 stacked panels):**
    1. **Scope & Observed Tool Trace:** Selected task's `scope_prompt` (editable via `VimEditor` before approving!) + live/recorded `evidence_events` list (`Read src/auth.rs`, `Grep ...`) proving the subagent didn't skim.
    2. **Submitted Findings / Report:** Markdown rendering of `investigation_reports.report_markdown` + linked evidence refs.
    3. **Checker Verdict:** `ticketChecker`'s verdict (`sufficient` | `needs_deeper_layer` | `escalate_planner` | `rejected`), reasoning, failed criteria list, and preserved history of prior verdicts.
  - **Right Inspector (`Investigation`):** Task status, Run link, Related Evidence list, **"Approve Investigation Layer"** button (`POST /api/tickets/:id/investigations/:taskId/approve`), and **"Re-run Checker"** / **"Submit Verdict"** actions.

### 5.3 Tab 3: `Plan` (Wireframe `07`)
- **3-Panel Interior Layout:**
  - **Left Column (`Plan Outline & Versions`):**
    - Anchor jump links parsed from markdown headings (`Overview`, `Approach`, `Tasks`, `Risks`, `Tests`).
    - Version history list (`v1 · approved`, `v2 · draft`, `v3 · submitted`) — clicking switches viewed version or selects diff baseline.
  - **Center Column (`VimEditor` Plan Surface):**
    - Uses **`VimEditor`** (`modePreset="plan"`, `initialVimMode="normal"`, `minHeight="440px"`).
    - Editing a `submitted`/`approved` version visibly shows banner `"Editing will fork draft v(N+1) and require re-approval"`.
    - Status bar displays `NORMAL · Ln 12, Col 1 · draft` (or `INSERT` / `VISUAL`).
    - Toggle **"Compare Versions"** switches center pane to a side-by-side or unified diff viewer (`GET /api/tickets/:id/plan/diff?from=v1&to=v2`).
  - **Inner Right Side-Rail (or Drawer on `<1400px`):**
    1. **Recipient / Forward Controls:** Multi-select agent checkboxes + **`VimEditor`** (`modePreset="prompt"`) for custom forwarding instructions + **"Forward to Agents"** button (`POST /api/tickets/:id/plan/forward`). Never auto-sends on save!
    2. **Inline Correction Comments (`plan_comments`):** Filter by `section_key` / `line_number`; add comment using **`VimEditor`** (`modePreset="comment"`) and resolve toggles.
    3. **Approval Status:** Links to active `approval_requests` status.
  - **Bottom Action Bar:** `Save Draft` (`PUT /api/tickets/:id/plan/draft` — never notifies agents), `Compare Versions`, `Submit for Approval` (`POST /api/tickets/:id/plan/submit`), and `Approve Plan` (when pending human approval).
- **Right Inspector (`Plan Meta`):** Active version, author, approval decision history, linked assignments generated from this plan.

### 5.4 Tab 4: `Execution` (Wireframe `08`)
- **Top Strip:** Assignment Dependency Timeline / DAG summary (showing prerequisite edges `A1 -> A2` and statuses).
- **2-Column Body:**
  - Left: Assignment List (`subtask_title`, assigned `@agent`, status badge, `+ Create Assignment` button using `VimEditor` for `prompt`).
  - Right (Selected Assignment Detail):
    - Current / Selected `ExecutionRun` (`Attempt #1`, status, branch `raven/t142/a31`, worktree path `.raven/worktrees/142/assignment-31`).
    - Changed Files list (`git diff --numstat`), commit summary, and `test_results` command exit codes + expandable output logs.
    - Sibling worktree overlap/conflict warning banner if two assignments touch the same file.
- **Right Inspector (`Run Details`):** Runtime/Worktree state (`workspaces.lifecycle_state`), Run History switcher (`Attempt #1`, `Attempt #2`), Blockers/Dependencies, and **Retry Assignment** (opens `VimEditor` for optional `prompt_override` -> `POST /api/assignments/:id/retry`) / **Stop** controls.

### 5.5 Tab 5: `Review` (Wireframe `09`)
- **Review Summary Card:** Assignment selector, branch, base/head commit, changed file count, additions/deletions.
- **Diff Viewer:** Split or unified diff viewer (`GET /api/assignments/:id/diff`) with file tree navigation on the left and syntax-highlighted diff hunks on the right.
- **Bottom Split:**
  - Left: Test Results & Logs (`test_results`).
  - Right: Checker / Reviewer Verdicts (`review_records` history + evidence refs).
- **Right Inspector (`Review Actions`):** Approval state (`approval_requests` for `merge_integration`), **Request Changes** (opens `VimEditor` `modePreset="prompt"` for required reasoning), **Approve & Complete**, **Reject**, and **Re-run Checks**.

### 5.6 Tab 6: `Activity`
- Chronological timeline of `ticket_history` events (`status_changed`, `triage_submitted`, `plan_approved`, `assignment_dispatched`, `worktree_created`, `review_submitted`) with actor badges, from/to pills, and expandable JSON metadata.

---

## 6. Screen 10 — Activity, Evidence & Notification Center (`/activity`)

Maps to wireframe `10 Activity & evidence`:

- **Filter Bar:** Filter by Agent, Ticket (`#id`), Event Type (`PostToolUse`, `SubagentStop`, `TaskCompleted`, `SessionStart`, `SessionEnd`, `Audit`), and search text.
- **2-Column Main Body:**
  - Left (`Event Timeline`): Reverse-chronological selectable rows showing event icon, tool/action name, agent badge, ticket badge, timestamp.
  - Right (`Selected Event Inspector`):
    - Full normalized event metadata (`dedup_key`, `observed_at`, `ingested_at`, `execution_run_id`).
    - Syntax-highlighted `args_redacted_json` (explicitly highlighting `[REDACTED]` tokens) and `result_summary`.
    - Related attachments / source file references.
- **Right Inspector (`Notifications`):**
  1. **Mentions / Acknowledgements:** Un-acked `@mentions` across agents.
  2. **Approval Requests:** Inline cards for pending `plan_execution`, `heavy_agent_instruction`, `assignment_start`, and `merge_integration` approvals — each with **Approve** and **Reject** buttons (plus optional note via `VimEditor`).
  3. **Agent Failures / Disconnected:** Alerts when any registered agent drops to `disconnected` or `failed`.
  4. **Blocked Tickets:** Direct links to tickets currently in `blocked` status.

---

## 7. Settings View (`/settings`)

- Read-only inspection of `.raven/config.toml` (`server.http_port`, `daemon.wake_message`, `tmux.prompt_patterns`, `security.redact_keys`, `security.heavy_roles_require_approval`).
- **Client UI Preferences (persisted in `localStorage`):**
  - Default `ChatComposer` Vim start mode (`Insert` vs `Normal`).
  - `Enter` key behavior in `ChatComposer` Insert mode (`Newline (submit with Ctrl+Enter)` vs `Submit (newline with Shift+Enter)`).
  - Toggle Right Inspector default collapsed state.
- **Keyboard Shortcuts Cheat Sheet:** Lists global navigation (`g c` Team Chat, `g a` Agents, `g t` Tickets, `g e` Activity, `?` Help) and Vim Ex commands (`:w`, `:send`, `:q`, `:q!`).
