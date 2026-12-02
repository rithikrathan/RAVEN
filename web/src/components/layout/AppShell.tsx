import { useEffect, useState, type ReactNode } from "react";
import {
  Activity,
  Bot,
  Menu,
  MessageSquare,
  PanelRightClose,
  PanelRightOpen,
  Settings,
  ShieldAlert,
  Ticket,
  X,
} from "lucide-react";
import { PREF_KEYS, cn } from "@/lib/utils";
import { useAppStore } from "@/stores/useAppStore";
import { Badge, IconButton } from "@/components/ui";

export type NavRoute = "chat" | "agents" | "tickets" | "activity" | "settings";

export function AppShell({
  route,
  selectedAgent,
  selectedTicketId,
  onNavigate,
  onOpenApprovals,
  rightInspector,
  children,
}: {
  route: NavRoute;
  selectedAgent: string | null;
  selectedTicketId: number | null;
  onNavigate: (route: NavRoute, agentName?: string | null, ticketId?: number | null) => void;
  onOpenApprovals: () => void;
  rightInspector?: ReactNode;
  children: ReactNode;
}) {
  const { wsStatus, agents, tickets, approvals } = useAppStore();
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(() => {
    return localStorage.getItem(PREF_KEYS.inspector) !== "closed";
  });

  useEffect(() => {
    if (!sidebarOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setSidebarOpen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [sidebarOpen]);

  const toggleInspector = () => {
    setInspectorOpen((prev) => {
      const next = !prev;
      localStorage.setItem(PREF_KEYS.inspector, next ? "open" : "closed");
      return next;
    });
  };

  const navItems: { id: NavRoute; label: string; icon: ReactNode }[] = [
    { id: "chat", label: "Team chat", icon: <MessageSquare className="w-4 h-4" /> },
    { id: "agents", label: "Agents", icon: <Bot className="w-4 h-4" /> },
    { id: "tickets", label: "Tickets", icon: <Ticket className="w-4 h-4" /> },
    { id: "activity", label: "Activity", icon: <Activity className="w-4 h-4" /> },
  ];

  const sidebarContent = (
    <div className="flex flex-col h-full">
      <div className="p-3 space-y-1">
        <div className="px-2 pb-1 text-xs font-semibold uppercase tracking-wider text-text-muted">
          Workspace
        </div>
        {navItems.map((item) => {
          const active = route === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => {
                onNavigate(item.id, null, null);
                setSidebarOpen(false);
              }}
              className={cn(
                "w-full flex items-center gap-2.5 px-2.5 py-1.5 rounded-md text-xs font-medium text-left transition-colors duration-150",
                "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                active
                  ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/50"
                  : "text-text-secondary hover:bg-bg-raised",
              )}
            >
              {item.icon}
              <span>{item.label}</span>
            </button>
          );
        })}
      </div>

      <div className="border-t border-border p-3 space-y-1">
        <div className="px-2 pb-1 text-xs font-semibold uppercase tracking-wider text-text-muted">
          Agents
        </div>
        {agents.length === 0 ? (
          <div className="px-2.5 py-1.5 text-xs text-text-muted">None registered</div>
        ) : (
          agents.map((a) => (
            <button
              key={a.id}
              type="button"
              onClick={() => {
                onNavigate("agents", a.name, null);
                setSidebarOpen(false);
              }}
              className={cn(
                "w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-md text-xs transition-colors duration-150",
                "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                route === "agents" && selectedAgent === a.name
                  ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/40"
                  : "text-text-secondary hover:bg-bg-raised",
              )}
            >
              <span className="flex items-center gap-2 truncate">
                <span
                  className={cn(
                    "w-2 h-2 rounded-full shrink-0",
                    a.runtime_state === "idle"
                      ? "bg-success"
                      : a.runtime_state === "working"
                        ? "bg-info"
                        : a.runtime_state === "waiting"
                          ? "bg-warning"
                          : "bg-text-disabled",
                  )}
                />
                <span className="truncate font-mono">{a.name}</span>
                {(a.active_subagents ?? 0) > 0 && (
                  <span className="text-xs font-mono text-text-muted">
                    ({a.active_subagents})
                  </span>
                )}
              </span>
              {(a.pending_inbox ?? 0) > 0 ? (
                <Badge variant="pink" className="px-1.5 py-0">
                  {a.pending_inbox}
                </Badge>
              ) : (
                <Badge variant="neutral" className="px-1.5 py-0">
                  {a.role}
                </Badge>
              )}
            </button>
          ))
        )}
      </div>

      <div className="border-t border-border p-3 space-y-1 flex-1 overflow-y-auto">
        <div className="px-2 pb-1 text-xs font-semibold uppercase tracking-wider text-text-muted">
          Tickets
        </div>
        {tickets.length === 0 ? (
          <div className="px-2.5 py-1.5 text-xs text-text-muted">No open tickets</div>
        ) : (
          tickets.slice(0, 8).map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => {
                onNavigate("tickets", null, t.id);
                setSidebarOpen(false);
              }}
              className={cn(
                "w-full flex items-center gap-2 px-2.5 py-1.5 rounded-md text-xs text-left truncate transition-colors duration-150",
                "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                route === "tickets" && selectedTicketId === t.id
                  ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/40"
                  : "text-text-secondary hover:bg-bg-raised",
              )}
            >
              <span className="font-mono text-accent-pink">#{t.id}</span>
              <span className="truncate">{t.title}</span>
            </button>
          ))
        )}
      </div>

      <div className="border-t border-border p-3">
        <button
          type="button"
          onClick={() => {
            onNavigate("settings", null, null);
            setSidebarOpen(false);
          }}
          className={cn(
            "w-full flex items-center gap-2 px-2.5 py-1.5 rounded-md text-xs transition-colors duration-150",
            "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
            route === "settings"
              ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/40"
              : "text-text-muted hover:text-text-secondary hover:bg-bg-raised",
          )}
        >
          <Settings className="w-3.5 h-3.5" />
          <span>Settings</span>
        </button>
      </div>
    </div>
  );

  return (
    <div className="h-dvh w-screen overflow-hidden flex flex-col bg-bg-base text-text-primary">
      <header className="h-11 shrink-0 bg-bg-subtle border-b border-border px-4 flex items-center justify-between">
        <div className="flex items-center gap-2.5">
          <IconButton
            onClick={() => setSidebarOpen((v) => !v)}
            className="lg:hidden"
            aria-label="Toggle navigation"
          >
            {sidebarOpen ? <X className="w-4 h-4" /> : <Menu className="w-4 h-4" />}
          </IconButton>
          <span className="w-2.5 h-2.5 rounded-full bg-brand" />
          <span className="font-display font-bold tracking-tight text-sm leading-tight">RAVEN</span>
          <span className="text-text-muted text-xs">·</span>
          <span className="text-xs text-text-secondary font-mono">{route}</span>
        </div>
        <div className="flex items-center gap-3">
          {approvals.length > 0 && (
            <button
              type="button"
              onClick={onOpenApprovals}
              className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-crimson-deep text-accent-pink border border-border-crimson text-xs font-medium hover:bg-crimson-deep/80 active:scale-95 transition-[transform,background-color] duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
            >
              <ShieldAlert className="w-3.5 h-3.5" />
              <span className="font-mono tabular-nums">{approvals.length}</span>
              <span>approvals</span>
            </button>
          )}
          <div className="flex items-center gap-1.5 text-xs text-text-muted font-mono">
            <span
              className={cn(
                "w-2 h-2 rounded-full",
                wsStatus === "connected"
                  ? "bg-success"
                  : wsStatus === "reconnecting"
                    ? "bg-warning"
                    : "bg-text-muted",
              )}
            />
            <span className="hidden sm:inline">
              {wsStatus === "connected" ? "daemon online" : wsStatus}
            </span>
          </div>
          {rightInspector && (
            <IconButton
              onClick={toggleInspector}
              className="hidden md:inline-flex"
              aria-label="Toggle right inspector"
              title={inspectorOpen ? "Hide team inspector" : "Show team inspector"}
            >
              {inspectorOpen ? (
                <PanelRightClose className="w-4 h-4" />
              ) : (
                <PanelRightOpen className="w-4 h-4" />
              )}
            </IconButton>
          )}
        </div>
      </header>

      <div className="flex-1 min-h-0 flex overflow-hidden relative">
        <aside className="hidden lg:flex w-60 shrink-0 bg-bg-subtle border-r border-border flex-col overflow-y-auto">
          {sidebarContent}
        </aside>

        {sidebarOpen && (
          <>
            <div
              onClick={() => setSidebarOpen(false)}
              aria-hidden="true"
              className="lg:hidden fixed inset-0 z-30 bg-bg-overlay backdrop-blur-sm"
            />
            <aside className="lg:hidden absolute inset-y-0 left-0 z-40 w-64 bg-bg-subtle border-r border-border shadow-lg overflow-y-auto">
              {sidebarContent}
            </aside>
          </>
        )}

        <main className="flex-1 min-w-0 flex flex-col overflow-hidden bg-bg-base">{children}</main>

        {rightInspector && inspectorOpen && (
          <aside className="hidden md:flex w-72 shrink-0 bg-bg-subtle border-l border-border flex-col overflow-y-auto p-3 gap-3">
            {rightInspector}
          </aside>
        )}
      </div>
    </div>
  );
}
