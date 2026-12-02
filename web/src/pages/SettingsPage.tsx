import { useState, type ReactNode } from "react";
import { Trash2 } from "lucide-react";
import { AlertBanner, Button } from "@/components/ui";
import { PREF_KEYS, clearVimDrafts, getBoolPref, setBoolPref } from "@/lib/utils";

function Keycap({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex items-center px-1.5 py-0.5 rounded-sm border border-border-strong bg-bg-elevated font-mono text-xs text-accent-pink">
      {children}
    </kbd>
  );
}

export function SettingsPage() {
  const [showRetracted, setShowRetracted] = useState(() =>
    getBoolPref(PREF_KEYS.showRetracted, false),
  );
  const [vimNormalDefault, setVimNormalDefault] = useState(() =>
    getBoolPref(PREF_KEYS.vimNormalDefault, false),
  );
  const [notice, setNotice] = useState<string | null>(null);

  const editorShortcuts = [
    { keys: ["Ctrl", "Enter"], label: "Submit current composer or comment" },
    { keys: [":w"], label: "Save draft (or submit in single-shot composers)" },
    { keys: [":send"], label: "Submit message or comment" },
    { keys: [":q"], label: "Cancel inline edit" },
    { keys: ["Esc"], label: "Return to Normal mode (isolated inside modals)" },
  ];

  const navShortcuts = [
    { keys: ["g", "c"], label: "Open Team chat" },
    { keys: ["g", "a"], label: "Open Agents inspector" },
    { keys: ["g", "t"], label: "Open Tickets board" },
    { keys: ["g", "e"], label: "Open Activity & evidence" },
    { keys: ["?"], label: "Open Settings & shortcuts" },
  ];

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      <div className="h-14 shrink-0 border-b border-border px-5 flex items-center bg-bg-subtle/40">
        <h1 className="font-display font-semibold text-base tracking-tight leading-tight">
          Settings &amp; Shortcuts
        </h1>
      </div>
      <div className="flex-1 overflow-y-auto p-5 space-y-4 max-w-3xl">
        {notice && <AlertBanner tone="success" message={notice} onDismiss={() => setNotice(null)} />}

        <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-3">
          <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
            Client Preferences
          </div>
          <label className="flex items-start justify-between gap-4 cursor-pointer">
            <div>
              <div className="text-sm font-medium text-text-primary">
                Show retracted chat messages by default
              </div>
              <div className="text-xs text-text-muted leading-relaxed">
                Keep retracted entries visible in Team chat when reloading.
              </div>
            </div>
            <input
              type="checkbox"
              checked={showRetracted}
              onChange={(e) => {
                setShowRetracted(e.target.checked);
                setBoolPref(PREF_KEYS.showRetracted, e.target.checked);
              }}
              className="mt-1 rounded-sm accent-brand focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
            />
          </label>
          <label className="flex items-start justify-between gap-4 cursor-pointer pt-2 border-t border-border">
            <div>
              <div className="text-sm font-medium text-text-primary">
                Start chat composer in Vim Normal mode
              </div>
              <div className="text-xs text-text-muted leading-relaxed">
                Applies to newly opened composers across chat and modals.
              </div>
            </div>
            <input
              type="checkbox"
              checked={vimNormalDefault}
              onChange={(e) => {
                setVimNormalDefault(e.target.checked);
                setBoolPref(PREF_KEYS.vimNormalDefault, e.target.checked);
              }}
              className="mt-1 rounded-sm accent-brand focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand"
            />
          </label>
          <div className="flex items-center justify-between gap-4 pt-2 border-t border-border">
            <div>
              <div className="text-sm font-medium text-text-primary">Local Vim drafts</div>
              <div className="text-xs text-text-muted leading-relaxed">
                Clear unsent chat, plan, and comment drafts saved in browser storage.
              </div>
            </div>
            <Button
              size="xs"
              variant="secondary"
              onClick={() => {
                const count = clearVimDrafts();
                setNotice(count > 0 ? `Cleared ${count} saved draft(s).` : "No saved drafts found.");
              }}
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Clear Drafts</span>
            </Button>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-2.5">
            <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
              Vim Editor Shortcuts
            </div>
            <div className="space-y-2">
              {editorShortcuts.map((s) => (
                <div key={s.label} className="flex items-center justify-between gap-3 text-xs">
                  <span className="text-text-secondary">{s.label}</span>
                  <span className="inline-flex items-center gap-1 shrink-0">
                    {s.keys.map((k) => (
                      <Keycap key={k}>{k}</Keycap>
                    ))}
                  </span>
                </div>
              ))}
            </div>
          </div>

          <div className="rounded-lg border border-border bg-bg-raised p-4 space-y-2.5">
            <div className="text-xs font-semibold uppercase tracking-wider text-text-muted">
              Global Navigation
            </div>
            <div className="space-y-2">
              {navShortcuts.map((s) => (
                <div key={s.label} className="flex items-center justify-between gap-3 text-xs">
                  <span className="text-text-secondary">{s.label}</span>
                  <span className="inline-flex items-center gap-1 shrink-0">
                    {s.keys.map((k) => (
                      <Keycap key={k}>{k}</Keycap>
                    ))}
                  </span>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
