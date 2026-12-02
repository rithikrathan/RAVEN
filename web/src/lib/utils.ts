import { useEffect, useState } from "react";
import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

const PINNED_TICKETS_KEY = "raven:pinned-tickets";
const PINNED_TICKETS_EVENT = "raven:pinned-tickets-change";

export function getPinnedTicketIds(): number[] {
  try {
    const raw = localStorage.getItem(PINNED_TICKETS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((n) => typeof n === "number") : [];
  } catch {
    return [];
  }
}

export function togglePinnedTicket(ticketId: number): void {
  const cur = new Set(getPinnedTicketIds());
  if (cur.has(ticketId)) cur.delete(ticketId);
  else cur.add(ticketId);
  try {
    localStorage.setItem(PINNED_TICKETS_KEY, JSON.stringify(Array.from(cur)));
  } catch {
    // Ignore storage errors
  }
  window.dispatchEvent(new CustomEvent(PINNED_TICKETS_EVENT));
}

export function usePinnedTickets(): Set<number> {
  const [ids, setIds] = useState<Set<number>>(() => new Set(getPinnedTicketIds()));
  useEffect(() => {
    const sync = () => setIds(new Set(getPinnedTicketIds()));
    window.addEventListener(PINNED_TICKETS_EVENT, sync);
    return () => window.removeEventListener(PINNED_TICKETS_EVENT, sync);
  }, []);
  return ids;
}

export const PREF_KEYS = {
  sidebarCollapsed: "raven:ui:sidebar-collapsed",
  agentsSectionCollapsed: "raven:ui:agents-section-collapsed",
  ticketsSectionCollapsed: "raven:ui:tickets-section-collapsed",
  showRetracted: "raven:pref:show-retracted",
  vimNormalDefault: "raven:pref:vim-normal-default",
} as const;

export function getBoolPref(key: string, fallback = false): boolean {
  try {
    const raw = localStorage.getItem(key);
    if (raw === null) return fallback;
    return raw === "true" || raw === "open";
  } catch {
    return fallback;
  }
}

export function setBoolPref(key: string, value: boolean): void {
  try {
    localStorage.setItem(key, String(value));
  } catch {
    // Ignore storage quota errors
  }
}

export function clearVimDrafts(): number {
  let cleared = 0;
  try {
    const keys: string[] = [];
    for (let i = 0; i < localStorage.length; i += 1) {
      const k = localStorage.key(i);
      if (k?.startsWith("raven:draft:")) keys.push(k);
    }
    for (const k of keys) {
      localStorage.removeItem(k);
      cleared += 1;
    }
  } catch {
    // Ignore storage errors
  }
  return cleared;
}

export function formatTimestamp(raw?: string | null): { label: string; full: string } {
  if (!raw) return { label: "—", full: "" };
  const normalized =
    raw.includes(" ") && !raw.includes("T") ? `${raw.replace(" ", "T")}Z` : raw;
  const date = new Date(normalized);
  if (Number.isNaN(date.getTime())) {
    return { label: raw, full: raw };
  }

  const diffSec = Math.floor((Date.now() - date.getTime()) / 1000);
  const full = date.toLocaleString();
  if (diffSec < 10 && diffSec >= -5) return { label: "just now", full };
  if (diffSec >= 10 && diffSec < 60) return { label: `${diffSec}s ago`, full };
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin >= 1 && diffMin < 60) return { label: `${diffMin}m ago`, full };
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr >= 1 && diffHr < 24) return { label: `${diffHr}h ago`, full };

  const label = date.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  return { label, full };
}

export function readCssToken(name: string): string | undefined {
  if (typeof window === "undefined") return undefined;
  const val = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return val || undefined;
}
