// After a change made in the viewer: a notification with Undo, and the question when an undo meets a
// later edit.
import { useCallback, useEffect, useRef, useState } from "react";
import { dismissToast, toast } from "../theme-kit/ui/toast";
import { errorText } from "../time/parts";
import { reloadViews, takeBack } from "./actions";
import { type ConflictView, type HistoryChanged, type Keep, historyApi, onBackend } from "./api";
import { ConflictDialog } from "./ConflictDialog";

export function UndoNotice() {
  const [conflicts, setConflicts] = useState<ConflictView[]>([]);
  /** The notification of the last change. The next one takes its place: older changes are in History. */
  const shown = useRef<number | null>(null);

  const undo = useCallback(async (ids: number[]) => {
    try {
      const result = await takeBack(() => historyApi.undo(ids));
      setConflicts(result.conflicts);
      if (!result.conflicts.length) toast("Undone.");
    } catch (e) {
      throw new Error(errorText(e), { cause: e });
    }
  }, []);

  useEffect(
    () =>
      onBackend<HistoryChanged>("history-changed", ({ changes, notice }) => {
        if (!notice) return;
        if (shown.current !== null) dismissToast(shown.current);
        shown.current = toast(notice, "success", { undo: changes.length ? () => undo(changes) : null });
      }),
    [undo],
  );

  const keep = async (choice: Keep) => {
    try {
      await historyApi.resolve(conflicts[0].conflict, choice);
      setConflicts((all) => all.slice(1));
    } catch (e) {
      setConflicts([]);
      toast(errorText(e), "error");
    }
    reloadViews();
  };

  return conflicts.length > 0 ? (
    <ConflictDialog view={conflicts[0]} onKeep={keep} onClose={() => setConflicts((all) => all.slice(1))} />
  ) : null;
}
