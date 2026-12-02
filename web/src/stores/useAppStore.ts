import { create } from "zustand";
import { api } from "@/api/client";
import { logFrontend } from "@/lib/logger";
import type {
  AgentSummary,
  ApprovalRequestDto,
  MessageDto,
  RuntimeState,
  TicketDto,
  WsEvent,
} from "@/types";

type TerminalListener = (agentName: string, content: string) => void;

interface AppState {
  wsStatus: "connecting" | "connected" | "reconnecting";
  latestSeq: number;
  agents: AgentSummary[];
  tickets: TicketDto[];
  messages: MessageDto[];
  approvals: ApprovalRequestDto[];
  loading: boolean;
  terminalListeners: Set<TerminalListener>;
  setWsStatus: (s: "connecting" | "connected" | "reconnecting") => void;
  subscribeTerminal: (cb: TerminalListener) => () => void;
  hydrate: () => Promise<void>;
  applyWsEvent: (ev: WsEvent) => void;
}

export const useAppStore = create<AppState>((set, get) => ({
  wsStatus: "connecting",
  latestSeq: 0,
  agents: [],
  tickets: [],
  messages: [],
  approvals: [],
  loading: true,
  terminalListeners: new Set(),

  setWsStatus: (wsStatus) => set({ wsStatus }),

  subscribeTerminal: (cb) => {
    const listeners = get().terminalListeners;
    listeners.add(cb);
    return () => {
      listeners.delete(cb);
    };
  },

  hydrate: async () => {
    set({ loading: true });
    try {
      const data = await api.bootstrap();
      logFrontend("INFO", "store", "hydrate.ok", {
        agents: data.agents.length,
        tickets: data.tickets.length,
        messages: data.recent_messages.length,
        approvals: data.pending_approvals.length,
        latestSeq: data.latest_seq,
      });
      set({
        agents: data.agents,
        tickets: data.tickets,
        messages: data.recent_messages,
        approvals: data.pending_approvals,
        latestSeq: data.latest_seq,
        loading: false,
      });
    } catch (e) {
      logFrontend("ERROR", "store", "hydrate.failed", {
        error: e instanceof Error ? e.message : String(e),
      });
      set({ loading: false });
    }
  },

  applyWsEvent: (ev) => {
    if (ev.event_type === "terminal.snapshot" || ev.event_type === "terminal.output") {
      const name = String(ev.data.agent_name ?? "");
      const content = String(ev.data.content ?? "");
      get().terminalListeners.forEach((cb) => cb(name, content));
      return;
    }
    if (ev.event_type === "resync_required") {
      logFrontend("WARN", "store", "ws.resync_required", ev.data);
      void get().hydrate();
      return;
    }

    const { latestSeq } = get();
    if (ev.seq > 0) {
      if (ev.seq <= latestSeq) return;
      if (ev.seq > latestSeq + 1 && latestSeq > 0) {
        logFrontend("WARN", "store", "ws.seq_gap_resync", {
          expected: latestSeq + 1,
          received: ev.seq,
        });
        void get().hydrate();
        return;
      }
      set({ latestSeq: ev.seq });
    }
    logFrontend("DEBUG", "store", `ws.event:${ev.event_type}`, { seq: ev.seq });

    if (ev.event_type === "message.created" && ev.data.message) {
      const msg = ev.data.message as MessageDto;
      set((s) => ({
        messages: s.messages.some((m) => m.id === msg.id) ? s.messages : [...s.messages, msg],
      }));
    } else if (
      (ev.event_type === "message.updated" || ev.event_type === "message.retracted") &&
      ev.data.message
    ) {
      const msg = ev.data.message as MessageDto;
      set((s) => ({
        messages: s.messages.map((m) => (m.id === msg.id ? msg : m)),
      }));
    } else if (ev.event_type === "messages.cleared") {
      set({ messages: [] });
    } else if (ev.event_type === "agent.status_changed") {
      const name = String(ev.data.agent_name ?? "");
      const state = String(ev.data.runtime_state ?? "unknown") as RuntimeState;
      set((s) => ({
        agents: s.agents.map((a) => (a.name === name ? { ...a, runtime_state: state } : a)),
      }));
    } else if (ev.event_type === "ticket.created" && ev.data.ticket) {
      const t = ev.data.ticket as TicketDto;
      set((s) => ({
        tickets: s.tickets.some((x) => x.id === t.id) ? s.tickets : [t, ...s.tickets],
      }));
    } else if (
      ev.event_type === "ticket.updated" ||
      ev.event_type === "agent.registered" ||
      ev.event_type === "approval.requested" ||
      ev.event_type === "approval.decided"
    ) {
      void get().hydrate();
    }
  },
}));
