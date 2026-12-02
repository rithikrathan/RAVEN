# RAVEN Web Design System ("Crimson Night")

## Stack
- framework: Vite + React 19 + TypeScript
- styling: Tailwind CSS + CSS custom properties (`src/styles/globals.css`)
- components: Custom token-strict primitives (`src/components/ui/index.tsx`), shared `VimEditor` (`@replit/codemirror-vim`), `@xterm/xterm`
- typography: `@fontsource/bricolage-grotesque`, `@fontsource/ibm-plex-sans`, `@fontsource/jetbrains-mono`
- icons: `lucide-react`

## Tokens
- brand: `#E60026` (Vibrant Crimson), readable small-text crimson: `#FF5C77`
- bg-base: `#0B0B0C` (Deep Black), subtle: `#121114`, raised: `#1A171C`, elevated: `#231E26`
- crimson surfaces: `#5C0F1F` (Dark Red), `#340A13` (Muted Crimson)
- accent: `#F4A2B9` (Soft Pink)
- text-primary: `#ECECED`, text-secondary: `#D1D3D4` (Light Gray), text-muted: `#9698A0`
- radius: `4px` / `6px` / `10px`
- borders: `rgba(255, 255, 255, 0.08)` / `0.16`

## Decisions
- 2026-12-02 — Initialized Crimson Night design contract with local `@fontsource` fonts, WCAG AA text contrast rules, zero side-accent card stripes, and shared CodeMirror Vim editor across all authoring surfaces.
- 2026-12-02 — UI/UX cleanup & refinement: added `Select`, `IconButton`, `AlertBanner`, `formatTimestamp`, and `PREF_KEYS`; fixed WebSocket disconnect cleanup (`ws.ts`), deduplicated chat `abstract_text`/`body` + added smart auto-scroll & jump-to-latest, themed CM6 `@mention` autocomplete, added xterm `ResizeObserver` + token-read theme, responsive mobile drawer backdrop & `ActivityPage` stacking, accessible Approvals `dialog`, ticket action loading/error feedback + inline plan comments view, and interactive `SettingsPage` preferences.

## Components
- `src/components/ui/index.tsx` — `Button`, `IconButton`, `Input`, `Select`, `Badge`, `AlertBanner`, `Tabs`, `EmptyState`, `Skeleton`
- `src/lib/utils.ts` — `cn`, `formatTimestamp`, `readCssToken`, `PREF_KEYS` preference helpers
- `src/components/editor/VimEditor.tsx` — Shared CodeMirror 6 + `@replit/codemirror-vim` editor
- `src/components/layout/AppShell.tsx` — Responsive 3-column Crimson Night shell
- `src/pages/TeamChatPage.tsx` — Global conversation stream, media paste/drop, `#inject`/`@mention`/`plain` Vim composer
- `src/pages/AgentsPage.tsx` — 6-tab Agent Inspector with virtual Inbox/Outbox/Messages and xterm.js terminal
- `src/pages/TicketsPage.tsx` — 5-tab Tickets Board + 6-tab Ticket Detail (Overview, Investigation, Plan, Execution, Review, Activity)
- `src/pages/ActivityPage.tsx` — Hook telemetry and evidence stream
- `src/pages/SettingsPage.tsx` — Shortcuts and client preferences

## Non-Goals
- No OpenTUI / terminal UI components
- No web-based agent process launching
- No banned AI defaults (Inter/Roboto/Space Grotesk, indigo gradients, decorative glass blobs)
