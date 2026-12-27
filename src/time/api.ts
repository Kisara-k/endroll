// Mirrors the Tauri commands in src-tauri/src/commands (time, reports) and the shapes in crates/time.
// Change both sides together. All times are Unix milliseconds; ranges are [from, to).
import { call } from "../api";

/** Owner of the person's own time. Every other owner is the name of an agent. */
export const USER = "user";
/** `app` of an unnamed period: an excluded application was in front. */
export const EXCLUDED_APP = "(excluded)";

/** An activity period with the project its rule assigns, if any. */
export interface Span {
  id: number;
  start_ts: number;
  end_ts: number;
  /** Executable name, lower case. */
  app: string;
  app_name: string;
  title: string;
  project_id: number | null;
  /** Host name of the website in front; empty when unknown. */
  site: string;
  /** Without input: a video or a call. */
  passive: boolean;
}

export interface Project {
  id: number;
  name: string;
  /** `#rrggbb`. */
  color: string;
  archived: boolean;
  created_ts: number;
  /** One line on why it matters. */
  why: string;
  /** Its activity counts as a break. */
  is_break: boolean;
}

export interface ProjectPatch {
  name?: string;
  color?: string;
  archived?: boolean;
  why?: string;
  is_break?: boolean;
}

export interface Entry {
  id: number;
  start_ts: number;
  /** `null` while running. */
  end_ts: number | null;
  project_id: number | null;
  description: string;
  owner: string;
  created_by: string;
  created_ts: number;
  updated_ts: number;
  /** Sorted by name. */
  tags: string[];
  /** The focus session it belongs to. */
  session_id: number | null;
  /** The to-do it was started from. */
  todo_id: number | null;
}

/** A missing key leaves the field; `project_id: null` clears the project; `tags` replaces them all. */
export interface EntryPatch {
  start_ts?: number;
  end_ts?: number;
  description?: string;
  project_id?: number | null;
  tags?: string[];
}

export interface Tag {
  id: number;
  name: string;
  /** Entries that carry it. */
  entries: number;
}

/** What an import did, as `time_import_csv` answers. */
export interface ImportReport {
  added: number;
  /** Rows the user already has, or that repeat an earlier row of the file. */
  skipped: number;
  projects_created: number;
  tags_created: number;
  /** One sentence per row that could not be read; those rows are skipped. */
  errors: string[];
}

/** The totals of a whole range, counted by the backend; all in milliseconds. */
export interface RangeTotals {
  active_ms: number;
  /** Activity in projects that are breaks, not part of `active_ms`; absent from an older backend. */
  break_ms?: number;
  /** The part of `active_ms` without input. */
  passive_ms?: number;
  /** Time covered by the user's entries; overlapping entries count once. */
  user_ms: number;
  agent_ms: number;
  /** The user's entry time with each entry in full. */
  entered_ms: number;
  /** Entry time per owner, each entry in full, longest first. */
  owners: { owner: string; ms: number; count: number }[];
  /** The days with any time, oldest first. */
  days: (DayTotal & { entered_ms: number })[];
}

/** Activity of one application in a time range put under a project; it decides before any rule. */
export interface Assignment {
  id: number;
  /** A period belongs to it when the period starts in `[start_ts, end_ts)`. */
  start_ts: number;
  end_ts: number;
  app: string;
  /** Text the window title must contain; `null` means any title. */
  title: string | null;
  project_id: number;
  /** Who made it: "user", or the AI or agent that did. */
  source: string;
  created_ts: number;
  /** Host name, with its subdomains; `null` means any. */
  site: string | null;
}

export type NewAssignment = Pick<Assignment, "start_ts" | "end_ts" | "app" | "title" | "project_id"> & { site?: string | null };

export type RuleField = "app" | "title" | "site";

export interface Rule {
  id: number;
  project_id: number;
  field: RuleField;
  pattern: string;
  /** Lower comes first. */
  priority: number;
  enabled: boolean;
  /** Applies to periods starting at this time or later; null or absent means always. */
  from_ts?: number | null;
  /** Who made it: "user", or the AI or agent that did. */
  source?: string;
}

export type NewRule = Omit<Rule, "id" | "from_ts" | "source">;
export type RulePatch = Partial<NewRule> & { from_ts?: number | null };

export type ActivityGroup = "app" | "title" | "project" | "site";

export interface ActivityTotal {
  key: string;
  label: string;
  app: string;
  app_name: string;
  project_id: number | null;
  ms: number;
}

export interface EntryTotal {
  project_id: number | null;
  owner: string;
  ms: number;
  count: number;
}

/** Entry time of one project, the user's apart from all agents'; `null` is without a project. */
export interface ProjectTime {
  project_id: number | null;
  user_ms: number;
  agent_ms: number;
}

export interface DayTotal {
  /** Local day as YYYYMMDD. */
  day: number;
  active_ms: number;
  break_ms?: number;
  passive_ms?: number;
  user_ms: number;
  agent_ms: number;
}

export interface DayProjectTotal {
  day: number;
  project_id: number | null;
  owner: string;
  ms: number;
}

export interface Suggestion {
  start_ts: number;
  end_ts: number;
  project_id: number;
  active_ms: number;
  apps: string[];
}

export const timeApi = {
  spans: (from: number, to: number) => call<Span[]>("time_spans", { from, to }),
  projects: (includeArchived: boolean) =>
    call<Project[]>("time_projects", { include_archived: includeArchived }),
  projectCreate: (name: string, color?: string) =>
    call<Project>("time_project_create", { name, color: color ?? null }),
  projectUpdate: (id: number, patch: ProjectPatch) => call<Project>("time_project_update", { id, patch }),
  projectDelete: (id: number) => call<boolean>("time_project_delete", { id }),
  /** Entries of every owner; with `tag`, only those that carry it. */
  entries: (from: number, to: number, tag?: string | null) =>
    call<Entry[]>("time_entries", { from, to, tag: tag || null }),
  timerStart: (projectId: number | null, description: string, tags: string[] = []) =>
    call<Entry>("time_timer_start", { project_id: projectId, description, tags }),
  /** A new timer like a finished entry of the user; a running one stops. */
  entryContinue: (id: number) => call<Entry>("time_entry_continue", { id }),
  tags: () => call<Tag[]>("time_tags"),
  tagRename: (id: number, name: string) => call<Tag>("time_tag_rename", { id, name }),
  tagDelete: (id: number) => call<boolean>("time_tag_delete", { id }),
  /** Writes the user's finished entries in `[from, to)` to `path`, with `tag` only those that carry it; the number of rows. */
  exportCsv: (from: number, to: number, tag: string, path: string) =>
    call<number>("time_export_csv", { from, to, tag: tag || null, path }),
  importCsv: (path: string) => call<ImportReport>("time_import_csv", { path }),
  timerStop: () => call<Entry | null>("time_timer_stop"),
  running: () => call<Entry[]>("time_running"),
  entryAdd: (startTs: number, endTs: number, projectId: number | null, description: string, tags: string[] = []) =>
    call<Entry>("time_entry_add", { start_ts: startTs, end_ts: endTs, project_id: projectId, description, tags }),
  entryUpdate: (id: number, patch: EntryPatch) => call<Entry>("time_entry_update", { id, patch }),
  entryDelete: (id: number) => call<boolean>("time_entry_delete", { id }),
  rules: () => call<Rule[]>("time_rules"),
  ruleCreate: (rule: NewRule) => call<Rule>("time_rule_create", { rule }),
  ruleUpdate: (id: number, patch: RulePatch) => call<Rule>("time_rule_update", { id, patch }),
  ruleDelete: (id: number) => call<boolean>("time_rule_delete", { id }),
  activitySummary: (from: number, to: number, by: ActivityGroup) =>
    call<ActivityTotal[]>("time_activity_summary", { from, to, by }),
  entrySummary: (from: number, to: number, tag?: string | null) =>
    call<EntryTotal[]>("time_entry_summary", { from, to, tag: tag || null }),
  projectTotals: (from: number, to: number) => call<ProjectTime[]>("time_project_totals", { from, to }),
  entrySummaryByDay: (from: number, to: number, tag?: string | null) =>
    call<DayProjectTotal[]>("time_entry_summary_by_day", { from, to, tag: tag || null }),
  /** With `tag`, `user_ms` and `agent_ms` count only entries that carry it. */
  dailyTotals: (from: number, to: number, tag?: string | null) =>
    call<DayTotal[]>("time_daily_totals", { from, to, tag: tag || null }),
  suggestions: (from: number, to: number) => call<Suggestion[]>("time_suggestions", { from, to }),
  rangeTotals: (from: number, to: number, tag?: string | null) =>
    call<RangeTotals>("time_range_totals", { from, to, tag: tag || null }),
  assignments: () => call<Assignment[]>("time_assignments"),
  assignmentCreate: (assignment: NewAssignment) =>
    call<Assignment>("time_assignment_create", { ...assignment }),
  assignmentDelete: (id: number) => call<boolean>("time_assignment_delete", { id }),
};
