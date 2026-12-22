// Sort activity: start a run, and decide the groups the model was not sure about. What it was sure
// about is already assigned; the Assistant and History views list it with Undo.
import { Check, Shuffle, Undo2, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { onRequestsChanged } from "../assistant/api";
import { takeBack } from "../history/actions";
import { historyApi, onBackend } from "../history/api";
import { type Project, timeApi } from "../time/api";
import { dateInputValue, formatLength, presetRange } from "../time/logic";
import { Dot, errorText, projectInfo, useRefresh } from "../time/parts";
import { type Decision, type PendingReview, type ReviewGroup, type SortStatus, sortApi } from "./api";
import { dayLabel } from "./text";
import "./review.css";

const REFRESH_MS = 5000;

const SPANS = [
  { id: "today", label: "Today" },
  { id: "yesterday", label: "Yesterday" },
  { id: "last_7_days", label: "Last 7 days" },
] as const;

type SpanId = (typeof SPANS)[number]["id"];

interface Done {
  text: string;
  changes: number[];
}

interface RowProps {
  group: ReviewGroup;
  projects: Project[];
  value: number | null;
  busy: boolean;
  onPick: (project: number | null) => void;
  onAssign: () => void;
  onDismiss: () => void;
}

function Row({ group, projects, value, busy, onPick, onAssign, onDismiss }: RowProps) {
  const app = group.app_name || group.app;
  const name = group.title || app;
  return (
    <li className="sort-row">
      <div className="sort-what">
        <span className="sort-title">{name}</span>
        {group.title && <span className="sort-app">{app}</span>}
      </div>
      <span className="sort-time">{formatLength(group.ms)}</span>
      <div className="sort-choice">
        {value !== null && <Dot color={projectInfo(projects, value).color} />}
        <select
          aria-label={`Project for ${name}`}
          value={value ?? ""}
          disabled={busy}
          onChange={(e) => onPick(e.target.value ? Number(e.target.value) : null)}
        >
          <option value="">Choose a project</option>
          {projects.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
        <button
          type="button"
          className="soft-button small"
          aria-label={`Assign ${name}`}
          disabled={busy || value === null}
          onClick={onAssign}
        >
          <Check size={14} aria-hidden="true" />
          <span>Assign</span>
        </button>
        <button
          type="button"
          className="quiet-button small"
          aria-label={`Dismiss ${name}`}
          title="Leave it without a project and do not ask again"
          disabled={busy}
          onClick={onDismiss}
        >
          <X size={14} aria-hidden="true" />
          <span>Dismiss</span>
        </button>
      </div>
    </li>
  );
}

export function SortView() {
  const [status, setStatus] = useState<SortStatus | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [span, setSpan] = useState<SpanId>("yesterday");
  /** Picks that differ from the model's guess, by "request/group". */
  const [picks, setPicks] = useState<Record<string, number | null>>({});
  const [done, setDone] = useState<Done | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    try {
      const [next, list] = await Promise.all([sortApi.status(), timeApi.projects(false)]);
      setStatus(next);
      setProjects(list);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);
  useRefresh(load, REFRESH_MS);
  useEffect(() => onRequestsChanged(load), [load]);
  useEffect(() => onBackend("data-changed", load), [load]);

  const act = async (work: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
      await load();
    }
  };

  const run = () =>
    act(async () => {
      const { from, to } = presetRange(span);
      setDone(null);
      // The range ends at the start of the day after its last one.
      await sortApi.run(dateInputValue(from), dateInputValue(to - 1));
    });

  const picked = (review: PendingReview, group: ReviewGroup) => {
    const key = `${review.request}/${group.id}`;
    const value = key in picks ? picks[key] : group.guess;
    // A project deleted or archived meanwhile is no choice.
    return projects.some((p) => p.id === value) ? value : null;
  };

  const decide = (review: PendingReview, decisions: Decision[], text: string) =>
    act(async () => {
      setDone(null);
      const { changes } = await sortApi.decide(review.request, decisions);
      setDone({ text, changes });
    });

  const undo = (changes: number[]) =>
    act(async () => {
      const result = await takeBack(() => historyApi.undo(changes));
      setDone({
        text: result.conflicts.length ? "Some of it was changed since. Settle it in History." : "Undone.",
        changes: [],
      });
    });

  const last = status?.last ?? null;
  const running = last?.state === "waiting" || last?.state === "working";
  const reviews = (status?.reviews ?? []).filter((r) => r.groups.length > 0);

  return (
    <main className="main glass sort">
      <header className="day-head">
        <div className="day-title">
          <h2>Sort activity</h2>
          <p>Activity without a project is sorted into your projects. What is not clear waits here.</p>
        </div>
        <form
          className="sort-run"
          onSubmit={(e) => {
            e.preventDefault();
            run();
          }}
        >
          <select aria-label="Days to sort" value={span} onChange={(e) => setSpan(e.target.value as SpanId)}>
            {SPANS.map((s) => (
              <option key={s.id} value={s.id}>
                {s.label}
              </option>
            ))}
          </select>
          <button type="submit" className="primary-button" disabled={busy || running}>
            <Shuffle size={15} aria-hidden="true" />
            <span>Sort</span>
          </button>
        </form>
      </header>

      <div className="view-scroll">
        <div className="sort-column">
          {error && (
            <div className="banner" role="alert">
              <span>{error}</span>
              <button type="button" className="quiet-button small" onClick={() => setError("")}>
                Dismiss
              </button>
            </div>
          )}
          {last && (
            <p className="sort-last" role="status" data-state={last.state}>
              <strong>{last.text}.</strong>{" "}
              {running
                ? (last.progress[last.progress.length - 1] ?? "Waiting")
                : last.state === "failed"
                  ? `It failed: ${last.error?.message ?? ""}`
                  : last.state === "stopped"
                    ? (last.reason ?? "Stopped.")
                    : // The count of a waiting review is what the list below shows.
                      last.state === "needs_review"
                      ? "What it was sure about is assigned and can be undone in History."
                      : last.answer}
            </p>
          )}
          {done && (
            <div className="sort-done" role="status">
              <span>{done.text}</span>
              {done.changes.length > 0 && (
                <button type="button" className="soft-button small" disabled={busy} onClick={() => undo(done.changes)}>
                  <Undo2 size={14} aria-hidden="true" />
                  <span>Undo</span>
                </button>
              )}
            </div>
          )}

          {status === null ? (
            <div className="empty" aria-busy="true" />
          ) : reviews.length === 0 ? (
            <div className="empty">
              <span className="empty-icon" aria-hidden="true">
                <Shuffle size={22} />
              </span>
              <h2>Nothing waits for you</h2>
              <p>Finished days are sorted when Endroll starts, while its AI may read window titles.</p>
            </div>
          ) : (
            reviews.map((review) => {
              const chosen = review.groups.flatMap((g) => {
                const project = picked(review, g);
                return project === null ? [] : [{ group: g.id, project_id: project }];
              });
              const days =
                review.from === review.to ? dayLabel(review.from) : `${dayLabel(review.from)} to ${dayLabel(review.to)}`;
              return (
                <section key={review.request} className="sort-review" aria-label={`Waiting from ${days}`}>
                  <header>
                    <h3>
                      {days}
                      <span className="count">{review.groups.length}</span>
                    </h3>
                    {chosen.length > 1 && (
                      <button
                        type="button"
                        className="soft-button small"
                        disabled={busy}
                        onClick={() => decide(review, chosen, `Assigned ${chosen.length} groups.`)}
                      >
                        <Check size={14} aria-hidden="true" />
                        <span>Assign all {chosen.length} chosen</span>
                      </button>
                    )}
                  </header>
                  <ul>
                    {review.groups.map((g) => {
                      const value = picked(review, g);
                      const name = g.title || g.app_name || g.app;
                      return (
                        <Row
                          key={g.id}
                          group={g}
                          projects={projects}
                          value={value}
                          busy={busy}
                          onPick={(p) => setPicks((all) => ({ ...all, [`${review.request}/${g.id}`]: p }))}
                          onAssign={() =>
                            decide(
                              review,
                              [{ group: g.id, project_id: value }],
                              `Assigned "${name}" to ${projectInfo(projects, value).name}.`,
                            )
                          }
                          onDismiss={() =>
                            decide(review, [{ group: g.id, project_id: null }], `Dismissed "${name}". It will not be asked again.`)
                          }
                        />
                      );
                    })}
                  </ul>
                </section>
              );
            })
          )}
        </div>
      </div>
    </main>
  );
}
