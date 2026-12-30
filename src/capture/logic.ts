// Pure parts of screenshots of windows: selection, window and rule matching, size presets,
// filters by window and the sentences shown.
import type { Exported, Settings, Shot, Size, WatchRule, WindowInfo, WindowSize } from "../api";
import { dateToDay, formatCount, formatDayShort } from "../format";

export const sizeText = (s: Size) => `${s.width} x ${s.height}`;

export const sameSize = (a: Size, b: Size) => a.width === b.width && a.height === b.height;

/** What to say when a window did not take the size asked for; null when it did. */
export function refusal(name: string, asked: Size, got: Size): string | null {
  return sameSize(asked, got) ? null : `${name} is now ${sizeText(got)}. It does not allow ${sizeText(asked)}.`;
}

const images = (n: number) => `${formatCount(n)} ${n === 1 ? "image" : "images"}`;

export function exportText(done: Exported): string {
  const text = `Exported ${images(done.files)} to ${done.folder}.`;
  if (done.missing === 0) return text;
  return `${text} ${images(done.missing)} ${done.missing === 1 ? "was" : "were"} missing.`;
}

export const SOURCE_LABELS: Record<Shot["source"], string> = {
  monitor: "Whole screen",
  window: "Window",
  screen: "Cut out of the screen",
};

/** Open windows in an order that stays put while the front window changes. */
export function sortWindows(windows: WindowInfo[]): WindowInfo[] {
  return [...windows].sort((a, b) => a.app_name.localeCompare(b.app_name) || a.app.localeCompare(b.app) || a.hwnd - b.hwnd);
}

/** Rules are told apart as the recorder does it: by program and title text, case aside. */
export const ruleKey = (r: Pick<WatchRule, "app" | "title">) => `${r.app}\n${r.title.trim().toLowerCase()}`;

/** Whether a rule is about this window, on or off. */
export const coversWindow = (r: WatchRule, w: Pick<WindowInfo, "app" | "title">) =>
  r.app === w.app.toLowerCase() && w.title.toLowerCase().includes(r.title.toLowerCase());

/** The rule that watches this window: the first one that is on. */
export const watchingRule = (rules: WatchRule[], w: Pick<WindowInfo, "app" | "title">) =>
  rules.find((r) => r.on && coversWindow(r, w));

/**
 * The rules after the Watch switch of a window. On: a rule about it that was off comes back, or a
 * rule for its application is added. Off: every rule that watches it is switched off.
 */
export function watchWindow(rules: WatchRule[], w: Pick<WindowInfo, "app" | "title">, on: boolean): WatchRule[] {
  if (!on) return rules.map((r) => (r.on && coversWindow(r, w) ? { ...r, on: false } : r));
  if (watchingRule(rules, w)) return rules;
  const off = rules.find((r) => coversWindow(r, w));
  if (off) return rules.map((r) => (r === off ? { ...r, on: true } : r));
  return [...rules, { app: w.app.toLowerCase(), title: "", on: true, size: null, interval_ms: null }];
}

/** Change the rule with this key. Null when another rule already has the new program and title. */
export function changeRule(rules: WatchRule[], key: string, patch: Partial<WatchRule>): WatchRule[] | null {
  const at = rules.findIndex((r) => ruleKey(r) === key);
  if (at < 0) return rules;
  const next = { ...rules[at], ...patch };
  next.title = next.title.trim();
  if (rules.some((r, i) => i !== at && ruleKey(r) === ruleKey(next))) return null;
  return rules.map((r, i) => (i === at ? next : r));
}

export const removeRule = (rules: WatchRule[], key: string) => rules.filter((r) => ruleKey(r) !== key);

/** Times between two looks on offer, in milliseconds. */
export const INTERVALS = [10, 50, 100, 250, 500, 1000, 2000, 5000, 10_000, 30_000, 60_000];

export function intervalText(ms: number): string {
  if (ms >= 60_000 && ms % 60_000 === 0) return `${ms / 60_000} min`;
  return ms >= 1000 ? `${ms / 1000} s` : `${ms} ms`;
}

/** The shortest time at which a rule that is on is looked at; null when none is on. */
export function shortestInterval(settings: Pick<Settings, "watched_windows" | "watch_interval_ms">): number | null {
  const all = settings.watched_windows.filter((r) => r.on).map((r) => r.interval_ms ?? settings.watch_interval_ms);
  return all.length > 0 ? Math.min(...all) : null;
}

/** The preset with exactly this size, as its place in the list; empty when there is none. */
export function presetValue(sizes: WindowSize[], size: Size | null): string {
  if (!size) return "";
  const at = sizes.findIndex((s) => sameSize(s, size));
  return at < 0 ? "" : String(at);
}

export const presetLabel = (s: WindowSize) => (s.name ? `${s.name}, ${sizeText(s)}` : sizeText(s));

export function addSize(sizes: WindowSize[]): WindowSize[] {
  const names = new Set(sizes.map((s) => s.name));
  let name = "My size";
  for (let n = 2; names.has(name); n++) name = `My size ${n}`;
  return [...sizes, { name, width: 1600, height: 900 }];
}

export const changeSize = (sizes: WindowSize[], at: number, patch: Partial<WindowSize>) =>
  sizes.map((s, i) => (i === at ? { ...s, ...patch } : s));

export const removeSize = (sizes: WindowSize[], at: number) => sizes.filter((_, i) => i !== at);

/** A click on a check: in or out. */
export function toggleSelected(selection: ReadonlySet<number>, id: number): Set<number> {
  const next = new Set(selection);
  if (!next.delete(id)) next.add(id);
  return next;
}

/** A Shift click: everything from the anchor to here, in the order shown, joins the selection. */
export function selectRange(selection: ReadonlySet<number>, shown: number[], anchor: number | null, id: number): Set<number> {
  const to = shown.indexOf(id);
  const from = anchor === null ? -1 : shown.indexOf(anchor);
  if (to < 0 || from < 0) return new Set(selection).add(id);
  const next = new Set(selection);
  for (const each of shown.slice(Math.min(from, to), Math.max(from, to) + 1)) next.add(each);
  return next;
}

export interface WindowChoice {
  window: number;
  label: string;
}

/** The windows of one application on a day, each named by its latest title. Empty for one window. */
export function windowChoices(shots: Shot[], app: string): WindowChoice[] {
  const titles = new Map<number, string>();
  for (const s of shots) if (s.app === app && s.window !== 0) titles.set(s.window, s.title);
  if (titles.size < 2) return [];
  const used = new Map<string, number>();
  return [...titles].map(([window, title]) => {
    const base = title || "No window title";
    const n = (used.get(base) ?? 0) + 1;
    used.set(base, n);
    return { window, label: n === 1 ? base : `${base} (${n})` };
  });
}

/**
 * The settings the Windows page changes on its own. A dialog that saves a whole draft takes these
 * from the settings as they are now.
 */
export function keepWindowSettings(draft: Settings, now: Settings): Settings {
  return { ...draft, watched_windows: now.watched_windows, watch_interval_ms: now.watch_interval_ms, window_sizes: now.window_sizes, video: now.video };
}

/** The application and the time in the file name of a video, "2026-12-30 14-05-09 App.mp4". */
export function videoName(name: string): { app: string; when: string } {
  const m = /^(\d{4})-(\d\d)-(\d\d) (\d\d)-(\d\d)-\d\d (.+)\.mp4$/.exec(name);
  if (!m) return { app: name, when: "" };
  const date = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  return { app: m[6], when: `${formatDayShort(dateToDay(date))}, ${m[4]}:${m[5]}` };
}

/** "0:05", "12:40" or "1:02:05". */
export function clockText(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const two = (n: number) => String(n).padStart(2, "0");
  const minutes = Math.floor(s / 60) % 60;
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(minutes)}:${two(s % 60)}` : `${minutes}:${two(s % 60)}`;
}
