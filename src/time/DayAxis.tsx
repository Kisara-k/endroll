import { type KeyboardEvent, useState } from "react";
import { formatClock } from "../format";
import { Tooltip } from "../ui";
import { type Range, type Tick, formatLength, hourTicks, place } from "./logic";

/** One block on a lane of the axis: an activity period or an entry. */
export interface Segment {
  kind: "span" | "entry";
  id: number;
  start: number;
  /** For a running entry, the time the data was loaded. */
  end: number;
  running?: boolean;
  color: string;
  /** Application of a period; project of an entry. */
  name: string;
  /** Window title of a period; description of an entry. */
  detail: string;
}

export interface Selection {
  kind: "span" | "entry";
  id: number;
}

export function segmentTimes(s: Segment): string {
  return s.running ? `since ${formatClock(s.start)}` : `${formatClock(s.start)} to ${formatClock(s.end)}`;
}

interface LaneProps {
  /** Short name beside the lane. */
  name: string;
  /** Hook for scripts: "activity", "entries" or "agents". */
  lane: string;
  label: string;
  segments: Segment[];
  axis: Range;
  ticks: Tick[];
  selected: Selection | null;
  onSelect: (s: Selection | null) => void;
}

function Lane({ name, lane, label, segments, axis, ticks, selected, onSelect }: LaneProps) {
  // One tab stop per lane; the arrow keys move between its blocks.
  const [current, setCurrent] = useState<number | null>(null);
  const placed = segments.flatMap((s) => {
    const at = place(s.start, s.end, axis);
    return at ? [{ s, at }] : [];
  });
  const tabStop = placed.some((p) => p.s.id === current) ? current : (placed[0]?.s.id ?? null);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const from = (e.target as HTMLElement).closest<HTMLElement>(".seg");
    if (!from) return;
    const all = [...e.currentTarget.querySelectorAll<HTMLElement>(".seg")];
    const index = all.indexOf(from);
    const next =
      e.key === "ArrowRight" ? all[index + 1]
      : e.key === "ArrowLeft" ? all[index - 1]
      : e.key === "Home" ? all[0]
      : e.key === "End" ? all[all.length - 1]
      : undefined;
    if (e.key.startsWith("Arrow") || e.key === "Home" || e.key === "End") e.preventDefault();
    next?.focus();
  };

  return (
    <div className="axis-row">
      <span className="lane-name">{name}</span>
      <div
        className="axis-track lane"
        role="group"
        aria-label={label}
        data-lane={lane}
        onKeyDown={onKeyDown}
        onFocus={(e) => {
          const id = (e.target as HTMLElement).dataset.id;
          if (id) setCurrent(Number(id));
        }}
      >
        {ticks.map((t) => (
          <i key={t.ts} className="grid-line" style={{ left: `${t.at}%` }} />
        ))}
        {placed.map(({ s, at }) => {
          const isSelected = selected?.kind === s.kind && selected.id === s.id;
          const times = segmentTimes(s);
          const length = formatLength(s.end - s.start);
          return (
            <Tooltip
              key={s.id}
              label={
                <span className="seg-tip">
                  <strong>{s.name}</strong>
                  {s.detail && <span>{s.detail}</span>}
                  <span className="seg-tip-time">
                    {times}, {length}
                  </span>
                </span>
              }
            >
              <button
                type="button"
                className="seg"
                data-kind={s.kind}
                data-id={s.id}
                data-running={s.running ? "true" : undefined}
                aria-label={`${s.name}${s.detail ? `, ${s.detail}` : ""}, ${times}, ${length}`}
                aria-pressed={isSelected}
                tabIndex={s.id === tabStop ? 0 : -1}
                style={{ left: `${at.left}%`, width: `${at.width}%`, background: s.color }}
                onClick={() => onSelect(isSelected ? null : { kind: s.kind, id: s.id })}
              />
            </Tooltip>
          );
        })}
      </div>
    </div>
  );
}

interface Props {
  axis: Range;
  /** Activity periods. */
  activity: Segment[];
  /** The user's entries. */
  entries: Segment[];
  /** Entries of agents; the lane is left out when there are none. */
  agents: Segment[];
  /** Position of the present moment, when the axis shows today. */
  now: number | null;
  selected: Selection | null;
  onSelect: (s: Selection | null) => void;
}

/** The day on one horizontal time axis: hour marks, activity, the user's entries, agents' entries. */
export function DayAxis({ axis, activity, entries, agents, now, selected, onSelect }: Props) {
  const ticks = hourTicks(axis);
  const nowAt = now !== null && now > axis.from && now < axis.to ? ((now - axis.from) / (axis.to - axis.from)) * 100 : null;
  const lanes: Omit<LaneProps, "axis" | "ticks" | "selected" | "onSelect">[] = [
    { name: "Activity", lane: "activity", label: "Activity periods", segments: activity },
    { name: "Entries", lane: "entries", label: "Your entries", segments: entries },
  ];
  if (agents.length > 0) lanes.push({ name: "Agents", lane: "agents", label: "Entries of agents", segments: agents });

  return (
    <div className="axis" data-from={axis.from} data-to={axis.to}>
      <div className="axis-row axis-ticks" aria-hidden="true">
        <span className="lane-name" />
        <div className="axis-track">
          {ticks.map((t) => (
            <span
              key={t.ts}
              className={t.at <= 0.01 ? "tick tick-first" : t.at >= 99.99 ? "tick tick-last" : "tick"}
              style={{ left: `${t.at}%` }}
            >
              {t.label}
            </span>
          ))}
        </div>
      </div>
      {lanes.map((l) => (
        <Lane key={l.lane} {...l} axis={axis} ticks={ticks} selected={selected} onSelect={onSelect} />
      ))}
      {nowAt !== null && (
        <div className="axis-row axis-now" aria-hidden="true">
          <span className="lane-name" />
          <div className="axis-track">
            <i className="now-line" style={{ left: `${nowAt}%` }} />
          </div>
        </div>
      )}
    </div>
  );
}
