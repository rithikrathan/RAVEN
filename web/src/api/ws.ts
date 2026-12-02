import { logFrontend } from "@/lib/logger";
import type { WsEvent } from "@/types";

export class RavenWsClient {
  private ws: WebSocket | null = null;
  private reconnectTimer: number | null = null;
  private closed = false;

  constructor(
    private getAfterSeq: () => number,
    private onEvent: (ev: WsEvent) => void,
    private onStatus: (status: "connecting" | "connected" | "reconnecting") => void,
  ) {}

  connect() {
    this.closed = false;
    if (this.reconnectTimer !== null) {
      window.clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.onStatus("connecting");
    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const seq = this.getAfterSeq();
    const url = `${proto}//${window.location.host}/api/ws?after_seq=${seq}`;
    logFrontend("INFO", "ws", "connecting", { afterSeq: seq });
    const socket = new WebSocket(url);
    this.ws = socket;

    socket.onopen = () => {
      if (!this.closed && this.ws === socket) {
        logFrontend("INFO", "ws", "connected", { afterSeq: seq });
        this.onStatus("connected");
      }
    };
    socket.onmessage = (msg) => {
      if (this.closed) return;
      try {
        const ev = JSON.parse(msg.data) as WsEvent;
        this.onEvent(ev);
      } catch {
        logFrontend("WARN", "ws", "malformed_frame");
      }
    };
    socket.onerror = () => {
      if (!this.closed && this.ws === socket) {
        logFrontend("WARN", "ws", "socket_error");
      }
    };
    socket.onclose = (ev) => {
      if (this.closed || this.ws !== socket) return;
      logFrontend("WARN", "ws", "closed_reconnecting", { code: ev.code, reason: ev.reason });
      this.onStatus("reconnecting");
      this.reconnectTimer = window.setTimeout(() => this.connect(), 1500);
    };
  }

  sendControl(payload: Record<string, unknown>) {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(payload));
    }
  }

  disconnect() {
    logFrontend("INFO", "ws", "disconnect");
    this.closed = true;
    if (this.reconnectTimer !== null) {
      window.clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    const socket = this.ws;
    this.ws = null;
    socket?.close();
  }
}
