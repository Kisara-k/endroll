// Mirrors the Tauri commands in src-tauri/src/time_commands.rs and the shapes in crates/time.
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
}

export interface Project {
  id: number;
  name: string;
  /** `#rrggbb`. */
  color: string;
  archived: boolean;
  created_ts: number;
}

export interface ProjectPatch {
  name?: string;
  color?: string;
  archived?: boolean;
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
}

/** A missing key leaves the field; `project_id: null` clears the project. */
export interface EntryPatch {
  start_ts?: number;
  end_ts?: number;
  description?: string;
  project_id?: number | null;
}

export type RuleField = "app" | "title";

export interface Rule {
  id: number;
  project_id: number;
  field: RuleField;
  pattern: string;
  /** Lower comes first. */
  priority: number;
  enabled: boolean;
}

export type NewRule = Omit<Rule, "id">;
export type RulePatch = Partial<NewRule>;

export type ActivityGroup = "app" | "title" | "project";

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

export interface DayTotal {
  /** Local day as YYYYMMDD. */
  day: number;
  active_ms: number;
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
  entries: (from: number, to: number) => call<Entry[]>("time_entries", { from, to }),
  timerStart: (projectId: number | null, description: string) =>
    call<Entry>("time_timer_start", { project_id: projectId, description }),
  timerStop: () => call<Entry | null>("time_timer_stop"),
  running: () => call<Entry[]>("time_running"),
  entryAdd: (startTs: number, endTs: number, projectId: number | null, description: string) =>
    call<Entry>("time_entry_add", { start_ts: startTs, end_ts: endTs, project_id: projectId, description }),
  entryUpdate: (id: number, patch: EntryPatch) => call<Entry>("time_entry_update", { id, patch }),
  entryDelete: (id: number) => call<boolean>("time_entry_delete", { id }),
  rules: () => call<Rule[]>("time_rules"),
  ruleCreate: (rule: NewRule) => call<Rule>("time_rule_create", { rule }),
  ruleUpdate: (id: number, patch: RulePatch) => call<Rule>("time_rule_update", { id, patch }),
  ruleDelete: (id: number) => call<boolean>("time_rule_delete", { id }),
  activitySummary: (from: number, to: number, by: ActivityGroup) =>
    call<ActivityTotal[]>("time_activity_summary", { from, to, by }),
  entrySummary: (from: number, to: number) => call<EntryTotal[]>("time_entry_summary", { from, to }),
  entrySummaryByDay: (from: number, to: number) =>
    call<DayProjectTotal[]>("time_entry_summary_by_day", { from, to }),
  dailyTotals: (from: number, to: number) => call<DayTotal[]>("time_daily_totals", { from, to }),
  suggestions: (from: number, to: number) => call<Suggestion[]>("time_suggestions", { from, to }),
};
