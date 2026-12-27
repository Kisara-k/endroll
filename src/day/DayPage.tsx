// The day review: what was recorded on one day, each part with the way to where it is changed.
// It states facts and judges nothing.
import { Check, Circle } from "lucide-react";
import { type ReactNode, useCallback, useState } from "react";
import { type DayReview, type SessionReport, focusApi } from "../focus/api";
import { formatClock } from "../format";
import type { View } from "../TopBar";
import { type Project, type Span, type Suggestion, timeApi } from "../time/api";
import { appColor, formatLength, suggestionKey } from "../time/logic";
import { Bars, Dot, errorText, projectInfo, useRefresh } from "../time/parts";
import { FigureList, HourChart } from "./Figures";
import { SESSION_STATUS, checkins, goalRule, sessionBreaks } from "./logic";
import { GoalMeter } from "./TimeGoalsPanel";
import "./day.css";

const REFRESH_MS = 30_000;
const TOP = 5;

interface Data {
  review: DayReview;
  projects: Project[];
  suggestions: Suggestion[];
  spans: Span[];
}

interface Props {
  day: number;
  onShowScreenshots: (ts: number) => void;
  /** Show another view; the Time view shows the reviewed day. */
  onOpen?: (view: View) => void;
  /** Show where the time goals are changed. */
  onGoals?: () => void;
}

export function DayPage({ day, onShowScreenshots, onOpen, onGoals }: Props) {
  const [data, setData] = useState<Data | null>(null);
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    try {
      const review = await focusApi.dayReview(day);
      const [projects, suggestions, spans] = await Promise.all([
        timeApi.projects(true),
        timeApi.suggestions(review.from_ts, review.to_ts),
        timeApi.spans(review.from_ts, review.to_ts),
      ]);
      setData({ review, projects, suggestions, spans });
      setError("");
    } catch (e) {
      setError(errorText(e));
    }
  }, [day]);
  useRefresh(load, REFRESH_MS);

  const banner = error && (
    <div className="banner" role="alert">
      <span>The day could not be read. {error}</span>
      <button type="button" className="btn ghost small" onClick={load}>
        Try again
      </button>
    </div>
  );
  if (!data) {
    return (
      banner || (
        <div className="empty" aria-busy="true" role="status">
          <p>Reading the day.</p>
        </div>
      )
    );
  }

  const { review, projects, suggestions } = data;
  const nothing =
    review.active_ms + review.break_ms + review.entries_ms === 0 &&
    review.sessions.length + review.missed.length + review.todos_done.length + suggestions.length === 0;
  if (nothing) {
    return (
      <>
        {banner}
        <div className="empty" data-day-review="empty">
          <h2>Nothing on this day</h2>
          <p>No activity was recorded, no time was entered and no session ran.</p>
        </div>
      </>
    );
  }

  const link = (view: View, text: string) =>
    onOpen && (
      <button type="button" className="btn ghost small" data-open={view} onClick={() => onOpen(view)}>
        {text}
      </button>
    );
  const shares = review.projects.filter((p) => p.activity_ms + p.entries_ms > 0);
  const work = shares.filter((p) => !p.is_break && p.project_id !== null);
  const unsorted = shares.find((p) => p.project_id === null);
  const breaks = shares.filter((p) => p.is_break);
  const pauses = review.sessions.flatMap((s) => sessionBreaks(s.events));
  const unsortedApps = new Map<string, { label: string; ms: number }>();
  for (const s of data.spans) {
    if (s.project_id !== null) continue;
    const app = unsortedApps.get(s.app) ?? { label: s.app_name || s.app || "Unknown application", ms: 0 };
    app.ms += s.end_ts - s.start_ts;
    unsortedApps.set(s.app, app);
  }

  const shareRow = (p: DayReview["projects"][number]) => (
    <tr key={p.project_id ?? "none"} data-project-id={p.project_id ?? "none"}>
      <th scope="row">
        <span className="entry-project" title={p.name}>
          <Dot color={projectInfo(projects, p.project_id).color} />
          <span>{p.project_id === null ? "Unsorted" : p.name}</span>
        </span>
      </th>
      <td className="num">{p.activity_ms > 0 ? formatLength(p.activity_ms) : <span className="muted">None</span>}</td>
      <td className="num">{p.entries_ms > 0 ? formatLength(p.entries_ms) : <span className="muted">None</span>}</td>
    </tr>
  );

  return (
    <>
      {banner}
      <dl className="stats stats-inline day-stats">
        <Stat name="Active" value={formatLength(review.active_ms)} />
        {review.passive_ms > 0 && <Stat name="of it without input" value={formatLength(review.passive_ms)} />}
        <Stat name="Breaks" value={formatLength(review.break_ms)} />
        <Stat name="Unsorted" value={formatLength(review.unsorted_ms)} />
        <Stat name="Entries" value={formatLength(review.entries_ms)} />
      </dl>

      <div className="report-grid">
        <Panel name="projects" title="Time per project" action={link("time", "Open in Time")}>
          {shares.length === 0 ? (
            <p className="panel-empty">No activity and no entries.</p>
          ) : (
            <table className="day-table share-table">
              <thead>
                <tr>
                  <th scope="col">Project</th>
                  <th scope="col" className="num">Activity</th>
                  <th scope="col" className="num">Entries</th>
                </tr>
              </thead>
              <tbody>
                {work.map(shareRow)}
                {unsorted && shareRow(unsorted)}
              </tbody>
              {breaks.length > 0 && (
                <tbody>
                  <tr>
                    <th scope="colgroup" colSpan={3} className="share-group">
                      Breaks
                    </th>
                  </tr>
                  {breaks.map(shareRow)}
                </tbody>
              )}
            </table>
          )}
          {pauses.length > 0 && (
            <p className="panel-note">
              Breaks in sessions: {pauses.map((b) => `${formatClock(b.ts)} to ${b.until_ts ? formatClock(b.until_ts) : "now"}`).join(", ")}
            </p>
          )}
        </Panel>

        <Panel name="figures" title="Figures">
          <FigureList figures={review.figures} projects={projects} onShowScreenshots={onShowScreenshots} />
        </Panel>

        <Panel name="hours" title="Focus time by hour" wide>
          <HourChart values={review.figures.focus_by_hour} />
        </Panel>

        <Panel name="sessions" title="Sessions" count={review.sessions.length} action={link("focus", "Open in Focus")} wide>
          {review.sessions.length === 0 ? (
            <p className="panel-empty">No focus session on this day.</p>
          ) : (
            <ul className="review-list">
              {review.sessions.map((s) => (
                <Session key={s.session.id} report={s} projects={projects} />
              ))}
            </ul>
          )}
          {review.missed.length > 0 && (
            <>
              <h4 className="review-sub">Missed planned sessions</h4>
              <ul className="review-list">
                {review.missed.map((m) => (
                  <li key={`${m.schedule_id}:${m.day}`} className="review-line">
                    <span className="num">{formatClock(m.start_ts)}</span>
                    <span>{m.name}</span>
                  </li>
                ))}
              </ul>
            </>
          )}
        </Panel>

        <Panel name="goals" title="Time goals" action={onGoals && <button type="button" className="btn ghost small" onClick={onGoals}>Change goals</button>}>
          {review.goals.length === 0 ? (
            <p className="panel-empty">No time goals are on.</p>
          ) : (
            <ul className="goal-list">
              {review.goals.map((g) => (
                <li key={g.goal.id} className="goal-row" data-goal-id={g.goal.id}>
                  <div className="goal-title">
                    <span className="goal-name" title={g.name}>
                      {g.name}
                    </span>
                    <span className="goal-rule">{goalRule(g.goal)}</span>
                  </div>
                  <GoalMeter progress={g} when={g.goal.per === "day" ? "this day" : "in the week so far"} />
                </li>
              ))}
            </ul>
          )}
        </Panel>

        <Panel name="unsorted" title="Unsorted activity" action={link("sort", "Sort activity")}>
          {unsortedApps.size === 0 ? (
            <p className="panel-empty">All recorded activity is sorted.</p>
          ) : (
            <Bars
              stacked
              label="Unsorted activity per application"
              bars={[...unsortedApps.entries()]
                .sort((a, b) => b[1].ms - a[1].ms)
                .slice(0, TOP)
                .map(([app, a]) => ({ key: app, label: a.label, ms: a.ms, color: appColor(app) }))}
            />
          )}
        </Panel>

        <Panel name="suggestions" title="Open suggestions" count={suggestions.length} action={link("time", "Open in Time")}>
          {suggestions.length === 0 ? (
            <p className="panel-empty">No open suggestions.</p>
          ) : (
            <ul className="review-list">
              {suggestions.map((s) => (
                <li key={suggestionKey(s)} className="review-line">
                  <Dot color={projectInfo(projects, s.project_id).color} />
                  <span className="review-name">{projectInfo(projects, s.project_id).name}</span>
                  <span className="num muted">
                    {formatClock(s.start_ts)} to {formatClock(s.end_ts)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </Panel>

        {review.todos_done.length > 0 && (
          <Panel name="todos" title="To-dos done" count={review.todos_done.length} action={link("focus", "Open in Focus")}>
            <ul className="review-list">
              {review.todos_done.map((t) => (
                <li key={t.id} className="review-line">
                  <Check size={14} aria-hidden="true" />
                  <span className="review-name">{t.title}</span>
                  {t.done_ts !== null && <span className="num muted">{formatClock(t.done_ts)}</span>}
                </li>
              ))}
            </ul>
          </Panel>
        )}
      </div>
    </>
  );
}

function Stat({ name, value }: { name: string; value: string }) {
  return (
    <div className="stat">
      <dt>{name}</dt>
      <dd>{value}</dd>
    </div>
  );
}

function Panel(p: { name: string; title: string; count?: number; action?: ReactNode; wide?: boolean; children: ReactNode }) {
  return (
    <section className={p.wide ? "panel panel-wide" : "panel"} data-review={p.name} aria-label={p.title}>
      <div className="panel-head">
        <h3>
          {p.title}
          {!!p.count && <span className="count">{p.count}</span>}
        </h3>
        {p.action}
      </div>
      {p.children}
    </section>
  );
}

function Session({ report, projects }: { report: SessionReport; projects: Project[] }) {
  const { session: s, summary } = report;
  const project = s.project_id === null ? null : projectInfo(projects, s.project_id);
  const answers = checkins(report.events);
  const facts = [
    `${formatLength(summary.focused_ms)} focused${s.planned_ms === null ? "" : ` of ${formatLength(s.planned_ms)} planned`}`,
    summary.breaks > 0 && `${summary.breaks === 1 ? "1 break" : `${summary.breaks} breaks`}, ${formatLength(summary.break_ms)}`,
    summary.blocked > 0 && `${summary.blocked} blocked`,
    summary.allowed > 0 && `${summary.allowed} allowed`,
  ].filter((f): f is string => !!f);
  return (
    <li className="session-row" data-session-id={s.id}>
      <div className="session-head">
        <span className="num">
          {formatClock(s.started_ts)}
          {s.ended_ts !== null && ` to ${formatClock(s.ended_ts)}`}
        </span>
        <strong>{s.intention || "No intention"}</strong>
        {project && (
          <span className="entry-project">
            <Dot color={project.color} />
            <span>{project.name}</span>
          </span>
        )}
        <span className="badge">{SESSION_STATUS[s.status]}</span>
      </div>
      <p className="session-facts">
        {facts.map((f) => (
          <span key={f}>{f}</span>
        ))}
      </p>
      {s.goals.length > 0 && (
        <ul className="session-goals" aria-label="Goals">
          {s.goals.map((g) => (
            <li key={g.id}>
              {g.done_ts ? <Check size={14} aria-label="Done" /> : <Circle size={14} aria-label="Not done" />}
              <span>{g.text}</span>
            </li>
          ))}
        </ul>
      )}
      {answers.length > 0 && (
        <ul className="session-checkins" aria-label="Check-ins">
          {answers.map((a) => (
            <li key={a.id}>
              <span className="num">{formatClock(a.ts)}</span>
              <span>{a.answer}</span>
              {a.note && <span className="muted">{a.note}</span>}
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}
