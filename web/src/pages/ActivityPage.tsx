import { useCallback, useEffect, useState } from "react";
import { Activity, RefreshCw } from "lucide-react";
import { api } from "@/api/client";
import { AlertBanner, Badge, Button, EmptyState, Select, Skeleton } from "@/components/ui";
import { cn, formatTimestamp } from "@/lib/utils";
import type { EvidenceEventDto } from "@/types";

function formatJsonPayload(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

export function ActivityPage() {
  const [events, setEvents] = useState<EvidenceEventDto[]>([]);
  const [eventType, setEventType] = useState("");
  const [selected, setSelected] = useState<EvidenceEventDto | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const loadEvents = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const r = await api.listEvidence(undefined, eventType || undefined);
      setEvents(r.events);
      setSelected((prev) =>
        prev ? r.events.find((item) => item.id === prev.id) ?? r.events[0] ?? null : r.events[0] ?? null,
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load activity stream");
    } finally {
      setLoading(false);
    }
  }, [eventType]);

  useEffect(() => {
    void loadEvents();
  }, [loadEvents]);

  const selectedTs = selected ? formatTimestamp(selected.observed_at) : null;

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      <div className="h-14 shrink-0 border-b border-border px-5 flex items-center justify-between gap-2 bg-bg-subtle/40">
        <h1 className="font-display font-semibold text-base tracking-tight leading-tight">
          Activity &amp; evidence
        </h1>
        <div className="flex items-center gap-2">
          <Select
            label="Filter event type"
            value={eventType}
            onChange={(e) => setEventType(e.target.value)}
          >
            <option value="">All event types</option>
            <option value="PostToolUse">PostToolUse</option>
            <option value="SubagentStop">SubagentStop</option>
            <option value="TaskCompleted">TaskCompleted</option>
            <option value="SessionStart">SessionStart</option>
            <option value="SessionEnd">SessionEnd</option>
          </Select>
          <Button
            variant="ghost"
            size="xs"
            loading={loading}
            onClick={() => void loadEvents()}
            aria-label="Refresh activity stream"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </Button>
        </div>
      </div>

      {error && (
        <div className="px-5 pt-3">
          <AlertBanner message={error} onDismiss={() => setError(null)} />
        </div>
      )}

      <div className="flex-1 min-h-0 flex flex-col md:flex-row overflow-hidden">
        <div className="w-full md:w-80 max-h-64 md:max-h-none shrink-0 border-b md:border-b-0 md:border-r border-border overflow-y-auto p-3 space-y-2">
          {loading ? (
            <div className="space-y-2">
              <Skeleton className="h-16 w-full" />
              <Skeleton className="h-16 w-full" />
              <Skeleton className="h-16 w-full" />
            </div>
          ) : events.length === 0 ? (
            <EmptyState
              icon={<Activity className="w-5 h-5" />}
              title="No hook telemetry"
              description="Tool calls via `raven hook` appear here."
            />
          ) : (
            events.map((ev) => {
              const isSelected = selected?.id === ev.id;
              const ts = formatTimestamp(ev.observed_at);
              return (
                <button
                  key={ev.id}
                  type="button"
                  onClick={() => setSelected(ev)}
                  className={cn(
                    "w-full text-left rounded-md border p-2.5 space-y-1 transition-colors duration-150",
                    "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
                    isSelected
                      ? "bg-crimson-deep/50 border-border-crimson text-text-primary"
                      : "border-border bg-bg-raised hover:bg-bg-elevated",
                  )}
                >
                  <div className="flex items-center justify-between gap-2">
                    <Badge variant={isSelected ? "crimson" : "pink"}>{ev.event_type}</Badge>
                    <span className="font-mono text-xs text-text-muted" title={ts.full}>
                      {ts.label}
                    </span>
                  </div>
                  <div className="text-xs font-mono text-text-secondary truncate">
                    {ev.tool_name ?? "lifecycle"}
                  </div>
                </button>
              );
            })
          )}
        </div>

        <div className="flex-1 overflow-y-auto p-5">
          {selected ? (
            <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <Badge variant="crimson">{selected.event_type}</Badge>
                  {selected.tool_name && <Badge variant="neutral">{selected.tool_name}</Badge>}
                </div>
                {selectedTs && (
                  <span className="text-xs font-mono text-text-muted" title={selectedTs.full}>
                    {selectedTs.full}
                  </span>
                )}
              </div>
              <pre className="text-xs font-mono text-text-secondary bg-bg-base p-3 rounded-md border border-border overflow-x-auto leading-relaxed">
                {formatJsonPayload(selected.args_redacted_json)}
              </pre>
            </div>
          ) : (
            <EmptyState
              icon={<Activity className="w-5 h-5" />}
              title="Select an event"
              description="Click an evidence row on the left to inspect its redacted tool trace."
            />
          )}
        </div>
      </div>
    </div>
  );
}
