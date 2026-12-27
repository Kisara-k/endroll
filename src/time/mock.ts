// Sample time record for the browser preview (`pnpm dev`): two weeks of workdays with activity
// periods, projects, rules and entries, kept in memory. Only src/dev-mock.ts imports this, so it
// is never part of a production build. The real rules live in crates/time; this follows them
// closely enough for the screens to behave.
import { dateToDay } from "../format";
import type {
  ActivityGroup,
  ActivityTotal,
  DayProjectTotal,
  DayTotal,
  Entry,
  EntryPatch,
  EntryTotal,
  NewRule,
  Project,
  ProjectPatch,
  ProjectTime,
  RangeTotals,
  Rule,
  RulePatch,
  Span,
  ImportReport,
  Suggestion,
  Tag,
} from "./api";
import { EXCLUDED_APP, USER } from "./api";
import { PALETTE, type Range, clippedMs, dayRange, daysIn, shiftDay } from "./logic";
import { checkTag, sameTag } from "./tags";

const MIN = 60_000;
type RawSpan = Omit<Span, "project_id">;

const APPS: { app: string; name: string; titles: string[] }[] = [
  {
    app: "code.exe",
    name: "Visual Studio Code",
    titles: [
      "tracker.rs - endroll - Visual Studio Code",
      "TimeView.tsx - endroll - Visual Studio Code",
      "styles.css - endroll - Visual Studio Code",
    ],
  },
  {
    app: "chrome.exe",
    name: "Google Chrome",
    titles: [
      "Calling Rust from the Frontend | Tauri - Google Chrome",
      "Client website: staging - Google Chrome",
      "Inbox (3) - Mail - Google Chrome",
      "Write-Ahead Logging - SQLite - Google Chrome",
      "Lo-fi mix for a long afternoon - YouTube - Google Chrome",
    ],
  },
  { app: "windowsterminal.exe", name: "Windows Terminal", titles: ["PowerShell"] },
  { app: "slack.exe", name: "Slack", titles: ["general (Channel) - Workspace - Slack"] },
  { app: "winword.exe", name: "Word", titles: ["Client website proposal.docx - Word"] },
  { app: "excel.exe", name: "Excel", titles: ["Budget 2026.xlsx - Excel"] },
  { app: "explorer.exe", name: "Windows Explorer", titles: ["Downloads"] },
  { app: EXCLUDED_APP, name: "Excluded", titles: [""] },
];

/** A workday: [application, title, minutes]; application -1 is time away from the computer. */
const PLAN: [number, number, number][] = [
  [3, 0, 9], [1, 2, 14], [0, 0, 38], [2, 0, 6], [0, 0, 24], [1, 0, 11], [0, 1, 31],
  [-1, 0, 12],
  [1, 1, 26], [4, 0, 34], [1, 1, 9], [3, 0, 7],
  [-1, 0, 34], [1, 4, 14],
  [0, 1, 42], [2, 0, 5], [0, 2, 27], [1, 3, 13], [7, 0, 6], [0, 0, 35],
  [-1, 0, 9],
  [5, 0, 22], [1, 2, 10], [3, 0, 8], [0, 1, 44], [6, 0, 3], [0, 2, 18],
];

/** Website of each sample browser title, by its index. */
const CHROME_SITES = ["v2.tauri.app", "staging.client.example", "mail.google.com", "sqlite.org", "youtube.com"];
const VIDEO = 4;

const empty = new URLSearchParams(location.search).has("empty");
const startedAt = Date.now();
const today = dateToDay(new Date(startedAt));

let nextId = 1;
const spans: RawSpan[] = [];
let entries: Entry[] = [];
let projects: Project[] = [];
let rules: Rule[] = [];

/** Every tag the record knows, by key; tags stay when no entry carries them any more. */
const tagRegistry = new Map<string, { id: number; name: string }>();

/** Clean names as the record does (trimmed, once per case) and register the new ones. */
function applyTags(names: string[]): string[] {
  const out: string[] = [];
  for (const raw of names) {
    const checked = checkTag(raw);
    if (!checked.ok) throw new Error(checked.error);
    if (out.some((t) => sameTag(t, checked.name))) continue;
    const key = checked.name.toLowerCase();
    const known = tagRegistry.get(key) ?? { id: nextId++, name: checked.name };
    tagRegistry.set(key, known);
    out.push(known.name);
  }
  return out.sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase()));
}

function addEntry(
  start: number,
  end: number | null,
  project: number | null,
  description: string,
  owner = USER,
  tags: string[] = [],
) {
  if (start >= startedAt || (end !== null && end > startedAt)) return;
  entries.push({
    id: nextId++,
    session_id: null,
    todo_id: null,
    start_ts: start,
    end_ts: end,
    project_id: project,
    description,
    owner,
    created_by: owner === USER ? "viewer" : owner,
    created_ts: end ?? start,
    updated_ts: end ?? start,
    tags: applyTags(tags),
  });
}

function seed() {
  const created = startedAt - 40 * 24 * 60 * MIN;
  projects = [
    { id: 1, name: "Endroll", color: PALETTE[1], archived: false, created_ts: created, why: "Keeps my own record honest and private.", is_break: false },
    { id: 2, name: "Client website", color: PALETTE[0], archived: false, created_ts: created, why: "", is_break: false },
    { id: 3, name: "Admin", color: PALETTE[2], archived: false, created_ts: created, why: "", is_break: false },
    { id: 4, name: "Research", color: PALETTE[4], archived: false, created_ts: created, why: "", is_break: false },
    { id: 5, name: "Old migration", color: PALETTE[9], archived: true, created_ts: created, why: "", is_break: false },
    { id: 6, name: "Break", color: PALETTE[5], archived: false, created_ts: created, why: "", is_break: true },
  ];
  rules = [
    { id: 1, project_id: 2, field: "title", pattern: "client website", priority: 0, enabled: true },
    { id: 2, project_id: 1, field: "app", pattern: "code", priority: 10, enabled: true },
    { id: 3, project_id: 1, field: "app", pattern: "terminal", priority: 10, enabled: true },
    { id: 4, project_id: 3, field: "app", pattern: "slack", priority: 20, enabled: true },
    { id: 5, project_id: 3, field: "title", pattern: "inbox", priority: 20, enabled: true },
    { id: 6, project_id: 4, field: "title", pattern: "sqlite", priority: 30, enabled: false },
    { id: 7, project_id: 6, field: "site", pattern: "youtube.com", priority: 5, enabled: true },
  ];
  nextId = 10;

  for (let offset = 13; offset >= 0; offset--) {
    const day = shiftDay(today, -offset);
    const midnight = dayRange(day).from;
    const weekday = new Date(midnight).getDay();
    if (offset > 0 && (weekday === 0 || weekday === 6)) continue;
    let start = midnight + (8 * 60 + 40 - (offset % 3) * 12) * MIN;
    // Today starts early enough that the preview has a few hours to show, whatever the time.
    if (offset === 0) start = Math.min(start, Math.max(midnight + 5 * MIN, startedAt - 4 * 60 * MIN));
    let t = start;
    PLAN.forEach(([app, title, minutes], i) => {
      const length = Math.round(minutes * (0.8 + ((i * 7 + offset * 13) % 5) * 0.1)) * MIN;
      if (app >= 0 && t < startedAt) {
        const a = APPS[app];
        spans.push({
          id: nextId++,
          site: a.app === "chrome.exe" ? CHROME_SITES[title] : "",
          // A video or a call followed without touching anything.
          passive: (a.app === "chrome.exe" && title === VIDEO) || (a.app === "slack.exe" && minutes === 7),
          start_ts: t,
          end_ts: Math.min(t + length, startedAt),
          app: a.app,
          app_name: a.name,
          title: a.titles[title],
        });
      }
      t += length;
    });

    const at = (minutes: number) => start + minutes * MIN;
    addEntry(at(0), at(22), 3, "Mail and messages", USER, ["Admin work"]);
    // Today this stretch is left without an entry, so the activity suggests one.
    if (offset > 0) addEntry(at(23), at(140 + (offset % 4) * 6), 1, "Activity tracker", USER, ["Deep work"]);
    addEntry(at(157), at(233), 2, "Staging review and proposal", USER, ["Client", "Review"]);
    if (offset > 0) addEntry(at(281), at(397 - (offset % 3) * 15), 1, "Time view", USER, ["Deep work", "A tag with a long name for testing"]);
    if (offset % 2 === 0) addEntry(at(300), at(338), 1, "Refactor report queries", "claude");
    if (offset === 4) addEntry(at(410), at(450), null, "Budget numbers");
  }

  // The user's running timer, and an agent that logged its own finished work a moment ago.
  const first = spans.find((s) => s.start_ts >= dayRange(today).from);
  const timerStart = Math.max(startedAt - 47 * MIN, (first?.start_ts ?? startedAt) + MIN);
  if (timerStart < startedAt) addEntry(timerStart, null, 1, "Time view", USER, ["Deep work"]);
  if (!entries.some((e) => e.owner !== USER && e.start_ts >= dayRange(today).from)) {
    addEntry(startedAt - 95 * MIN, startedAt - 61 * MIN, 1, "Refactor report queries", "claude");
  }
}
if (!empty) seed();

function matchProject(span: RawSpan): number | null {
  if (span.app === EXCLUDED_APP) return null;
  const candidates = rules
    .filter((r) => r.enabled && r.pattern !== "")
    .filter((r) => {
      const pattern = r.pattern.toLowerCase();
      if (r.field === "site") return span.site === pattern || span.site.endsWith(`.${pattern}`);
      return r.field === "app"
        ? span.app.includes(pattern) || span.app_name.toLowerCase().includes(pattern)
        : span.title.toLowerCase().includes(pattern);
    })
    .sort((a, b) => a.priority - b.priority || a.id - b.id);
  return candidates[0]?.project_id ?? null;
}

const spansIn = (r: Range) => spans.filter((s) => s.end_ts > r.from && s.start_ts < r.to);
const endOf = (e: Entry) => e.end_ts ?? Date.now();
const entriesIn = (r: Range, tag?: string | null) =>
  entries
    .filter((e) => endOf(e) > r.from && e.start_ts < r.to)
    .filter((e) => !tag || e.tags.some((t) => sameTag(t, tag)))
    .sort((a, b) => a.start_ts - b.start_ts);

function activitySummary(r: Range, by: ActivityGroup): ActivityTotal[] {
  const totals = new Map<string, ActivityTotal>();
  for (const s of spansIn(r)) {
    const ms = clippedMs(s.start_ts, s.end_ts, r);
    let total: ActivityTotal;
    if (by === "site") {
      if (!s.site) continue;
      total = { key: s.site, label: s.site, app: s.app, app_name: s.app_name, project_id: null, ms: 0 };
    } else if (by === "app") {
      total = { key: s.app, label: s.app_name || s.app, app: s.app, app_name: s.app_name, project_id: null, ms: 0 };
    } else if (by === "title") {
      total = {
        key: `${s.app}\t${s.title}`,
        label: s.title || s.app_name,
        app: s.app,
        app_name: s.app_name,
        project_id: null,
        ms: 0,
      };
    } else {
      const id = matchProject(s);
      const name = projects.find((p) => p.id === id)?.name ?? "No project";
      total = { key: id === null ? "" : String(id), label: name, app: "", app_name: "", project_id: id, ms: 0 };
    }
    const known = totals.get(total.key) ?? total;
    known.ms += ms;
    totals.set(total.key, known);
  }
  return [...totals.values()].filter((t) => t.ms > 0).sort((a, b) => b.ms - a.ms);
}

function entrySummary(r: Range, tag?: string | null): EntryTotal[] {
  const totals = new Map<string, EntryTotal>();
  for (const e of entriesIn(r, tag)) {
    const key = `${e.owner}\t${e.project_id}`;
    const total = totals.get(key) ?? { project_id: e.project_id, owner: e.owner, ms: 0, count: 0 };
    total.ms += clippedMs(e.start_ts, endOf(e), r);
    total.count++;
    totals.set(key, total);
  }
  return [...totals.values()].sort((a, b) => b.ms - a.ms);
}

function entrySummaryByDay(r: Range, tag?: string | null): DayProjectTotal[] {
  const out: DayProjectTotal[] = [];
  for (const day of daysIn(r)) {
    const d = dayRange(day);
    const part = { from: Math.max(d.from, r.from), to: Math.min(d.to, r.to) };
    for (const t of entrySummary(part, tag)) {
      if (t.ms > 0) out.push({ day, project_id: t.project_id, owner: t.owner, ms: t.ms });
    }
  }
  return out;
}

function dailyTotals(r: Range, tag?: string | null): DayTotal[] {
  const out: DayTotal[] = [];
  for (const day of daysIn(r)) {
    const d = dayRange(day);
    const part = { from: Math.max(d.from, r.from), to: Math.min(d.to, r.to) };
    const sum = (list: Entry[]) => list.reduce((n, e) => n + clippedMs(e.start_ts, endOf(e), part), 0);
    const inDay = entriesIn(part, tag);
    const recorded = spansIn(part).map((s) => ({
      s,
      ms: clippedMs(s.start_ts, s.end_ts, part),
      pause: projects.find((p) => p.id === matchProject(s))?.is_break === true,
    }));
    const add = (list: typeof recorded) => list.reduce((n, x) => n + x.ms, 0);
    const total: DayTotal = {
      day,
      active_ms: add(recorded.filter((x) => !x.pause)),
      break_ms: add(recorded.filter((x) => x.pause)),
      passive_ms: add(recorded.filter((x) => x.s.passive && !x.pause)),
      user_ms: sum(inDay.filter((e) => e.owner === USER)),
      agent_ms: sum(inDay.filter((e) => e.owner !== USER)),
    };
    if (total.active_ms + total.break_ms! + total.user_ms + total.agent_ms > 0) out.push(total);
  }
  return out;
}

function rangeTotals(r: Range, tag?: string | null): RangeTotals {
  const out: RangeTotals = { break_ms: 0, passive_ms: 0, active_ms: 0, user_ms: 0, agent_ms: 0, entered_ms: 0, owners: [], days: [] };
  for (const t of entrySummary(r, tag)) {
    const owner = out.owners.find((o) => o.owner === t.owner);
    if (owner) {
      owner.ms += t.ms;
      owner.count += t.count;
    } else out.owners.push({ owner: t.owner, ms: t.ms, count: t.count });
    if (t.owner === USER) out.entered_ms += t.ms;
  }
  out.owners.sort((a, b) => b.ms - a.ms);
  const byDay = entrySummaryByDay(r, tag).filter((t) => t.owner === USER);
  for (const d of dailyTotals(r, tag)) {
    out.active_ms += d.active_ms;
    out.break_ms! += d.break_ms ?? 0;
    out.passive_ms! += d.passive_ms ?? 0;
    out.user_ms += d.user_ms;
    out.agent_ms += d.agent_ms;
    out.days.push({ ...d, entered_ms: byDay.filter((t) => t.day === d.day).reduce((n, t) => n + t.ms, 0) });
  }
  return out;
}

function suggestions(r: Range): Suggestion[] {
  const gap = 5 * MIN;
  const runs: { from: number; to: number; project: number }[] = [];
  const matched = spansIn(r)
    .map((s) => ({ s, project: matchProject(s) }))
    .filter((m): m is { s: RawSpan; project: number } => m.project !== null)
    .sort((a, b) => a.s.start_ts - b.s.start_ts);
  for (const project of new Set(matched.map((m) => m.project))) {
    let run: { from: number; to: number; project: number } | null = null;
    for (const { s } of matched.filter((m) => m.project === project)) {
      if (run && s.start_ts - run.to <= gap) run.to = Math.max(run.to, s.end_ts);
      else runs.push((run = { from: s.start_ts, to: s.end_ts, project }));
    }
  }
  const covered = entriesIn(r).filter((e) => e.owner === USER);
  const out: Suggestion[] = [];
  for (const run of runs) {
    let pieces: Range[] = [{ from: Math.max(run.from, r.from), to: Math.min(run.to, r.to) }];
    for (const e of covered) {
      pieces = pieces.flatMap((p) =>
        [
          { from: p.from, to: Math.min(p.to, e.start_ts) },
          { from: Math.max(p.from, endOf(e)), to: p.to },
        ].filter((x) => x.to > x.from),
      );
    }
    for (const piece of pieces) {
      const inside = matched.filter((m) => m.project === run.project && clippedMs(m.s.start_ts, m.s.end_ts, piece) > 0);
      const active = inside.reduce((n, m) => n + clippedMs(m.s.start_ts, m.s.end_ts, piece), 0);
      if (active < 5 * MIN) continue;
      const perApp = new Map<string, number>();
      for (const m of inside) perApp.set(m.s.app, (perApp.get(m.s.app) ?? 0) + clippedMs(m.s.start_ts, m.s.end_ts, piece));
      out.push({
        start_ts: Math.max(piece.from, Math.min(...inside.map((m) => m.s.start_ts))),
        end_ts: Math.min(piece.to, Math.max(...inside.map((m) => m.s.end_ts))),
        project_id: run.project,
        active_ms: active,
        apps: [...perApp.entries()].sort((a, b) => b[1] - a[1]).map(([app]) => app),
      });
    }
  }
  return out.sort((a, b) => a.start_ts - b.start_ts);
}

function requireProject(id: number | null | undefined) {
  if (id != null && !projects.some((p) => p.id === id)) throw new Error("The project does not exist.");
}

function find<T extends { id: number }>(list: T[], id: number): T {
  const item = list.find((x) => x.id === id);
  if (!item) throw new Error("This item no longer exists.");
  return item;
}

function cleanName(name: string, except?: number): string {
  const clean = name.trim();
  if (!clean) throw new Error("A project needs a name.");
  if (projects.some((p) => p.id !== except && p.name.toLowerCase() === clean.toLowerCase()))
    throw new Error(`A project named "${clean}" already exists.`);
  return clean;
}

const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

function tagList(): Tag[] {
  return [...tagRegistry.values()]
    .map((t) => ({ ...t, entries: entries.filter((e) => e.tags.some((x) => sameTag(x, t.name))).length }))
    .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
}

/**
 * What the recorder does when the person discards time away: the user's running entry ends at
 * `from` and a like one starts at `to`. `false` when no entry runs or it started after `from`.
 */
export function mockCutRunning(from: number, to: number): boolean {
  const running = entries.find((e) => e.owner === USER && e.end_ts === null);
  if (!running || running.start_ts > from) return false;
  running.end_ts = from;
  entries.push({ ...running, id: nextId++, start_ts: to, end_ts: null, created_by: "recorder", created_ts: to, updated_ts: to });
  return true;
}

/** The running entry of the user, for the sample away notice. */
export const mockRunningUserEntry = () => entries.find((e) => e.owner === USER && e.end_ts === null) ?? null;

const SAMPLE_IMPORT: ImportReport = {
  added: 12,
  skipped: 3,
  projects_created: 1,
  tags_created: 2,
  errors: ["Row 15: the end is before the start.", "Row 21: the start date is not a date."],
};

/** The sample answer to a `time_*` command; `undefined` for any other command. */
export function mockTime(command: string, args: Record<string, unknown> = {}): unknown {
  const range: Range = { from: args.from as number, to: args.to as number };
  const id = args.id as number;
  const now = Date.now();
  switch (command) {
    case "time_spans":
      return spansIn(range).map((s) => ({ ...s, project_id: matchProject(s) }));
    case "time_projects":
      return copy(projects.filter((p) => args.include_archived || !p.archived));
    case "time_project_create": {
      const project: Project = {
        id: nextId++,
        name: cleanName(args.name as string),
        why: "",
        is_break: false,
        color: (args.color as string | null) ?? PALETTE[projects.length % PALETTE.length],
        archived: false,
        created_ts: now,
      };
      projects.push(project);
      return copy(project);
    }
    case "time_project_update": {
      const project = find(projects, id);
      const patch = args.patch as ProjectPatch;
      if (patch.name !== undefined) project.name = cleanName(patch.name, id);
      if (patch.color !== undefined) project.color = patch.color;
      if (patch.archived !== undefined) project.archived = patch.archived;
      if (patch.why !== undefined) project.why = patch.why.trim();
      if (patch.is_break !== undefined) project.is_break = patch.is_break;
      return copy(project);
    }
    case "time_project_delete":
      if (!projects.some((p) => p.id === id)) return false;
      projects = projects.filter((p) => p.id !== id);
      rules = rules.filter((r) => r.project_id !== id);
      for (const e of entries) if (e.project_id === id) e.project_id = null;
      return true;
    case "time_entries":
      return copy(entriesIn(range, args.tag as string | null));
    case "time_timer_start": {
      requireProject(args.project_id as number | null);
      for (const e of entries) if (e.owner === USER && e.end_ts === null) e.end_ts = Math.max(now, e.start_ts);
      const entry: Entry = {
        id: nextId++,
        session_id: null,
        todo_id: null,
        start_ts: now,
        end_ts: null,
        project_id: (args.project_id as number | null) ?? null,
        description: (args.description as string).trim(),
        owner: USER,
        created_by: "viewer",
        created_ts: now,
        updated_ts: now,
        tags: applyTags((args.tags as string[] | undefined) ?? []),
      };
      entries.push(entry);
      return copy(entry);
    }
    case "time_entry_continue": {
      const from = find(entries, id);
      if (from.owner !== USER) throw new Error("Only your own entries can be continued");
      for (const e of entries) if (e.owner === USER && e.end_ts === null) e.end_ts = Math.max(now, e.start_ts);
      const entry: Entry = { ...from, id: nextId++, start_ts: now, end_ts: null, created_by: "viewer", created_ts: now, updated_ts: now, tags: [...from.tags] };
      entries.push(entry);
      return copy(entry);
    }
    case "time_tags":
      return tagList();
    case "time_tag_rename": {
      const old = [...tagRegistry.entries()].find(([, t]) => t.id === id);
      if (!old) throw new Error("This item no longer exists.");
      const checked = checkTag(args.name as string);
      if (!checked.ok) throw new Error(checked.error);
      const target = tagRegistry.get(checked.name.toLowerCase());
      if (target && target.id !== id) {
        // Onto an existing name: the two merge.
        tagRegistry.delete(old[0]);
        for (const e of entries) if (e.tags.some((t) => sameTag(t, old[1].name))) e.tags = applyTags([...e.tags.filter((t) => !sameTag(t, old[1].name)), target.name]);
        return tagList().find((t) => t.id === target.id);
      }
      tagRegistry.delete(old[0]);
      tagRegistry.set(checked.name.toLowerCase(), { id, name: checked.name });
      for (const e of entries) e.tags = e.tags.map((t) => (sameTag(t, old[1].name) ? checked.name : t)).sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase()));
      return tagList().find((t) => t.id === id);
    }
    case "time_tag_delete": {
      const old = [...tagRegistry.entries()].find(([, t]) => t.id === id);
      if (!old) return false;
      tagRegistry.delete(old[0]);
      for (const e of entries) e.tags = e.tags.filter((t) => !sameTag(t, old[1].name));
      return true;
    }
    case "time_export_csv": {
      if (!args.path) throw new Error("The file could not be created.");
      return entriesIn(range, args.tag as string | null).filter((e) => e.owner === USER && e.end_ts !== null).length;
    }
    case "time_import_csv":
      if (!args.path) throw new Error("The file could not be opened.");
      return copy(SAMPLE_IMPORT);
    case "time_timer_stop": {
      const running = entries.find((e) => e.owner === USER && e.end_ts === null);
      if (!running) return null;
      running.end_ts = Math.max(now, running.start_ts);
      running.updated_ts = now;
      return copy(running);
    }
    case "time_running":
      return copy(entries.filter((e) => e.end_ts === null));
    case "time_entry_add": {
      requireProject(args.project_id as number | null);
      if ((args.end_ts as number) < (args.start_ts as number)) throw new Error("An entry cannot end before it starts.");
      const entry: Entry = {
        id: nextId++,
        session_id: null,
        todo_id: null,
        start_ts: args.start_ts as number,
        end_ts: args.end_ts as number,
        project_id: (args.project_id as number | null) ?? null,
        description: (args.description as string).trim(),
        owner: USER,
        created_by: "viewer",
        created_ts: now,
        updated_ts: now,
        tags: applyTags((args.tags as string[] | undefined) ?? []),
      };
      entries.push(entry);
      return copy(entry);
    }
    case "time_entry_update": {
      const entry = find(entries, id);
      const patch = args.patch as EntryPatch;
      const next = { ...entry };
      if (patch.start_ts !== undefined) next.start_ts = patch.start_ts;
      if (patch.end_ts !== undefined) next.end_ts = patch.end_ts;
      if (patch.description !== undefined) next.description = patch.description.trim();
      if (patch.project_id !== undefined) {
        requireProject(patch.project_id);
        next.project_id = patch.project_id;
      }
      if (patch.tags !== undefined) next.tags = applyTags(patch.tags);
      if (next.end_ts !== null && next.end_ts < next.start_ts) throw new Error("An entry cannot end before it starts.");
      Object.assign(entry, next, { updated_ts: now });
      return copy(entry);
    }
    case "time_entry_delete":
      if (!entries.some((e) => e.id === id)) return false;
      entries = entries.filter((e) => e.id !== id);
      return true;
    case "time_rules":
      return copy([...rules].sort((a, b) => a.priority - b.priority || a.id - b.id));
    case "time_rule_create": {
      const draft = args.rule as NewRule;
      requireProject(draft.project_id);
      if (!draft.pattern.trim()) throw new Error("A rule needs text to look for.");
      const rule: Rule = { ...draft, pattern: draft.pattern.trim(), id: nextId++ };
      rules.push(rule);
      return copy(rule);
    }
    case "time_rule_update": {
      const rule = find(rules, id);
      const patch = args.patch as RulePatch;
      if (patch.pattern !== undefined && !patch.pattern.trim()) throw new Error("A rule needs text to look for.");
      Object.assign(rule, patch, patch.pattern !== undefined ? { pattern: patch.pattern.trim() } : {});
      return copy(rule);
    }
    case "time_rule_delete":
      if (!rules.some((r) => r.id === id)) return false;
      rules = rules.filter((r) => r.id !== id);
      return true;
    case "time_activity_summary":
      return activitySummary(range, args.by as ActivityGroup);
    case "time_entry_summary":
      return entrySummary(range, args.tag as string | null);
    case "time_project_totals": {
      const totals = new Map<number | null, ProjectTime>();
      for (const t of entrySummary(range)) {
        const p = totals.get(t.project_id) ?? { project_id: t.project_id, user_ms: 0, agent_ms: 0 };
        if (t.owner === USER) p.user_ms += t.ms;
        else p.agent_ms += t.ms;
        totals.set(t.project_id, p);
      }
      return [...totals.values()];
    }
    case "time_entry_summary_by_day":
      return entrySummaryByDay(range, args.tag as string | null);
    case "time_daily_totals":
      return dailyTotals(range, args.tag as string | null);
    case "time_range_totals":
      return rangeTotals(range, args.tag as string | null);
    case "time_suggestions":
      return suggestions(range);
    default:
      return undefined;
  }
}
