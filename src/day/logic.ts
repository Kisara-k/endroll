// Pure logic of the day review, the time goals and the hour chart.
import type { Figures, GoalProgress, SessionEvent, SessionStatus, TimeGoal } from "../focus/api";
import { formatLength } from "../time/logic";

const HOUR = 3_600_000;
const MIN = 60_000;

/** "2 h", "1 h 30 min", "45 min". */
export function goalLength(ms: number): string {
  const h = Math.floor(ms / HOUR);
  const m = Math.round((ms % HOUR) / MIN);
  return h === 0 ? `${m} min` : m === 0 ? `${h} h` : `${h} h ${m} min`;
}

export function goalRule(goal: Pick<TimeGoal, "direction" | "ms" | "per">): string {
  return `${goal.direction === "at_least" ? "At least" : "At most"} ${goalLength(goal.ms)} per ${goal.per}`;
}

/** What the progress says, as a fact. */
export function goalState(p: GoalProgress): string {
  const left = p.goal.ms - p.used_ms;
  if (p.goal.direction === "at_least") return p.reached ? "Reached" : `${formatLength(left)} to go`;
  if (!p.reached) return `${formatLength(left)} left`;
  return p.goal.block ? `Used up, kept away until the ${p.goal.per} ends` : "Used up";
}

/** The filled part of a goal's bar, 0 to 100. */
export const goalShare = (used: number, ms: number) => (ms > 0 ? Math.max(0, Math.min(100, (used / ms) * 100)) : 0);

/** Why a goal's time cannot be saved; "" when it can. */
export function goalTimeProblem(hours: number, minutes: number, per: TimeGoal["per"]): string {
  const ms = hours * HOUR + minutes * MIN;
  if (ms <= 0) return "Set a time above zero.";
  const max = per === "day" ? 24 : 168;
  return ms > max * HOUR ? `A ${per} has ${max} hours.` : "";
}

export const SESSION_STATUS: Record<SessionStatus, string> = {
  running: "Running",
  paused: "Paused",
  completed: "Completed",
  ended_early: "Ended early",
};

const ANSWERS: Record<string, string> = { on_track: "On track", sidetracked: "Sidetracked", not_now: "Not now" };

/** The answered check-ins of a session. The event's note is the answer, or `asked`. */
export const checkins = (events: SessionEvent[]) =>
  events
    .filter((e) => e.kind === "checkin" && e.note !== "asked")
    .map((e) => ({ id: e.id, ts: e.ts, answer: ANSWERS[e.note] ?? "No answer" }));

/** The breaks of a session: its pauses for a break, each up to the next resume. */
export const sessionBreaks = (events: SessionEvent[]) =>
  events.flatMap((e, i) =>
    e.kind === "paused" && e.note === "break"
      ? [{ id: e.id, ts: e.ts, end: events.slice(i).find((r) => r.kind === "resumed")?.ts ?? null }]
      : [],
  );

/** The top of the hour chart: the next quarter, half or full hour above the largest value. */
export function chartMax(values: number[]): number {
  const top = Math.max(0, ...values);
  return [15, 30, 60].map((m) => m * MIN).find((m) => top <= m) ?? Math.ceil(top / HOUR) * HOUR;
}

/** "09:00 to 10:00". */
export const hourSpan = (hour: number) => `${String(hour).padStart(2, "0")}:00 to ${String(hour + 1).padStart(2, "0")}:00`;

export const hasFigures = (f: Figures) =>
  f.longest !== null || f.sessions_completed > 0 || f.sessions_ended_early > 0 || f.switches_per_hour !== null || f.focus_by_hour.some((v) => v > 0);
