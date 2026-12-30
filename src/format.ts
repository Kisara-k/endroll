import type { Shot } from "./api";

const pad = (n: number) => String(n).padStart(2, "0");

/** 09:02:15 in local time. */
export function formatTime(ts: number): string {
  const d = new Date(ts);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/** 09:02 in local time. */
export function formatClock(ts: number): string {
  const d = new Date(ts);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** A YYYYMMDD day number as a local date at midnight. */
export function dayToDate(day: number): Date {
  return new Date(Math.floor(day / 10000), (Math.floor(day / 100) % 100) - 1, day % 100);
}

export function dateToDay(d: Date): number {
  return d.getFullYear() * 10000 + (d.getMonth() + 1) * 100 + d.getDate();
}

/** "Today", "Yesterday" or "Thu, Dec 10". */
export function formatDayShort(day: number, now = new Date()): string {
  if (day === dateToDay(now)) return "Today";
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (day === dateToDay(yesterday)) return "Yesterday";
  return dayToDate(day).toLocaleDateString("en-US", {
    weekday: "short",
    month: "short",
    day: "numeric",
  });
}

/** "Thursday, December 10, 2026". */
export function formatDayLong(day: number): string {
  return dayToDate(day).toLocaleDateString("en-US", {
    weekday: "long",
    month: "long",
    day: "numeric",
    year: "numeric",
  });
}

/** "December 2026". */
export function formatMonth(day: number): string {
  return dayToDate(day).toLocaleDateString("en-US", { month: "long", year: "numeric" });
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value >= 100 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

/** "14 h 20 min", "35 min" or "less than a minute". */
export function formatDuration(ms: number): string {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return "less than a minute";
  const hours = Math.floor(minutes / 60);
  if (hours === 0) return `${minutes} min`;
  return `${hours} h ${pad(minutes % 60)} min`;
}

export const formatCount = (n: number) => n.toLocaleString("en-US");

const TRIGGER_LABELS: Record<string, string> = {
  click: "Click",
  drag: "Drag",
  scroll: "Scrolling",
  scroll_end: "Scroll end",
  typing_pause: "Typing pause",
  typing: "Typing",
  key: "Key press",
  action_key: "Action key",
  shortcut: "Shortcut",
  window: "Window change",
  periodic: "Periodic",
  resume: "Recording resumed",
  manual: "Taken by hand",
  watch: "Watched window",
};

export const triggerLabel = (trigger: string) => TRIGGER_LABELS[trigger] ?? trigger;

/** Name to show for a shot's application. */
export const appLabel = (shot: Pick<Shot, "app" | "app_name">) =>
  shot.app_name || shot.app || "Unknown application";

export interface AppCount {
  app: string;
  label: string;
  count: number;
}

/** Applications of a day, most captured first. */
export function countApps(shots: Shot[]): AppCount[] {
  const map = new Map<string, AppCount>();
  for (const s of shots) {
    const entry = map.get(s.app);
    if (entry) entry.count++;
    else map.set(s.app, { app: s.app, label: appLabel(s), count: 1 });
  }
  return [...map.values()].sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
}

export interface Filters {
  apps: ReadonlySet<string>;
  /** "HH:MM" or empty. */
  from: string;
  to: string;
  query: string;
  /** Only kept screenshots. */
  kept: boolean;
  /** Only pictures of this window; null for all. */
  window: number | null;
}

export const NO_FILTERS: Filters = { apps: new Set(), from: "", to: "", query: "", kept: false, window: null };

export const hasFilters = (f: Filters) =>
  f.apps.size > 0 || f.from !== "" || f.to !== "" || f.query.trim() !== "" || f.kept || f.window !== null;

function minutesOf(hhmm: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm);
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
}

export function applyFilters(shots: Shot[], f: Filters): Shot[] {
  if (!hasFilters(f)) return shots;
  const from = minutesOf(f.from);
  const to = minutesOf(f.to);
  const query = f.query.trim().toLowerCase();
  return shots.filter((s) => {
    if (f.apps.size > 0 && !f.apps.has(s.app)) return false;
    if (f.kept && !s.kept) return false;
    if (f.window !== null && s.window !== f.window) return false;
    if (from !== null || to !== null) {
      const d = new Date(s.ts);
      const minute = d.getHours() * 60 + d.getMinutes();
      if (from !== null && minute < from) return false;
      if (to !== null && minute > to) return false;
    }
    if (query && !s.title.toLowerCase().includes(query) && !appLabel(s).toLowerCase().includes(query))
      return false;
    return true;
  });
}

export type Row =
  | { kind: "hour"; hour: number; count: number }
  | { kind: "shots"; shots: Shot[]; start: number };

/** Lay shots out as hour headers followed by rows of `columns` thumbnails. */
export function buildRows(shots: Shot[], columns: number): Row[] {
  const rows: Row[] = [];
  const cols = Math.max(1, columns);
  let i = 0;
  while (i < shots.length) {
    const hour = new Date(shots[i].ts).getHours();
    let end = i;
    while (end < shots.length && new Date(shots[end].ts).getHours() === hour) end++;
    rows.push({ kind: "hour", hour, count: end - i });
    for (let j = i; j < end; j += cols) {
      rows.push({ kind: "shots", shots: shots.slice(j, Math.min(j + cols, end)), start: j });
    }
    i = end;
  }
  return rows;
}
