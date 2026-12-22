// Every action newest first: one that made several changes is a row that opens to them. Each can be
// undone and redone; a recorded change can be erased for good.
import { ChevronRight, Eraser, History, Redo2, Undo2 } from "lucide-react";
import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import { ConfirmDialog, errorText, useRefresh } from "../time/parts";
import { IconButton } from "../ui";
import { takeBack } from "./actions";
import {
  type ChangeView,
  type ConflictView,
  type HistoryItem,
  type HistoryPage,
  type Keep,
  type RequestItem,
  type UndoResult,
  historyApi,
  onBackend,
} from "./api";
import { ConflictDialog } from "./ConflictDialog";
import { clock, dayHeading, whoLabel } from "./text";
import "./history.css";

const PAGE = 100;
/** The tray and the command line change the record without telling the window. */
const REFRESH_MS = 10_000;

export function HistoryView() {
  const [limit, setLimit] = useState(PAGE);
  const [page, setPage] = useState<HistoryPage | null>(null);
  const [open, setOpen] = useState<Record<number, ChangeView[]>>({});
  const [selected, setSelected] = useState<Map<number, ChangeView>>(new Map());
  const [conflicts, setConflicts] = useState<ConflictView[]>([]);
  const [erasing, setErasing] = useState<ChangeView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const openIds = useRef<number[]>([]);
  openIds.current = Object.keys(open).map(Number);

  const load = useCallback(async () => {
    try {
      const next = await historyApi.list(limit);
      const expanded = await Promise.all(
        openIds.current.map(async (id) => [id, await historyApi.request(id)] as const),
      );
      setPage(next);
      setOpen(Object.fromEntries(expanded));
    } catch (e) {
      setError(errorText(e));
    }
  }, [limit]);

  useRefresh(load, REFRESH_MS);
  useEffect(() => {
    const stops = [onBackend("history-changed", load), onBackend("data-changed", load)];
    return () => stops.forEach((stop) => stop());
  }, [load]);

  const run = async (work: () => Promise<UndoResult>) => {
    setBusy(true);
    setError("");
    try {
      const result = await takeBack(work);
      setConflicts(result.conflicts);
      setSelected(new Map());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
      await load();
    }
  };

  const keep = async (choice: Keep) => {
    try {
      await historyApi.resolve(conflicts[0].conflict, choice);
      setConflicts((all) => all.slice(1));
    } catch (e) {
      setConflicts([]);
      setError(errorText(e));
    }
    await load();
  };

  const erase = async (row: ChangeView) => {
    setErasing(null);
    try {
      await historyApi.erase(row.id);
    } catch (e) {
      setError(errorText(e));
    }
    await load();
  };

  const toggle = async (id: number) => {
    if (open[id]) {
      setOpen(({ [id]: _closed, ...rest }) => rest);
      return;
    }
    try {
      const rows = await historyApi.request(id);
      setOpen((old) => ({ ...old, [id]: rows }));
    } catch (e) {
      setError(errorText(e));
    }
  };

  const select = (row: ChangeView, on: boolean) =>
    setSelected((old) => {
      const next = new Map(old);
      if (on) next.set(row.id, row);
      else next.delete(row.id);
      return next;
    });

  /** Only the changes of a request that are undone can be redone. */
  const redoRequest = async (id: number) => {
    await run(async () => {
      const rows = await historyApi.request(id);
      return historyApi.redo(rows.filter((r) => r.undone).map((r) => r.id));
    });
  };

  const changeRow = (row: ChangeView, child = false) => (
    <li key={`c${row.id}`} className={`history-row${child ? " history-child" : ""}`} data-undone={row.undone || undefined}>
      <span className="history-lead">
        {!row.erased && (
          <input
            type="checkbox"
            aria-label={`Select: ${row.text}`}
            checked={selected.has(row.id)}
            onChange={(e) => select(row, e.target.checked)}
          />
        )}
      </span>
      <time className="history-time" dateTime={row.at}>
        {clock(row.at)}
      </time>
      <span className="chip chip-quiet history-who" data-who={row.who.kind}>
        {whoLabel(row.who)}
      </span>
      <span className="history-text">{row.text}</span>
      <span className="history-state">{row.undone && <span className="chip">Undone</span>}</span>
      <span className="history-actions">
        {!row.erased && (
          <button
            type="button"
            className="quiet-button small"
            disabled={busy}
            aria-label={`${row.undone ? "Redo" : "Undo"}: ${row.text}`}
            onClick={() => run(() => (row.undone ? historyApi.redo([row.id]) : historyApi.undo([row.id])))}
          >
            {row.undone ? <Redo2 size={14} aria-hidden="true" /> : <Undo2 size={14} aria-hidden="true" />}
            <span>{row.undone ? "Redo" : "Undo"}</span>
          </button>
        )}
        {!row.erased && (
          <IconButton label="Erase for good" disabled={busy} onClick={() => setErasing(row)}>
            <Eraser size={15} />
          </IconButton>
        )}
      </span>
    </li>
  );

  const requestRow = (item: RequestItem) => {
    const rows = open[item.id];
    const allUndone = item.undone === item.changes;
    return (
      <Fragment key={`r${item.id}`}>
        <li className="history-row" data-undone={allUndone || undefined}>
          <span className="history-lead">
            <button
              type="button"
              className="icon-button history-toggle"
              aria-expanded={rows !== undefined}
              aria-label={`Show the changes of: ${item.text}`}
              onClick={() => toggle(item.id)}
            >
              <ChevronRight size={15} />
            </button>
          </span>
          <time className="history-time" dateTime={item.at}>
            {clock(item.at)}
          </time>
          <span className="chip chip-quiet history-who" data-who={item.who.kind}>
            {whoLabel(item.who)}
          </span>
          <span className="history-text">
            {item.text}
            <span className="history-count">
              {item.changes === 1 ? "1 change" : `${item.changes} changes`}
              {item.state === "stopped" && item.reason ? `, stopped: ${item.reason}` : ""}
            </span>
          </span>
          <span className="history-state">
            {item.state === "open" && <span className="chip">Working</span>}
            {item.undone > 0 && <span className="chip">{allUndone ? "Undone" : "Partly undone"}</span>}
          </span>
          <span className="history-actions">
            {!allUndone && (
              <button
                type="button"
                className="quiet-button small"
                disabled={busy || item.state === "open"}
                aria-label={`Undo all of: ${item.text}`}
                onClick={() => run(() => historyApi.undoRequest(item.id))}
              >
                <Undo2 size={14} aria-hidden="true" />
                <span>Undo all</span>
              </button>
            )}
            {allUndone && (
              <button
                type="button"
                className="quiet-button small"
                disabled={busy}
                aria-label={`Redo all of: ${item.text}`}
                onClick={() => redoRequest(item.id)}
              >
                <Redo2 size={14} aria-hidden="true" />
                <span>Redo all</span>
              </button>
            )}
          </span>
        </li>
        {rows?.map((row) => changeRow(row, true))}
      </Fragment>
    );
  };

  const days: { heading: string; items: HistoryItem[] }[] = [];
  for (const item of page?.items ?? []) {
    const heading = dayHeading(item.at);
    if (days[days.length - 1]?.heading !== heading) days.push({ heading, items: [] });
    days[days.length - 1].items.push(item);
  }

  const picked = [...selected.values()];
  const pickedUndone = picked.length > 0 && picked.every((r) => r.undone);

  return (
    <main className="main glass history">
      <header className="day-head">
        <div className="day-title">
          <h2>History</h2>
          <p>Every change to your time record and settings, and who made it.</p>
        </div>
        {picked.length > 0 && (
          <div className="history-selection" role="group" aria-label="Selected changes">
            <span role="status">{picked.length} selected</span>
            <button
              type="button"
              className="soft-button small"
              disabled={busy}
              onClick={() => {
                const ids = picked.filter((r) => r.undone === pickedUndone).map((r) => r.id);
                run(() => (pickedUndone ? historyApi.redo(ids) : historyApi.undo(ids)));
              }}
            >
              {pickedUndone ? "Redo selected" : "Undo selected"}
            </button>
            <button type="button" className="quiet-button small" onClick={() => setSelected(new Map())}>
              Clear
            </button>
          </div>
        )}
      </header>

      <div className="view-scroll">
        {error && (
          <div className="banner" role="alert">
            <span>{error}</span>
            <button type="button" className="quiet-button small" onClick={() => setError("")}>
              Dismiss
            </button>
          </div>
        )}
        {page === null ? (
          <div className="empty" aria-busy="true" />
        ) : page.items.length === 0 ? (
          <div className="empty">
            <span className="empty-icon" aria-hidden="true">
              <History size={22} />
            </span>
            <h2>Nothing has changed yet</h2>
            <p>Timers, entries, projects, rules and settings appear here, each with Undo.</p>
          </div>
        ) : (
          days.map((day) => (
            <section key={day.heading} className="history-day" aria-label={day.heading}>
              <h3>{day.heading}</h3>
              <ul>{day.items.map((item) => (item.type === "request" ? requestRow(item) : changeRow(item)))}</ul>
            </section>
          ))
        )}
        {page?.more && (
          <button type="button" className="soft-button history-more" onClick={() => setLimit(limit + PAGE)}>
            Show older
          </button>
        )}
      </div>

      {conflicts.length > 0 && (
        <ConflictDialog view={conflicts[0]} onKeep={keep} onClose={() => setConflicts((all) => all.slice(1))} />
      )}
      {erasing && (
        <ConfirmDialog
          title="Erase for good?"
          confirmLabel="Erase for good"
          onConfirm={() => erase(erasing)}
          onClose={() => setErasing(null)}
        >
          <p>
            What "{erasing.text}" held is removed from the history. It can no longer be read or undone, and erasing
            cannot be undone. Your time record and settings stay as they are.
          </p>
        </ConfirmDialog>
      )}
    </main>
  );
}
