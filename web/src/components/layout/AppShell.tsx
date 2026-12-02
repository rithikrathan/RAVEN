import { useEffect, useState, type ReactNode } from "react";
import {
  Activity,
  Bot,
  ChevronDown,
  ChevronRight,
  Menu,
  MessageSquare,
  PanelLeftClose,
  PanelLeftOpen,
  Pin,
  Settings,
  ShieldAlert,
  Ticket,
  X,
} from "lucide-react";
import { PREF_KEYS, cn, getBoolPref, setBoolPref, usePinnedTickets } from "@/lib/utils";
import { useAppStore } from "@/stores/useAppStore";
import { Badge, IconButton } from "@/components/ui";
import { AgentAvatar } from "@/components/ui/AgentAvatar";

export type NavRoute = "chat" | "agents" | "tickets" | "activity" | "settings";

function agentDotClass(state: string): string {
  if (state === "idle") return "bg-success";
  if (state === "working") return "bg-info";
  if (state === "waiting") return "bg-warning";
  return "bg-text-disabled";
}

export function AppShell({
  route,
  selectedAgent,
  selectedTicketId,
  onNavigate,
  onOpenApprovals,
  children,
}: {
  route: NavRoute;
  selectedAgent: string | null;
  selectedTicketId: number | null;
  onNavigate: (route: NavRoute, agentName?: string | null, ticketId?: number | null) => void;
  onOpenApprovals: () => void;
  children: ReactNode;
}) {
  const { wsStatus, latestSeq, agents, tickets, approvals } = useAppStore();
  const pinnedTicketIds = usePinnedTickets();
  const sidebarTickets = tickets.filter(
    (t) => pinnedTicketIds.has(t.id) || t.priority === "high" || t.priority === "critical",
  );
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(() =>
    getBoolPref(PREF_KEYS.sidebarCollapsed, false),
  );
  const [agentsCollapsed, setAgentsCollapsed] = useState(() =>
    getBoolPref(PREF_KEYS.agentsSectionCollapsed, false),
  );
  const [ticketsCollapsed, setTicketsCollapsed] = useState(() =>
    getBoolPref(PREF_KEYS.ticketsSectionCollapsed, false),
  );

  useEffect(() => {
    if (!sidebarOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setSidebarOpen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [sidebarOpen]);

  const toggleSidebarCollapsed = () => {
    setSidebarCollapsed((prev) => {
      const next = !prev;
      setBoolPref(PREF_KEYS.sidebarCollapsed, next);
      return next;
    });
  };

  const toggleAgentsSection = () => {
    setAgentsCollapsed((prev) => {
      const next = !prev;
      setBoolPref(PREF_KEYS.agentsSectionCollapsed, next);
      return next;
    });
  };

  const toggleTicketsSection = () => {
    setTicketsCollapsed((prev) => {
      const next = !prev;
      setBoolPref(PREF_KEYS.ticketsSectionCollapsed, next);
      return next;
    });
  };

  const navItems: { id: NavRoute; label: string; icon: ReactNode }[] = [
    { id: "chat", label: "Team chat", icon: <MessageSquare className="w-4 h-4 shrink-0" /> },
    { id: "agents", label: "Agents", icon: <Bot className="w-4 h-4 shrink-0" /> },
    { id: "tickets", label: "Tickets", icon: <Ticket className="w-4 h-4 shrink-0" /> },
    { id: "activity", label: "Activity", icon: <Activity className="w-4 h-4 shrink-0" /> },
  ];

  const renderSidebarContent = (collapsed: boolean) => (
    <div className="flex flex-col h-full">
      <div className={cn("p-2 space-y-1", !collapsed && "p-3")}>
        {!collapsed && (
          <div className="px-2 pb-1 text-xs font-semibold uppercase tracking-wider text-text-muted">
            Workspace
          </div>
        )}
        {navItems.map((item) => {
          const active = route === item.id;
          return (
            <button
              key={item.id}
              type="button"
              title={collapsed ? item.label : undefined}
              aria-label={item.label}
              onClick={() => {
                onNavigate(item.id, null, null);
                setSidebarOpen(false);
              }}
              className={cn(
                "w-full flex items-center rounded-md text-xs font-medium transition-colors duration-150",
                "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                collapsed ? "justify-center p-2" : "gap-2.5 px-2.5 py-1.5 text-left",
                active
                  ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/50"
                  : "text-text-secondary hover:bg-bg-raised",
              )}
            >
              {item.icon}
              {!collapsed && <span>{item.label}</span>}
            </button>
          );
        })}
      </div>

      <div className={cn("border-t border-border space-y-1", collapsed ? "p-2" : "p-3")}>
        {!collapsed && (
          <button
            type="button"
            onClick={toggleAgentsSection}
            aria-expanded={!agentsCollapsed}
            className="w-full flex items-center justify-between px-2 pb-1 text-xs font-semibold uppercase tracking-wider text-text-muted hover:text-text-secondary rounded-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
          >
            <span>Agents ({agents.length})</span>
            {agentsCollapsed ? (
              <ChevronRight className="w-3.5 h-3.5" />
            ) : (
              <ChevronDown className="w-3.5 h-3.5" />
            )}
          </button>
        )}
        {(collapsed || !agentsCollapsed) &&
          (agents.length === 0 ? (
            !collapsed && <div className="px-2.5 py-1.5 text-xs text-text-muted">None registered</div>
          ) : (
            agents.map((a) => {
              const isSelected = route === "agents" && selectedAgent === a.name;
              const label = `${a.name} (${a.role} · ${a.runtime_state})`;
              return collapsed ? (
                <button
                  key={a.id}
                  type="button"
                  title={label}
                  aria-label={label}
                  onClick={() => {
                    onNavigate("agents", a.name, null);
                    setSidebarOpen(false);
                  }}
                  className={cn(
                    "relative w-full flex items-center justify-center p-2 rounded-md text-xs font-mono transition-colors duration-150",
                    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                    isSelected
                      ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/50"
                      : "text-text-secondary hover:bg-bg-raised",
                  )}
                >
                  <AgentAvatar name={a.name} role={a.role} tier={a.tier} size="sm" />
                  <span
                    className={cn(
                      "absolute bottom-1 right-1 w-2 h-2 rounded-full border border-bg-subtle",
                      agentDotClass(a.runtime_state),
                    )}
                  />
                  {(a.pending_inbox ?? 0) > 0 && (
                    <span className="absolute top-1 right-1 w-1.5 h-1.5 rounded-full bg-accent-pink" />
                  )}
                </button>
              ) : (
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
                    isSelected
                      ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/40"
                      : "text-text-secondary hover:bg-bg-raised",
                  )}
                >
                  <span className="flex items-center gap-2 truncate">
                    <span className={cn("w-2 h-2 rounded-full shrink-0", agentDotClass(a.runtime_state))} />
                    <AgentAvatar name={a.name} role={a.role} tier={a.tier} size="xs" />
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
              );
            })
          ))}
      </div>

      <div className={cn("border-t border-border space-y-1 flex-1 overflow-y-auto", collapsed ? "p-2" : "p-3")}>
        {!collapsed && (
          <button
            type="button"
            onClick={toggleTicketsSection}
            aria-expanded={!ticketsCollapsed}
            className="w-full flex items-center justify-between px-2 pb-1 text-xs font-semibold uppercase tracking-wider text-text-muted hover:text-text-secondary rounded-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
          >
            <span>Tickets ({sidebarTickets.length})</span>
            {ticketsCollapsed ? (
              <ChevronRight className="w-3.5 h-3.5" />
            ) : (
              <ChevronDown className="w-3.5 h-3.5" />
            )}
          </button>
        )}
        {(collapsed || !ticketsCollapsed) &&
          (sidebarTickets.length === 0 ? (
            !collapsed && (
              <div className="px-2.5 py-1.5 text-xs text-text-muted">
                No pinned or high-priority tickets
              </div>
            )
          ) : (
            sidebarTickets.slice(0, 8).map((t) => {
              const isSelected = route === "tickets" && selectedTicketId === t.id;
              const isPinned = pinnedTicketIds.has(t.id);
              return collapsed ? (
                <button
                  key={t.id}
                  type="button"
                  title={`#${t.id} ${t.title}`}
                  aria-label={`Ticket #${t.id} ${t.title}`}
                  onClick={() => {
                    onNavigate("tickets", null, t.id);
                    setSidebarOpen(false);
                  }}
                  className={cn(
                    "w-full flex items-center justify-center py-1.5 rounded-md text-xs font-mono transition-colors duration-150",
                    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                    isSelected
                      ? "bg-crimson-deep/60 text-accent-pink border border-border-crimson/50"
                      : "text-text-secondary hover:bg-bg-raised",
                  )}
                >
                  #{t.id}
                </button>
              ) : (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => {
                    onNavigate("tickets", null, t.id);
                    setSidebarOpen(false);
                  }}
                  className={cn(
                    "w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-md text-xs text-left transition-colors duration-150",
                    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                    isSelected
                      ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/40"
                      : "text-text-secondary hover:bg-bg-raised",
                  )}
                >
                  <span className="flex items-center gap-2 min-w-0 truncate">
                    <span className="font-mono text-accent-pink shrink-0">#{t.id}</span>
                    <span className="truncate">{t.title}</span>
                  </span>
                  {isPinned && <Pin className="w-3 h-3 text-accent-pink shrink-0" />}
                </button>
              );
            })
          ))}
      </div>

      <div className={cn("border-t border-border", collapsed ? "p-2" : "p-3")}>
        <button
          type="button"
          title={collapsed ? "Settings" : undefined}
          aria-label="Settings"
          onClick={() => {
            onNavigate("settings", null, null);
            setSidebarOpen(false);
          }}
          className={cn(
            "w-full flex items-center rounded-md text-xs transition-colors duration-150",
            "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
            collapsed ? "justify-center p-2" : "gap-2 px-2.5 py-1.5",
            route === "settings"
              ? "bg-crimson-deep/60 text-text-primary border border-border-crimson/40"
              : "text-text-muted hover:text-text-secondary hover:bg-bg-raised",
          )}
        >
          <Settings className="w-4 h-4 shrink-0" />
          {!collapsed && <span>Settings</span>}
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
          <IconButton
            onClick={toggleSidebarCollapsed}
            className="hidden lg:inline-flex"
            aria-label={sidebarCollapsed ? "Expand sidebar" : "Collapse sidebar"}
            title={sidebarCollapsed ? "Expand sidebar" : "Collapse sidebar"}
          >
            {sidebarCollapsed ? (
              <PanelLeftOpen className="w-4 h-4" />
            ) : (
              <PanelLeftClose className="w-4 h-4" />
            )}
          </IconButton>
          <span className="w-2.5 h-2.5 rounded-full bg-brand" />
          <span className="font-display font-bold tracking-tight text-sm leading-tight">RAVEN</span>
          <span className="text-text-muted text-xs">·</span>
          <span className="text-xs text-text-secondary font-mono">{route}</span>
        </div>
        <div className="flex items-center gap-3">
          <div className="hidden md:flex items-center gap-3 text-xs font-mono text-text-muted">
            <button
              type="button"
              onClick={() => onNavigate("agents", null, null)}
              className="inline-flex items-center gap-1 hover:text-text-primary rounded-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
            >
              <span>agents</span>
              <span className="text-text-primary tabular-nums">{agents.length}</span>
            </button>
            <span aria-hidden="true">·</span>
            <button
              type="button"
              onClick={() => onNavigate("tickets", null, null)}
              className="inline-flex items-center gap-1 hover:text-text-primary rounded-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
            >
              <span>tickets</span>
              <span className="text-text-primary tabular-nums">{tickets.length}</span>
            </button>
            <span aria-hidden="true">·</span>
            <span className="tabular-nums">seq #{latestSeq}</span>
          </div>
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
        </div>
      </header>

      <div className="flex-1 min-h-0 flex overflow-hidden relative">
        <aside
          className={cn(
            "hidden lg:flex shrink-0 bg-bg-subtle border-r border-border flex-col overflow-y-auto transition-[width] duration-150",
            sidebarCollapsed ? "w-14" : "w-60",
          )}
        >
          {renderSidebarContent(sidebarCollapsed)}
        </aside>

        {sidebarOpen && (
          <>
            <div
              onClick={() => setSidebarOpen(false)}
              aria-hidden="true"
              className="lg:hidden fixed inset-0 z-30 bg-bg-overlay backdrop-blur-sm"
            />
            <aside className="lg:hidden absolute inset-y-0 left-0 z-40 w-64 bg-bg-subtle border-r border-border shadow-lg overflow-y-auto">
              {renderSidebarContent(false)}
            </aside>
          </>
        )}

        <main className="flex-1 min-w-0 flex flex-col overflow-hidden bg-bg-base">{children}</main>
      </div>
    </div>
  );
}
