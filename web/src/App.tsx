import { useEffect, useRef, useState } from "react";
import { ShieldCheck } from "lucide-react";
import { api } from "@/api/client";
import { RavenWsClient } from "@/api/ws";
import { useAppStore } from "@/stores/useAppStore";
import { AppShell, type NavRoute } from "@/components/layout/AppShell";
import { AlertBanner, Badge, Button, EmptyState, Input } from "@/components/ui";
import { TeamChatPage } from "@/pages/TeamChatPage";
import { AgentsPage } from "@/pages/AgentsPage";
import { TicketsPage } from "@/pages/TicketsPage";
import { ActivityPage } from "@/pages/ActivityPage";
import { SettingsPage } from "@/pages/SettingsPage";

export function App() {
  const { hydrate, applyWsEvent, setWsStatus, latestSeq, agents, tickets, approvals } =
    useAppStore();
  const [route, setRoute] = useState<NavRoute>("chat");
  const [selectedAgent, setSelectedAgent] = useState<string | null>(null);
  const [selectedTicketId, setSelectedTicketId] = useState<number | null>(null);
  const [showApprovals, setShowApprovals] = useState(false);
  const [approvalNotes, setApprovalNotes] = useState<Record<number, string>>({});
  const [decidingId, setDecidingId] = useState<number | null>(null);
  const [approvalError, setApprovalError] = useState<string | null>(null);
  const wsRef = useRef<RavenWsClient | null>(null);

  useEffect(() => {
    void hydrate();
    const ws = new RavenWsClient(
      () => useAppStore.getState().latestSeq,
      applyWsEvent,
      setWsStatus,
    );
    ws.connect();
    wsRef.current = ws;
    return () => {
      ws.disconnect();
      wsRef.current = null;
    };
  }, [hydrate, applyWsEvent, setWsStatus]);

  useEffect(() => {
    if (!showApprovals) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setShowApprovals(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [showApprovals]);

  useEffect(() => {
    let lastKey = "";
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA" || target?.closest(".cm-editor")) {
        return;
      }
      if (lastKey === "g") {
        if (e.key === "c") setRoute("chat");
        else if (e.key === "a") setRoute("agents");
        else if (e.key === "t") setRoute("tickets");
        else if (e.key === "e") setRoute("activity");
        lastKey = "";
        return;
      }
      if (e.key === "g") {
        lastKey = "g";
      } else if (e.key === "?") {
        setRoute("settings");
      } else {
        lastKey = "";
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const handleDecide = async (id: number, decision: "approved" | "rejected") => {
    setDecidingId(id);
    setApprovalError(null);
    try {
      const note = approvalNotes[id]?.trim() || undefined;
      await api.decideApproval(id, decision, note);
      await hydrate();
    } catch (e) {
      setApprovalError(e instanceof Error ? e.message : "Failed to submit approval decision");
    } finally {
      setDecidingId(null);
    }
  };

  const rightInspector = (
    <div className="space-y-3">
      <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
        Team Status
      </div>
      <div className="rounded-lg border border-border bg-bg-raised p-3 space-y-1">
        <div className="text-xs text-text-muted">Registered agents</div>
        <div className="text-lg font-mono font-semibold tabular-nums">{agents.length}</div>
      </div>
      <div className="rounded-lg border border-border bg-bg-raised p-3 space-y-1">
        <div className="text-xs text-text-muted">Open tickets</div>
        <div className="text-lg font-mono font-semibold tabular-nums">{tickets.length}</div>
      </div>
      <div className="rounded-lg border border-border bg-bg-raised p-3 space-y-1">
        <div className="text-xs text-text-muted">Pending approvals</div>
        <div className="text-lg font-mono font-semibold tabular-nums text-accent-pink">
          {approvals.length}
        </div>
      </div>
      <div className="text-xs font-mono text-text-muted">seq #{latestSeq}</div>
    </div>
  );

  return (
    <>
      <AppShell
        route={route}
        selectedAgent={selectedAgent}
        selectedTicketId={selectedTicketId}
        onNavigate={(nextRoute, agentName, ticketId) => {
          setRoute(nextRoute);
          setSelectedAgent(agentName ?? null);
          setSelectedTicketId(ticketId ?? null);
        }}
        onOpenApprovals={() => {
          setApprovalError(null);
          setShowApprovals(true);
        }}
        rightInspector={rightInspector}
      >
        {route === "chat" && <TeamChatPage />}
        {route === "agents" && (
          <AgentsPage
            selectedAgent={selectedAgent}
            onWsControl={(payload) => wsRef.current?.sendControl(payload)}
          />
        )}
        {route === "tickets" && (
          <TicketsPage
            selectedTicketId={selectedTicketId}
            onSelectTicket={setSelectedTicketId}
          />
        )}
        {route === "activity" && <ActivityPage />}
        {route === "settings" && <SettingsPage />}
      </AppShell>

      {showApprovals && (
        <div
          onClick={() => setShowApprovals(false)}
          className="fixed inset-0 bg-bg-overlay backdrop-blur-xl flex items-center justify-center p-4 z-50"
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="approvals-modal-title"
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-lg rounded-lg border border-border-strong bg-bg-raised shadow-lg p-5 space-y-4"
          >
            <div className="flex items-center justify-between">
              <h2
                id="approvals-modal-title"
                className="font-display font-semibold text-base tracking-tight leading-tight"
              >
                Pending Approvals
              </h2>
              <Button variant="ghost" size="xs" onClick={() => setShowApprovals(false)}>
                Close
              </Button>
            </div>
            {approvalError && (
              <AlertBanner message={approvalError} onDismiss={() => setApprovalError(null)} />
            )}
            <div className="space-y-2.5 max-h-96 overflow-y-auto">
              {approvals.length === 0 ? (
                <EmptyState
                  icon={<ShieldCheck className="w-5 h-5" />}
                  title="Approval queue clear"
                  description="All pending heavy-tier actions and plan gates have been decided."
                  action={
                    <Button size="sm" variant="secondary" onClick={() => setShowApprovals(false)}>
                      Done
                    </Button>
                  }
                />
              ) : (
                approvals.map((a) => (
                  <div
                    key={a.id}
                    className="rounded-md border border-border bg-bg-base p-3 space-y-2.5"
                  >
                    <div className="flex items-center justify-between">
                      <Badge variant="crimson">{a.operation_type}</Badge>
                      <span className="font-mono text-xs text-text-muted">by {a.requested_by}</span>
                    </div>
                    <div className="text-xs text-text-primary leading-relaxed">{a.summary}</div>
                    <Input
                      value={approvalNotes[a.id] ?? ""}
                      onChange={(e) =>
                        setApprovalNotes((prev) => ({ ...prev, [a.id]: e.target.value }))
                      }
                      placeholder="Optional note or condition..."
                    />
                    <div className="flex justify-end gap-2">
                      <Button
                        variant="destructive"
                        size="xs"
                        loading={decidingId === a.id}
                        onClick={() => void handleDecide(a.id, "rejected")}
                      >
                        Reject
                      </Button>
                      <Button
                        variant="primary"
                        size="xs"
                        loading={decidingId === a.id}
                        onClick={() => void handleDecide(a.id, "approved")}
                      >
                        Approve
                      </Button>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
      )}
    </>
  );
}
export default App;
