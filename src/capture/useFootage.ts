// Choosing screenshots of the shown day, keeping them and exporting them.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type Shot, api, inTauri } from "../api";
import { closesDialog } from "../ui";
import { exportText, selectRange, toggleSelected } from "./logic";
import type { Format } from "./ScreensBar";

interface Props {
  day: number | null;
  /** All screenshots of the day, and those the filters show. */
  shots: Shot[];
  shown: Shot[];
  /** The list is in front, so that Ctrl+A and Escape are its own. */
  active: boolean;
  onKept: (ids: number[], kept: boolean) => void;
  onError: (e: unknown) => void;
}

export function useFootage({ day, shots, shown, active, onKept, onError }: Props) {
  const [selection, setSelection] = useState<ReadonlySet<number>>(new Set());
  const [format, setFormat] = useState<Format>("webp");
  const [exporting, setExporting] = useState(false);
  const [report, setReport] = useState("");
  const anchor = useRef<number | null>(null);
  const shownRef = useRef(shown);
  shownRef.current = shown;

  const clear = useCallback(() => setSelection(new Set()), []);
  useEffect(clear, [day, clear]);

  const select = useCallback((shot: Shot, range: boolean) => {
    const ids = shownRef.current.map((s) => s.id);
    const from = anchor.current;
    setSelection((current) => (range ? selectRange(current, ids, from, shot.id) : toggleSelected(current, shot.id)));
    if (!range || from === null) anchor.current = shot.id;
  }, []);

  const chosen = useMemo(() => (selection.size === 0 ? [] : shots.filter((s) => selection.has(s.id))), [shots, selection]);
  const hidden = useMemo(() => {
    if (chosen.length === 0) return 0;
    const ids = new Set(shown.map((s) => s.id));
    return chosen.filter((s) => !ids.has(s.id)).length;
  }, [chosen, shown]);

  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      if (target.closest("input:not([type=checkbox]), textarea, .dialog")) return;
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "a") {
        e.preventDefault();
        setSelection(new Set(shownRef.current.map((s) => s.id)));
      } else if (closesDialog(e)) clear();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active, clear]);

  const keep = useCallback(
    async (ids: number[], kept: boolean) => {
      try {
        await api.keepShots(ids, kept);
        onKept(ids, kept);
      } catch (e) {
        onError(e);
      }
    },
    [onKept, onError],
  );

  const runExport = async () => {
    const ids = (chosen.length > 0 ? chosen : shown).map((s) => s.id);
    if (ids.length === 0) return;
    setExporting(true);
    setReport("");
    try {
      let folder = await api.pickFolder("Choose where to export");
      // The browser preview has no folder dialog.
      if (!folder && import.meta.env.DEV && !inTauri) folder = "C:\\Users\\me\\Videos";
      if (folder) setReport(exportText(await api.exportShots(ids, folder, format)));
    } catch (e) {
      onError(e);
    } finally {
      setExporting(false);
    }
  };

  return {
    selection,
    select,
    clear,
    chosen,
    hidden,
    keep,
    format,
    setFormat,
    exporting,
    runExport,
    report,
    dismissReport: () => setReport(""),
  };
}
