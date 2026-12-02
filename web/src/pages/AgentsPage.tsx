import { useEffect, useRef, useState } from "react";
import { Bell, Bot, Lock, Send, Terminal as TerminalIcon, Unlock } from "lucide-react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { api } from "@/api/client";
import { useAppStore } from "@/stores/useAppStore";
import { AlertBanner, Badge, Button, EmptyState, Input, Skeleton, Tabs } from "@/components/ui";
import { AgentAvatar } from "@/components/ui/AgentAvatar";
import { VimEditor } from "@/components/editor/VimEditor";
import {
  AGENT_AVATARS,
  getCustomAvatarId,
  setCustomAvatarId,
  useAgentAvatarVersion,
} from "@/lib/agentAvatars";
import { cn, formatTimestamp, readCssToken } from "@/lib/utils";
import type { EvidenceEventDto, MessageDto } from "@/types";

export function AgentsPage({
  selectedAgent,
  onWsControl,
}: {
  selectedAgent: string | null;
  onWsControl: (payload: Record<string, unknown>) => void;
}) {
  const { agents, loading, subscribeTerminal, hydrate } = useAppStore();
  useAgentAvatarVersion();
  const activeAgent = agents.find((a) => a.name === selectedAgent) ?? agents[0] ?? null;
  const [tab, setTab] = useState("overview");
  const [tabLoading, setTabLoading] = useState(false);
  const [pageError, setPageError] = useState<string | null>(null);
  const [wakeNotice, setWakeNotice] = useState<string | null>(null);
  const [waking, setWaking] = useState(false);
  const [sendingReply, setSendingReply] = useState(false);
  const [sendingTerm, setSendingTerm] = useState(false);

  const [msgs, setMsgs] = useState<MessageDto[]>([]);
  const [subagents, setSubagents] = useState<
    { id: string; name: string; role: string; status: string; started_at: string }[]
  >([]);
  const [injections, setInjections] = useState<
    { id: number; injected_text: string; delivered: boolean; rejection_reason: string | null; created_at: string }[]
  >([]);
  const [evidence, setEvidence] = useState<EvidenceEventDto[]>([]);
  const [replyDraft, setReplyDraft] = useState("");
  const [unlockedInput, setUnlockedInput] = useState(false);
  const [terminalInput, setTerminalInput] = useState("");
  const [termError, setTermError] = useState<string | null>(null);
  const termHostRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setTermError(null);
    setPageError(null);
    setWakeNotice(null);
    setUnlockedInput(false);
    setTerminalInput("");
  }, [activeAgent?.name]);

  useEffect(() => {
    if (!activeAgent) return;
    let cancelled = false;
    setTabLoading(true);
    setPageError(null);

    if (tab === "overview") {
      void api
        .getAgentDetail(activeAgent.name)
        .then((d) => {
          if (!cancelled) setSubagents(d.subagents);
        })
        .catch((e) => {
          if (!cancelled) setPageError(e instanceof Error ? e.message : "Failed to load agent detail");
        })
        .finally(() => {
          if (!cancelled) setTabLoading(false);
        });
    } else if (tab === "inbox" || tab === "outbox" || tab === "messages") {
      const view = tab === "messages" ? "all" : tab;
      void api
        .listAgentMessages(activeAgent.name, view)
        .then((r) => {
          if (!cancelled) setMsgs(r.messages);
        })
        .catch((e) => {
          if (!cancelled) setPageError(e instanceof Error ? e.message : "Failed to load messages");
        })
        .finally(() => {
          if (!cancelled) setTabLoading(false);
        });
    } else if (tab === "activity") {
      void api
        .listEvidence()
        .then((r) => {
          if (!cancelled) setEvidence(r.events.filter((e) => e.agent_id === activeAgent.id));
        })
        .catch((e) => {
          if (!cancelled) setPageError(e instanceof Error ? e.message : "Failed to load telemetry");
        })
        .finally(() => {
          if (!cancelled) setTabLoading(false);
        });
    } else {
      setTabLoading(false);
    }

    return () => {
      cancelled = true;
    };
  }, [activeAgent?.name, activeAgent?.id, tab]);

  useEffect(() => {
    if (tab !== "terminal" || !activeAgent || !termHostRef.current) return;
    const host = termHostRef.current;
    const term = new Terminal({
      theme: {
        background: readCssToken("--color-bg-base"),
        foreground: readCssToken("--color-text-primary"),
        cursor: readCssToken("--color-brand"),
      },
      fontFamily: "JetBrains Mono, monospace",
      fontSize: 12,
      convertEol: true,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);
    fit.fit();

    const ro = new ResizeObserver(() => {
      try {
        fit.fit();
      } catch {
        // Ignore transient detach during unmount
      }
    });
    ro.observe(host);

    let cancelled = false;
    void api
      .getTerminalSnapshot(activeAgent.name)
      .then((res) => {
        if (!cancelled && res.snapshot) term.write(res.snapshot);
      })
      .catch((e) => {
        if (!cancelled) setTermError(e instanceof Error ? e.message : "Failed to fetch snapshot");
      });
    void api
      .listInjections(activeAgent.name)
      .then((r) => {
        if (!cancelled) setInjections(r.injections);
      })
      .catch(() => {
        if (!cancelled) setInjections([]);
      });
    onWsControl({ type: "subscribe_terminal", agent_name: activeAgent.name });

    const unsub = subscribeTerminal((name, content) => {
      if (name === activeAgent.name) {
        term.reset();
        term.write(content);
      }
    });

    return () => {
      cancelled = true;
      ro.disconnect();
      unsub();
      onWsControl({ type: "unsubscribe_terminal", agent_name: activeAgent.name });
      term.dispose();
    };
  }, [tab, activeAgent?.name, onWsControl, subscribeTerminal]);

  const handleWake = async () => {
    if (!activeAgent) return;
    setWaking(true);
    setPageError(null);
    setWakeNotice(null);
    try {
      const res = await api.notifyAgent(activeAgent.name);
      setWakeNotice(
        res.queued
          ? `Wake notification queued for @${activeAgent.name}`
          : `No wake queued for @${activeAgent.name}`,
      );
    } catch (e) {
      setPageError(e instanceof Error ? e.message : "Failed to queue wake notification");
    } finally {
      setWaking(false);
    }
  };

  const handleSendDirectReply = async (rawBody?: string) => {
    if (!activeAgent) return;
    const text = (rawBody ?? replyDraft).trim();
    if (!text) return;
    setSendingReply(true);
    setPageError(null);
    try {
      await api.sendMessage({ raw_text: `@${activeAgent.name} ${text}` });
      localStorage.removeItem(`raven:draft:agent-msg-${activeAgent.name}`);
      setReplyDraft("");
      await hydrate();
      const view = tab === "messages" ? "all" : (tab as "inbox" | "outbox");
      const refreshed = await api.listAgentMessages(activeAgent.name, view);
      setMsgs(refreshed.messages);
    } catch (e) {
      setPageError(e instanceof Error ? e.message : "Failed to send message");
    } finally {
      setSendingReply(false);
    }
  };

  const handleSendTerminal = async () => {
    if (!activeAgent || !terminalInput.trim()) return;
    setSendingTerm(true);
    setTermError(null);
    try {
      const res = await api.sendTerminalInput(activeAgent.name, terminalInput);
      if (!res.delivered) {
        setTermError(res.reason ?? "Rejected: agent busy");
      } else {
        setTerminalInput("");
        const inj = await api.listInjections(activeAgent.name);
        setInjections(inj.injections);
      }
    } catch (e) {
      setTermError(e instanceof Error ? e.message : "Terminal inject failed");
    } finally {
      setSendingTerm(false);
    }
  };

  if (loading) {
    return (
      <div className="p-5 space-y-3">
        <Skeleton className="h-12 w-full" />
        <Skeleton className="h-48 w-full" />
      </div>
    );
  }

  if (!activeAgent) {
    return (
      <EmptyState
        icon={<Bot className="w-5 h-5" />}
        title="No agents registered"
        description="Run `raven register --here -n <name>` inside an agent tmux pane."
      />
    );
  }

  const lastActivity = formatTimestamp(activeAgent.last_activity_at);

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      <div className="min-h-14 shrink-0 border-b border-border px-5 py-2.5 flex flex-wrap items-center justify-between gap-2 bg-bg-subtle/40">
        <div className="flex flex-wrap items-center gap-2.5">
          <AgentAvatar
            name={activeAgent.name}
            role={activeAgent.role}
            tier={activeAgent.tier}
            size="lg"
          />
          <h1 className="font-display font-semibold text-base font-mono tracking-tight leading-tight">
            {activeAgent.name}
          </h1>
          <Badge variant="crimson">{activeAgent.role}</Badge>
          <Badge variant="neutral">{activeAgent.tier}</Badge>
          <Badge variant={activeAgent.runtime_state === "idle" ? "success" : "info"}>
            {activeAgent.runtime_state}
          </Badge>
        </div>
        <Button variant="secondary" size="sm" loading={waking} onClick={() => void handleWake()}>
          <Bell className="w-3.5 h-3.5" />
          <span>{waking ? "Waking..." : "Wake"}</span>
        </Button>
      </div>

      <Tabs
        activeId={tab}
        onChange={setTab}
        items={[
          { id: "overview", label: "Overview" },
          { id: "inbox", label: "Inbox" },
          { id: "outbox", label: "Outbox" },
          { id: "messages", label: "Messages" },
          { id: "terminal", label: "Terminal" },
          { id: "activity", label: "Activity" },
        ]}
      />

      <div className="flex-1 overflow-y-auto p-5 space-y-4">
        {wakeNotice && (
          <AlertBanner tone="success" message={wakeNotice} onDismiss={() => setWakeNotice(null)} />
        )}
        {pageError && (
          <AlertBanner tone="error" message={pageError} onDismiss={() => setPageError(null)} />
        )}

        {tabLoading ? (
          <div className="space-y-3">
            <Skeleton className="h-24 w-full" />
            <Skeleton className="h-24 w-full" />
          </div>
        ) : (
          <>
            {tab === "overview" && (
              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-2">
                  <div className="text-xs font-semibold text-text-muted uppercase tracking-wider">
                    Runtime Session
                  </div>
                  <div className="text-sm font-mono text-text-primary">
                    tmux: {activeAgent.tmux_target ?? "disconnected"}
                  </div>
                  <div className="text-xs text-text-secondary">
                    Approval required: {activeAgent.requires_approval ? "Yes (heavy)" : "No"}
                  </div>
                  <div className="text-xs font-mono text-text-muted" title={lastActivity.full}>
                    Last activity: {lastActivity.label}
                  </div>
                </div>
                <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-2">
                  <div className="text-xs font-semibold text-text-muted uppercase tracking-wider">
                    Subagent Hierarchy ({subagents.length})
                  </div>
                  {subagents.length === 0 ? (
                    <div className="text-xs text-text-muted">No subagents spawned by this agent.</div>
                  ) : (
                    <div className="space-y-1.5">
                      {subagents.map((s) => (
                        <div key={s.id} className="flex items-center justify-between text-xs font-mono">
                          <span>{s.name}</span>
                          <Badge variant={s.status === "running" ? "info" : "neutral"}>
                            {s.status}
                          </Badge>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
                <div className="md:col-span-2 rounded-lg border border-border bg-bg-raised p-4 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <div className="text-xs font-semibold text-text-muted uppercase tracking-wider">
                      Profile Icon
                    </div>
                    <Button
                      size="xs"
                      variant={getCustomAvatarId(activeAgent.name) ? "ghost" : "crimson-tint"}
                      onClick={() => setCustomAvatarId(activeAgent.name, null)}
                    >
                      Auto match
                    </Button>
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {AGENT_AVATARS.map((opt) => {
                      const active = getCustomAvatarId(activeAgent.name) === opt.id;
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          title={opt.label}
                          aria-label={`Use ${opt.label} icon for ${activeAgent.name}`}
                          onClick={() => setCustomAvatarId(activeAgent.name, opt.id)}
                          className={cn(
                            "inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-md border text-xs transition-colors duration-150",
                            "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                            active
                              ? "bg-crimson-deep/70 border-border-crimson text-accent-pink"
                              : "bg-bg-base border-border text-text-secondary hover:bg-bg-elevated",
                          )}
                        >
                          <img src={opt.src} alt="" className="w-4 h-4 object-contain" />
                          <span>{opt.label}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>
            )}

            {(tab === "inbox" || tab === "outbox" || tab === "messages") && (
              <div className="space-y-3">
                {msgs.length === 0 ? (
                  <EmptyState
                    icon={<Bot className="w-5 h-5" />}
                    title={`No messages in ${tab}`}
                    description="Virtual views filter the shared SQLite message store."
                  />
                ) : (
                  msgs.map((m) => {
                    const ts = formatTimestamp(m.created_at);
                    const showSeparateAbstract =
                      Boolean(m.abstract_text.trim()) && m.abstract_text.trim() !== m.body.trim();
                    return (
                      <div key={m.id} className="rounded-lg border border-border bg-bg-raised p-3 space-y-1">
                        <div className="flex items-center justify-between text-xs">
                          <span className="font-mono text-accent-pink">{m.sender_name}</span>
                          <span className="font-mono text-text-muted" title={ts.full}>
                            {ts.label}
                          </span>
                        </div>
                        {showSeparateAbstract && (
                          <div className="text-xs font-semibold leading-snug">{m.abstract_text}</div>
                        )}
                        <div className="text-sm text-text-secondary whitespace-pre-wrap leading-relaxed">
                          {m.body}
                        </div>
                      </div>
                    );
                  })
                )}
                <div className="flex items-end gap-2">
                  <div className="flex-1 min-w-0">
                    <VimEditor
                      value={replyDraft}
                      onChange={setReplyDraft}
                      surfaceId={`agent-msg-${activeAgent.name}`}
                      modePreset="prompt"
                      enableMentions
                      agents={agents}
                      onSubmit={(val) => void handleSendDirectReply(val)}
                    />
                  </div>
                  <Button
                    size="md"
                    loading={sendingReply}
                    disabled={!replyDraft.trim()}
                    onClick={() => void handleSendDirectReply()}
                  >
                    <Send className="w-3.5 h-3.5" />
                    <span>Send</span>
                  </Button>
                </div>
              </div>
            )}

            {tab === "terminal" && (
              <div className="space-y-3">
                <div ref={termHostRef} className="h-80 rounded-md border border-border bg-bg-base p-2" />
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <Button
                    variant={unlockedInput ? "crimson-tint" : "secondary"}
                    size="xs"
                    onClick={() => setUnlockedInput((v) => !v)}
                  >
                    {unlockedInput ? (
                      <Unlock className="w-3.5 h-3.5 text-warning" />
                    ) : (
                      <Lock className="w-3.5 h-3.5" />
                    )}
                    <span>{unlockedInput ? "Interactive input unlocked" : "Unlock terminal input"}</span>
                  </Button>
                  <span className="text-xs font-mono text-text-muted">
                    {activeAgent.tmux_target ?? "disconnected"}
                  </span>
                </div>
                {termError && <AlertBanner message={termError} onDismiss={() => setTermError(null)} />}
                {unlockedInput && (
                  <div className="flex items-center gap-2">
                    <div className="flex-1 min-w-0">
                      <Input
                        value={terminalInput}
                        onChange={(e) => setTerminalInput(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void handleSendTerminal();
                          }
                        }}
                        placeholder={`Send raw line to ${activeAgent.name} pane...`}
                        className="font-mono border-border-crimson"
                      />
                    </div>
                    <Button
                      size="sm"
                      loading={sendingTerm}
                      disabled={!terminalInput.trim()}
                      onClick={() => void handleSendTerminal()}
                    >
                      <TerminalIcon className="w-3.5 h-3.5" />
                      <span>Inject</span>
                    </Button>
                  </div>
                )}
                <div className="rounded-lg border border-border bg-bg-raised p-3 space-y-1.5">
                  <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
                    Operator #inject Audit Trail
                  </div>
                  {injections.length === 0 ? (
                    <div className="text-xs text-text-muted">No direct terminal injections yet.</div>
                  ) : (
                    injections.map((inj) => (
                      <div key={inj.id} className="flex items-center justify-between gap-2 text-xs font-mono">
                        <span className="truncate text-text-secondary">{inj.injected_text}</span>
                        <Badge variant={inj.delivered ? "success" : "warning"}>
                          {inj.delivered ? "delivered" : inj.rejection_reason ?? "rejected"}
                        </Badge>
                      </div>
                    ))
                  )}
                </div>
              </div>
            )}

            {tab === "activity" && (
              <div className="space-y-2">
                {evidence.length === 0 ? (
                  <EmptyState
                    icon={<Bot className="w-5 h-5" />}
                    title="No tool telemetry yet"
                    description="Hook events for this agent appear here."
                  />
                ) : (
                  evidence.map((ev) => {
                    const ts = formatTimestamp(ev.observed_at);
                    return (
                      <div key={ev.id} className="rounded-lg border border-border bg-bg-raised p-3 space-y-1">
                        <div className="flex items-center justify-between text-xs">
                          <div className="flex items-center gap-2">
                            <Badge variant="pink">{ev.event_type}</Badge>
                            {ev.tool_name && <Badge variant="neutral">{ev.tool_name}</Badge>}
                          </div>
                          <span className="font-mono text-text-muted" title={ts.full}>
                            {ts.label}
                          </span>
                        </div>
                        <pre className="text-xs font-mono text-text-secondary overflow-x-auto">
                          {ev.args_redacted_json}
                        </pre>
                      </div>
                    );
                  })
                )}
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
