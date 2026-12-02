import { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  Edit2,
  EyeOff,
  MessageSquare,
  Paperclip,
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
import { VimEditor } from "@/components/editor/VimEditor";
import { PREF_KEYS, cn, formatTimestamp, getBoolPref } from "@/lib/utils";
import type { MessageDto } from "@/types";

export function TeamChatPage() {
  const { messages, agents, tickets, loading, hydrate } = useAppStore();
  const reducedMotion = useReducedMotion();
  const [draft, setDraft] = useState("");
  const [attachments, setAttachments] = useState<{ id: string; name: string; url: string }[]>([]);
  const [priority, setPriority] = useState<"normal" | "high" | "override">("normal");
  const [replyTo, setReplyTo] = useState<MessageDto | null>(null);
  const [linkedTicketId, setLinkedTicketId] = useState<number | undefined>(undefined);
  const [editingMsgId, setEditingMsgId] = useState<number | null>(null);
  const [editDraft, setEditDraft] = useState("");
  const [savingEdit, setSavingEdit] = useState(false);
  const [retractingId, setRetractingId] = useState<number | null>(null);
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

  const composerAnalysis = useMemo(() => {
    const trimmed = draft.trim();
    const known = new Set(agents.map((a) => a.name));
    if (trimmed.startsWith("#")) {
      const m = trimmed.match(/^#([A-Za-z0-9][A-Za-z0-9_-]{0,31})/);
      const handle = m?.[1] ?? "";
      return {
        mode: "inject" as const,
        unknownHandle: handle && !known.has(handle) ? `#${handle}` : null,
        target: handle,
      };
    }
    const mentionMatches = [...trimmed.matchAll(/(?:^|[\s(\["])@([A-Za-z0-9][A-Za-z0-9_-]{0,31})/g)];
    for (const mm of mentionMatches) {
      if (!known.has(mm[1])) {
        return { mode: "mention" as const, unknownHandle: `@${mm[1]}`, target: mm[1] };
      }
    }
    if (mentionMatches.length > 0) {
      return { mode: "mention" as const, unknownHandle: null, target: mentionMatches[0][1] };
    }
    return { mode: "plain" as const, unknownHandle: null, target: "" };
  }, [draft, agents]);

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
    const text = textOverride ?? draft;
    if ((!text.trim() && attachments.length === 0) || composerAnalysis.unknownHandle) return;
    setSending(true);
    setError(null);
    try {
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
      localStorage.removeItem("raven:draft:chat");
      setDraft("");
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
                  "px-2 py-1 rounded-sm text-xs font-mono border transition-colors duration-150",
                  "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                  followed
                    ? "bg-crimson-deep text-accent-pink border-border-crimson"
                    : hidden
                      ? "bg-bg-base text-text-disabled border-border line-through"
                      : "bg-bg-raised text-text-secondary border-border hover:bg-bg-elevated",
                )}
              >
                {a.name}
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
          className="flex-1 overflow-y-auto p-5 space-y-3"
        >
          {loading ? (
            <div className="space-y-3">
              <Skeleton className="h-20 w-3/4" />
              <Skeleton className="h-24 w-4/5" />
              <Skeleton className="h-16 w-2/3" />
            </div>
          ) : visibleMessages.length === 0 ? (
            <EmptyState
              icon={<MessageSquare className="w-5 h-5" />}
              title="No team messages yet"
              description="Send a plain message to share context, @mention an agent to wake it, or #agent to inject directly."
            />
          ) : (
            visibleMessages.map((m) => {
              const ts = formatTimestamp(m.created_at);
              const showSeparateAbstract =
                Boolean(m.abstract_text.trim()) && m.abstract_text.trim() !== m.body.trim();
              return (
                <div
                  key={m.id}
                  className={cn(
                    "rounded-lg border p-3.5 space-y-1.5",
                    m.routing_type === "mention"
                      ? "bg-crimson-muted/50 border-border-crimson/40"
                      : "bg-bg-raised border-border",
                  )}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2 flex-wrap">
                      <Badge variant={m.sender_type === "human" ? "pink" : "neutral"}>
                        {m.sender_name}
                      </Badge>
                      <Badge variant={m.routing_type === "mention" ? "crimson" : "neutral"}>
                        {m.routing_type === "mention" ? "@mention" : "Everyone"}
                      </Badge>
                      {m.priority !== "normal" && (
                        <Badge variant={m.priority === "override" ? "error" : "warning"}>
                          {m.priority.toUpperCase()}
                        </Badge>
                      )}
                      {m.ticket_id && <Badge variant="info">#{m.ticket_id}</Badge>}
                      {m.reply_to_id && <Badge variant="neutral">↩ #{m.reply_to_id}</Badge>}
                      {m.status === "updated" && <Badge variant="neutral">edited</Badge>}
                      {m.status === "retracted" && <Badge variant="error">retracted</Badge>}
                    </div>
                    <div className="flex items-center gap-1 shrink-0">
                      <span className="font-mono text-xs text-text-muted" title={ts.full}>
                        {ts.label}
                      </span>
                      {m.status !== "retracted" && (
                        <>
                          <IconButton
                            onClick={() => setReplyTo(m)}
                            title="Reply to message"
                            aria-label={`Reply to message #${m.id}`}
                          >
                            <Reply className="w-3.5 h-3.5" />
                          </IconButton>
                          {m.sender_type === "human" && (
                            <IconButton
                              tone="accent"
                              onClick={() => {
                                setEditingMsgId(m.id);
                                setEditDraft(m.body);
                              }}
                              title="Edit message in Vim"
                              aria-label={`Edit message #${m.id}`}
                            >
                              <Edit2 className="w-3.5 h-3.5" />
                            </IconButton>
                          )}
                          <IconButton
                            tone="danger"
                            disabled={retractingId === m.id}
                            onClick={() => void handleRetract(m.id)}
                            title="Retract message"
                            aria-label={`Retract message #${m.id}`}
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </IconButton>
                        </>
                      )}
                    </div>
                  </div>

                  {editingMsgId === m.id ? (
                    <div className="space-y-2 pt-1">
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
                    m.status !== "retracted" && (
                      <>
                        {showSeparateAbstract && (
                          <div className="text-xs font-semibold text-text-primary leading-snug">
                            {m.abstract_text}
                          </div>
                        )}
                        <div className="text-sm text-text-secondary whitespace-pre-wrap leading-relaxed">
                          {m.body}
                        </div>
                      </>
                    )
                  )}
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
              onChange={setDraft}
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
              (!draft.trim() && attachments.length === 0)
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
