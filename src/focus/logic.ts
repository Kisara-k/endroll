// Pure logic of the Focus view: time texts, lengths, the form's draft, days and schedules.
import { dateToDay, dayToDate, formatClock, formatDayShort } from "../format";
import { formatLength } from "../time/logic";
import type { BlockList, FocusOptions, NewGoal, NewSession, Schedule, Session, SessionReport } from "./api";

const MIN = 60_000;
export const MAX_SESSION_MS = 600 * MIN;
export const MAX_GOALS = 20;
export const MAX_LINE = 200;
export const LENGTHS = [25, 50, 90];

/** "45", "45 min", "1h30", "1 h 30 min" or "1:30" in milliseconds; null outside 1 minute to 10 hours. */
export function parseLength(text: string): number | null {
  const t = text.trim().toLowerCase();
  const clock = /^(\d{1,2}):([0-5]\d)$/.exec(t);
  const units = /^(?:(\d{1,2})\s*h(?:ours?)?)?\s*(?:(\d{1,3})\s*(?:m|min|minutes?)?)?$/.exec(t);
  let minutes: number;
  if (clock) minutes = Number(clock[1]) * 60 + Number(clock[2]);
  else if (t && units) minutes = Number(units[1] ?? 0) * 60 + Number(units[2] ?? 0);
  else return null;
  const ms = minutes * MIN;
  return ms >= MIN && ms <= MAX_SESSION_MS ? ms : null;
}

/** Time left at `now`; null without an end or when finished. */
export function leftAt(s: Session, now: number): number | null {
  if (s.status === "paused") return s.paused_left_ms;
  return s.status === "running" && s.ends_ts !== null ? Math.max(0, s.ends_ts - now) : null;
}

/** Time without pauses at `now`. */
export function focusedAt(s: Session, now: number): number {
  if (s.status !== "running" || s.resumed_ts === null) return s.focused_ms;
  const until = s.ends_ts === null ? now : Math.min(now, s.ends_ts);
  return s.focused_ms + Math.max(0, until - s.resumed_ts);
}

/** Why the session stands, or "Running". */
export function stateText(s: Session, now: number): string {
  if (s.status === "running") return "Running";
  const since = s.paused_ts === null ? "" : ` since ${formatClock(s.paused_ts)}`;
  if (s.pause_kind === "away") return `Paused, you have been away${since}`;
  if (s.pause_kind === "break") {
    if (s.pause_until === null) return `On a break${since}`;
    return now < s.pause_until ? `On a break until ${formatClock(s.pause_until)}` : "The break is over";
  }
  return `Paused${since}`;
}

export type LengthChoice = "25" | "50" | "90" | "own" | "open";

/** What the start form and a planned session are made of. */
export interface Draft {
  length: LengthChoice;
  own: string;
  intention: string;
  goals: NewGoal[];
  projectId: number | null;
  todoId: number | null;
  listId: number | null;
  breaks: boolean;
  breakEvery: number;
  breakFor: number;
  checkins: boolean;
  checkinEvery: number;
}

const NO_OPTIONS: FocusOptions = { list_id: null, break_every_ms: null, break_ms: null, checkin_every_ms: null };

/** A draft from a session to start, or from the last settings; without any, 25 minutes. */
export function draftFrom(from: Partial<NewSession> | null): Draft {
  const planned = from?.planned_ms === undefined ? 25 * MIN : from.planned_ms;
  const options = from?.options ?? NO_OPTIONS;
  const minutes = planned === null ? null : planned / MIN;
  const preset = minutes !== null && LENGTHS.includes(minutes);
  return {
    length: minutes === null ? "open" : preset ? (String(minutes) as LengthChoice) : "own",
    own: minutes === null || preset ? "" : String(minutes),
    intention: from?.intention ?? "",
    goals: from?.goals ?? [],
    projectId: from?.project_id ?? null,
    todoId: from?.todo_id ?? null,
    listId: options.list_id,
    breaks: options.break_every_ms !== null,
    breakEvery: (options.break_every_ms ?? 50 * MIN) / MIN,
    breakFor: (options.break_ms ?? 10 * MIN) / MIN,
    checkins: options.checkin_every_ms !== null,
    checkinEvery: (options.checkin_every_ms ?? 60 * MIN) / MIN,
  };
}

/** The length of a draft: null for no end, undefined while the own value cannot be read. */
export function draftLength(d: Draft): number | null | undefined {
  if (d.length === "open") return null;
  if (d.length === "own") return parseLength(d.own) ?? undefined;
  return Number(d.length) * MIN;
}

export function sessionFrom(d: Draft): NewSession | null {
  const planned_ms = draftLength(d);
  if (planned_ms === undefined) return null;
  return {
    planned_ms,
    intention: d.intention.trim(),
    goals: d.goals,
    project_id: d.projectId,
    todo_id: d.todoId,
    options: {
      list_id: d.listId,
      break_every_ms: d.breaks ? d.breakEvery * MIN : null,
      break_ms: d.breaks ? d.breakFor * MIN : null,
      checkin_every_ms: d.checkins ? d.checkinEvery * MIN : null,
    },
    reference: null,
  };
}

export function listText(list: Pick<BlockList, "name" | "mode">): string {
  return `${list.mode === "block" ? "Blocks" : "Only allowed"}: ${list.name}`;
}

/** What "More" holds, so that nothing set there is out of sight while it is closed. */
export function extrasText(d: Draft, lists: BlockList[]): string[] {
  const list = lists.find((l) => l.id === d.listId);
  const out: string[] = [];
  if (d.goals.length) out.push(d.goals.length === 1 ? "1 goal" : `${d.goals.length} goals`);
  if (d.listId !== null) out.push(list ? listText(list) : "With a list");
  if (d.breaks) out.push(`Break every ${d.breakEvery} min`);
  if (d.checkins) out.push(`Check-in every ${d.checkinEvery} min`);
  return out;
}

export interface SessionDay {
  day: number;
  focused_ms: number;
  reports: SessionReport[];
}

/** Finished sessions by the local day they started on, newest first. */
export function groupByDay(reports: SessionReport[]): SessionDay[] {
  const days = new Map<number, SessionDay>();
  const finished = reports.filter((r) => r.session.ended_ts !== null);
  for (const r of finished.sort((a, b) => b.session.started_ts - a.session.started_ts)) {
    const day = dateToDay(new Date(r.session.started_ts));
    const group = days.get(day) ?? { day, focused_ms: 0, reports: [] };
    group.focused_ms += r.summary.focused_ms;
    group.reports.push(r);
    days.set(day, group);
  }
  return [...days.values()];
}

export const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** Bit 0 is Monday. */
export function weekdaysText(mask: number): string {
  if (mask === 127) return "Every day";
  if (mask === 31) return "Weekdays";
  if (mask === 96) return "Weekends";
  return WEEKDAYS.filter((_, i) => mask & (1 << i)).join(", ");
}

export const minuteText = (minute: number) =>
  `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;

export function minuteOf(hhmm: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm);
  return m && Number(m[1]) < 24 && Number(m[2]) < 60 ? Number(m[1]) * 60 + Number(m[2]) : null;
}

export const lengthText = (planned_ms: number | null) => (planned_ms === null ? "No end" : formatLength(planned_ms));

export function scheduleName(s: Pick<Schedule, "name" | "session">): string {
  return s.name || s.session.intention || "Focus";
}

export function scheduleDays(s: Pick<Schedule, "day" | "weekdays">, now = new Date()): string {
  if (s.weekdays !== null) return weekdaysText(s.weekdays);
  return s.day === null ? "" : dayText(s.day, now);
}

/** "Today", "Tomorrow", "Yesterday" or "Thu, Dec 31". */
export function dayText(day: number, now = new Date()): string {
  const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  return day === dateToDay(tomorrow) ? "Tomorrow" : formatDayShort(day, now);
}

/** "today 14:00" or "Thu, Dec 31 09:00", for the middle of a sentence. */
export function whenText(ts: number, now = new Date()): string {
  const day = dayText(dateToDay(new Date(ts)), now).replace(/^(Today|Tomorrow|Yesterday)$/, (w) => w.toLowerCase());
  return `${day} ${formatClock(ts)}`;
}

/** "YYYY-MM-DD" of a day number, for the date field. */
export const dayInput = (day: number) => {
  const d = dayToDate(day);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};
