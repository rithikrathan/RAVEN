export type FrontendLogLevel = "DEBUG" | "INFO" | "WARN" | "ERROR";

interface QueuedEntry {
  level: FrontendLogLevel;
  source: string;
  message: string;
  data?: unknown;
  timestamp: string;
}

const queue: QueuedEntry[] = [];
let flushTimer: number | null = null;
let installed = false;

function scheduleFlush(immediate: boolean) {
  if (immediate || queue.length >= 25) {
    if (flushTimer !== null) {
      window.clearTimeout(flushTimer);
      flushTimer = null;
    }
    void flushLogs();
    return;
  }
  if (flushTimer === null) {
    flushTimer = window.setTimeout(() => {
      flushTimer = null;
      void flushLogs();
    }, 250);
  }
}

export async function flushLogs(): Promise<void> {
  if (queue.length === 0) return;
  const batch = queue.splice(0, queue.length);
  try {
    await fetch("/api/logs", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ entries: batch }),
      keepalive: true,
    });
  } catch {
    // Drop quietly so logging failures never recurse
  }
}

export function logFrontend(
  level: FrontendLogLevel,
  source: string,
  message: string,
  data?: unknown,
): void {
  queue.push({
    level,
    source,
    message,
    data,
    timestamp: new Date().toISOString(),
  });
  scheduleFlush(level === "ERROR" || level === "WARN");
}

export function installGlobalErrorLogging(): void {
  if (installed || typeof window === "undefined") return;
  installed = true;

  logFrontend("INFO", "app", "frontend.boot", { href: window.location.href });

  window.addEventListener("error", (ev) => {
    logFrontend("ERROR", "window.error", ev.message || "Uncaught error", {
      filename: ev.filename,
      lineno: ev.lineno,
      colno: ev.colno,
    });
  });

  window.addEventListener("unhandledrejection", (ev) => {
    const reason =
      ev.reason instanceof Error
        ? { name: ev.reason.name, message: ev.reason.message }
        : String(ev.reason);
    logFrontend("ERROR", "window.unhandledrejection", "Unhandled promise rejection", reason);
  });

  window.addEventListener("pagehide", () => {
    if (queue.length === 0) return;
    const batch = queue.splice(0, queue.length);
    try {
      const blob = new Blob([JSON.stringify({ entries: batch })], {
        type: "application/json",
      });
      navigator.sendBeacon("/api/logs", blob);
    } catch {
      // Ignore pagehide errors
    }
  });
}
