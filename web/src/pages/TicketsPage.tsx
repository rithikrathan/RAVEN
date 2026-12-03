import { useEffect, useMemo, useState } from "react";
import { diffLines } from "diff";
import { ArrowLeft, Pin, PinOff, Plus, Ticket as TicketIcon } from "lucide-react";
import { api } from "@/api/client";
import { useAppStore } from "@/stores/useAppStore";
import {
  AlertBanner,
  Badge,
  Button,
  EmptyState,
  Input,
  Select,
  Skeleton,
  Tabs,
} from "@/components/ui";
import { VimEditor } from "@/components/editor/VimEditor";
import { cn, formatTimestamp, togglePinnedTicket, usePinnedTickets } from "@/lib/utils";
import type { TicketDetailBundle } from "@/types";

export function TicketsPage({
  selectedTicketId,
  onSelectTicket,
}: {
  selectedTicketId: number | null;
  onSelectTicket: (id: number | null) => void;
}) {
  const { tickets, agents, loading, hydrate } = useAppStore();
  const pinnedTicketIds = usePinnedTickets();
  const [listTab, setListTab] = useState("all");
  const [searchQ, setSearchQ] = useState("");
  const [detailTab, setDetailTab] = useState("overview");
  const [detail, setDetail] = useState<TicketDetailBundle | null>(null);
  const [loadingDetail, setLoadingDetail] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);

  const [creating, setCreating] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [newDesc, setNewDesc] = useState("");
  const [planDraft, setPlanDraft] = useState("");
  const [planComment, setPlanComment] = useState("");
  const [forwardNote, setForwardNote] = useState("");
  const [forwardTarget, setForwardTarget] = useState("");
  const [showDiff, setShowDiff] = useState(false);
  const [diffText, setDiffText] = useState<{ from: string; to: string } | null>(null);
  const [commentDraft, setCommentDraft] = useState("");
  const [verdictReason, setVerdictReason] = useState("");
  const [reviewReason, setReviewReason] = useState("");
  const [assignAgent, setAssignAgent] = useState("");
  const [assignTitle, setAssignTitle] = useState("");
  const [assignPrompt, setAssignPrompt] = useState("");
  const [assignmentDiff, setAssignmentDiff] = useState<string>("");

  const refreshDetail = async (id: number, showLoader = false) => {
    if (showLoader) setLoadingDetail(true);
    setError(null);
    try {
      const bundle = await api.getTicketFull(id);
      setDetail(bundle);
      const latestPlan = bundle.plan?.versions?.[0];
      if (latestPlan) setPlanDraft(latestPlan.markdown_body);
      else setPlanDraft("");
      if (bundle.assignments.length > 0) {
        void api
          .getAssignmentDiff(bundle.assignments[0].id)
          .then((d) => setAssignmentDiff(d.unified_diff))
          .catch(() => setAssignmentDiff(""));
      } else {
        setAssignmentDiff("");
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load ticket");
    } finally {
      if (showLoader) setLoadingDetail(false);
    }
  };

  useEffect(() => {
    setError(null);
    setNotice(null);
    setShowDiff(false);
    setDiffText(null);
    if (selectedTicketId) {
      setDetail(null);
      void refreshDetail(selectedTicketId, true);
    } else {
      setDetail(null);
    }
  }, [selectedTicketId]);

  const runAction = async (key: string, fn: () => Promise<void>, successMessage?: string) => {
    setBusyAction(key);
    setError(null);
    setNotice(null);
    try {
      await fn();
      if (successMessage) setNotice(successMessage);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Action failed");
    } finally {
      setBusyAction(null);
    }
  };

  const filteredTickets = useMemo(() => {
    return tickets.filter((t) => {
      if (listTab === "assigned" && !t.owner_agent_id) return false;
      if (listTab === "active" && ["completed", "cancelled", "blocked", "open"].includes(t.status))
        return false;
      if (listTab === "blocked" && t.status !== "blocked") return false;
      if (listTab === "completed" && t.status !== "completed") return false;
      if (
        searchQ.trim() &&
        !t.title.toLowerCase().includes(searchQ.toLowerCase()) &&
        !String(t.id).includes(searchQ.trim())
      ) {
        return false;
      }
      return true;
    });
  }, [tickets, listTab, searchQ]);

  if (selectedTicketId) {
    if (loadingDetail && !detail) {
      return (
        <div className="flex-1 min-h-0 flex flex-col">
          <div className="h-14 shrink-0 border-b border-border px-5 flex items-center gap-3 bg-bg-subtle/40">
            <Button variant="ghost" size="xs" onClick={() => onSelectTicket(null)}>
              <ArrowLeft className="w-3.5 h-3.5" />
              <span>Tickets</span>
            </Button>
            <Skeleton className="h-5 w-48" />
          </div>
          <div className="p-5 space-y-4">
            <Skeleton className="h-28 w-full" />
            <Skeleton className="h-44 w-full" />
          </div>
        </div>
      );
    }

    if (!detail) {
      return (
        <div className="flex-1 min-h-0 flex flex-col">
          <div className="h-14 shrink-0 border-b border-border px-5 flex items-center gap-3 bg-bg-subtle/40">
            <Button variant="ghost" size="xs" onClick={() => onSelectTicket(null)}>
              <ArrowLeft className="w-3.5 h-3.5" />
              <span>Tickets</span>
            </Button>
          </div>
          <div className="p-5 space-y-4">
            {error && <AlertBanner message={error} onDismiss={() => setError(null)} />}
            <EmptyState
              icon={<TicketIcon className="w-5 h-5" />}
              title={`Ticket #${selectedTicketId} unavailable`}
              description="Retry loading or return to the ticket list."
              action={
                <Button size="sm" variant="secondary" onClick={() => void refreshDetail(selectedTicketId, true)}>
                  Retry
                </Button>
              }
            />
          </div>
        </div>
      );
    }

    const activeTicket = detail.ticket;
    const criteria: { id: string; text: string; done: boolean }[] = (() => {
      try {
        return JSON.parse(activeTicket.acceptance_criteria_json || "[]");
      } catch {
        return [];
      }
    })();

    return (
      <div className="flex-1 min-h-0 flex flex-col">
        <div className="min-h-14 shrink-0 border-b border-border px-5 py-2.5 flex flex-wrap items-center justify-between gap-2 bg-bg-subtle/40">
          <div className="flex flex-wrap items-center gap-2 min-w-0">
            <Button variant="ghost" size="xs" onClick={() => onSelectTicket(null)}>
              <ArrowLeft className="w-3.5 h-3.5" />
              <span>Tickets</span>
            </Button>
            <Badge variant="pink">#{activeTicket.id}</Badge>
            <h1 className="font-display font-semibold text-base truncate tracking-tight leading-tight">
              {activeTicket.title}
            </h1>
            <Badge variant="crimson">{activeTicket.status}</Badge>
            <Badge variant="neutral">{activeTicket.priority}</Badge>
          </div>
          <Button
            size="xs"
            variant={pinnedTicketIds.has(activeTicket.id) ? "crimson-tint" : "ghost"}
            onClick={() => togglePinnedTicket(activeTicket.id)}
          >
            {pinnedTicketIds.has(activeTicket.id) ? (
              <>
                <PinOff className="w-3.5 h-3.5" />
                <span>Unpin</span>
              </>
            ) : (
              <>
                <Pin className="w-3.5 h-3.5" />
                <span>Pin to Sidebar</span>
              </>
            )}
          </Button>
        </div>

        <Tabs
          activeId={detailTab}
          onChange={setDetailTab}
          items={[
            { id: "overview", label: "Overview" },
            { id: "investigation", label: "Investigation", count: detail.investigations.length },
            { id: "plan", label: "Plan" },
            { id: "execution", label: "Execution", count: detail.assignments.length },
            { id: "review", label: "Review", count: detail.reviews.length },
            { id: "activity", label: "Activity", count: detail.history.length },
          ]}
        />

        <div className="flex-1 overflow-y-auto p-5 space-y-4">
          {error && <AlertBanner tone="error" message={error} onDismiss={() => setError(null)} />}
          {notice && <AlertBanner tone="success" message={notice} onDismiss={() => setNotice(null)} />}

          {detailTab === "overview" && (
            <>
              <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-2">
                <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
                  Description
                </div>
                <p className="text-sm text-text-secondary whitespace-pre-wrap leading-relaxed">
                  {activeTicket.description || "No description provided."}
                </p>
              </div>
              {criteria.length > 0 && (
                <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-2">
                  <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
                    Acceptance Criteria
                  </div>
                  {criteria.map((c) => (
                    <label
                      key={c.id}
                      className="flex items-center gap-2.5 text-xs text-text-secondary cursor-pointer py-0.5"
                    >
                      <input
                        type="checkbox"
                        checked={c.done}
                        disabled={busyAction === `criteria-${c.id}`}
                        className="rounded-sm accent-brand focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
                        onChange={() =>
                          void runAction(`criteria-${c.id}`, async () => {
                            const next = criteria.map((item) =>
                              item.id === c.id ? { ...item, done: !item.done } : item,
                            );
                            await api.patchTicket(activeTicket.id, { acceptance_criteria: next });
                            await refreshDetail(activeTicket.id);
                          })
                        }
                      />
                      <span className={c.done ? "line-through text-text-muted" : ""}>{c.text}</span>
                    </label>
                  ))}
                </div>
              )}
              <div className="space-y-2.5">
                <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
                  Discussion ({detail.comments.length})
                </div>
                {detail.comments.map((c) => {
                  const ts = formatTimestamp(c.created_at);
                  return (
                    <div key={c.id} className="rounded-md border border-border bg-bg-raised p-3 text-xs">
                      <div className="flex justify-between text-text-muted font-mono mb-1">
                        <span className="text-accent-pink">{c.author_name}</span>
                        <span title={ts.full}>{ts.label}</span>
                      </div>
                      <div className="text-text-secondary whitespace-pre-wrap leading-relaxed">
                        {c.body}
                      </div>
                    </div>
                  );
                })}
                <VimEditor
                  value={commentDraft}
                  onChange={setCommentDraft}
                  surfaceId={`ticket-comment-${activeTicket.id}`}
                  modePreset="comment"
                  agents={agents}
                  onSubmit={(val) => {
                    if (!val.trim()) return;
                    void runAction("ticket-comment", async () => {
                      await api.addTicketComment(activeTicket.id, val);
                      localStorage.removeItem(`raven:draft:ticket-comment-${activeTicket.id}`);
                      setCommentDraft("");
                      await refreshDetail(activeTicket.id);
                    });
                  }}
                />
                <div className="flex justify-end">
                  <Button
                    size="xs"
                    loading={busyAction === "ticket-comment"}
                    disabled={!commentDraft.trim()}
                    onClick={() =>
                      void runAction("ticket-comment", async () => {
                        await api.addTicketComment(activeTicket.id, commentDraft);
                        localStorage.removeItem(`raven:draft:ticket-comment-${activeTicket.id}`);
                        setCommentDraft("");
                        await refreshDetail(activeTicket.id);
                      })
                    }
                  >
                    Post Comment
                  </Button>
                </div>
              </div>
            </>
          )}

          {detailTab === "investigation" && (
            <div className="space-y-4">
              {detail.investigations.length === 0 ? (
                <EmptyState
                  icon={<TicketIcon className="w-5 h-5" />}
                  title="No investigation layers yet"
                  description="Tasks created by ticketChecker appear here for approval and verdict review."
                />
              ) : (
                detail.investigations.map((task) => {
                  const taskReports = detail.reports.filter((r) => r.task_id === task.id);
                  return (
                    <div
                      key={task.id}
                      className="rounded-lg border border-border bg-bg-raised p-4 space-y-3"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-2">
                          <Badge variant="pink">Layer {task.layer_num}</Badge>
                          <span className="text-sm font-semibold">{task.title}</span>
                        </div>
                        <div className="flex items-center gap-2">
                          <Badge variant="neutral">{task.status}</Badge>
                          {task.status === "pending" && (
                            <Button
                              size="xs"
                              loading={busyAction === `approve-inv-${task.id}`}
                              onClick={() =>
                                void runAction(
                                  `approve-inv-${task.id}`,
                                  async () => {
                                    await api.approveInvestigation(activeTicket.id, task.id);
                                    await refreshDetail(activeTicket.id);
                                  },
                                  `Approved Layer ${task.layer_num}`,
                                )
                              }
                            >
                              Approve Layer
                            </Button>
                          )}
                        </div>
                      </div>
                      <pre className="text-xs font-mono text-text-secondary whitespace-pre-wrap leading-relaxed">
                        {task.scope_prompt}
                      </pre>
                      {taskReports.map((r) => (
                        <div
                          key={r.id}
                          className="rounded-md border border-border bg-bg-base p-3 space-y-1 text-xs"
                        >
                          <div className="flex items-center justify-between">
                            <span className="font-semibold text-accent-pink">Report #{r.id}</span>
                            {r.verdict && <Badge variant="crimson">{r.verdict}</Badge>}
                          </div>
                          <div className="text-text-secondary whitespace-pre-wrap leading-relaxed">
                            {r.report_markdown}
                          </div>
                        </div>
                      ))}
                      {task.status === "awaiting_review" && (
                        <div className="space-y-2 pt-2 border-t border-border">
                          <VimEditor
                            value={verdictReason}
                            onChange={setVerdictReason}
                            surfaceId={`verdict-${task.id}`}
                            modePreset="prompt"
                          />
                          <div className="flex flex-wrap gap-2">
                            <Button
                              size="xs"
                              loading={busyAction === `verdict-suff-${task.id}`}
                              onClick={() =>
                                void runAction(`verdict-suff-${task.id}`, async () => {
                                  await api.verdictInvestigation(activeTicket.id, task.id, {
                                    verdict: "sufficient",
                                    reasoning: verdictReason || "Root cause verified",
                                  });
                                  setVerdictReason("");
                                  await refreshDetail(activeTicket.id);
                                })
                              }
                            >
                              Verdict: Sufficient
                            </Button>
                            <Button
                              variant="secondary"
                              size="xs"
                              loading={busyAction === `verdict-deep-${task.id}`}
                              onClick={() =>
                                void runAction(`verdict-deep-${task.id}`, async () => {
                                  await api.verdictInvestigation(activeTicket.id, task.id, {
                                    verdict: "needs_deeper_layer",
                                    reasoning: verdictReason || "Requires next layer",
                                  });
                                  setVerdictReason("");
                                  await refreshDetail(activeTicket.id);
                                })
                              }
                            >
                              Needs Deeper Layer
                            </Button>
                          </div>
                        </div>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          )}

          {detailTab === "plan" && (
            <div className="space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2">
                  {detail.plan?.versions.map((v) => (
                    <button
                      key={v.id}
                      type="button"
                      onClick={() => setPlanDraft(v.markdown_body)}
                      className={cn(
                        "px-2 py-1 rounded-sm text-xs font-mono border transition-colors duration-150",
                        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                        v.version === detail.plan?.active_version
                          ? "border-border-crimson bg-crimson-deep/60 text-accent-pink"
                          : "border-border bg-bg-raised hover:bg-bg-elevated text-text-secondary",
                      )}
                    >
                      v{v.version} · {v.status}
                    </button>
                  ))}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {detail.plan && detail.plan.versions.length >= 2 && (
                    <Button
                      size="xs"
                      variant="ghost"
                      loading={busyAction === "diff-plan"}
                      onClick={() =>
                        void runAction("diff-plan", async () => {
                          const versions = detail.plan?.versions ?? [];
                          const d = await api.diffPlan(
                            activeTicket.id,
                            versions[1].version,
                            versions[0].version,
                          );
                          setDiffText({ from: d.from_markdown, to: d.to_markdown });
                          setShowDiff((v) => !v);
                        })
                      }
                    >
                      {showDiff ? "Hide Diff" : "Compare Versions"}
                    </Button>
                  )}
                  <Button
                    size="xs"
                    variant="secondary"
                    loading={busyAction === "save-plan"}
                    disabled={!planDraft.trim()}
                    onClick={() =>
                      void runAction(
                        "save-plan",
                        async () => {
                          await api.savePlanDraft(activeTicket.id, planDraft);
                          await refreshDetail(activeTicket.id);
                        },
                        "Plan draft saved",
                      )
                    }
                  >
                    Save Draft
                  </Button>
                  <Button
                    size="xs"
                    loading={busyAction === "submit-plan"}
                    disabled={!planDraft.trim()}
                    onClick={() =>
                      void runAction(
                        "submit-plan",
                        async () => {
                          await api.savePlanDraft(activeTicket.id, planDraft);
                          await api.submitPlan(activeTicket.id);
                          await refreshDetail(activeTicket.id);
                          await hydrate();
                        },
                        "Plan submitted for approval",
                      )
                    }
                  >
                    Submit for Approval
                  </Button>
                </div>
              </div>

              {showDiff && diffText ? (
                <div className="rounded-md border border-border bg-bg-base p-3 font-mono text-xs overflow-x-auto">
                  {diffLines(diffText.from, diffText.to).map((part, i) => (
                    <pre
                      key={i}
                      className={cn(
                        part.added
                          ? "text-success bg-success-subtle"
                          : part.removed
                            ? "text-error bg-error-subtle"
                            : "text-text-secondary",
                      )}
                    >
                      {part.value}
                    </pre>
                  ))}
                </div>
              ) : (
                <VimEditor
                  value={planDraft}
                  onChange={setPlanDraft}
                  surfaceId={`plan-${activeTicket.id}`}
                  modePreset="plan"
                  minHeight="340px"
                  onSaveDraft={(val) =>
                    void runAction(
                      "save-plan",
                      async () => {
                        await api.savePlanDraft(activeTicket.id, val);
                        await refreshDetail(activeTicket.id);
                      },
                      "Plan draft saved",
                    )
                  }
                />
              )}

              <div className="grid grid-cols-1 md:grid-cols-2 gap-4 pt-2">
                <div className="space-y-2">
                  <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
                    Inline Plan Comments ({detail.plan?.comments.length ?? 0})
                  </div>
                  {detail.plan && detail.plan.comments.length > 0 && (
                    <div className="space-y-1.5 max-h-48 overflow-y-auto">
                      {detail.plan.comments.map((pc) => {
                        const ts = formatTimestamp(pc.created_at);
                        return (
                          <div
                            key={pc.id}
                            className="rounded-md border border-border bg-bg-raised p-2.5 text-xs space-y-1"
                          >
                            <div className="flex items-center justify-between font-mono text-text-muted">
                              <span className="text-accent-pink">{pc.author_name}</span>
                              <span title={ts.full}>{ts.label}</span>
                            </div>
                            <div className="text-text-secondary whitespace-pre-wrap">
                              {pc.comment_text}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  )}
                  <VimEditor
                    value={planComment}
                    onChange={setPlanComment}
                    surfaceId={`plan-comment-${activeTicket.id}`}
                    modePreset="comment"
                    onSubmit={(val) => {
                      const vid = detail.plan?.versions[0]?.id;
                      if (!vid || !val.trim()) return;
                      void runAction("plan-comment", async () => {
                        await api.addPlanComment(activeTicket.id, {
                          plan_version_id: vid,
                          comment_text: val,
                        });
                        localStorage.removeItem(`raven:draft:plan-comment-${activeTicket.id}`);
                        setPlanComment("");
                        await refreshDetail(activeTicket.id);
                      });
                    }}
                  />
                  <div className="flex justify-end">
                    <Button
                      size="xs"
                      variant="secondary"
                      loading={busyAction === "plan-comment"}
                      disabled={!detail.plan?.versions[0]?.id || !planComment.trim()}
                      onClick={() => {
                        const vid = detail.plan?.versions[0]?.id;
                        if (!vid || !planComment.trim()) return;
                        void runAction("plan-comment", async () => {
                          await api.addPlanComment(activeTicket.id, {
                            plan_version_id: vid,
                            comment_text: planComment,
                          });
                          localStorage.removeItem(`raven:draft:plan-comment-${activeTicket.id}`);
                          setPlanComment("");
                          await refreshDetail(activeTicket.id);
                        });
                      }}
                    >
                      Add Plan Comment
                    </Button>
                  </div>
                </div>
                <div className="space-y-2">
                  <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
                    Forward Plan / Instructions to Agent
                  </div>
                  <Select
                    label="Select target agent"
                    value={forwardTarget}
                    onChange={(e) => setForwardTarget(e.target.value)}
                    className="w-full"
                  >
                    <option value="">Select agent...</option>
                    {agents.map((a) => (
                      <option key={a.id} value={a.name}>
                        @{a.name} ({a.role})
                      </option>
                    ))}
                  </Select>
                  <VimEditor
                    value={forwardNote}
                    onChange={setForwardNote}
                    surfaceId={`plan-forward-${activeTicket.id}`}
                    modePreset="prompt"
                    agents={agents}
                    enableMentions
                    onSubmit={(val) => {
                      if (!forwardTarget) return;
                      void runAction(
                        "forward-plan",
                        async () => {
                          await api.forwardPlan(activeTicket.id, {
                            receivers: [forwardTarget],
                            note: val,
                            version: detail.plan?.active_version ?? 1,
                          });
                          localStorage.removeItem(`raven:draft:plan-forward-${activeTicket.id}`);
                          setForwardNote("");
                        },
                        `Forwarded plan to @${forwardTarget}`,
                      );
                    }}
                  />
                  <div className="flex justify-end">
                    <Button
                      size="xs"
                      loading={busyAction === "forward-plan"}
                      disabled={!forwardTarget || !forwardNote.trim()}
                      onClick={() => {
                        if (!forwardTarget) return;
                        void runAction(
                          "forward-plan",
                          async () => {
                            await api.forwardPlan(activeTicket.id, {
                              receivers: [forwardTarget],
                              note: forwardNote,
                              version: detail.plan?.active_version ?? 1,
                            });
                            localStorage.removeItem(`raven:draft:plan-forward-${activeTicket.id}`);
                            setForwardNote("");
                          },
                          `Forwarded plan to @${forwardTarget}`,
                        );
                      }}
                    >
                      Forward to Agent
                    </Button>
                  </div>
                </div>
              </div>
            </div>
          )}

          {detailTab === "execution" && (
            <div className="space-y-4">
              <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-2.5">
                <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
                  Create Assignment
                </div>
                <div className="flex flex-wrap gap-2">
                  <Select
                    label="Assignment agent"
                    value={assignAgent}
                    onChange={(e) => setAssignAgent(e.target.value)}
                    className="h-9"
                  >
                    <option value="">Agent...</option>
                    {agents.map((a) => (
                      <option key={a.id} value={a.name}>
                        {a.name}
                      </option>
                    ))}
                  </Select>
                  <div className="flex-1 min-w-48">
                    <Input
                      value={assignTitle}
                      onChange={(e) => setAssignTitle(e.target.value)}
                      placeholder="Subtask title"
                    />
                  </div>
                </div>
                <VimEditor
                  value={assignPrompt}
                  onChange={setAssignPrompt}
                  surfaceId={`assign-${activeTicket.id}`}
                  modePreset="prompt"
                  onSubmit={(val) => {
                    if (!assignAgent || !assignTitle.trim()) return;
                    void runAction(
                      "create-assignment",
                      async () => {
                        await api.createAssignment(activeTicket.id, {
                          agent_name: assignAgent,
                          subtask_title: assignTitle.trim(),
                          prompt: val,
                        });
                        localStorage.removeItem(`raven:draft:assign-${activeTicket.id}`);
                        setAssignTitle("");
                        setAssignPrompt("");
                        await refreshDetail(activeTicket.id);
                      },
                      `Assigned subtask to @${assignAgent}`,
                    );
                  }}
                />
                <div className="flex justify-end">
                  <Button
                    size="xs"
                    loading={busyAction === "create-assignment"}
                    disabled={!assignAgent || !assignTitle.trim() || !assignPrompt.trim()}
                    onClick={() =>
                      void runAction(
                        "create-assignment",
                        async () => {
                          await api.createAssignment(activeTicket.id, {
                            agent_name: assignAgent,
                            subtask_title: assignTitle.trim(),
                            prompt: assignPrompt,
                          });
                          localStorage.removeItem(`raven:draft:assign-${activeTicket.id}`);
                          setAssignTitle("");
                          setAssignPrompt("");
                          await refreshDetail(activeTicket.id);
                        },
                        `Assigned subtask to @${assignAgent}`,
                      )
                    }
                  >
                    Create Assignment
                  </Button>
                </div>
              </div>

              {detail.assignments.length === 0 ? (
                <EmptyState
                  icon={<TicketIcon className="w-5 h-5" />}
                  title="No assignments yet"
                  description="Assign an agent above to spin up an isolated worktree task."
                />
              ) : (
                detail.assignments.map((a) => (
                  <div
                    key={a.id}
                    className="rounded-lg border border-border bg-bg-raised p-3 flex items-center justify-between gap-2"
                  >
                    <div className="min-w-0">
                      <div className="text-sm font-medium truncate">{a.subtask_title}</div>
                      <div className="text-xs font-mono text-text-muted">@{a.agent_name}</div>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <Badge variant="crimson">{a.status}</Badge>
                      <Button
                        size="xs"
                        variant="secondary"
                        loading={busyAction === `retry-${a.id}`}
                        onClick={() =>
                          void runAction(
                            `retry-${a.id}`,
                            async () => {
                              await api.retryAssignment(a.id);
                              await refreshDetail(activeTicket.id);
                            },
                            `Retry queued for #${a.id}`,
                          )
                        }
                      >
                        Retry
                      </Button>
                    </div>
                  </div>
                ))
              )}
            </div>
          )}

          {detailTab === "review" && (
            <div className="space-y-4">
              {assignmentDiff && (
                <pre className="rounded-md border border-border bg-bg-base p-3 text-xs font-mono overflow-x-auto max-h-72 text-text-secondary">
                  {assignmentDiff}
                </pre>
              )}
              <VimEditor
                value={reviewReason}
                onChange={setReviewReason}
                surfaceId={`review-${activeTicket.id}`}
                modePreset="prompt"
              />
              <div className="flex gap-2">
                <Button
                  size="sm"
                  loading={busyAction === "review-approve"}
                  onClick={() =>
                    void runAction(
                      "review-approve",
                      async () => {
                        await api.submitReview(activeTicket.id, {
                          decision: "approved",
                          reasoning: reviewReason || "Approved",
                        });
                        setReviewReason("");
                        await refreshDetail(activeTicket.id);
                      },
                      "Review submitted: approved",
                    )
                  }
                >
                  Approve
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  loading={busyAction === "review-changes"}
                  onClick={() =>
                    void runAction(
                      "review-changes",
                      async () => {
                        await api.submitReview(activeTicket.id, {
                          decision: "changes_requested",
                          reasoning: reviewReason || "Changes requested",
                        });
                        setReviewReason("");
                        await refreshDetail(activeTicket.id);
                      },
                      "Review submitted: changes requested",
                    )
                  }
                >
                  Request Changes
                </Button>
              </div>
            </div>
          )}

          {detailTab === "activity" && (
            <div className="space-y-2">
              {detail.history.length === 0 ? (
                <EmptyState
                  icon={<TicketIcon className="w-5 h-5" />}
                  title="No ticket activity yet"
                  description="Lifecycle transitions and reviews appear here."
                />
              ) : (
                detail.history.map((h) => {
                  const ts = formatTimestamp(h.created_at);
                  return (
                    <div
                      key={h.id}
                      className="rounded-md border border-border bg-bg-raised px-3 py-2 flex items-center justify-between gap-2 text-xs font-mono"
                    >
                      <div className="min-w-0 truncate">
                        <span className="text-accent-pink">{h.actor_name}</span> · {h.event_type}{" "}
                        {h.from_value && h.to_value ? `(${h.from_value} → ${h.to_value})` : ""}
                      </div>
                      <span className="text-text-muted shrink-0" title={ts.full}>
                        {ts.label}
                      </span>
                    </div>
                  );
                })
              )}
            </div>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      <div className="h-14 shrink-0 border-b border-border px-5 flex items-center justify-between bg-bg-subtle/40">
        <h1 className="font-display font-semibold text-base tracking-tight leading-tight">
          Tickets
        </h1>
        <Button size="sm" onClick={() => setCreating((v) => !v)}>
          <Plus className="w-3.5 h-3.5" />
          <span>New Ticket</span>
        </Button>
      </div>

      <Tabs
        activeId={listTab}
        onChange={setListTab}
        items={[
          { id: "all", label: "All", count: tickets.length },
          { id: "assigned", label: "Assigned" },
          { id: "active", label: "Active" },
          { id: "blocked", label: "Blocked" },
          { id: "completed", label: "Completed" },
        ]}
      />

      <div className="flex-1 overflow-y-auto p-5 space-y-4">
        {error && <AlertBanner tone="error" message={error} onDismiss={() => setError(null)} />}

        <Input
          value={searchQ}
          onChange={(e) => setSearchQ(e.target.value)}
          placeholder="Filter by ticket ID or title..."
        />

        {creating && (
          <div className="rounded-lg border border-border-strong bg-bg-raised p-4 space-y-3">
            <Input
              value={newTitle}
              onChange={(e) => setNewTitle(e.target.value)}
              placeholder="Ticket title (required)"
            />
            <VimEditor
              value={newDesc}
              onChange={setNewDesc}
              surfaceId="new-ticket"
              modePreset="prompt"
              onSubmit={(val) => {
                if (!newTitle.trim()) return;
                void runAction("create-ticket", async () => {
                  await api.createTicket({ title: newTitle.trim(), description: val });
                  localStorage.removeItem("raven:draft:new-ticket");
                  setNewTitle("");
                  setNewDesc("");
                  setCreating(false);
                  await hydrate();
                });
              }}
            />
            <div className="flex justify-end gap-2">
              <Button variant="ghost" size="sm" onClick={() => setCreating(false)}>
                Cancel
              </Button>
              <Button
                size="sm"
                loading={busyAction === "create-ticket"}
                disabled={!newTitle.trim()}
                onClick={() =>
                  void runAction("create-ticket", async () => {
                    await api.createTicket({ title: newTitle.trim(), description: newDesc });
                    localStorage.removeItem("raven:draft:new-ticket");
                    setNewTitle("");
                    setNewDesc("");
                    setCreating(false);
                    await hydrate();
                  })
                }
              >
                Create Ticket
              </Button>
            </div>
          </div>
        )}

        {loading ? (
          <div className="space-y-2">
            <Skeleton className="h-12 w-full" />
            <Skeleton className="h-12 w-full" />
          </div>
        ) : filteredTickets.length === 0 ? (
          <EmptyState
            icon={<TicketIcon className="w-5 h-5" />}
            title="No tickets match"
            description="Create a ticket or clear filters."
          />
        ) : (
          <div className="space-y-2">
            {filteredTickets.map((t) => {
              const isPinned = pinnedTicketIds.has(t.id);
              return (
                <div
                  key={t.id}
                  onClick={() => onSelectTicket(t.id)}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      onSelectTicket(t.id);
                    }
                  }}
                  className={cn(
                    "w-full text-left rounded-lg border border-border bg-bg-raised hover:bg-bg-elevated px-4 py-3 flex items-center justify-between gap-2 cursor-pointer transition-colors duration-150",
                    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                  )}
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <span className="font-mono text-xs text-accent-pink shrink-0">#{t.id}</span>
                    <span className="text-sm font-medium truncate">{t.title}</span>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      type="button"
                      title={isPinned ? "Unpin from sidebar" : "Pin to sidebar"}
                      aria-label={isPinned ? `Unpin ticket #${t.id}` : `Pin ticket #${t.id}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        togglePinnedTicket(t.id);
                      }}
                      className={cn(
                        "p-1 rounded-sm transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                        isPinned
                          ? "text-accent-pink bg-crimson-deep/60"
                          : "text-text-muted hover:text-text-primary hover:bg-bg-base",
                      )}
                    >
                      <Pin className="w-3.5 h-3.5" />
                    </button>
                    <Badge variant="crimson">{t.status}</Badge>
                    <Badge variant="neutral">{t.priority}</Badge>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
