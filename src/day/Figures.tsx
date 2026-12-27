// The figures of a day or a range, and the focus time by hour of the day.
import { Images } from "lucide-react";
import type { Figures } from "../focus/api";
import { dateToDay, formatClock, formatDayShort } from "../format";
import type { Project } from "../time/api";
import { formatLength } from "../time/logic";
import { projectInfo } from "../time/parts";
import { chartMax, goalLength, hourSpan } from "./logic";
import "./day.css";

interface Props {
  figures: Figures;
  projects: Project[];
  onShowScreenshots?: (ts: number) => void;
  /** Name the day of the longest stretch, for a range of days. */
  withDay?: boolean;
}

export function FigureList({ figures: f, projects, onShowScreenshots, withDay }: Props) {
  const longest = f.longest;
  return (
    <dl className="figures">
      <div data-figure="longest">
        <dt>Longest stretch on one project</dt>
        <dd>
          {longest ? (
            <>
              <strong>{formatLength(longest.ms)}</strong>
              <span>
                {projectInfo(projects, longest.project_id).name}, {withDay && `${formatDayShort(dateToDay(new Date(longest.from_ts)))}, `}
                {formatClock(longest.from_ts)} to {formatClock(longest.to_ts)}
              </span>
              {onShowScreenshots && (
                <button type="button" className="btn ghost small" onClick={() => onShowScreenshots(longest.from_ts)}>
                  <Images size={14} />
                  <span>Screenshots</span>
                </button>
              )}
            </>
          ) : (
            <span className="muted">No activity in a project</span>
          )}
        </dd>
      </div>
      <div data-figure="switches">
        <dt>Application switches per hour</dt>
        <dd>{f.switches_per_hour === null ? <span className="muted">No activity</span> : <strong>{Math.round(f.switches_per_hour)}</strong>}</dd>
      </div>
      <div data-figure="sessions">
        <dt>Sessions</dt>
        <dd>
          <span>
            {f.sessions_completed} completed, {f.sessions_ended_early} ended early
          </span>
        </dd>
      </div>
      <div data-figure="planned">
        <dt>Planned and focused time</dt>
        <dd>
          {f.planned_ms > 0 ? (
            <span>
              {formatLength(f.planned_focused_ms)} focused of {formatLength(f.planned_ms)} planned
            </span>
          ) : (
            <span className="muted">No finished session with a length</span>
          )}
        </dd>
      </div>
    </dl>
  );
}

/** 24 bars, one per hour of the day: time without pauses in sessions. */
export function HourChart({ values }: { values: number[] }) {
  if (!values.some((v) => v > 0)) return <p className="panel-empty">No focus sessions, so there is no focus time to show.</p>;
  const max = chartMax(values);
  return (
    <figure className="hours">
      <div className="hours-scale" aria-hidden="true">
        <span>{goalLength(max)}</span>
        <span>{goalLength(max / 2)}</span>
        <span>0</span>
      </div>
      <div className="hours-plot" role="group" aria-label="Focus time by hour of the day">
        {values.map((v, hour) => {
          const text = `${hourSpan(hour)}: ${formatLength(v)}`;
          return (
            <span
              key={hour}
              className="hours-column"
              data-hour={hour}
              data-ms={v}
              data-tooltip={v > 0 ? text : undefined}
              tabIndex={v > 0 ? 0 : undefined}
              role={v > 0 ? "img" : undefined}
              aria-label={v > 0 ? text : undefined}
            >
              {v > 0 && <span style={{ height: `${(v / max) * 100}%` }} />}
            </span>
          );
        })}
      </div>
      <div className="hours-axis" aria-hidden="true">
        {[0, 3, 6, 9, 12, 15, 18, 21].map((h) => (
          <span key={h}>{String(h).padStart(2, "0")}</span>
        ))}
      </div>
    </figure>
  );
}
