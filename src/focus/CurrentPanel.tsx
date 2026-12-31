// The session that runs or is paused.
import { Coffee, Pause, Play, Square } from "lucide-react";
import { useState } from "react";
import { formatClock } from "../format";
import { TimeField } from "../theme-kit/ui/TimeField";
import { ProjectSelect } from "../time/parts";
import { formatElapsed, formatLength, timeInputValue, withTime } from "../time/logic";
import type { CurrentSession, FocusAction, SessionReport } from "./api";
import { focusedAt, leftAt, listText, stateText } from "./logic";
import { type Choices, GoalList, InlineText, useNow } from "./parts";

interface Props {
  current: CurrentSession;
  choices: Choices;
  /** Its events and figures so far. */
  report: SessionReport | null;
  disabled: boolean;
  act: (change: FocusAction, session: number) => Promise<boolean>;
}

export function CurrentPanel({ current, choices, report, disabled, act }: Props) {
  const s = current.session;
  const running = s.status === "running";
  const now = useNow(running || s.pause_until !== null);
  const [ending, setEnding] = useState<string | null>(null);
  const change = (action: FocusAction) => act(action, s.id);
  const goal = (c: Extract<FocusAction, { action: "goal" }>["change"]) => change({ action: "goal", change: c });

  const left = leftAt(s, now);
  const focused = focusedAt(s, now);
  const project = choices.projects.find((p) => p.id === s.project_id);
  const share = s.planned_ms && left !== null ? Math.min(1, Math.max(0, 1 - left / s.planned_ms)) : null;
  const blocked = report?.summary.blocked ?? 0;
  const allowed = (report?.events ?? []).filter((e) => e.kind === "allowed" && (e.until_ts === null || e.until_ts > now));

  const setEnd = async (ends_ts: number | null) => {
    if (await change({ action: "set_end", ends_ts })) setEnding(null);
  };
  const submitEnd = () => {
    let at = ending === null ? null : withTime(Date.now(), ending);
    if (at === null) return;
    // A time that has passed today is meant for tomorrow.
    if (at <= Date.now()) at += 24 * 3_600_000;
    setEnd(at);
  };

  return (
    <section className="panel focus-current" aria-label="Current session" data-status={s.status}>
      <div className="focus-row">
        <span className="focus-state" data-status={s.status} role="status">
          {stateText(s, now)}
        </span>
        {current.list && <span className="badge focus-list truncate">{listText(current.list)}</span>}
      </div>

      <div className="focus-time">
        <output className="focus-clock num" aria-label={left === null ? "Time elapsed" : "Time left"}>
          {formatElapsed(left === null ? focused : Math.ceil(left / 1000) * 1000)}
        </output>
        <span className="focus-facts">
          <span>{left === null ? "elapsed, no end" : "left"}</span>
          {s.ends_ts !== null && <span>Ends at {formatClock(s.ends_ts)}</span>}
          {left !== null && focused >= 60_000 && <span>{formatLength(focused)} focused</span>}
        </span>
      </div>
      {share !== null && (
        <span className="progress-bar" aria-hidden="true">
          <span style={{ width: `${share * 100}%` }} />
        </span>
      )}

      <div className="focus-row focus-actions">
        <button
          type="button"
          className="btn primary focus-main"
          disabled={disabled}
          onClick={() => change({ action: running ? "pause" : "resume" })}
        >
          {running ? <Pause size={16} /> : <Play size={16} />}
          <span>{running ? "Pause" : "Resume"}</span>
        </button>
        {s.planned_ms !== null && (
          <button type="button" className="btn" disabled={disabled} onClick={() => change({ action: "add_time", ms: 5 * 60_000 })}>
            +5 min
          </button>
        )}
        <button
          type="button"
          className="btn"
          disabled={disabled}
          aria-expanded={ending !== null}
          onClick={() => setEnding(ending === null ? timeInputValue(s.ends_ts ?? Date.now() + 30 * 60_000) : null)}
        >
          Set end
        </button>
        {s.pause_kind !== "break" && (
          <button type="button" className="btn" disabled={disabled} onClick={() => change({ action: "take_break", ms: null })}>
            <Coffee size={16} />
            <span>Take a break</span>
          </button>
        )}
        <button type="button" className="btn ghost focus-end" disabled={disabled} onClick={() => change({ action: "end" })}>
          <Square size={14} />
          <span>End session</span>
        </button>
      </div>
      {ending !== null && (
        <form
          className="focus-row"
          aria-label="Set the end"
          onSubmit={(e) => {
            e.preventDefault();
            submitEnd();
          }}
        >
          <label className="focus-row focus-sub">
            Ends at
            <TimeField aria-label="Ends at" value={ending} onChange={setEnding} />
          </label>
          <button type="submit" className="btn small" disabled={disabled}>
            Set
          </button>
          {s.planned_ms !== null && (
            <button type="button" className="btn ghost small" disabled={disabled} onClick={() => setEnd(null)}>
              Remove the end
            </button>
          )}
        </form>
      )}

      <InlineText
        label="Intention"
        className="focus-intention"
        placeholder="Add an intention"
        value={s.intention}
        onSave={(intention) => change({ action: "edit", patch: { intention } })}
      />
      <div className="focus-row">
        <ProjectSelect
          projects={choices.projects}
          value={s.project_id}
          label="Project"
          onChange={(project_id) => change({ action: "edit", patch: { project_id } })}
        />
        {project?.why && <span className="focus-why">{project.why}</span>}
      </div>

      <div className="field">
        <span>Goals</span>
        <GoalList
          goals={s.goals.map((g) => ({ key: g.id, text: g.text, done: g.done_ts !== null }))}
          todos={choices.todos}
          taken={s.goals.map((g) => g.todo_id)}
          onDone={(id, done) => goal({ goal: "done", id, done })}
          onEdit={(id, text) => goal({ goal: "edit", id, text })}
          onRemove={(id) => goal({ goal: "remove", id })}
          onAdd={(text, todo_id) => goal({ goal: "add", text, todo_id })}
        />
      </div>

      {(blocked > 0 || allowed.length > 0) && (
        <p className="focus-facts">
          {blocked > 0 && <span>Blocked {blocked === 1 ? "once" : `${blocked} times`}</span>}
          {allowed.map((e) => (
            <span key={e.id}>
              {e.subject} allowed {e.until_ts === null ? "for this session" : `until ${formatClock(e.until_ts)}`}
            </span>
          ))}
        </p>
      )}
    </section>
  );
}
