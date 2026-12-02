import { useEffect, useRef, useState } from "react";
import { EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { markdown } from "@codemirror/lang-markdown";
import { autocompletion, type CompletionContext } from "@codemirror/autocomplete";
import { basicSetup } from "codemirror";
import { getCM, Vim, vim } from "@replit/codemirror-vim";
import { PREF_KEYS, cn, getBoolPref } from "@/lib/utils";
import type { AgentSummary } from "@/types";

interface VimActionHandlers {
  onSubmit?: () => void;
  onSaveDraft?: () => void;
  onCancel?: () => void;
}

const exHandlers = new WeakMap<EditorView, VimActionHandlers>();
let exRegistered = false;

function ensureExCommands() {
  if (exRegistered) return;
  exRegistered = true;

  const resolveView = (cm: unknown): EditorView | undefined =>
    (cm as { editor?: { cm6?: EditorView }; cm6?: EditorView })?.editor?.cm6 ??
    (cm as { cm6?: EditorView })?.cm6;

  Vim.defineEx("write", "w", (cm: unknown) => {
    const view = resolveView(cm);
    if (!view) return;
    const h = exHandlers.get(view);
    if (h?.onSaveDraft) h.onSaveDraft();
    else h?.onSubmit?.();
  });

  Vim.defineEx("send", "send", (cm: unknown) => {
    const view = resolveView(cm);
    if (view) exHandlers.get(view)?.onSubmit?.();
  });

  Vim.defineEx("quit", "q", (cm: unknown) => {
    const view = resolveView(cm);
    if (view) exHandlers.get(view)?.onCancel?.();
  });
}

export interface VimEditorProps {
  value: string;
  onChange: (next: string) => void;
  surfaceId: string;
  modePreset: "chat" | "plan" | "prompt" | "comment";
  initialVimMode?: "insert" | "normal";
  minHeight?: string;
  enableMentions?: boolean;
  agents?: AgentSummary[];
  onSubmit?: (currentValue: string) => void;
  onSaveDraft?: (currentValue: string) => void;
  onCancel?: () => void;
  className?: string;
}

export function VimEditor({
  value,
  onChange,
  surfaceId,
  modePreset,
  initialVimMode,
  minHeight = "84px",
  enableMentions = false,
  agents = [],
  onSubmit,
  onSaveDraft,
  onCancel,
  className,
}: VimEditorProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const lastSpaceAtRef = useRef<number>(0);
  const resolvedDefaultMode =
    initialVimMode ??
    (getBoolPref(PREF_KEYS.vimNormalDefault) || modePreset !== "chat" ? "normal" : "insert");

  const [vimMode, setVimMode] = useState<string>(resolvedDefaultMode.toUpperCase());
  const [cursorPos, setCursorPos] = useState<{ line: number; col: number }>({ line: 1, col: 1 });

  const latestRef = useRef({ onChange, onSubmit, onSaveDraft, onCancel, agents });
  latestRef.current = { onChange, onSubmit, onSaveDraft, onCancel, agents };

  useEffect(() => {
    if (!hostRef.current) return;
    ensureExCommands();

    const draftKey = `raven:draft:${surfaceId}`;
    const initialDoc = value || localStorage.getItem(draftKey) || "";

    const mentionSource = (context: CompletionContext) => {
      const word = context.matchBefore(/[@#][A-Za-z0-9_-]*/);
      if (!word) return null;
      const prefix = word.text[0];
      return {
        from: word.from,
        options: latestRef.current.agents.map((a) => ({
          label: `${prefix}${a.name}`,
          detail: `${a.role} · ${a.runtime_state}`,
        })),
      };
    };

    const extensions = [
      vim({ status: false }),
      keymap.of([
        {
          key: "Mod-Enter",
          run: (view) => {
            latestRef.current.onSubmit?.(view.state.doc.toString());
            return true;
          },
        },
      ]),
      basicSetup,
      markdown(),
      EditorView.theme({
        "&": {
          backgroundColor: "var(--color-bg-base)",
          color: "var(--color-text-primary)",
          fontFamily: "var(--font-mono)",
          fontSize: "13px",
          minHeight,
        },
        ".cm-content": { caretColor: "var(--color-accent-pink)", padding: "8px 0" },
        ".cm-cursor, .cm-dropCursor": {
          borderLeftColor: "var(--color-accent-pink)",
          borderLeftWidth: "2px",
        },
        ".cm-gutters": {
          backgroundColor: "var(--color-bg-subtle)",
          color: "var(--color-text-disabled)",
          borderRight: "1px solid var(--color-border)",
        },
        ".cm-activeLine": { backgroundColor: "var(--color-bg-subtle)" },
        ".cm-activeLineGutter": {
          backgroundColor: "var(--color-bg-raised)",
          color: "var(--color-text-muted)",
        },
        ".cm-selectionBackground": { backgroundColor: "var(--color-crimson-deep) !important" },
        ".cm-tooltip": {
          backgroundColor: "var(--color-bg-elevated)",
          color: "var(--color-text-primary)",
          border: "1px solid var(--color-border-strong)",
          borderRadius: "var(--radius-md)",
          boxShadow: "var(--shadow-lg)",
          overflow: "hidden",
        },
        ".cm-tooltip.cm-tooltip-autocomplete > ul": {
          fontFamily: "var(--font-mono)",
          fontSize: "12px",
        },
        ".cm-tooltip.cm-tooltip-autocomplete > ul > li": {
          padding: "5px 10px",
          color: "var(--color-text-secondary)",
        },
        ".cm-tooltip.cm-tooltip-autocomplete > ul > li[aria-selected]": {
          backgroundColor: "var(--color-crimson-deep)",
          color: "var(--color-accent-pink)",
        },
        ".cm-completionDetail": {
          color: "var(--color-text-muted)",
          marginLeft: "8px",
        },
      }),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          const text = update.state.doc.toString();
          localStorage.setItem(draftKey, text);
          latestRef.current.onChange(text);
        }
        const head = update.state.selection.main.head;
        const line = update.state.doc.lineAt(head);
        setCursorPos({ line: line.number, col: head - line.from + 1 });
      }),
    ];

    if (enableMentions) {
      extensions.push(autocompletion({ override: [mentionSource] }));
    }

    const view = new EditorView({
      state: EditorState.create({ doc: initialDoc, extensions }),
      parent: hostRef.current,
    });
    viewRef.current = view;

    exHandlers.set(view, {
      onSubmit: () => latestRef.current.onSubmit?.(view.state.doc.toString()),
      onSaveDraft: () => latestRef.current.onSaveDraft?.(view.state.doc.toString()),
      onCancel: () => latestRef.current.onCancel?.(),
    });

    const cm = getCM(view) as { on?: (ev: string, cb: (arg: { mode?: string }) => void) => void } | null;
    cm?.on?.("vim-mode-change", (arg) => {
      setVimMode((arg.mode ?? "normal").toUpperCase());
    });

    return () => {
      exHandlers.delete(view);
      view.destroy();
      viewRef.current = null;
    };
  }, [surfaceId, enableMentions, minHeight]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (value !== current) {
      view.dispatch({ changes: { from: 0, to: current.length, insert: value } });
    }
  }, [value]);

  return (
    <div
      onKeyDownCapture={(e) => {
        if (e.key === " ") {
          lastSpaceAtRef.current = performance.now();
          return;
        }
        if (
          e.key === "Tab" &&
          vimMode !== "NORMAL" &&
          performance.now() - lastSpaceAtRef.current < 450
        ) {
          e.preventDefault();
          e.stopPropagation();
          lastSpaceAtRef.current = 0;
          const view = viewRef.current;
          if (view) {
            const head = view.state.selection.main.head;
            if (vimMode === "INSERT" && head > 0 && view.state.doc.sliceString(head - 1, head) === " ") {
              view.dispatch({ changes: { from: head - 1, to: head, insert: "" } });
            }
            const cm = getCM(view);
            if (cm) {
              Vim.handleKey(cm, "<Esc>", "user");
            }
          }
          return;
        }
        if (e.key === "Escape" && vimMode !== "NORMAL") {
          e.stopPropagation();
        }
      }}
      className={cn(
        "rounded-md border border-border-strong bg-bg-base overflow-hidden transition-colors duration-150 focus-within:border-brand",
        className,
      )}
    >
      <div ref={hostRef} />
      <div className="min-h-7 px-2.5 py-1 bg-bg-subtle border-t border-border flex flex-wrap items-center justify-between gap-2 font-mono text-xs">
        <div className="flex items-center gap-2">
          <span
            className={cn(
              "px-1.5 py-0.5 rounded-sm font-semibold",
              vimMode === "INSERT"
                ? "bg-accent-pink-subtle text-accent-pink"
                : vimMode === "VISUAL"
                  ? "bg-crimson-deep text-accent-pink"
                  : "bg-bg-elevated text-text-secondary",
            )}
          >
            {vimMode}
          </span>
          <span className="text-text-muted tabular-nums">
            Ln {cursorPos.line}, Col {cursorPos.col}
          </span>
        </div>
        <span className="text-text-muted hidden sm:inline">
          Ctrl+Enter send · :w save · Space+Tab / Esc normal
        </span>
      </div>
    </div>
  );
}
