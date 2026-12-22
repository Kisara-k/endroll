// Pure logic of the Time, Reports and Projects views: durations, local days and ranges, the
// layout of the day axis and colors. No React and no backend calls, so everything is unit tested.
import { dateToDay, dayToDate, formatDuration } from "../format";
import { EXCLUDED_APP, type RangeTotals } from "./api";

const pad = (n: number) => String(n).padStart(2, "0");
const HOUR = 3_600_000;

/** "1 h 05 min", "12 min", seconds below a minute ("40 s"), and "0 min" for nothing. */
export function formatLength(ms: number): string {
  if (ms < 1000) return "0 min";
  if (ms < 60_000) return `${Math.floor(ms / 1000)} s`;
  return formatDuration(ms);
}

/** A running timer: "0:04:09", "12:30:00". */
export function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(total / 3600)}:${pad(Math.floor(total / 60) % 60)}:${pad(total % 60)}`;
}

/** A range of time, `[from, to)` in Unix milliseconds. */
export interface Range {
  from: number;
  to: number;
}

/** The local day `day` (YYYYMMDD) from midnight to the next midnight. */
export function dayRange(day: number): Range {
  const start = dayToDate(day);
  const end = new Date(start.getFullYear(), start.getMonth(), start.getDate() + 1);
  return { from: start.getTime(), to: end.getTime() };
}

/** The day `delta` days after `day`. */
export function shiftDay(day: number, delta: number): number {
  const d = dayToDate(day);
  return dateToDay(new Date(d.getFullYear(), d.getMonth(), d.getDate() + delta));
}

/** Every local day that `[from, to)` touches, oldest first. */
export function daysIn(range: Range): number[] {
  const days: number[] = [];
  if (range.to <= range.from) return days;
  const last = dateToDay(new Date(range.to - 1));
  for (let day = dateToDay(new Date(range.from)); day <= last; day = shiftDay(day, 1)) days.push(day);
  return days;
}

/** The counted figures of every day of `range`, oldest first; zeros for the days the backend left out. */
export function dayFigures(range: Range, counted: RangeTotals["days"]): RangeTotals["days"] {
  const byDay = new Map(counted.map((d) => [d.day, d]));
  return daysIn(range).map((day) => byDay.get(day) ?? { day, active_ms: 0, user_ms: 0, agent_ms: 0, entered_ms: 0 });
}

/** The part of `[start, end)` inside `range`, in milliseconds. */
export function clippedMs(start: number, end: number, range: Range): number {
  return Math.max(0, Math.min(end, range.to) - Math.max(start, range.from));
}

// Range presets of the Reports view.

export type PresetId = "today" | "yesterday" | "this_week" | "last_7_days" | "this_month";

export const PRESETS: { id: PresetId; label: string }[] = [
  { id: "today", label: "Today" },
  { id: "yesterday", label: "Yesterday" },
  { id: "this_week", label: "This week" },
  { id: "last_7_days", label: "Last 7 days" },
  { id: "this_month", label: "This month" },
];

/** A preset as a range of whole local days that ends with today (yesterday for "Yesterday"). Weeks start on Monday. */
export function presetRange(id: PresetId, now = new Date()): Range {
  const day = (offset: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset).getTime();
  const tomorrow = day(1);
  switch (id) {
    case "today":
      return { from: day(0), to: tomorrow };
    case "yesterday":
      return { from: day(-1), to: day(0) };
    case "this_week":
      return { from: day(-((now.getDay() + 6) % 7)), to: tomorrow };
    case "last_7_days":
      return { from: day(-6), to: tomorrow };
    case "this_month":
      return { from: new Date(now.getFullYear(), now.getMonth(), 1).getTime(), to: tomorrow };
  }
}

/** "2026-12-10" for a date input. */
export function dateInputValue(ts: number): string {
  const d = new Date(ts);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function parseDateInput(value: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!m) return null;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  return d.getMonth() === Number(m[2]) - 1 ? d : null;
}

/** The range from the day `from` up to and including the day `to` (both "YYYY-MM-DD"); `null` when a date is missing or they are in the wrong order. */
export function customRange(from: string, to: string): Range | null {
  const a = parseDateInput(from);
  const b = parseDateInput(to);
  if (!a || !b || b < a) return null;
  return { from: a.getTime(), to: new Date(b.getFullYear(), b.getMonth(), b.getDate() + 1).getTime() };
}

/** "Dec 10" or "Dec 7 to Dec 10, 2026" for a range of whole days. */
export function formatRange(range: Range): string {
  const first = new Date(range.from);
  const last = new Date(range.to - 1);
  const short = (d: Date) => d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  const long = (d: Date) => d.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
  if (dateToDay(first) === dateToDay(last)) return long(first);
  return first.getFullYear() === last.getFullYear() ? `${short(first)} to ${long(last)}` : `${long(first)} to ${long(last)}`;
}

/** "09:05" for a time input. */
export function timeInputValue(ts: number): string {
  const d = new Date(ts);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** The time "HH:MM" on the local date of `base`; `null` when the text is not a time. */
export function withTime(base: number, hhmm: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm);
  if (!m || Number(m[1]) > 23 || Number(m[2]) > 59) return null;
  const d = new Date(base);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate(), Number(m[1]), Number(m[2])).getTime();
}

// The day axis.

function floorHour(ts: number): number {
  const d = new Date(ts);
  d.setMinutes(0, 0, 0);
  return d.getTime();
}

function ceilHour(ts: number): number {
  const floor = floorHour(ts);
  return floor === ts ? ts : floor + HOUR;
}

/**
 * The stretch of `day` the axis shows: from the first to the last item, rounded outwards to
 * whole hours, at least `minHours` long and never outside the day. A day without items shows
 * 09:00 onwards.
 */
export function axisRange(items: { start: number; end: number }[], day: Range, minHours = 8): Range {
  const min = Math.min(minHours * HOUR, day.to - day.from);
  let from: number;
  let to: number;
  const inDay = items.filter((i) => i.end > day.from && i.start < day.to);
  if (inDay.length === 0) {
    from = Math.min(day.from + 9 * HOUR, day.to - min);
    to = from + min;
  } else {
    from = Math.max(day.from, floorHour(Math.min(...inDay.map((i) => i.start))));
    to = Math.min(day.to, ceilHour(Math.max(...inDay.map((i) => i.end))));
  }
  if (to - from < min) to = Math.min(day.to, from + min);
  if (to - from < min) from = Math.max(day.from, to - min);
  return { from, to };
}

export interface Tick {
  ts: number;
  /** Position on the axis, 0 to 100. */
  at: number;
  /** "09:00". */
  label: string;
}

/** Hour marks of the axis, thinned to every 2nd, 3rd, 4th or 6th hour so that at most `max` remain. */
export function hourTicks(axis: Range, max = 12): Tick[] {
  const hours = Math.round((axis.to - axis.from) / HOUR);
  const step = [1, 2, 3, 4, 6, 12].find((s) => Math.floor(hours / s) + 1 <= max) ?? 12;
  const ticks: Tick[] = [];
  for (let ts = ceilHour(axis.from); ts <= axis.to; ts += HOUR) {
    const d = new Date(ts);
    // Marks sit on round hours of the clock, whatever hour the axis starts at.
    if (d.getHours() % step !== 0) continue;
    const label = ts === axis.to && d.getHours() === 0 ? "24:00" : `${pad(d.getHours())}:00`;
    ticks.push({ ts, at: ((ts - axis.from) / (axis.to - axis.from)) * 100, label });
  }
  return ticks;
}

export interface Placement {
  /** Left edge, 0 to 100. */
  left: number;
  /** Width, 0 to 100. */
  width: number;
}

/** Where `[start, end)` sits on the axis, clipped to it; `null` when it is entirely outside. */
export function place(start: number, end: number, axis: Range): Placement | null {
  if (start >= axis.to || end < axis.from || (end === axis.from && start < axis.from)) return null;
  const a = Math.max(start, axis.from);
  const b = Math.min(end, axis.to);
  const length = axis.to - axis.from;
  return { left: ((a - axis.from) / length) * 100, width: (Math.max(0, b - a) / length) * 100 };
}

// Colors.

/** Fixed colors a project can have; the same list as `end_time::PALETTE`. */
export const PALETTE = [
  "#4f8cff", "#34c38f", "#f1b44c", "#f46a6a", "#a78bfa",
  "#22b8cf", "#f783ac", "#94d82d", "#ff922b", "#868e96",
];

/** Color of time without a project. */
export const NO_PROJECT_COLOR = "#7c8480";

function hash(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

/** A color for an application that stays the same for the same executable name. */
export function appColor(app: string): string {
  if (app === EXCLUDED_APP || app === "") return "#5d6360";
  const h = hash(app.toLowerCase());
  // 24 hues, two lightness steps: distinct enough side by side, calm on the dark ground.
  const hue = (h % 24) * 15;
  const light = (h >>> 8) % 2 === 0 ? 58 : 68;
  return `hsl(${hue} 42% ${light}%)`;
}

/** Share of `ms` in `max` as a bar width, 0 to 100; anything above zero stays visible. */
export function barShare(ms: number, max: number): number {
  if (ms <= 0 || max <= 0) return 0;
  return Math.max(1, Math.min(100, (ms / max) * 100));
}

/** Key of a suggestion, to remember the ones dismissed in this session. */
export const suggestionKey = (s: { start_ts: number; end_ts: number; project_id: number }) =>
  `${s.project_id}:${s.start_ts}:${s.end_ts}`;
