// Finished sessions by day, each with its summary, corrections and deletion.
import { ChevronDown, ChevronRight, Trash2 } from "lucide-react";
import { useState } from "react";
import { formatClock } from "../format";
import { ConfirmDialog, Dot, ProjectSelect, errorText, projectInfo } from "../time/parts";
import { formatLength } from "../time/logic";
import { type SessionReport, focusApi } from "./api";
import { type SessionDay, dayText, lengthText, whenText } from "./logic";
import { type Choices, GoalList, InlineText } from "./parts";

interface Props {
  days: SessionDay[];
  choices: Choices;
  /** How many days back are shown. */
  range: number;
  onOlder: () => void;
  run: (change: () => Promise<unknown>) => Promise<boolean>;
}

export function PastSessions({ days, choices, range, onOlder, run }: Props) {
  const [open, setOpen] = useState<number | null>(null);
  const [deleting, setDeleting] = useState<SessionReport | null>(null);
  const [deleteError, setDeleteError] = useState("");

  const remove = async () => {
    if (!deleting) return;
    const ok = await run(async () => {
      try {
        await focusApi.deleteSession(deleting.session.id);
      } catch (e) {
        setDeleteError(errorText(e));
        throw e;
      }
    });
    if (ok) {
      setDeleting(null);
      setDeleteError("");
    }
  };

  return (
    <section className="panel focus-past" aria-labelledby="past-title">
      <div className="panel-head">
        <h3 id="past-title">Past sessions</h3>
        <span className="focus-facts">
          <span>Last {range} days</span>
        </span>
      </div>
      {days.length === 0 ? (
        <p className="panel-empty">No finished sessions in this time. Each one appears here with its summary.</p>
      ) : (
        days.map((d) => (
          <div key={d.day} className="focus-day">
            <h4>
              <span>{dayText(d.day)}</span>
              <span className="focus-day-total num">{formatLength(d.focused_ms)} focused</span>
            </h4>
            <ul>
              {d.reports.map((r) => (
                <Row
                  key={r.session.id}
                  report={r}
                  choices={choices}
                  open={open === r.session.id}
                  onToggle={() => setOpen(open === r.session.id ? null : r.session.id)}
                  onDelete={() => setDeleting(r)}
                  run={run}
                />
              ))}
            </ul>
          </div>
        ))
      )}
      <button type="button" className="btn ghost small focus-older" onClick={onOlder}>
        Show older
      </button>
      {deleting && (
        <ConfirmDialog
          title="Delete session"
          confirmLabel="Delete"
          error={deleteError}
          onClose={() => {
            setDeleting(null);
            setDeleteError("");
          }}
          onConfirm={remove}
        >
          <p>
            Delete the session that started {whenText(deleting.session.started_ts)}? Its time entries stay.
          </p>
        </ConfirmDialog>
      )}
    </section>
  );
}

interface RowProps {
  report: SessionReport;
  choices: Choices;
  open: boolean;
  onToggle: () => void;
  onDelete: () => void;
  run: Props["run"];
}

function Row({ report, choices, open, onToggle, onDelete, run }: RowProps) {
  const { session: s, summary } = report;
  const project = projectInfo(choices.projects, s.project_id);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <li className="focus-session" data-open={open ? "true" : undefined}>
      <button type="button" className="focus-session-head" aria-expanded={open} onClick={onToggle}>
        <Chevron size={15} aria-hidden="true" />
        <span className="num focus-session-time">
          {formatClock(s.started_ts)} to {formatClock(s.ended_ts ?? s.started_ts)}
        </span>
        <span className="focus-session-what">
          <span className={s.intention ? "focus-name truncate" : "focus-name truncate muted"}>{s.intention || "No intention"}</span>
          {s.project_id !== null && (
            <span className="focus-session-project">
              <Dot color={project.color} />
              <span className="truncate">{project.name}</span>
            </span>
          )}
        </span>
        {s.status === "ended_early" && <span className="badge">Ended early</span>}
        {summary.goals_total > 0 && (
          <span className="focus-session-goals num">
            {summary.goals_done} of {summary.goals_total} goals
          </span>
        )}
        <span className="num focus-session-length">{formatLength(summary.focused_ms)}</span>
      </button>
      {open && <Detail report={report} choices={choices} onDelete={onDelete} run={run} />}
    </li>
  );
}

function Detail({ report, choices, onDelete, run }: Pick<RowProps, "report" | "choices" | "onDelete" | "run">) {
  const { session: s, summary, events } = report;
  const goal = (change: Parameters<typeof focusApi.sessionGoal>[1]) => run(() => focusApi.sessionGoal(s.id, change));
  const checkins = events.filter((e) => e.kind === "checkin" && e.note !== "asked");
  const figures: [string, string][] = [
    ["Planned", lengthText(summary.planned_ms)],
    ["Focused", formatLength(summary.focused_ms)],
    ["From start to end", formatLength(summary.elapsed_ms)],
    ["In project activity", formatLength(summary.in_project_ms)],
    ["Elsewhere", formatLength(summary.elsewhere_ms)],
    ["Away", formatLength(summary.away_ms)],
    ["Switches", String(summary.switches)],
    ["Blocked", String(summary.blocked)],
    ["Allowed", String(summary.allowed)],
    ["Breaks", summary.breaks ? `${summary.breaks}, ${formatLength(summary.break_ms)}` : "0"],
  ];
  // Without a project there is no activity that is "in" it.
  const shown = s.project_id === null ? figures.filter(([k]) => k !== "In project activity" && k !== "Elsewhere") : figures;
  return (
    <div className="focus-detail">
      <dl className="focus-figures">
        {shown.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      {checkins.length > 0 && (
        <p className="focus-facts">
          {checkins.map((e) => (
            <span key={e.id}>
              Check-in {formatClock(e.ts)}: {e.note === "on_track" ? "on track" : e.note === "sidetracked" ? "sidetracked" : "not now"}
            </span>
          ))}
        </p>
      )}
      <div className="field">
        <span>Intention</span>
        <InlineText
          label="Intention"
          placeholder="Add an intention"
          value={s.intention}
          onSave={(intention) => run(() => focusApi.editSession(s.id, { intention }))}
        />
      </div>
      <div className="field">
        <span>Project</span>
        <ProjectSelect
          projects={choices.projects}
          value={s.project_id}
          label="Project"
          onChange={(project_id) => run(() => focusApi.editSession(s.id, { project_id }))}
        />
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
      <button type="button" className="btn ghost small focus-delete" onClick={onDelete}>
        <Trash2 size={15} />
        <span>Delete session</span>
      </button>
    </div>
  );
}
