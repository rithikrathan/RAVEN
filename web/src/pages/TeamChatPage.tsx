import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  Copy,
  Edit2,
  EyeOff,
  MessageSquare,
  MoreVertical,
  Paperclip,
  Plus,
  Reply,
  Send,
  Trash2,
  X,
} from "lucide-react";
import { api } from "@/api/client";
import { useAppStore } from "@/stores/useAppStore";
import { useReducedMotion } from "@/hooks/useReducedMotion";
import {
  AlertBanner,
  Badge,
  Button,
  EmptyState,
  IconButton,
  Select,
  Skeleton,
} from "@/components/ui";
import { AgentAvatar } from "@/components/ui/AgentAvatar";
import { VimEditor } from "@/components/editor/VimEditor";
import { resolveAgentColor, useAgentAvatarVersion } from "@/lib/agentAvatars";
import { PREF_KEYS, cn, formatTimestamp, getBoolPref } from "@/lib/utils";
import type { AgentSummary, MessageDto } from "@/types";

function renderMessageBody(body: string, agents: AgentSummary[]) {
  const agentMap = new Map(agents.map((a) => [a.name, a]));
  const parts = body.split(/(@[A-Za-z0-9][A-Za-z0-9_-]{0,31})/g);
  return parts.map((part, idx) => {
    if (part.startsWith("@")) {
      const handle = part.slice(1);
      const matched = agentMap.get(handle);
      if (matched) {
        const color = resolveAgentColor(matched.name, matched.role);
        return (
          <span
            key={idx}
            className={cn(
              "inline-flex items-center px-1.5 py-0.5 mx-0.5 rounded-sm border font-mono text-xs font-medium align-baseline",
              color.bgClass,
              color.borderClass,
              color.textClass,
            )}
          >
            {part}
          </span>
        );
      }
    }
    return <Fragment key={idx}>{part}</Fragment>;
  });
}

export function TeamChatPage() {
  const { messages, agents, tickets, loading, hydrate } = useAppStore();
  useAgentAvatarVersion();
  const reducedMotion = useReducedMotion();
  const [draft, setDraft] = useState("");
  const [tagKind, setTagKind] = useState<"mention" | "inject">("mention");
  const [taggedAgents, setTaggedAgents] = useState<string[]>([]);
  const [attachments, setAttachments] = useState<{ id: string; name: string; url: string }[]>([]);
  const [priority, setPriority] = useState<"normal" | "high" | "override">("normal");
  const [replyTo, setReplyTo] = useState<MessageDto | null>(null);
  const [linkedTicketId, setLinkedTicketId] = useState<number | undefined>(undefined);
  const [editingMsgId, setEditingMsgId] = useState<number | null>(null);
  const [editDraft, setEditDraft] = useState("");
  const [savingEdit, setSavingEdit] = useState(false);
  const [retractingId, setRetractingId] = useState<number | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [openMenuId, setOpenMenuId] = useState<number | null>(null);
  const [hiddenAgents, setHiddenAgents] = useState<Set<string>>(new Set());
  const [followAgent, setFollowAgent] = useState<string | null>(null);
  const [showRetracted, setShowRetracted] = useState(() =>
    getBoolPref(PREF_KEYS.showRetracted, false),
  );
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [showJumpLatest, setShowJumpLatest] = useState(false);

  const feedRef = useRef<HTMLDivElement>(null);
  const nearBottomRef = useRef(true);

  useEffect(() => {
    if (openMenuId === null) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpenMenuId(null);
    };
    const onClick = () => setOpenMenuId(null);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("click", onClick);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("click", onClick);
    };
  }, [openMenuId]);

  const handleDraftChange = (next: string) => {
    const known = new Set(agents.map((a) => a.name));
    const injectHits: string[] = [];
    const mentionHits: string[] = [];

    let cleaned = next.replace(/(^|[\s(\["])#([A-Za-z0-9][A-Za-z0-9_-]{0,31})(?=\s)/g, (full, lead, handle) => {
      if (known.has(handle)) {
        injectHits.push(handle);
        return lead;
      }
      return full;
    });

    cleaned = cleaned.replace(/(^|[\s(\["])@([A-Za-z0-9][A-Za-z0-9_-]{0,31})(?=\s)/g, (full, lead, handle) => {
      if (known.has(handle)) {
        mentionHits.push(handle);
        return lead;
      }
      return full;
    });

    if (injectHits.length > 0 || mentionHits.length > 0) {
      if (injectHits.length > 0) setTagKind("inject");
      else if (taggedAgents.length === 0) setTagKind("mention");
      setTaggedAgents((prev) => {
        const nextSet = new Set(prev);
        for (const h of [...injectHits, ...mentionHits]) nextSet.add(h);
        return Array.from(nextSet);
      });
      setDraft(cleaned.replace(/^\s+/, ""));
      return;
    }
    setDraft(next);
  };

  const composerAnalysis = useMemo(() => {
    const trimmed = draft.trim();
    const known = new Set(agents.map((a) => a.name));
    if (trimmed.startsWith("#") || (taggedAgents.length > 0 && tagKind === "inject")) {
      const m = trimmed.match(/^#([A-Za-z0-9][A-Za-z0-9_-]{0,31})/);
      const handle = m?.[1] ?? "";
      return {
        mode: "inject" as const,
        unknownHandle: handle && !known.has(handle) ? `#${handle}` : null,
        target: taggedAgents[0] ?? handle,
      };
    }
    const mentionMatches = [...trimmed.matchAll(/(?:^|[\s(\["])@([A-Za-z0-9][A-Za-z0-9_-]{0,31})/g)];
    for (const mm of mentionMatches) {
      if (!known.has(mm[1])) {
        return { mode: "mention" as const, unknownHandle: `@${mm[1]}`, target: mm[1] };
      }
    }
    if (taggedAgents.length > 0 || mentionMatches.length > 0) {
      return {
        mode: "mention" as const,
        unknownHandle: null,
        target: taggedAgents[0] ?? mentionMatches[0][1],
      };
    }
    return { mode: "plain" as const, unknownHandle: null, target: "" };
  }, [draft, agents, taggedAgents, tagKind]);

  const visibleMessages = useMemo(() => {
    return messages.filter((m) => {
      if (!showRetracted && m.status === "retracted") return false;
      if (hiddenAgents.has(m.sender_name)) return false;
      if (followAgent && m.sender_name !== followAgent) return false;
      if (linkedTicketId && m.ticket_id !== linkedTicketId) return false;
      return true;
    });
  }, [messages, showRetracted, hiddenAgents, followAgent, linkedTicketId]);

  const scrollToLatest = (forceSmooth = true) => {
    const el = feedRef.current;
    if (!el) return;
    el.scrollTo({
      top: el.scrollHeight,
      behavior: !forceSmooth || reducedMotion ? "auto" : "smooth",
    });
    nearBottomRef.current = true;
    setShowJumpLatest(false);
  };

  useEffect(() => {
    if (nearBottomRef.current) {
      scrollToLatest(false);
    } else if (visibleMessages.length > 0) {
      setShowJumpLatest(true);
    }
  }, [visibleMessages.length]);

  const handleFiles = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    setError(null);
    setUploading(true);
    try {
      for (const file of Array.from(files)) {
        const up = await api.uploadMedia(file);
        setAttachments((prev) => [
          ...prev,
          { id: up.attachment_id, name: up.original_filename, url: up.url },
        ]);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "Upload failed");
    } finally {
      setUploading(false);
    }
  };

  const handleSend = async (textOverride?: string) => {
    const rawBody = (textOverride ?? draft).trim();
    if ((!rawBody && attachments.length === 0 && taggedAgents.length === 0) || composerAnalysis.unknownHandle) {
      return;
    }

    setSending(true);
    setError(null);
    try {
      if (tagKind === "inject" && taggedAgents.length > 0 && !rawBody.startsWith("#")) {
        if (!rawBody) {
          setError("Enter a prompt/command to inject to tagged agents");
          return;
        }
        const failures: string[] = [];
        for (const target of taggedAgents) {
          const res = await api.sendMessage({
            raw_text: `#${target} ${rawBody}`,
            ticket_id: linkedTicketId,
            reply_to_id: replyTo?.id,
            attachments: attachments.map((a) => a.id),
            priority,
          });
          if (res.kind === "terminal_injection" && res.delivered === false) {
            failures.push(`#${target}: ${res.reason ?? "pane busy or unsafe"}`);
          }
        }
        if (failures.length > 0) {
          setError(failures.join(" · "));
          return;
        }
      } else {
        const mentionPrefix =
          composerAnalysis.mode !== "inject" && taggedAgents.length > 0
            ? `${taggedAgents.map((n) => `@${n}`).join(" ")}${rawBody ? " " : ""}`
            : "";
        const text = `${mentionPrefix}${rawBody}`;
        if (!text.trim() && attachments.length === 0) return;

        const res = await api.sendMessage({
          raw_text: text,
          ticket_id: linkedTicketId,
          reply_to_id: replyTo?.id,
          attachments: attachments.map((a) => a.id),
          priority,
        });
        if (res.kind === "terminal_injection" && res.delivered === false) {
          setError(res.reason ?? "Terminal injection blocked: pane busy or unsafe");
          return;
        }
      }

      localStorage.removeItem("raven:draft:chat");
      setDraft("");
      setTaggedAgents([]);
      setAttachments([]);
      setReplyTo(null);
      setPriority("normal");
      nearBottomRef.current = true;
      await hydrate();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Send failed");
    } finally {
      setSending(false);
    }
  };

  const handleSaveEdit = async (msgId: number, body: string) => {
    if (!body.trim()) return;
    setSavingEdit(true);
    setError(null);
    try {
      await api.editMessage(msgId, { body });
      localStorage.removeItem(`raven:draft:msg-edit-${msgId}`);
      setEditingMsgId(null);
      await hydrate();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to save message edit");
    } finally {
      setSavingEdit(false);
    }
  };

  const handleRetract = async (msgId: number) => {
    setRetractingId(msgId);
    setOpenMenuId(null);
    setError(null);
    try {
      await api.retractMessage(msgId);
      await hydrate();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to retract message");
    } finally {
      setRetractingId(null);
    }
  };

  const handleClearChat = async () => {
    setClearing(true);
    setError(null);
    try {
      await api.clearMessages();
      setConfirmClear(false);
      await hydrate();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to clear chat messages");
    } finally {
      setClearing(false);
    }
  };

  return (
    <div
      className="flex-1 min-h-0 flex flex-col"
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault();
        void handleFiles(e.dataTransfer.files);
      }}
      onPaste={(e) => {
        if (e.clipboardData.files.length > 0) {
          void handleFiles(e.clipboardData.files);
        }
      }}
    >
      <div className="shrink-0 border-b border-border px-5 py-3 flex flex-wrap items-center justify-between gap-2 bg-bg-subtle/40">
        <div>
          <h1 className="font-display font-semibold text-base tracking-tight leading-tight">
            Team conversation
          </h1>
          <p className="text-xs text-text-muted leading-relaxed">
            Shared team stream &amp; targeted @agent mentions
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Select
            label="Filter by ticket"
            value={linkedTicketId ?? ""}
            onChange={(e) =>
              setLinkedTicketId(e.target.value ? Number(e.target.value) : undefined)
            }
          >
            <option value="">All tickets</option>
            {tickets.map((t) => (
              <option key={t.id} value={t.id}>
                #{t.id} {t.title}
              </option>
            ))}
          </Select>
          {agents.map((a) => {
            const hidden = hiddenAgents.has(a.name);
            const followed = followAgent === a.name;
            const color = resolveAgentColor(a.name, a.role);
            return (
              <button
                key={a.id}
                type="button"
                onClick={() => setFollowAgent((cur) => (cur === a.name ? null : a.name))}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setHiddenAgents((prev) => {
                    const next = new Set(prev);
                    if (next.has(a.name)) next.delete(a.name);
                    else next.add(a.name);
                    return next;
                  });
                }}
                title="Click to follow · Right-click to mute"
                className={cn(
                  "inline-flex items-center gap-1.5 px-2 py-1 rounded-sm text-xs font-mono border transition-colors duration-150",
                  "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                  followed
                    ? cn(color.bgClass, color.textClass, color.borderClass)
                    : hidden
                      ? "bg-bg-base text-text-disabled border-border line-through"
                      : "bg-bg-raised text-text-secondary border-border hover:bg-bg-elevated",
                )}
              >
                <span className={cn("w-1.5 h-1.5 rounded-full", color.dotClass)} />
                <span>{a.name}</span>
              </button>
            );
          })}
          <button
            type="button"
            onClick={() => setShowRetracted((v) => !v)}
            className="inline-flex items-center gap-1 text-xs text-text-muted hover:text-text-secondary px-2 py-1 rounded-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
          >
            <EyeOff className="w-3.5 h-3.5" />
            <span>{showRetracted ? "Hide retracted" : "Show retracted"}</span>
          </button>
          {messages.length > 0 &&
            (confirmClear ? (
              <div className="inline-flex items-center gap-1">
                <Button
                  size="xs"
                  variant="destructive"
                  loading={clearing}
                  onClick={() => void handleClearChat()}
                >
                  Confirm clear
                </Button>
                <Button
                  size="xs"
                  variant="ghost"
                  disabled={clearing}
                  onClick={() => setConfirmClear(false)}
                >
                  Cancel
                </Button>
              </div>
            ) : (
              <Button
                size="xs"
                variant="ghost"
                onClick={() => setConfirmClear(true)}
                title="Clear all chat messages"
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>Clear chat</span>
              </Button>
            ))}
        </div>
      </div>

      <div className="flex-1 min-h-0 relative flex flex-col">
        <div
          ref={feedRef}
          onScroll={() => {
            const el = feedRef.current;
            if (!el) return;
            const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 96;
            nearBottomRef.current = nearBottom;
            if (nearBottom) setShowJumpLatest(false);
          }}
          className="flex-1 overflow-y-auto px-5 py-4 space-y-3"
        >
          {loading ? (
            <div className="space-y-3">
              <Skeleton className="h-16 w-2/3" />
              <Skeleton className="h-20 w-2/3 ml-auto" />
              <Skeleton className="h-16 w-1/2" />
            </div>
          ) : visibleMessages.length === 0 ? (
            <EmptyState
              icon={<MessageSquare className="w-5 h-5" />}
              title="No team messages yet"
              description="Send a plain message to share context, @mention agents as tags to wake them, or #agent to inject directly."
            />
          ) : (
            visibleMessages.map((m) => {
              const isMine = m.sender_type === "human";
              const ts = formatTimestamp(m.created_at);
              const showSeparateAbstract =
                Boolean(m.abstract_text.trim()) && m.abstract_text.trim() !== m.body.trim();
              const menuOpen = openMenuId === m.id;
              const senderAgent = !isMine ? agents.find((a) => a.name === m.sender_name) : undefined;
              const senderColor = !isMine
                ? resolveAgentColor(m.sender_name, senderAgent?.role)
                : null;

              if (m.status === "retracted") {
                return (
                  <div
                    key={m.id}
                    className={cn("flex", isMine ? "justify-end" : "justify-start")}
                  >
                    <div className="rounded-xl border border-border bg-bg-subtle px-3.5 py-2 text-xs italic text-text-muted flex items-center gap-2">
                      <span>{m.sender_name}: message retracted</span>
                      <span className="font-mono not-italic" title={ts.full}>
                        {ts.label}
                      </span>
                    </div>
                  </div>
                );
              }

              return (
                <div
                  key={m.id}
                  className={cn(
                    "flex items-end gap-2",
                    isMine ? "justify-end" : "justify-start",
                  )}
                >
                  {!isMine && (
                    <AgentAvatar
                      name={m.sender_name}
                      role={senderAgent?.role}
                      tier={senderAgent?.tier}
                      size="md"
                      className="mb-0.5"
                    />
                  )}

                  <div
                    className={cn(
                      "relative max-w-xl rounded-2xl border px-3.5 py-2.5 shadow-sm space-y-1.5",
                      isMine
                        ? "rounded-br-sm bg-crimson-deep/75 border-border-crimson text-text-primary"
                        : m.routing_type === "mention"
                          ? "rounded-bl-sm bg-crimson-muted/60 border-border-crimson/50 text-text-primary"
                          : "rounded-bl-sm bg-bg-raised border-border text-text-primary",
                    )}
                  >
                    <div className="flex items-center justify-between gap-3">
                      <div className="flex items-center gap-1.5 flex-wrap">
                        {!isMine && senderColor && (
                          <span className={cn("text-xs font-mono font-semibold", senderColor.textClass)}>
                            {m.sender_name}
                          </span>
                        )}
                        {m.routing_type === "mention" && (
                          <Badge variant="crimson" className="px-1.5 py-0">
                            @mention
                          </Badge>
                        )}
                        {m.priority !== "normal" && (
                          <Badge
                            variant={m.priority === "override" ? "error" : "warning"}
                            className="px-1.5 py-0"
                          >
                            {m.priority.toUpperCase()}
                          </Badge>
                        )}
                        {m.ticket_id && (
                          <Badge variant="info" className="px-1.5 py-0">
                            #{m.ticket_id}
                          </Badge>
                        )}
                        {m.reply_to_id && (
                          <Badge variant="neutral" className="px-1.5 py-0">
                            ↩ #{m.reply_to_id}
                          </Badge>
                        )}
                      </div>

                      <div className="relative shrink-0" onClick={(e) => e.stopPropagation()}>
                        <IconButton
                          onClick={() => setOpenMenuId((cur) => (cur === m.id ? null : m.id))}
                          aria-label={`Message #${m.id} actions`}
                          aria-expanded={menuOpen}
                          aria-haspopup="menu"
                          className="p-1"
                        >
                          <MoreVertical className="w-3.5 h-3.5" />
                        </IconButton>

                        {menuOpen && (
                          <div
                            role="menu"
                            className={cn(
                              "absolute top-7 z-20 min-w-36 rounded-md border border-border-strong bg-bg-elevated shadow-lg py-1",
                              isMine ? "right-0" : "left-0",
                            )}
                          >
                            <button
                              type="button"
                              role="menuitem"
                              onClick={() => {
                                setReplyTo(m);
                                if (!isMine && !taggedAgents.includes(m.sender_name)) {
                                  setTaggedAgents((prev) => [...prev, m.sender_name]);
                                }
                                setOpenMenuId(null);
                              }}
                              className="w-full px-3 py-1.5 text-left text-xs text-text-secondary hover:bg-bg-raised hover:text-text-primary flex items-center gap-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
                            >
                              <Reply className="w-3.5 h-3.5" />
                              <span>Reply</span>
                            </button>
                            <button
                              type="button"
                              role="menuitem"
                              onClick={() => {
                                void navigator.clipboard?.writeText(m.body);
                                setOpenMenuId(null);
                              }}
                              className="w-full px-3 py-1.5 text-left text-xs text-text-secondary hover:bg-bg-raised hover:text-text-primary flex items-center gap-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
                            >
                              <Copy className="w-3.5 h-3.5" />
                              <span>Copy text</span>
                            </button>
                            {isMine && (
                              <button
                                type="button"
                                role="menuitem"
                                onClick={() => {
                                  setEditingMsgId(m.id);
                                  setEditDraft(m.body);
                                  setOpenMenuId(null);
                                }}
                                className="w-full px-3 py-1.5 text-left text-xs text-text-secondary hover:bg-bg-raised hover:text-accent-pink flex items-center gap-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
                              >
                                <Edit2 className="w-3.5 h-3.5" />
                                <span>Edit</span>
                              </button>
                            )}
                            <button
                              type="button"
                              role="menuitem"
                              disabled={retractingId === m.id}
                              onClick={() => void handleRetract(m.id)}
                              className="w-full px-3 py-1.5 text-left text-xs text-error hover:bg-error-subtle flex items-center gap-2 disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                              <span>{retractingId === m.id ? "Retracting..." : "Retract"}</span>
                            </button>
                          </div>
                        )}
                      </div>
                    </div>

                    {editingMsgId === m.id ? (
                      <div className="space-y-2 pt-1 min-w-72">
                        <VimEditor
                          value={editDraft}
                          onChange={setEditDraft}
                          surfaceId={`msg-edit-${m.id}`}
                          modePreset="chat"
                          agents={agents}
                          enableMentions
                          onSubmit={(val) => void handleSaveEdit(m.id, val)}
                          onCancel={() => setEditingMsgId(null)}
                        />
                        <div className="flex justify-end gap-2">
                          <Button
                            variant="ghost"
                            size="xs"
                            disabled={savingEdit}
                            onClick={() => setEditingMsgId(null)}
                          >
                            Cancel
                          </Button>
                          <Button
                            size="xs"
                            loading={savingEdit}
                            disabled={!editDraft.trim()}
                            onClick={() => void handleSaveEdit(m.id, editDraft)}
                          >
                            Save Edit
                          </Button>
                        </div>
                      </div>
                    ) : (
                      <>
                        {showSeparateAbstract && (
                          <div className="text-xs font-semibold text-text-primary leading-snug">
                            {m.abstract_text}
                          </div>
                        )}
                        <div className="text-sm text-text-primary whitespace-pre-wrap leading-relaxed break-words">
                          {renderMessageBody(m.body, agents)}
                        </div>
                        <div className="flex items-center justify-end gap-1.5 pt-0.5 font-mono text-xs text-text-muted">
                          {m.status === "updated" && <span>edited ·</span>}
                          <span title={ts.full}>{ts.label}</span>
                        </div>
                      </>
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>

        {showJumpLatest && (
          <div className="absolute bottom-3 right-5 z-10">
            <Button
              size="xs"
              variant="secondary"
              onClick={() => scrollToLatest(true)}
              className="shadow-md"
            >
              <ArrowDown className="w-3.5 h-3.5" />
              <span>Jump to latest</span>
            </Button>
          </div>
        )}
      </div>

      <div
        className={cn(
          "shrink-0 border-t bg-bg-subtle p-4 space-y-2.5",
          composerAnalysis.mode === "inject" ? "border-border-crimson" : "border-border",
        )}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            {composerAnalysis.mode === "inject" ? (
              <Badge variant="warning">
                # INJECT · Direct tmux send-keys (bypasses chat &amp; SQLite)
              </Badge>
            ) : composerAnalysis.mode === "mention" ? (
              <Badge variant="pink">@ MENTION · Targeted inbox + wake</Badge>
            ) : (
              <Badge variant="neutral">TEAM · plain broadcast</Badge>
            )}
            {composerAnalysis.unknownHandle && (
              <Badge variant="error">Unknown handle {composerAnalysis.unknownHandle}</Badge>
            )}
            {replyTo && (
              <span className="inline-flex items-center gap-1 text-xs font-mono text-accent-pink">
                Replying to #{replyTo.id}
                <IconButton
                  tone="danger"
                  onClick={() => setReplyTo(null)}
                  aria-label="Cancel reply"
                >
                  <X className="w-3 h-3" />
                </IconButton>
              </span>
            )}
          </div>
          <div className="flex items-center gap-2">
            <Select
              label="Message priority"
              value={priority}
              onChange={(e) => setPriority(e.target.value as "normal" | "high" | "override")}
            >
              <option value="normal">priority: normal</option>
              <option value="high">priority: high</option>
              <option value="override">priority: override</option>
            </Select>
            <label className="inline-flex items-center gap-1.5 text-xs text-text-secondary hover:text-text-primary cursor-pointer px-2.5 h-8 rounded-md border border-border-strong bg-bg-raised focus-within:ring-2 focus-within:ring-brand">
              <Paperclip className="w-3.5 h-3.5" />
              <span>{uploading ? "Uploading..." : "Attach / Drop / Paste"}</span>
              <input
                type="file"
                multiple
                disabled={uploading}
                className="sr-only"
                onChange={(e) => void handleFiles(e.target.files)}
              />
            </label>
          </div>
        </div>

        {agents.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5">
            <div className="inline-flex rounded-md border border-border-strong bg-bg-base p-0.5 text-xs font-mono">
              <button
                type="button"
                onClick={() => setTagKind("mention")}
                className={cn(
                  "px-2 py-0.5 rounded-sm transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                  tagKind === "mention"
                    ? "bg-crimson-deep text-accent-pink"
                    : "text-text-muted hover:text-text-primary",
                )}
              >
                @ Mention
              </button>
              <button
                type="button"
                onClick={() => setTagKind("inject")}
                className={cn(
                  "px-2 py-0.5 rounded-sm transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                  tagKind === "inject"
                    ? "bg-warning-subtle text-warning"
                    : "text-text-muted hover:text-text-primary",
                )}
              >
                # Inject
              </button>
            </div>
            {taggedAgents.map((name) => {
              const a = agents.find((x) => x.name === name);
              const color = resolveAgentColor(name, a?.role);
              const prefix = tagKind === "inject" ? "#" : "@";
              return (
                <span
                  key={name}
                  className={cn(
                    "inline-flex items-center gap-1.5 pl-1.5 pr-1 py-0.5 rounded-full border text-xs font-mono",
                    tagKind === "inject"
                      ? "bg-warning-subtle border-warning/40 text-warning"
                      : cn(color.bgClass, color.borderClass, color.textClass),
                  )}
                >
                  <AgentAvatar name={name} role={a?.role} tier={a?.tier} size="xs" />
                  <span>
                    {prefix}
                    {name}
                  </span>
                  <button
                    type="button"
                    onClick={() => setTaggedAgents((prev) => prev.filter((n) => n !== name))}
                    aria-label={`Untag ${name}`}
                    className="p-0.5 rounded-full hover:bg-bg-base/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
                  >
                    <X className="w-3 h-3" />
                  </button>
                </span>
              );
            })}
            {agents
              .filter((a) => !taggedAgents.includes(a.name))
              .map((a) => (
                <button
                  key={a.id}
                  type="button"
                  onClick={() => setTaggedAgents((prev) => [...prev, a.name])}
                  className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border border-border bg-bg-raised text-xs font-mono text-text-muted hover:text-text-primary hover:bg-bg-elevated transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
                  title={`Tag ${tagKind === "inject" ? "#" : "@"}${a.name}`}
                >
                  <Plus className="w-3 h-3" />
                  <span>
                    {tagKind === "inject" ? "#" : "@"}
                    {a.name}
                  </span>
                </button>
              ))}
          </div>
        )}

        {attachments.length > 0 && (
          <div className="flex flex-wrap gap-2">
            {attachments.map((att) => (
              <div
                key={att.id}
                className="inline-flex items-center gap-1.5 pl-2 pr-1 py-0.5 rounded-md bg-bg-raised border border-border text-xs font-mono"
              >
                <span className="truncate max-w-40">{att.name}</span>
                <IconButton
                  tone="danger"
                  onClick={() => setAttachments((p) => p.filter((x) => x.id !== att.id))}
                  aria-label={`Remove attachment ${att.name}`}
                >
                  <X className="w-3 h-3" />
                </IconButton>
              </div>
            ))}
          </div>
        )}

        {error && <AlertBanner message={error} onDismiss={() => setError(null)} />}

        <div className="flex items-end gap-2">
          <div className="flex-1 min-w-0">
            <VimEditor
              value={draft}
              onChange={handleDraftChange}
              surfaceId="chat"
              modePreset="chat"
              enableMentions
              agents={agents}
              onSubmit={(val) => void handleSend(val)}
            />
          </div>
          <Button
            variant="primary"
            size="md"
            loading={sending}
            disabled={
              sending ||
              uploading ||
              Boolean(composerAnalysis.unknownHandle) ||
              (!draft.trim() && attachments.length === 0 && taggedAgents.length === 0)
            }
            onClick={() => void handleSend()}
          >
            <Send className="w-3.5 h-3.5" />
            <span>{sending ? "Sending..." : "Send"}</span>
          </Button>
        </div>
      </div>
    </div>
  );
}
