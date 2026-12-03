import { useEffect, useState } from "react";

export interface AgentAvatarOption {
  id: string;
  label: string;
  src: string;
  keywords: string[];
}

export interface AgentColorOption {
  id: string;
  label: string;
  textClass: string;
  bgClass: string;
  borderClass: string;
  ringClass: string;
  dotClass: string;
}

export const AGENT_AVATARS: AgentAvatarOption[] = [
  { id: "anthropic", label: "Anthropic", src: "/icons/agents/anthropic.svg", keywords: ["anthropic"] },
  { id: "claude", label: "Claude", src: "/icons/agents/claude.svg", keywords: ["claude"] },
  { id: "openai", label: "OpenAI", src: "/icons/agents/openai.svg", keywords: ["openai", "codex", "gpt"] },
  { id: "gemini", label: "Gemini", src: "/icons/agents/gemini.svg", keywords: ["gemini", "agy", "antigravity", "planning"] },
  { id: "copilot", label: "Copilot", src: "/icons/agents/copilot.svg", keywords: ["copilot"] },
  { id: "cursor", label: "Cursor", src: "/icons/agents/cursor.svg", keywords: ["cursor"] },
  { id: "windsurf", label: "Windsurf", src: "/icons/agents/windsurf.svg", keywords: ["windsurf"] },
  { id: "ollama", label: "Ollama", src: "/icons/agents/ollama.svg", keywords: ["ollama", "local"] },
  { id: "huggingface", label: "Hugging Face", src: "/icons/agents/huggingface.svg", keywords: ["huggingface", "hf"] },
  { id: "mistral", label: "Mistral", src: "/icons/agents/mistral.svg", keywords: ["mistral"] },
  { id: "perplexity", label: "Perplexity", src: "/icons/agents/perplexity.svg", keywords: ["perplexity"] },
  { id: "replit", label: "Replit", src: "/icons/agents/replit.svg", keywords: ["replit"] },
  { id: "opencode", label: "OpenCode / CLI", src: "/icons/agents/opencode.svg", keywords: ["opencode", "main", "coder"] },
  { id: "bot", label: "Bot", src: "/icons/agents/bot.svg", keywords: ["dummy", "test", "bot"] },
  { id: "planner", label: "Planner", src: "/icons/agents/planner.svg", keywords: ["planner", "architect"] },
  { id: "shield", label: "Reviewer", src: "/icons/agents/shield.svg", keywords: ["review", "guard", "security"] },
  { id: "wrench", label: "Builder", src: "/icons/agents/wrench.svg", keywords: ["builder", "fix", "tool"] },
  { id: "cpu", label: "Worker", src: "/icons/agents/cpu.svg", keywords: ["worker", "heavy"] },
  { id: "rust", label: "Rust", src: "/icons/agents/rust.svg", keywords: ["rust", "cargo"] },
  { id: "typescript", label: "TypeScript", src: "/icons/agents/typescript.svg", keywords: ["typescript", "ts", "frontend", "web"] },
  { id: "gnubash", label: "Bash", src: "/icons/agents/gnubash.svg", keywords: ["bash", "shell", "sh"] },
  { id: "tmux", label: "tmux", src: "/icons/agents/tmux.svg", keywords: ["tmux"] },
  { id: "neovim", label: "Neovim", src: "/icons/agents/neovim.svg", keywords: ["neovim", "nvim", "editor"] },
];

export const AGENT_COLORS: AgentColorOption[] = [
  {
    id: "pink",
    label: "Rose Pink",
    textClass: "text-accent-pink",
    bgClass: "bg-accent-pink-subtle",
    borderClass: "border-accent-pink/40",
    ringClass: "ring-accent-pink/40",
    dotClass: "bg-accent-pink",
  },
  {
    id: "crimson",
    label: "Crimson",
    textClass: "text-brand-text",
    bgClass: "bg-crimson-deep/70",
    borderClass: "border-border-crimson",
    ringClass: "ring-brand/40",
    dotClass: "bg-brand",
  },
  {
    id: "emerald",
    label: "Emerald",
    textClass: "text-success",
    bgClass: "bg-success-subtle",
    borderClass: "border-success/40",
    ringClass: "ring-success/40",
    dotClass: "bg-success",
  },
  {
    id: "amber",
    label: "Amber",
    textClass: "text-warning",
    bgClass: "bg-warning-subtle",
    borderClass: "border-warning/40",
    ringClass: "ring-warning/40",
    dotClass: "bg-warning",
  },
  {
    id: "sky",
    label: "Sky Blue",
    textClass: "text-info",
    bgClass: "bg-info-subtle",
    borderClass: "border-info/40",
    ringClass: "ring-info/40",
    dotClass: "bg-info",
  },
  {
    id: "silver",
    label: "Silver",
    textClass: "text-text-secondary",
    bgClass: "bg-bg-elevated",
    borderClass: "border-border-strong",
    ringClass: "ring-border-strong",
    dotClass: "bg-text-secondary",
  },
];

const AVATAR_EVENT = "raven:avatar-change";
const STORAGE_PREFIX = "raven:agent-avatar:";
const COLOR_PREFIX = "raven:agent-color:";

export function getCustomAvatarId(agentName: string): string | null {
  try {
    return localStorage.getItem(`${STORAGE_PREFIX}${agentName}`);
  } catch {
    return null;
  }
}

export function setCustomAvatarId(agentName: string, iconId: string | null): void {
  try {
    if (iconId) {
      localStorage.setItem(`${STORAGE_PREFIX}${agentName}`, iconId);
    } else {
      localStorage.removeItem(`${STORAGE_PREFIX}${agentName}`);
    }
  } catch {
    // Ignore storage errors
  }
  window.dispatchEvent(new CustomEvent(AVATAR_EVENT));
}

export function getCustomColorId(agentName: string): string | null {
  try {
    return localStorage.getItem(`${COLOR_PREFIX}${agentName}`);
  } catch {
    return null;
  }
}

export function setCustomColorId(agentName: string, colorId: string | null): void {
  try {
    if (colorId) {
      localStorage.setItem(`${COLOR_PREFIX}${agentName}`, colorId);
    } else {
      localStorage.removeItem(`${COLOR_PREFIX}${agentName}`);
    }
  } catch {
    // Ignore storage errors
  }
  window.dispatchEvent(new CustomEvent(AVATAR_EVENT));
}

export function resolveAgentAvatar(
  agentName: string,
  role?: string | null,
  tier?: string | null,
): AgentAvatarOption {
  const customId = getCustomAvatarId(agentName);
  if (customId) {
    const found = AGENT_AVATARS.find((a) => a.id === customId);
    if (found) return found;
  }

  const haystack = `${agentName} ${role ?? ""} ${tier ?? ""}`.toLowerCase();
  for (const option of AGENT_AVATARS) {
    if (option.keywords.some((kw) => haystack.includes(kw))) {
      return option;
    }
  }
  return AGENT_AVATARS.find((a) => a.id === "bot") ?? AGENT_AVATARS[0];
}

export function resolveAgentColor(agentName: string, role?: string | null): AgentColorOption {
  const customId = getCustomColorId(agentName);
  if (customId) {
    const found = AGENT_COLORS.find((c) => c.id === customId);
    if (found) return found;
  }

  const r = (role ?? "").toLowerCase();
  if (r.includes("main") || r.includes("lead")) return AGENT_COLORS[1];
  if (r.includes("plan")) return AGENT_COLORS[4];
  if (r.includes("dummy") || r.includes("test")) return AGENT_COLORS[3];
  if (r.includes("review")) return AGENT_COLORS[2];

  let hash = 0;
  for (let i = 0; i < agentName.length; i += 1) {
    hash = (hash * 31 + agentName.charCodeAt(i)) >>> 0;
  }
  return AGENT_COLORS[hash % AGENT_COLORS.length];
}

export function useAgentAvatarVersion(): number {
  const [version, setVersion] = useState(0);
  useEffect(() => {
    const onChange = () => setVersion((v) => v + 1);
    window.addEventListener(AVATAR_EVENT, onChange);
    return () => window.removeEventListener(AVATAR_EVENT, onChange);
  }, []);
  return version;
}
