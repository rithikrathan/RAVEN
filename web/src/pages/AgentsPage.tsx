import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  Bell,
  Bot,
  Lock,
  MoreVertical,
  Palette,
  Plus,
  RefreshCw,
  Send,
  Terminal as TerminalIcon,
  Trash2,
  Unlock,
} from "lucide-react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { api } from "@/api/client";
import { useAppStore } from "@/stores/useAppStore";
import {
  AlertBanner,
  Badge,
  Button,
  EmptyState,
  IconButton,
  Input,
  Select,
  Skeleton,
  Tabs,
} from "@/components/ui";
import { AgentAvatar } from "@/components/ui/AgentAvatar";
import { VimEditor } from "@/components/editor/VimEditor";
import {
  AGENT_AVATARS,
  AGENT_COLORS,
  getCustomAvatarId,
  getCustomColorId,
  resolveAgentColor,
  setCustomAvatarId,
  setCustomColorId,
  useAgentAvatarVersion,
} from "@/lib/agentAvatars";
import { cn, formatTimestamp, readCssToken } from "@/lib/utils";
import type { AgentSummary, EvidenceEventDto, MessageDto } from "@/types";

interface TmuxPaneRow {
  pane_id: string;
  session_name: string;
  window_index: string;
  pane_index: string;
  tmux_target: string;
  current_command: string;
  pane_active: boolean;
  registered_agent_name: string | null;
}

export function AgentsPage({
  selectedAgent,
  onSelectAgent,
  onWsControl,
}: {
  selectedAgent: string | null;
  onSelectAgent: (name: string | null) => void;
  onWsControl: (payload: Record<string, unknown>) => void;
}) {
  const { agents, loading, subscribeTerminal, hydrate } = useAppStore();
  useAgentAvatarVersion();
  const activeAgent = selectedAgent ? agents.find((a) => a.name === selectedAgent) ?? null : null;

  const [tab, setTab] = useState("overview");
  const [tabLoading, setTabLoading] = useState(false);
  const [pageError, setPageError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [wakingName, setWakingName] = useState<string | null>(null);
  const [sendingReply, setSendingReply] = useState(false);
  const [sendingTerm, setSendingTerm] = useState(false);

  const [openMenuAgent, setOpenMenuAgent] = useState<string | null>(null);
  const [configAgent, setConfigAgent] = useState<AgentSummary | null>(null);
  const [editRole, setEditRole] = useState("");
  const [editTier, setEditTier] = useState<"light" | "medium" | "heavy">("light");
  const [editCli, setEditCli] = useState("custom");
  const [savingConfig, setSavingConfig] = useState(false);

  const [panes, setPanes] = useState<TmuxPaneRow[]>([]);
  const [loadingPanes, setLoadingPanes] = useState(false);
  const [showSpawn, setShowSpawn] = useState(false);
  const [spawnName, setSpawnName] = useState("");
  const [spawnRole, setSpawnRole] = useState("coder");
  const [spawnTier, setSpawnTier] = useState<"light" | "medium" | "heavy">("light");
  const [spawnCli, setSpawnCli] = useState("opencode");
  const [spawnCmd, setSpawnCmd] = useState("");
  const [spawning, setSpawning] = useState(false);

  const [attachPaneId, setAttachPaneId] = useState<string | null>(null);
  const [attachName, setAttachName] = useState("");
  const [attachRole, setAttachRole] = useState("coder");
  const [attachTier, setAttachTier] = useState<"light" | "medium" | "heavy">("light");
  const [attachCli, setAttachCli] = useState("custom");
  const [attaching, setAttaching] = useState(false);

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

  const refreshPanes = useCallback(async () => {
    setLoadingPanes(true);
    try {
      const res = await api.listTmuxPanes();
      setPanes(res.panes);
    } catch {
      setPanes([]);
    } finally {
      setLoadingPanes(false);
    }
  }, []);

  useEffect(() => {
    if (!selectedAgent) {
      void refreshPanes();
    }
  }, [selectedAgent, refreshPanes]);

  useEffect(() => {
    if (!openMenuAgent) return;
    const close = () => setOpenMenuAgent(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("click", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [openMenuAgent]);

  useEffect(() => {
    if (!configAgent) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setConfigAgent(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [configAgent]);

  useEffect(() => {
    setTermError(null);
    setPageError(null);
    setNotice(null);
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

  const openConfigureModal = (agent: AgentSummary) => {
    setConfigAgent(agent);
    setEditRole(agent.role);
    setEditTier(agent.tier);
    setEditCli(
      agent.name.toLowerCase().includes("planning")
        ? "agy"
        : agent.role.toLowerCase().includes("plan")
          ? "agy"
          : "opencode",
    );
    setOpenMenuAgent(null);
  };

  const handleWake = async (agentName: string) => {
    setWakingName(agentName);
    setOpenMenuAgent(null);
    setPageError(null);
    setNotice(null);
    try {
      const res = await api.notifyAgent(agentName);
      setNotice(
        res.queued ? `Wake notification queued for @${agentName}` : `No wake queued for @${agentName}`,
      );
    } catch (e) {
      setPageError(e instanceof Error ? e.message : "Failed to queue wake notification");
    } finally {
      setWakingName(null);
    }
  };

  const handleUnregister = async (agentName: string) => {
    setOpenMenuAgent(null);
    setPageError(null);
    try {
      await api.unregisterAgent(agentName, true);
      if (selectedAgent === agentName) onSelectAgent(null);
      await hydrate();
      await refreshPanes();
      setNotice(`Removed agent @${agentName}`);
    } catch (e) {
      setPageError(e instanceof Error ? e.message : "Failed to unregister agent");
    }
  };

  const handleSaveRuntimeConfig = async () => {
    if (!configAgent) return;
    setSavingConfig(true);
    setPageError(null);
    try {
      const paneMatch = panes.find((p) => p.registered_agent_name === configAgent.name);
      if (paneMatch) {
        await api.registerAgent({
          name: configAgent.name,
          role: editRole.trim() || configAgent.role,
          tier: editTier,
          cli_type: editCli,
          pane_id: paneMatch.pane_id,
        });
        await hydrate();
      }
      setNotice(`Saved configuration for @${configAgent.name}`);
      setConfigAgent(null);
    } catch (e) {
      setPageError(e instanceof Error ? e.message : "Failed to save agent configuration");
    } finally {
      setSavingConfig(false);
    }
  };

  const handleSpawnAgent = async () => {
    if (!spawnName.trim()) return;
    setSpawning(true);
    setPageError(null);
    try {
      await api.spawnAgent({
        name: spawnName.trim(),
        role: spawnRole.trim() || "coder",
        tier: spawnTier,
        cli_type: spawnCli,
        command: spawnCmd.trim() || undefined,
      });
      setNotice(`Spawned and registered @${spawnName.trim()}`);
      setSpawnName("");
      setSpawnCmd("");
      setShowSpawn(false);
      await hydrate();
      await refreshPanes();
    } catch (e) {
      setPageError(e instanceof Error ? e.message : "Failed to spawn agent window");
    } finally {
      setSpawning(false);
    }
  };

  const handleAttachPane = async (paneId: string) => {
    if (!attachName.trim()) return;
    setAttaching(true);
    setPageError(null);
    try {
      await api.registerAgent({
        name: attachName.trim(),
        role: attachRole.trim() || "coder",
        tier: attachTier,
        cli_type: attachCli,
        pane_id: paneId,
      });
      setNotice(`Registered @${attachName.trim()} to pane ${paneId}`);
      setAttachPaneId(null);
      setAttachName("");
      await hydrate();
      await refreshPanes();
    } catch (e) {
      setPageError(e instanceof Error ? e.message : "Failed to register pane");
    } finally {
      setAttaching(false);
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

  const configModal = configAgent && (
    <div
      onClick={() => setConfigAgent(null)}
      className="fixed inset-0 bg-bg-overlay backdrop-blur-xl flex items-center justify-center p-4 z-50"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="agent-config-title"
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl rounded-lg border border-border-strong bg-bg-raised shadow-lg p-5 space-y-4 max-h-screen overflow-y-auto"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <AgentAvatar
              name={configAgent.name}
              role={configAgent.role}
              tier={configAgent.tier}
              size="md"
            />
            <h2 id="agent-config-title" className="font-display font-semibold text-base">
              Configure @{configAgent.name}
            </h2>
          </div>
          <Button variant="ghost" size="xs" onClick={() => setConfigAgent(null)}>
            Close
          </Button>
        </div>

        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-xs font-semibold uppercase tracking-wider text-text-muted">
              Profile Icon
            </span>
            <Button
              size="xs"
              variant={getCustomAvatarId(configAgent.name) ? "ghost" : "crimson-tint"}
              onClick={() => setCustomAvatarId(configAgent.name, null)}
            >
              Auto match
            </Button>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {AGENT_AVATARS.map((opt) => {
              const active = getCustomAvatarId(configAgent.name) === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setCustomAvatarId(configAgent.name, opt.id)}
                  className={cn(
                    "inline-flex items-center gap-1.5 px-2 py-1 rounded-md border text-xs transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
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

        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-xs font-semibold uppercase tracking-wider text-text-muted">
              Agent Color
            </span>
            <Button
              size="xs"
              variant={getCustomColorId(configAgent.name) ? "ghost" : "crimson-tint"}
              onClick={() => setCustomColorId(configAgent.name, null)}
            >
              Auto
            </Button>
          </div>
          <div className="flex flex-wrap gap-2">
            {AGENT_COLORS.map((c) => {
              const active = getCustomColorId(configAgent.name) === c.id;
              return (
                <button
                  key={c.id}
                  type="button"
                  onClick={() => setCustomColorId(configAgent.name, c.id)}
                  className={cn(
                    "inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md border text-xs transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                    active
                      ? cn(c.bgClass, c.borderClass, c.textClass)
                      : "bg-bg-base border-border text-text-secondary hover:bg-bg-elevated",
                  )}
                >
                  <span className={cn("w-2.5 h-2.5 rounded-full", c.dotClass)} />
                  <span>{c.label}</span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 pt-2 border-t border-border">
          <Input
            label="Role"
            value={editRole}
            onChange={(e) => setEditRole(e.target.value)}
            placeholder="coder"
          />
          <div className="flex flex-col gap-1">
            <span className="text-xs font-medium text-text-secondary">Tier</span>
            <Select
              label="Agent tier"
              value={editTier}
              onChange={(e) => setEditTier(e.target.value as "light" | "medium" | "heavy")}
              className="w-full h-9"
            >
              <option value="light">light</option>
              <option value="medium">medium</option>
              <option value="heavy">heavy</option>
            </Select>
          </div>
          <div className="flex flex-col gap-1">
            <span className="text-xs font-medium text-text-secondary">CLI Type</span>
            <Select
              label="CLI type"
              value={editCli}
              onChange={(e) => setEditCli(e.target.value)}
              className="w-full h-9"
            >
              <option value="opencode">opencode</option>
              <option value="agy">agy</option>
              <option value="claude">claude</option>
              <option value="custom">custom</option>
            </Select>
          </div>
        </div>

        <div className="flex justify-end gap-2 pt-2">
          <Button variant="ghost" size="sm" onClick={() => setConfigAgent(null)}>
            Cancel
          </Button>
          <Button size="sm" loading={savingConfig} onClick={() => void handleSaveRuntimeConfig()}>
            Save Changes
          </Button>
        </div>
      </div>
    </div>
  );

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
      <div className="flex-1 min-h-0 flex flex-col">
        <div className="min-h-14 shrink-0 border-b border-border px-5 py-2.5 flex flex-wrap items-center justify-between gap-2 bg-bg-subtle/40">
          <div>
            <h1 className="font-display font-semibold text-base tracking-tight leading-tight">
              Agents &amp; tmux Windows
            </h1>
            <p className="text-xs text-text-muted">
              Inspect registered agents, attach live tmux panes, or spawn new agent windows
            </p>
          </div>
          <div className="flex items-center gap-2">
            <Button
              size="sm"
              variant="secondary"
              loading={loadingPanes}
              onClick={() => void refreshPanes()}
            >
              <RefreshCw className="w-3.5 h-3.5" />
              <span>Refresh tmux</span>
            </Button>
            <Button size="sm" onClick={() => setShowSpawn((v) => !v)}>
              <Plus className="w-3.5 h-3.5" />
              <span>Spawn Agent</span>
            </Button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-6">
          {notice && <AlertBanner tone="success" message={notice} onDismiss={() => setNotice(null)} />}
          {pageError && <AlertBanner tone="error" message={pageError} onDismiss={() => setPageError(null)} />}

          {showSpawn && (
            <div className="rounded-lg border border-border-crimson bg-bg-raised p-4 space-y-3">
              <div className="text-xs font-semibold uppercase tracking-wider text-accent-pink">
                Spawn New tmux Window &amp; Register Agent
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2.5">
                <Input
                  label="Agent name"
                  value={spawnName}
                  onChange={(e) => setSpawnName(e.target.value)}
                  placeholder="worker-1"
                />
                <Input
                  label="Role"
                  value={spawnRole}
                  onChange={(e) => setSpawnRole(e.target.value)}
                  placeholder="coder"
                />
                <div className="flex flex-col gap-1">
                  <span className="text-xs font-medium text-text-secondary">Tier</span>
                  <Select
                    label="Tier"
                    value={spawnTier}
                    onChange={(e) => setSpawnTier(e.target.value as "light" | "medium" | "heavy")}
                    className="w-full h-9"
                  >
                    <option value="light">light</option>
                    <option value="medium">medium</option>
                    <option value="heavy">heavy</option>
                  </Select>
                </div>
                <div className="flex flex-col gap-1">
                  <span className="text-xs font-medium text-text-secondary">CLI Type</span>
                  <Select
                    label="CLI type"
                    value={spawnCli}
                    onChange={(e) => setSpawnCli(e.target.value)}
                    className="w-full h-9"
                  >
                    <option value="opencode">opencode</option>
                    <option value="agy">agy</option>
                    <option value="claude">claude</option>
                    <option value="custom">custom</option>
                  </Select>
                </div>
                <Input
                  label="Startup command (optional)"
                  value={spawnCmd}
                  onChange={(e) => setSpawnCmd(e.target.value)}
                  placeholder="opencode"
                />
              </div>
              <div className="flex justify-end gap-2">
                <Button variant="ghost" size="xs" onClick={() => setShowSpawn(false)}>
                  Cancel
                </Button>
                <Button
                  size="xs"
                  loading={spawning}
                  disabled={!spawnName.trim()}
                  onClick={() => void handleSpawnAgent()}
                >
                  Spawn Window &amp; Register
                </Button>
              </div>
            </div>
          )}

          <div className="space-y-3">
            <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
              Registered Agents ({agents.length})
            </div>
            {agents.length === 0 ? (
              <EmptyState
                icon={<Bot className="w-5 h-5" />}
                title="No agents registered"
                description="Spawn a new agent window above or attach a running tmux pane below."
              />
            ) : (
              <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
                {agents.map((a) => {
                  const color = resolveAgentColor(a.name, a.role);
                  const ts = formatTimestamp(a.last_activity_at);
                  const menuOpen = openMenuAgent === a.name;
                  return (
                    <div
                      key={a.id}
                      onClick={() => onSelectAgent(a.name)}
                      className="rounded-lg border border-border bg-bg-raised hover:bg-bg-elevated p-4 space-y-3 cursor-pointer transition-colors duration-150"
                    >
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex items-center gap-2.5 min-w-0">
                          <AgentAvatar name={a.name} role={a.role} tier={a.tier} size="lg" />
                          <div className="min-w-0">
                            <div className={cn("font-mono font-semibold text-sm truncate", color.textClass)}>
                              {a.name}
                            </div>
                            <div className="text-xs font-mono text-text-muted truncate">
                              {a.tmux_target ?? "disconnected"}
                            </div>
                          </div>
                        </div>

                        <div
                          className="relative shrink-0"
                          onClick={(e) => e.stopPropagation()}
                        >
                          <IconButton
                            onClick={() =>
                              setOpenMenuAgent((cur) => (cur === a.name ? null : a.name))
                            }
                            aria-label={`Actions for ${a.name}`}
                            aria-expanded={menuOpen}
                            aria-haspopup="menu"
                          >
                            <MoreVertical className="w-4 h-4" />
                          </IconButton>

                          {menuOpen && (
                            <div
                              role="menu"
                              className="absolute right-0 top-8 z-20 min-w-44 rounded-md border border-border-strong bg-bg-elevated shadow-lg py-1"
                            >
                              <button
                                type="button"
                                role="menuitem"
                                onClick={() => {
                                  setOpenMenuAgent(null);
                                  onSelectAgent(a.name);
                                }}
                                className="w-full px-3 py-1.5 text-left text-xs text-text-secondary hover:bg-bg-raised hover:text-text-primary flex items-center gap-2"
                              >
                                <TerminalIcon className="w-3.5 h-3.5" />
                                <span>Inspect &amp; Terminal</span>
                              </button>
                              <button
                                type="button"
                                role="menuitem"
                                onClick={() => void handleWake(a.name)}
                                className="w-full px-3 py-1.5 text-left text-xs text-text-secondary hover:bg-bg-raised hover:text-text-primary flex items-center gap-2"
                              >
                                <Bell className="w-3.5 h-3.5" />
                                <span>Wake Agent</span>
                              </button>
                              <button
                                type="button"
                                role="menuitem"
                                onClick={() => openConfigureModal(a)}
                                className="w-full px-3 py-1.5 text-left text-xs text-text-secondary hover:bg-bg-raised hover:text-accent-pink flex items-center gap-2"
                              >
                                <Palette className="w-3.5 h-3.5" />
                                <span>Configure Icon, Color &amp; Role</span>
                              </button>
                              <button
                                type="button"
                                role="menuitem"
                                onClick={() => void handleUnregister(a.name)}
                                className="w-full px-3 py-1.5 text-left text-xs text-error hover:bg-error-subtle flex items-center gap-2"
                              >
                                <Trash2 className="w-3.5 h-3.5" />
                                <span>Unregister</span>
                              </button>
                            </div>
                          )}
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge variant="crimson">{a.role}</Badge>
                        <Badge variant="neutral">{a.tier}</Badge>
                        <Badge variant={a.runtime_state === "idle" ? "success" : "info"}>
                          {a.runtime_state}
                        </Badge>
                        {(a.pending_inbox ?? 0) > 0 && (
                          <Badge variant="pink">{a.pending_inbox} inbox</Badge>
                        )}
                      </div>

                      <div className="flex items-center justify-between text-xs font-mono text-text-muted pt-1 border-t border-border">
                        <span>{a.requires_approval ? "approval gated" : "standard"}</span>
                        <span title={ts.full}>{ts.label}</span>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          <div className="space-y-3">
            <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
              Live tmux Panes ({panes.length})
            </div>
            {panes.length === 0 ? (
              <div className="rounded-lg border border-border bg-bg-raised p-4 text-xs text-text-muted">
                No active tmux panes detected in this environment.
              </div>
            ) : (
              <div className="space-y-2">
                {panes.map((p) => (
                  <div
                    key={p.pane_id}
                    className="rounded-lg border border-border bg-bg-raised p-3 space-y-2.5"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-2 text-xs font-mono">
                        <Badge variant="neutral">{p.pane_id}</Badge>
                        <span className="text-text-primary font-semibold">{p.tmux_target}</span>
                        <Badge variant="info">{p.current_command}</Badge>
                        {p.registered_agent_name && (
                          <Badge variant="pink">@{p.registered_agent_name}</Badge>
                        )}
                      </div>
                      {p.registered_agent_name ? (
                        <Button
                          size="xs"
                          variant="ghost"
                          onClick={() => onSelectAgent(p.registered_agent_name)}
                        >
                          Inspect
                        </Button>
                      ) : (
                        <Button
                          size="xs"
                          variant="secondary"
                          onClick={() => {
                            setAttachPaneId(p.pane_id);
                            setAttachName(
                              p.tmux_target.split(":")[1]?.split(".")[0]?.replace(/[^a-zA-Z0-9_-]/g, "_") ||
                                `agent_${p.pane_id.replace("%", "")}`,
                            );
                            setAttachCli(
                              p.current_command.includes("agy")
                                ? "agy"
                                : p.current_command.includes("opencode")
                                  ? "opencode"
                                  : p.current_command.includes("claude")
                                    ? "claude"
                                    : "custom",
                            );
                          }}
                        >
                          <Plus className="w-3.5 h-3.5" />
                          <span>Register Pane</span>
                        </Button>
                      )}
                    </div>

                    {attachPaneId === p.pane_id && (
                      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2 pt-2 border-t border-border">
                        <Input
                          value={attachName}
                          onChange={(e) => setAttachName(e.target.value)}
                          placeholder="Agent name"
                        />
                        <Input
                          value={attachRole}
                          onChange={(e) => setAttachRole(e.target.value)}
                          placeholder="Role"
                        />
                        <Select
                          label="Tier"
                          value={attachTier}
                          onChange={(e) =>
                            setAttachTier(e.target.value as "light" | "medium" | "heavy")
                          }
                          className="w-full h-9"
                        >
                          <option value="light">light</option>
                          <option value="medium">medium</option>
                          <option value="heavy">heavy</option>
                        </Select>
                        <Select
                          label="CLI type"
                          value={attachCli}
                          onChange={(e) => setAttachCli(e.target.value)}
                          className="w-full h-9"
                        >
                          <option value="opencode">opencode</option>
                          <option value="agy">agy</option>
                          <option value="claude">claude</option>
                          <option value="custom">custom</option>
                        </Select>
                        <div className="flex items-center gap-2">
                          <Button
                            size="sm"
                            loading={attaching}
                            disabled={!attachName.trim()}
                            onClick={() => void handleAttachPane(p.pane_id)}
                          >
                            Add
                          </Button>
                          <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => setAttachPaneId(null)}
                          >
                            Cancel
                          </Button>
                        </div>
                      </div>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
        {configModal}
      </div>
    );
  }

  const lastActivity = formatTimestamp(activeAgent.last_activity_at);
  const activeColor = resolveAgentColor(activeAgent.name, activeAgent.role);

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      <div className="min-h-14 shrink-0 border-b border-border px-5 py-2.5 flex flex-wrap items-center justify-between gap-2 bg-bg-subtle/40">
        <div className="flex flex-wrap items-center gap-2.5">
          <Button variant="ghost" size="xs" onClick={() => onSelectAgent(null)}>
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>Agents</span>
          </Button>
          <AgentAvatar
            name={activeAgent.name}
            role={activeAgent.role}
            tier={activeAgent.tier}
            size="lg"
          />
          <h1
            className={cn(
              "font-display font-semibold text-base font-mono tracking-tight leading-tight",
              activeColor.textClass,
            )}
          >
            {activeAgent.name}
          </h1>
          <Badge variant="crimson">{activeAgent.role}</Badge>
          <Badge variant="neutral">{activeAgent.tier}</Badge>
          <Badge variant={activeAgent.runtime_state === "idle" ? "success" : "info"}>
            {activeAgent.runtime_state}
          </Badge>
        </div>
        <div className="flex items-center gap-2">
          <Button
            variant="secondary"
            size="sm"
            loading={wakingName === activeAgent.name}
            onClick={() => void handleWake(activeAgent.name)}
          >
            <Bell className="w-3.5 h-3.5" />
            <span>{wakingName === activeAgent.name ? "Waking..." : "Wake"}</span>
          </Button>
          <div className="relative" onClick={(e) => e.stopPropagation()}>
            <IconButton
              onClick={() =>
                setOpenMenuAgent((cur) => (cur === activeAgent.name ? null : activeAgent.name))
              }
              aria-label={`Configure ${activeAgent.name}`}
              aria-expanded={openMenuAgent === activeAgent.name}
            >
              <MoreVertical className="w-4 h-4" />
            </IconButton>
            {openMenuAgent === activeAgent.name && (
              <div
                role="menu"
                className="absolute right-0 top-9 z-20 min-w-44 rounded-md border border-border-strong bg-bg-elevated shadow-lg py-1"
              >
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => openConfigureModal(activeAgent)}
                  className="w-full px-3 py-1.5 text-left text-xs text-text-secondary hover:bg-bg-raised hover:text-accent-pink flex items-center gap-2"
                >
                  <Palette className="w-3.5 h-3.5" />
                  <span>Configure Icon, Color &amp; Role</span>
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => void handleUnregister(activeAgent.name)}
                  className="w-full px-3 py-1.5 text-left text-xs text-error hover:bg-error-subtle flex items-center gap-2"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>Unregister</span>
                </button>
              </div>
            )}
          </div>
        </div>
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
        {notice && <AlertBanner tone="success" message={notice} onDismiss={() => setNotice(null)} />}
        {pageError && <AlertBanner tone="error" message={pageError} onDismiss={() => setPageError(null)} />}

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
      {configModal}
    </div>
  );
}
