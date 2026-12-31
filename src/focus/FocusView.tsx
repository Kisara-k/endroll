// The Focus view: start a session or see the current one, planned sessions, to-dos, lists and past
// sessions. The recorder owns the session and reports it in `status.focus`; the record is read
// from the database, also while the recorder is not running.
import { AlertTriangle, Check, Clock, Coffee, Play, RotateCcw } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type Status, api } from "../api";
import { onBackend } from "../history/api";
import { dateToDay, formatClock } from "../format";
import { type Project, timeApi } from "../time/api";
import { dayRange, formatLength, shiftDay } from "../time/logic";
import { errorText, useRefresh } from "../time/parts";
import { ErrorNotice } from "../ui";
import {
  type BlockList,
  type FocusAction,
  type NewSession,
  type PlannedSession,
  type SessionReport,
  type Todo,
  focusApi,
} from "./api";
import { CurrentPanel } from "./CurrentPanel";
import "./focus.css";
import { PastSessions } from "./History";
import { ListsPanel } from "./lists/ListsPanel";
import { groupByDay, whenText } from "./logic";
import type { Choices } from "./parts";
import { PlannedPanel } from "./Planned";
import { StartForm } from "./StartForm";
import { TodosPanel } from "./todos/TodosPanel";

const REFRESH_MS = 5000;
const DAYS = 14;
const MORE_DAYS = 30;

interface Data {
  projects: Project[];
  reports: SessionReport[];
  planned: PlannedSession[];
  last: Partial<NewSession> | null;
  /** null: could not be read. */
  lists: BlockList[] | null;
  todos: Todo[] | null;
}

export function FocusView({ status, onStatus }: { status: Status | null; onStatus: (status: Status) => void }) {
  const [data, setData] = useState<Data | null>(null);
  const [range, setRange] = useState(DAYS);
  const [error, setError] = useState("");
  const [loadError, setLoadError] = useState("");
  const [known, setKnown] = useState(status !== null);
  const [todo, setTodo] = useState<{ todo: Todo; key: number } | null>(null);
  const [starting, setStarting] = useState(false);
  const form = useRef<HTMLDivElement>(null);
  const focus = status?.focus ?? null;
  const current = focus?.current ?? null;
  const finished = current ? null : (focus?.finished ?? null);

  // The app has no status until its first look; do not call the recorder missing before that.
  useEffect(() => {
    api.recorderStatus().then(
      (s) => {
        if (s) onStatus(s);
        setKnown(true);
      },
      () => setKnown(true),
    );
  }, [onStatus]);

  const load = useCallback(async () => {
    const today = dateToDay(new Date());
    try {
      const [projects, reports, planned, last, lists, todos] = await Promise.all([
        timeApi.projects(true),
        focusApi.sessions(dayRange(shiftDay(today, -range)).from, dayRange(today).to),
        focusApi.planned(),
        focusApi.lastSettings(),
        focusApi.lists().catch(() => null),
        focusApi.todos().catch(() => null),
      ]);
      setData({ projects, reports, planned, last, lists, todos });
      setLoadError("");
    } catch (e) {
      setLoadError(errorText(e));
    }
  }, [range]);
  useRefresh(load, REFRESH_MS);
  useEffect(() => {
    const stops = [onBackend("history-changed", load), onBackend("data-changed", load)];
    return () => stops.forEach((stop) => stop());
  }, [load]);
  // A session that started or ended, here or in the tray, changes the record.
  const seen = `${current?.session.id}/${current?.session.status}/${focus?.finished?.id}`;
  useEffect(() => {
    load();
  }, [seen, load]);

  const run = useCallback(
    async (change: () => Promise<unknown>) => {
      try {
        await change();
        setError("");
        await load();
        return true;
      } catch (e) {
        setError(errorText(e));
        load();
        return false;
      }
    },
    [load],
  );
  const act = useCallback(
    (action: FocusAction, session: number | null = null) =>
      run(async () => {
        const next = await focusApi.act(action, session);
        if (status) onStatus({ ...status, focus: next });
      }),
    [run, status, onStatus],
  );

  const startRecorder = async () => {
    setStarting(true);
    try {
      await api.startRecorder();
      // Give the new process a moment to open its pipe.
      for (let i = 0; i < 20; i++) {
        await new Promise((r) => setTimeout(r, 150));
        const s = await api.recorderStatus();
        if (s) {
          onStatus(s);
          break;
        }
      }
      setError("");
    } catch (e) {
      setError(errorText(e));
    }
    setStarting(false);
  };

  const fromTodo = (next: Todo) => {
    if (current) {
      setError("A session is running. End it first, or add the to-do to it as a goal.");
      return;
    }
    setTodo((t) => ({ todo: next, key: (t?.key ?? 0) + 1 }));
    window.requestAnimationFrame(() => form.current?.scrollIntoView({ block: "nearest" }));
  };

  const choices: Choices = { projects: data?.projects ?? [], lists: data?.lists ?? null, todos: data?.todos ?? null };
  const days = useMemo(() => groupByDay(data?.reports ?? []), [data?.reports]);
  const currentReport = data?.reports.find((r) => r.session.id === current?.session.id) ?? null;
  const stopped = known && !status;
  const next = focus?.next;

  return (
    <main className="main card flush" data-screen="focus">
      <header className="day-head">
        <div className="day-title">
          <h2>Focus</h2>
          <p>
            <span>{next ? `Next planned: ${next.name}, ${whenText(next.start_ts)}` : "One session at a time."}</span>
          </p>
        </div>
      </header>

      <div className="view-scroll">
        {(error || loadError) && (
          <ErrorNotice
            action={error ? "Dismiss" : "Try again"}
            onAction={() => {
              setError("");
              if (loadError) load();
            }}
          >
            {error || `The focus record could not be read. ${loadError}`}
          </ErrorNotice>
        )}
        {stopped && (
          <div className="notice warn" role="status" data-state="recorder-stopped">
            <AlertTriangle aria-hidden="true" />
            <p>The recorder is not running. Sessions need it; plans and past sessions can still be read.</p>
            <button type="button" className="btn small" disabled={starting} onClick={startRecorder}>
              Start recorder
            </button>
          </div>
        )}

        {!data ? (
          !loadError && <div className="empty" aria-busy="true" />
        ) : (
          <div className="focus-grid">
            <div className="focus-now" ref={form}>
              {focus?.missed.map((m) => (
                <div key={`${m.schedule_id}/${m.day}`} className="notice warn" data-kind="missed">
                  <Clock aria-hidden="true" />
                  <p>
                    <strong>{m.name}</strong> was planned for {formatClock(m.start_ts)} and did not start.
                  </p>
                  <button type="button" className="btn small" disabled={stopped || !!current} title={current ? "End the running session first" : undefined} onClick={() => act({ action: "start_missed", schedule_id: m.schedule_id, day: m.day })}>
                    <Play size={14} />
                    <span>Start now</span>
                  </button>
                </div>
              ))}
              {finished && (
                <div className="notice good" data-kind="finished">
                  <Check aria-hidden="true" />
                  <p>
                    <strong>{finished.intention || "Your session"}</strong>{" "}
                    {finished.status === "completed" ? "is complete" : "ended"} after {formatLength(finished.focused_ms)}
                    {finished.goals.length > 0 &&
                      `, with ${finished.goals.filter((g) => g.done_ts !== null).length} of ${finished.goals.length} goals done`}
                    .
                  </p>
                  <div className="notice-actions">
<button type="button" className="btn small" onClick={() => act({ action: "continue" })}>
                      <RotateCcw size={14} />
                      <span>Continue</span>
                    </button>
                    <button type="button" className="btn small" onClick={() => act({ action: "take_break", ms: null })}>
                      <Coffee size={14} />
                      <span>Take a break</span>
                    </button>
                  </div>
                </div>
              )}
              {current ? (
                <CurrentPanel key={current.session.id} current={current} choices={choices} report={currentReport} disabled={stopped} act={act} />
              ) : (
                <StartForm
                  key={todo?.key ?? 0}
                  choices={choices}
                  last={data.last}
                  todo={todo?.todo ?? null}
                  disabled={!status}
                  onStart={async (session) => {
                    const ok = await act({ action: "start", new: session });
                    if (ok) setTodo(null);
                    return ok;
                  }}
                />
              )}
            </div>

            <div className="focus-side">
              <TodosPanel onStart={fromTodo} />
              <PlannedPanel planned={data.planned} choices={choices} disabled={!status} act={act} run={run} />
              <ListsPanel />
            </div>

            <div className="focus-history">
              <PastSessions days={days} choices={choices} range={range} onOlder={() => setRange(range + MORE_DAYS)} run={run} />
            </div>
          </div>
        )}
      </div>
    </main>
  );
}
