# RAVEN — HTTP/WebSocket API & React Web Frontend

## 1. HTTP REST API Specification (`src/adapters/web/router.rs`)

Served by Axum on `http://<http_host>:<http_port>` (default `127.0.0.1:7337`).
- All JSON responses share `{ data: T }` on 2xx or `{ error: { code, message, details } }` on 4xx/5xx.
- Dev mode enables permissive CORS for Vite (`http://localhost:5173`). Production mode serves `web/dist` via `ServeDir` with SPA `index.html` fallback for non-`/api` routes.

### 1.1 Health, Project & Media Endpoints
| Method & Path | Purpose | Request / Query | Response (`data`) |
| --- | --- | --- | --- |
| `GET /api/health` | Daemon & project status | — | `{ status: "online", project_name, project_root, pid, uptime_secs, latest_seq }` |
| `GET /api/bootstrap` | Initial UI hydration snapshot | — | `{ health, agents, tickets, recent_messages, pending_approvals, latest_seq }` |
| `POST /api/media` | Upload pasted/dropped file | `multipart/form-data` (`file`) | `{ attachment_id, original_filename, mime_type, size_bytes, url }` |
| `GET /api/media/:id` | Download/preview attachment | `:id` (`sha256:...`) | Binary stream with `Content-Type` |

### 1.2 Communication Endpoints
| Method & Path | Purpose | Request / Query | Response (`data`) |
| --- | --- | --- | --- |
| `GET /api/messages` | Global Team Chat feed | `?before_id=&limit=50&agent=&hidden=` | `{ messages: MessageDto[], has_more }` |
| `POST /api/messages` | Send from human composer (`plain`, `@mention`, or `#inject`) | `{ raw_text, abstract?, ticket_id?, reply_to_id?, attachments?, priority? }` | If `#inject`: `{ kind: "terminal_injection", delivered, audit_id }`; Else: `{ kind: "message", message: MessageDto }` |
| `PATCH /api/messages/:id` | Edit message (resets acks) | `{ abstract?, body?, attachments?, priority? }` | `{ message: MessageDto }` |
| `POST /api/messages/:id/retract` | Retract message | `{}` | `{ message: MessageDto }` |
| `GET /api/injections` | Operator `#` injection audit log | `?agent=&limit=50` | `{ injections: TerminalInjectionDto[] }` |

### 1.3 Agents & Terminal Endpoints
| Method & Path | Purpose | Request / Query | Response (`data`) |
| --- | --- | --- | --- |
| `GET /api/agents` | List all registered agents | — | `{ agents: AgentDetailDto[] }` (includes runtime, subagents, pending inbox count) |
| `GET /api/agents/:name` | Single agent detail | — | `{ agent: AgentDetailDto, subagents: SubagentNodeDto[], active_assignment }` |
| `GET /api/agents/:name/messages` | Virtual Inbox / Outbox / Combined view | `?view=inbox\|outbox\|all&limit=50&before_id=` | `{ messages: MessageDto[], has_more }` |
| `GET /api/agents/:name/terminal` | Initial pane ANSI snapshot | — | `{ snapshot: string, runtime_state, can_inject, tmux_target }` |
| `POST /api/agents/:name/terminal/input` | Explicit interactive terminal send | `{ text: string, confirm_unlocked: true }` | `{ delivered: bool, reason? }` (reuses `#inject` safety check) |
| `POST /api/agents/:name/notify` | Manual operator wake trigger | `{}` | `{ queued: bool }` |

### 1.4 Tickets, Investigations, Plans, Execution & Reviews
| Method & Path | Purpose | Request / Query | Response (`data`) |
| --- | --- | --- | --- |
| `GET /api/tickets` | List tickets | `?status=&priority=&assignee=&q=` | `{ tickets: TicketSummaryDto[] }` |
| `POST /api/tickets` | Create ticket | `{ title, description, priority?, acceptance_criteria?: string[], labels?, deadline_at? }` (`TicketService` normalizes `string[]` into `{ id, text, done: false }[]`) | `{ ticket: TicketDetailDto }` |
| `GET /api/tickets/:id` | Full ticket detail | — | `{ ticket, history, comments, dependencies, investigations, plan, assignments, runs, workspaces, reviews, evidence_count }` |
| `PATCH /api/tickets/:id` | Update ticket metadata/status | `{ status?, priority?, owner_agent?, labels?, acceptance_criteria?, deadline_at?, note? }` | `{ ticket: TicketDetailDto }` |
| `POST /api/tickets/:id/comments` | Add ticket-scoped comment | `{ body: string }` | `{ comment: TicketCommentDto }` |
| `POST /api/tickets/:id/investigations/:taskId/approve` | Approve/edit investigation layer | `{ scope_prompt? }` | `{ task: InvestigationTaskDto }` |
| `POST /api/tickets/:id/investigations/:taskId/verdict` | Submit checker verdict | `{ verdict, reasoning, failed_criteria?, next_layer? }` | `{ report, ticket_status }` |
| `PUT /api/tickets/:id/plan/draft` | Save draft in Vim editor (no send) | `{ markdown_body, structured_json? }` | `{ plan_version: PlanVersionDto }` |
| `POST /api/tickets/:id/plan/submit` | Submit plan for approval | `{ version?: integer }` | `{ approval_request, ticket_status }` |
| `POST /api/tickets/:id/plan/comments` | Add inline section/line comment | `{ plan_version_id, section_key?, line_number?, comment_text }` | `{ comment: PlanCommentDto }` |
| `POST /api/tickets/:id/plan/forward` | Explicitly forward plan/notes to agents | `{ receivers: string[], note: string, version: integer }` | `{ message: MessageDto }` |
| `GET /api/tickets/:id/plan/diff` | Diff two plan versions | `?from=1&to=2` | `{ from_version, to_version, hunks }` |
| `POST /api/tickets/:id/assignments` | Create assignment | `{ agent_name, subtask_title, prompt, depends_on_ids?, provision_worktree? }` | `{ assignment: AssignmentDto }` |
| `POST /api/assignments/:id/retry` | Retry failed/stopped assignment | `{ prompt_override? }` | `{ run: ExecutionRunDto }` |
| `GET /api/assignments/:id/diff` | Live Git diff of assignment worktree | — | `{ branch, base_commit, files: DiffFileStat[], unified_diff: string }` |
| `POST /api/tickets/:id/reviews` | Submit human/agent review decision | `{ assignment_id?, decision, reasoning, failed_criteria? }` | `{ review: ReviewRecordDto }` |

### 1.5 Approvals & Evidence Endpoints
| Method & Path | Purpose | Request / Query | Response (`data`) |
| --- | --- | --- | --- |
| `GET /api/approvals` | List approval requests | `?status=pending` | `{ approvals: ApprovalRequestDto[] }` |
| `POST /api/approvals/:id/decide` | Approve or reject request | `{ decision: "approved" \| "rejected", note? }` | `{ decision: ApprovalDecisionDto, updated_request }` |
| `GET /api/evidence` | Search/list activity & hook telemetry | `?ticket_id=&agent=&event_type=&limit=100&before_id=` | `{ events: EvidenceEventDto[], has_more }` |

---

## 2. WebSocket Event Stream (`GET /api/ws`)

### 2.1 Connection & Resync Protocol
- Client connects to `ws://<host>:<port>/api/ws?after_seq=<last_seen_seq>`.
- **Server replay:** If `after_seq` is present:
  - Query `stream_events WHERE seq > after_seq ORDER BY seq ASC LIMIT 500`.
  - If `after_seq` is older than available/capped replay (> 500 missed events), send a `WsEvent` frame `{ seq: 0, event_type: "resync_required", timestamp, data: { latest_seq } }` so frontend triggers `GET /api/bootstrap`.
  - Otherwise replay missed events in order, then switch to live `tokio::sync::broadcast` stream.
- **Client-to-Server Control Frames:**
  - `{ type: "subscribe_terminal", agent_name: string }`
  - `{ type: "unsubscribe_terminal", agent_name: string }`
  - `{ type: "ping" }`

### 2.2 Server-to-Client Event Envelope
```text
WsEvent {
  seq: i64,            // 0 for ephemeral terminal/pong frames; >0 for durable stream_events
  event_type: string,
  timestamp: string,
  data: JsonValue
}
```
Durable `event_type` values:
- `message.created`, `message.updated`, `message.retracted`, `message.acked`
- `agent.registered`, `agent.status_changed`, `subagent.updated`
- `ticket.created`, `ticket.updated`, `ticket.comment_added`
- `investigation.updated`, `plan.updated`, `assignment.updated`, `workspace.updated`
- `approval.requested`, `approval.decided`
- `evidence.appended`
- `terminal.injection_audited`
Ephemeral `event_type` values (`seq = 0`):
- `terminal.snapshot` (`{ agent_name, content, runtime_state, can_inject }`)
- `terminal.output` (`{ agent_name, content }`)
- `resync_required` (`{ latest_seq }`)
- `pong`

---

## 3. React Web Frontend Architecture (`web/`)

> **Full UI Specification:** See [07-ui-design-system-and-anti-slop.md](./07-ui-design-system-and-anti-slop.md) for the mandatory **Crimson Night** token system, anti-AI-slop rules, 9-point component quality rubric, `web/DESIGN.md` contract, and shared **Embedded `VimEditor`** specification; and see [08-ui-screens-tabs-and-wireframes.md](./08-ui-screens-tabs-and-wireframes.md) for exact screen-by-screen layouts, every tab (`Overview`, `Inbox`, `Outbox`, `Messages`, `Terminal`, `Activity`; Ticket `All`/`Assigned`/`Active`/`Blocked`/`Completed` & `Overview`/`Investigation`/`Plan`/`Execution`/`Review`/`Activity`), skeletons, empty states, and wireframe mappings from `docs/plan/images/layout.svg`.

### 3.1 Summary of Core Surfaces
- **Design System & Palette:** Crimson Night (`#0B0B0C` deep black, `#5C0F1F` dark red, `#E60026` vibrant crimson, `#F4A2B9` soft pink, `#D1D3D4` light gray) paired with `Bricolage Grotesque`, `IBM Plex Sans`, and `JetBrains Mono`.
- **Shared Embedded `VimEditor`:** CodeMirror 6 + `@replit/codemirror-vim` embedded across **all** authoring surfaces—Team Chat composer, inline message edits, direct agent message/prompt forwarders, Ticket Plan Editor, assignment prompts, investigation prompt edits, ticket comments, and review feedback.
- **Core Routes:** `/chat` (`TeamChatPage`), `/agents` & `/agents/:name` (`AgentsPage` with 6 tabs + `xterm.js`), `/tickets` & `/tickets/:id` (`TicketsPage` + 6-tab `TicketDetail`), `/activity` (`ActivityPage` + Approval Queue), `/settings` (`SettingsPage`).
- **No "New Agent" or "Start Agent" buttons:** Agents register externally via `raven register --here`.

### 3.2 State Management & Reconnect Resilience (`web/src/api/ws.ts`, `stores/`)
- `useAppStore` tracks `latestSeq`, `wsStatus` (`connecting | connected | reconnecting`), `health`.
- Every incoming `WsEvent` with `seq > 0`:
  - If `seq <= latestSeq`: ignore duplicate.
  - If `seq > latestSeq + 1`: trigger `GET /api/bootstrap` resync.
  - Else apply deterministic reducer update to `useChatStore`, `useAgentStore`, or `useTicketStore` and set `latestSeq = seq`.
- Draft persistence: unsent `VimEditor` buffers across chat, inline message edits, agent prompts, and ticket plans are mirrored to `localStorage` keyed by `raven:draft:<surfaceId>` (e.g., `raven:draft:chat`, `raven:draft:plan:<ticket_id>`, `raven:draft:prompt:<context_id>`) so switching views never loses work.
