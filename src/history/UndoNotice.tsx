// The short notice after a change made in the viewer, with Undo.
import { AlertTriangle, Check, X } from "lucide-react";
import { useEffect, useState } from "react";
import { errorText } from "../time/parts";
import { IconButton } from "../ui";
import { takeBack } from "./actions";
import { type ConflictView, type HistoryChanged, type Keep, historyApi, onBackend } from "./api";
import { ConflictDialog } from "./ConflictDialog";
import "./history.css";

const SHOW_MS = 8000;

interface Notice {
  key: number;
  text: string;
  /** The changes Undo takes back; empty once there is nothing to offer. */
  ids: number[];
  failed?: boolean;
}

let shown = 0;

export function UndoNotice() {
  const [notice, setNotice] = useState<Notice | null>(null);
  const [conflicts, setConflicts] = useState<ConflictView[]>([]);
  const [held, setHeld] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(
    () =>
      onBackend<HistoryChanged>("history-changed", ({ changes, notice: text }) => {
        if (text) setNotice({ key: ++shown, text, ids: changes });
      }),
    [],
  );

  useEffect(() => {
    if (!notice || notice.failed || held || busy) return;
    const timer = window.setTimeout(() => setNotice(null), SHOW_MS);
    return () => window.clearTimeout(timer);
  }, [notice, held, busy]);

  // A notice that goes away takes the pointer and the focus with it.
  useEffect(() => {
    if (!notice) setHeld(false);
  }, [notice]);

  const undo = async (ids: number[]) => {
    setBusy(true);
    try {
      const result = await takeBack(() => historyApi.undo(ids));
      setConflicts(result.conflicts);
      setNotice(result.conflicts.length ? null : { key: ++shown, text: "Undone.", ids: [] });
    } catch (e) {
      setNotice({ key: ++shown, text: errorText(e), ids: [], failed: true });
    } finally {
      setBusy(false);
    }
  };

  const keep = async (choice: Keep) => {
    try {
      await historyApi.resolve(conflicts[0].conflict, choice);
      setConflicts((all) => all.slice(1));
    } catch (e) {
      setConflicts([]);
      setNotice({ key: ++shown, text: errorText(e), ids: [], failed: true });
    }
    document.dispatchEvent(new Event("visibilitychange"));
  };

  const Icon = notice?.failed ? AlertTriangle : Check;

  return (
    <>
      <div className="toasts undo-notice" role="status" aria-live="polite">
        {notice && (
          <div
            key={notice.key}
            className="toast"
            data-kind={notice.failed ? "error" : "success"}
            onPointerEnter={() => setHeld(true)}
            onPointerLeave={() => setHeld(false)}
            onFocus={() => setHeld(true)}
            onBlur={() => setHeld(false)}
          >
            <Icon className="toast-icon" aria-hidden="true" />
            <span className="toast-text" title={notice.text}>
              {notice.text}
            </span>
            {notice.ids.length > 0 && (
              <button type="button" className="btn small" disabled={busy} onClick={() => undo(notice.ids)}>
                Undo
              </button>
            )}
            <IconButton className="small" label="Dismiss" onClick={() => setNotice(null)}>
              <X size={15} />
            </IconButton>
          </div>
        )}
      </div>
      {conflicts.length > 0 && (
        <ConflictDialog view={conflicts[0]} onKeep={keep} onClose={() => setConflicts((all) => all.slice(1))} />
      )}
    </>
  );
}
