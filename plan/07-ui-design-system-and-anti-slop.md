# RAVEN — UI Design System ("Crimson Night"), Anti-Slop Rules & Embedded Vim Editor

This document governs all frontend implementation in `web/`. It merges the **UI Systemic Design Engine (`ui` skill)**, **Frontend Design & Impeccable Anti-Slop discipline**, and **UI Animation rules** into concrete, non-abstracted contracts tailored to RAVEN's **Crimson Night** palette and **Embedded Vim Editor** architecture.

---

## 1. Mandatory Worker Workflow (From `ui` Skill)

Before creating or modifying any component in `web/src/`:
1. **Materialize `web/DESIGN.md` first** using Section 2 below during frontend initialization.
2. **Enforce the 9-Point Quality Floor** on every component:
   1. Tokens only — zero hardcoded hex codes (`#...`) or arbitrary Tailwind values (`w-[347px]`, `bg-[#123]`).
   2. All 4 interactive states (`hover`, `active`, `focus-visible`, `disabled`) on every interactive control.
   3. Skeleton loader (`animate-pulse` matching actual geometry) on all data-backed panels/lists (exemptions: pure primitives `Button`, `Badge`, `Avatar`, `Divider`, `Spinner`, `Icon`, wrappers, typography).
   4. Empty state (icon + heading + concise instruction/action) on all lists/feeds/tables.
   5. WCAG AA contrast verified (`>= 4.5:1` body/labels, `>= 3.0:1` large text >=18px or >=14px bold).
   6. Responsive across at least `sm` (<768px), `md` (768–1279px), and `lg` (>=1280px) breakpoints without horizontal page overflow.
   7. `prefers-reduced-motion` guard via `useReducedMotion()` hook and CSS media query for any motion >150ms.
   8. Written to exact preset path (`web/src/components/ui/` for primitives, `web/src/components/features/` for domain features, `web/src/pages/` for routes).
   9. Registered in `web/DESIGN.md` (`## Components` and `## Decisions`).

---

## 2. Concrete `web/DESIGN.md` Contract

Workers must initialize `web/DESIGN.md` with these exact specifications:
- **Stack:** `vite` + `react` + `typescript` + `tailwindcss` (`vite-react-tailwind` preset), `lucide-react`, `@xterm/xterm`, `@codemirror/view` + `@codemirror/state` + `@replit/codemirror-vim` + `@codemirror/autocomplete`, `zustand`, `clsx` + `tailwind-merge` (`cn()` in `web/src/lib/utils.ts`).
- **Aesthetic Direction:** **Crimson Night** — obsidian dark operational cockpit with razor-sharp hairlines, surgical crimson focus/action signals, soft rose accents for agent handles and Vim mode badges, and zero decorative fluff.
- **Typography:**
  - Display / Titles (`--font-display`): `"Bricolage Grotesque"` (via `@fontsource/bricolage-grotesque`, weights `600`, `700`) — used strictly for view headers, ticket titles, and section headings (`tracking-tight`).
  - Body / UI (`--font-sans`): `"IBM Plex Sans"` (via `@fontsource/ibm-plex-sans`, weights `400`, `500`, `600`) — used for message text, descriptions, labels, controls.
  - Monospace / Code / Vim (`--font-mono`): `"JetBrains Mono"` (via `@fontsource/jetbrains-mono`, weights `400`, `500`, `600`) — used for `VimEditor`, `xterm.js`, ticket IDs (`#142`), branch names, SHA hashes, timestamps, and `tabular-nums` counters.
- **Non-Goals:** No TUI code, no light-mode toggle in MVP (dark-only Crimson Night; `:root` carries the Crimson Night tokens directly with `.dark` alias), no decorative hero metric cards.

---

## 3. Crimson Night Color Token System (`web/src/styles/globals.css` & `web/tailwind.config.ts`)

Derived strictly from the 5 Crimson Night anchor tones:
- **Deep Black:** `#0B0B0C`
- **Dark Red:** `#5C0F1F`
- **Vibrant Crimson:** `#E60026`
- **Soft Pink:** `#F4A2B9`
- **Light Gray:** `#D1D3D4`

### 3.1 Exact CSS Custom Properties (`:root`)

| Token | Value | Semantic Role |
| --- | --- | --- |
| `--color-bg-base` | `#0B0B0C` | Primary app canvas, chat stream backdrop, terminal viewport |
| `--color-bg-subtle` | `#121114` | Sidebar, topbar, right inspector, secondary panels (Layer 2) |
| `--color-bg-raised` | `#1A171C` | Message bubbles, cards, table rows, input surfaces, modals (Layer 3) |
| `--color-bg-elevated` | `#231E26` | Hover row states, dropdown popovers, active tab pills |
| `--color-bg-overlay` | `rgba(11, 11, 12, 0.80)` | Modal backdrop with `backdrop-blur-md` |
| `--color-text-primary` | `#ECECED` | Primary headings, active message bodies (Contrast vs base: `17.3:1` AAA) |
| `--color-text-secondary` | `#D1D3D4` | Standard body text, Light Gray anchor (Contrast vs base: `13.0:1` AAA) |
| `--color-text-muted` | `#9698A0` | Timestamps, table headers, secondary metadata (Contrast vs base: `6.8:1` AA) |
| `--color-text-disabled` | `#575861` | Disabled labels/icons |
| `--color-text-inverse` | `#FFFFFF` | Text on Vibrant Crimson / Dark Red buttons |
| `--color-brand` | `#E60026` | Vibrant Crimson — primary CTA fill, active indicator bar, focus ring |
| `--color-brand-hover` | `#FF1A40` | Primary button hover state |
| `--color-brand-active` | `#BD001E` | Primary button pressed state |
| `--color-brand-text` | `#FF5C77` | Readable crimson text/links on `#0B0B0C` (`5.9:1` AA — **use instead of `#E60026` for small text**) |
| `--color-crimson-deep` | `#5C0F1F` | Dark Red — active sidebar item bg, selected tab tint, danger surface tint |
| `--color-crimson-muted` | `#340A13` | Subtle dark-red tint for `@mention` card surface & gated rows |
| `--color-accent-pink` | `#F4A2B9` | Soft Pink — `@agent` mentions, active Vim `INSERT` badge, secondary highlight (`10.0:1` vs base) |
| `--color-accent-pink-subtle` | `rgba(244, 162, 185, 0.14)` | Soft pink pill fill |
| `--color-success` | `#34D399` | Daemon online dot, `idle` agent dot, passed tests, `✓✓` acked (`10.7:1` vs base) |
| `--color-success-subtle` | `rgba(52, 211, 153, 0.12)` | Success badge background |
| `--color-warning` | `#F59E0B` | `#inject` mode banner, `waiting`/`blocked` states, pending approvals (`9.2:1` vs base) |
| `--color-warning-subtle` | `rgba(245, 158, 11, 0.14)` | Warning banner/badge background |
| `--color-error` | `#FB3758` | Failed runs, validation errors, rejected states (`5.2:1` vs base) |
| `--color-error-subtle` | `rgba(251, 55, 88, 0.14)` | Error banner background |
| `--color-info` | `#93C5FD` | `working` status dot, informational tags (`10.9:1` vs base) |
| `--color-info-subtle` | `rgba(147, 197, 253, 0.12)` | Info badge background |
| `--color-border` | `rgba(255, 255, 255, 0.08)` | Hairline structural border (`0.5px` or `1px`) |
| `--color-border-strong` | `rgba(255, 255, 255, 0.16)` | Interactive input borders, focusable surfaces |
| `--color-border-crimson` | `rgba(230, 0, 38, 0.45)` | Active `#inject` or crimson-selected container border |
| `--shadow-sm` | `0 1px 3px rgba(0, 0, 0, 0.65), 0 1px 2px rgba(0, 0, 0, 0.50)` | Layered dark elevation |
| `--shadow-md` | `0 2px 6px rgba(0, 0, 0, 0.65), 0 8px 24px rgba(0, 0, 0, 0.55)` | Floating popovers, autocomplete menus |
| `--shadow-lg` | `0 4px 12px rgba(0, 0, 0, 0.75), 0 16px 40px rgba(0, 0, 0, 0.70), 0 0 0 1px rgba(255, 255, 255, 0.08)` | Modals, drawers |
| `--radius-sm` | `4px` | Code badges, kbd hints, Vim status bar chips |
| `--radius-md` | `6px` | Buttons, inputs, tabs, sidebar nav rows |
| `--radius-lg` | `10px` | Message bubbles, panel sections, modals |

### 3.2 Critical Contrast Rules (Mandatory Verification)
- **Never** render small text (< 18px) in `--color-brand` (`#E60026`) on `--color-bg-base` (`#0B0B0C`) because `#E60026` on `#0B0B0C` is `4.09:1` (fails AA `4.5:1`). Always use `--color-brand-text` (`#FF5C77`, `5.9:1`) or `--color-accent-pink` (`#F4A2B9`, `10.0:1`) for small text links/labels!
- **Primary Button Text:** Always use `--color-text-inverse` (`#FFFFFF` on `#E60026` = `4.81:1` AA pass). Never put `#0B0B0C` black text on `#E60026`!
- **Soft Pink on Dark Red:** `#F4A2B9` on `#5C0F1F` (`6.7:1` AA pass) is explicitly approved for selected mention badges and active mode pills.

---

## 4. Anti-AI-Slop Rules (Avoiding Common AI Agent Mistakes)

Swarm workers **MUST NOT** commit any of these 12 visual anti-patterns:
1. **No banned AI default fonts:** Never import or fall back to `Inter`, `Roboto`, or `Space Grotesk`.
2. **No purple/indigo/blue-slate defaults:** Never use Tailwind `slate-*`, `indigo-*`, `violet-*`, or `from-indigo-500 to-purple-500`. Use Crimson Night semantic Tailwind mappings (`bg-bg-base`, `bg-bg-subtle`, `bg-bg-raised`, `text-text-primary`, `bg-brand`, `bg-crimson-deep`, `text-accent-pink`).
3. **No gradient hero text or ambient gradient blobs:** Zero `bg-clip-text text-transparent` and zero floating radial background blurs.
4. **No side-accent 2px/4px colored stripes on cards:** Do **not** put `border-l-2 border-brand` or `border-l-4` strips on message cards, ticket cards, or alerts (Impeccable anti-pattern). Differentiate states via background surface (`bg-crimson-muted`), badges, and crisp full borders (`border-border-crimson`).
5. **No redundant card-in-card nesting:** Do not wrap a single row inside a card inside another card. Use flat panels separated by `1px solid var(--color-border)` (`rgba(255,255,255,0.08)`), reserving elevated cards (`bg-bg-raised`) strictly for discrete interactive items (messages, ticket rows, investigation reports).
6. **No rounded-3xl pills on square boxes or decorative icon tiles above headers:** Stick strictly to `--radius-sm` (`4px`), `--radius-md` (`6px`), `--radius-lg` (`10px`). Never place giant glowing icon squares above empty headers.
7. **No generic marketing/KPI metric fluff:** Do not invent fake charts, percentages, or vanity counters. Every number shown must map directly to live backend fields (unread count, active subagents, ticket count, seq ID).
8. **No `transition: all` or layout animations:** Never animate `width`, `height`, `top`, `left`. Animate only `transform`, `opacity`, `background-color`, `border-color`, `color` using explicit durations (`120ms`–`250ms`) and curves (`cubic-bezier(0.22, 1, 0.36, 1)` enter, `cubic-bezier(0.25, 0.46, 0.45, 0.94)` press).
9. **No keyboard-shortcut animations:** Tab switching, Vim mode changes, and autocomplete keyboard selection (`ArrowUp`/`ArrowDown`) must respond instantaneously (`0ms`).
10. **No `backdrop-blur` without the full 3-property contract:** Floating popovers/modals using blur must pair translucent bg + `backdrop-filter: blur(16px) saturate(150%)` + `border: 1px solid var(--color-border)`. Never slap `backdrop-blur` onto static content panels.
11. **No placeholder/broken controls or agent launchers:** Never render "Start Agent", "New Agent", or fake "Save" buttons that don't bind to real API calls.
12. **No corner toasts for inline actions:** Confirm inline actions in-place on the button/status label (e.g., `"Saved"` -> `"Save Draft"`). Reserve corner notifications strictly for asynchronous WebSocket events (`approval.requested`, `agent.disconnected`, `error`).

---

## 5. Core Primitive Component Specifications (`web/src/components/ui/`)

Every primitive exports a `forwardRef` component (where applicable), typed `Props`, `className` override via `cn()`, and explicit Tailwind classes from `tailwind.config.ts`:

| Component | Variants / Props | Interactive & Accessibility Contract |
| --- | --- | --- |
| `Button` | `variant`: `'primary' \| 'secondary' \| 'ghost' \| 'crimson-tint' \| 'destructive'`; `size`: `'xs' \| 'sm' \| 'md'`; `loading?: boolean` | `hover`: bg shift + `-translate-y-[0.5px]`; `active`: `scale-[0.98]`; `focus-visible`: `ring-2 ring-brand ring-offset-2 ring-offset-bg-base`; `disabled`: `opacity-50 pointer-events-none`. Shows inline spinner when `loading`. |
| `Badge` | `variant`: `'neutral' \| 'crimson' \| 'pink' \| 'success' \| 'warning' \| 'error' \| 'info'`; `dot?: boolean` | Non-interactive display primitive (exempt from skeleton/empty state). Uses `text-xs font-medium px-2 py-0.5 rounded-sm`. |
| `Input` | `label?`, `error?`, `hint?`, `prefixIcon?` | `bg-bg-base border-border-strong`, focus ring `ring-2 ring-brand`. Displays `error` in `text-error` below field. |
| `Tabs` | `items: { id, label, count?, badge? }[]`, `activeId`, `onChange` | Instant keyboard `ArrowLeft`/`ArrowRight` navigation (`role="tablist"`, `role="tab"`, `aria-selected`). Active tab shows `2px` `--color-brand` bottom indicator, `text-text-primary`. |
| `EmptyState` | `icon`, `title`, `description`, `action?` | Centered inside container with subtle `--color-bg-raised` icon badge (`40px`), `text-text-primary` title, `text-text-muted` hint, optional CTA `Button`. |
| `Skeleton` | `className` + domain skeletons (`MessageListSkeleton`, `TicketTableSkeleton`, `AgentDetailSkeleton`) | Uses `animate-pulse bg-bg-raised rounded-md` respecting `prefers-reduced-motion: reduce` (falls back to static opacity). Geometry matches real cards/rows. |
| `Modal` / `Drawer` | `open`, `onClose`, `title`, `size` | Focus trap, `Escape` closes (unless an inner `VimEditor` is in `INSERT`/`VISUAL` mode—must handle `Escape` propagation carefully: `VimEditor` consumes `Escape` to return to `NORMAL` mode and stops propagation!). |

---

## 6. Shared Embedded Vim Editor Architecture (`web/src/components/editor/VimEditor.tsx`)

### 6.1 Where `VimEditor` MUST Be Embedded (All Text Authoring Surfaces)
Never use plain `<textarea>` elements for multi-line or agent-facing authoring. Embed `VimEditor` in **all** of these surfaces:
1. **Team Chat Composer (`ChatComposer`):** Composing `plain`, `@mention`, and `#inject` messages.
2. **Inline Message Editor (`MessageBubble` Edit Mode):** Editing an existing sent message before saving (`PATCH /api/messages/:id`).
3. **Agent Message / Instruction / Prompt Forwarder (`ForwardPromptEditor`):**
   - Forwarding plan sections + correction notes to specific agents (`POST /api/tickets/:id/plan/forward`).
   - Crafting or editing assignment prompts (`POST /api/tickets/:id/assignments` and Retry `prompt_override`).
   - Direct agent messaging from the Agent Inspector (`Inbox`/`Messages` reply composer).
4. **Ticket Plan Editor (`PlanEditorTab`):** Authoring and revising full Markdown execution plans (`PUT /api/tickets/:id/plan/draft`).
5. **Ticket Description, Investigation Prompt & Review Feedback (`TicketModal`, `InvestigationTab`, `ReviewTab`):** Creating tickets, trimming Layer `scope_prompt`s before approving investigation, and writing `changes_requested` reasoning.

### 6.2 Technical Implementation Specification (CodeMirror 6 + `@replit/codemirror-vim`)
```text
VimEditorProps {
  value: string
  onChange: (next: string) => void
  surfaceId: string                // Used for localStorage draft key "raven:draft:<surfaceId>"
  modePreset: "chat" | "plan" | "prompt" | "comment"
  initialVimMode?: "insert" | "normal"   // Defaults: "chat" -> "insert", "plan" -> "normal", "prompt" -> "normal"
  placeholder?: string
  minHeight?: string               // e.g. "72px" for chat, "420px" for plan, "120px" for prompt
  maxHeight?: string
  enableMentions?: boolean         // Enables @agent and #agent autocomplete in CodeMirror
  agents?: AgentSummary[]          // Live agent roster passed to autocomplete source
  onSubmit?: (currentValue: string) => void   // Triggered by Ctrl+Enter / Cmd+Enter or Ex :send / :w
  onSaveDraft?: (currentValue: string) => void // Triggered by Ex :w (in plan/edit)
  onCancel?: () => void            // Triggered by Ex :q or Escape when already in NORMAL mode (if allowEscapeCancel)
  readOnly?: boolean
}
```

### 6.3 Exact Keybinding & Mode Collision Rules (Critical!)
1. **Extension Order & Status Hook:** Import `{ vim, Vim, getCM }` from `@replit/codemirror-vim`. Pass `vim({ status: false })` (hides the unstyled default CM5 panel so our Crimson Night status bar stays uniform) **before** `keymap.of([...])` and `basicSetup` extensions so Vim intercepts `h/j/k/l`, `dd`, `ciw`, `v`, `:`, etc. cleanly. On mount, retrieve `const cm = getCM(view)` and subscribe to `cm.on("vim-mode-change", ({ mode, subMode }) => ...)` and `cm.on("vim-keypress", ...)` to drive React's mode pill (`NORMAL`, `INSERT`, `VISUAL`, `REPLACE`).
2. **Multiline Chat vs Submit (`Enter` vs `Ctrl+Enter`):**
   - In `INSERT` mode (`chat` / `prompt` / `comment` presets): `Enter` inserts a newline (standard Vim editing; allows multi-line structured prompts). `Ctrl+Enter` / `Cmd+Enter` triggers `onSubmit`. (Optional user setting in Settings: `"Submit on Enter in Insert mode"`, off by default for safe Vim editing, with `Shift+Enter` for newline).
   - In `NORMAL` mode: `Enter` does **not** accidentally submit if the user is navigating; instead, `Ctrl+Enter` / `Cmd+Enter` OR Ex command `:send` / `:wq` submits!
3. **`Escape` Key Isolation inside Modals & Drawers:**
   - When `VimEditor` is in `INSERT`, `VISUAL`, or `COMMAND` (`:`) mode, pressing `Escape` transitions Vim back to `NORMAL` mode and calls `e.stopPropagation()` so parent modals/drawers do **not** close unexpectedly!
   - Pressing `Escape` while already in `NORMAL` mode propagates (or triggers `onCancel` on inline message edit).
4. **Custom Ex Commands (singleton-safe across multiple mounted `VimEditor`s):**
   - `Vim.defineEx` registers globally on the `@replit/codemirror-vim` `Vim` singleton. Register `:w`, `:send`, `:x`, `:wq`, `:q`, and `:q!` **once** at module level, and store per-editor callbacks in a `WeakMap<EditorView, VimActionHandlers>` keyed by `(cm as any).editor.cm6` (or `cm.cm6` depending on wrapper; extract `EditorView` defensively and unit-test with 2 mounted editors) so `:w` in `PlanEditorTab` never invokes `ChatComposer`'s handler!
   - `:w` -> invokes `onSaveDraft` (if provided) or `onSubmit` (for single-shot composers) and shows inline `"Saved"` flash in the editor status bar.
   - `:send` / `:x` / `:wq` -> invokes `onSubmit`.
   - `:q` -> invokes `onCancel` (if `dirty == false`, or warns `"Unsaved draft — use :q! to discard"`).
   - `:q!` -> clears draft from `localStorage` and invokes `onCancel`.
5. **Unified Crimson Night Editor Chrome & Status Bar:**
   - Container border: `1px solid var(--color-border-strong)`; focuses with `1px solid var(--color-brand)` (or `--color-warning` when `#inject` mode is active in `ChatComposer`).
   - Built-in `@codemirror/autocomplete` completion source (`enableMentions = true`): typing `@` or `#` pops a Crimson Night styled dropdown showing `agent.name`, `role`, `tier`, and live status dot; `Tab` / `Enter` accepts completion without breaking Vim Insert mode.
   - **Bottom Status Bar (`24px` height, `font-mono text-xs`):**
     - Left: Mode pill (`NORMAL` in `bg-bg-elevated text-text-secondary`, `INSERT` in `bg-accent-pink-subtle text-accent-pink`, `VISUAL` in `bg-crimson-deep text-accent-pink`, `REPLACE` in `bg-error-subtle text-error`) + cursor `Ln X, Col Y` + dirty indicator (`• unsaved draft`).
     - Right: Context hint (`Ctrl+Enter send · :w save · Esc normal`) or live `#inject` / `@mention` / `Team` mode badge.
6. **CodeMirror Crimson Night Syntax & Selection Theme:**
   - Background: `--color-bg-base` (`#0B0B0C`) for `plan` / `--color-bg-raised` (`#1A171C`) for inline composers.
   - Gutter: `--color-bg-subtle` (`#121114`), line numbers `--color-text-disabled`, active line number `--color-accent-pink`.
   - Cursor (Block cursor in Normal mode, bar cursor in Insert mode): `--color-brand` (`#E60026`) block with white glyph contrast, `--color-accent-pink` bar in Insert.
   - Selection: `rgba(230, 0, 38, 0.25)` (`--color-brand` translucent).
   - Active line highlight: `rgba(255, 255, 255, 0.03)`.
   - Markdown headings in Plan Editor: `--color-accent-pink` bold; code blocks: `--color-text-secondary` on `--color-bg-subtle`; `@mentions` decorated in `--color-accent-pink` medium; `#inject` prefix decorated in `--color-warning` bold.
