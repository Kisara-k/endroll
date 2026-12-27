// The focus suite: sessions, schedules, lists, to-dos, time goals, the day review and the browser
// extension. Mirrors crates/core/src/focus.rs and the Tauri commands in
// src-tauri/src/commands/focus.rs. Change both sides together.
// Times are Unix milliseconds, days are local as YYYYMMDD.
import { call } from "../api";

export interface Reference {
  source: string;
  id: string;
}

export interface FocusOptions {
  list_id: number | null;
  break_every_ms: number | null;
  break_ms: number | null;
  checkin_every_ms: number | null;
}

export interface NewGoal {
  text: string;
  todo_id: number | null;
}

export interface NewSession {
  /** null: no end. */
  planned_ms: number | null;
  intention: string;
  goals: NewGoal[];
  project_id: number | null;
  todo_id: number | null;
  options: FocusOptions;
  reference: Reference | null;
}

export type SessionStatus = "running" | "paused" | "completed" | "ended_early";

export interface Goal {
  id: number;
  text: string;
  done_ts: number | null;
  todo_id: number | null;
}

export interface Session {
  id: number;
  status: SessionStatus;
  started_ts: number;
  planned_ms: number | null;
  /** When it completes; null without an end and while paused. */
  ends_ts: number | null;
  resumed_ts: number | null;
  paused_ts: number | null;
  pause_kind: "user" | "away" | "break" | null;
  pause_until: number | null;
  focused_ms: number;
  paused_left_ms: number | null;
  ended_ts: number | null;
  finish_no: number | null;
  intention: string;
  goals: Goal[];
  project_id: number | null;
  todo_id: number | null;
  continues_id: number | null;
  schedule_id: number | null;
  schedule_day: number | null;
  options: FocusOptions;
  reference: Reference | null;
  created_by: string;
  updated_ts: number;
}

export interface SessionEvent {
  id: number;
  session_id: number;
  ts: number;
  kind: "paused" | "resumed" | "time_changed" | "blocked" | "allowed" | "kept" | "break" | "checkin";
  subject: string;
  note: string;
  until_ts: number | null;
}

export interface SessionSummary {
  planned_ms: number | null;
  elapsed_ms: number;
  focused_ms: number;
  goals_done: number;
  goals_total: number;
  in_project_ms: number;
  elsewhere_ms: number;
  away_ms: number;
  switches: number;
  blocked: number;
  allowed: number;
  breaks: number;
  break_ms: number;
  on_track: number;
  sidetracked: number;
}

export interface SessionReport {
  session: Session;
  events: SessionEvent[];
  summary: SessionSummary;
}

/** A missing key leaves a field, null clears it. */
export interface SessionPatch {
  intention?: string;
  project_id?: number | null;
  options?: FocusOptions;
}

export type GoalChange =
  | { goal: "add"; text: string; todo_id: number | null }
  | { goal: "edit"; id: number; text: string }
  | { goal: "done"; id: number; done: boolean }
  | { goal: "remove"; id: number };

export interface Subject {
  kind: "app" | "site";
  name: string;
}

export type FocusAction =
  | { action: "start"; new: NewSession }
  | { action: "pause" | "resume" | "end" | "continue" }
  | { action: "add_time"; ms: number }
  | { action: "set_end"; ends_ts: number | null }
  | { action: "take_break"; ms: number | null }
  | { action: "postpone_break"; skip: boolean }
  | { action: "edit"; patch: SessionPatch }
  | { action: "goal"; change: GoalChange }
  | { action: "allow"; subject: Subject; minutes: number | null }
  | { action: "checkin"; answer: "on_track" | "sidetracked" | "not_now" }
  | { action: "start_missed"; schedule_id: number; day: number }
  | { action: "skip"; schedule_id: number; day: number; undo: boolean };

export interface CurrentSession {
  session: Session;
  /** At the status's now_ts. */
  left_ms: number | null;
  focused_ms: number;
  project: string | null;
  list: { id: number; name: string; mode: ListMode } | null;
  break_due_ts: number | null;
}

export interface MissedStart {
  schedule_id: number;
  day: number;
  name: string;
  start_ts: number;
  until_ts: number;
}

/** `focus` of the recorder's status. */
export interface FocusStatus {
  current: CurrentSession | null;
  /** The session that finished last, while it can be continued. */
  finished: Session | null;
  missed: MissedStart[];
  next: { schedule_id: number; day: number; name: string; start_ts: number } | null;
  limited: Subject[];
  /** Browsers whose extension is connected, by executable name. */
  browsers: string[];
}

export interface Schedule {
  id: number;
  name: string;
  enabled: boolean;
  day: number | null;
  /** Bit 0 is Monday, bit 6 Sunday. */
  weekdays: number | null;
  start_minute: number;
  from_day: number;
  session: NewSession;
  created_by: string;
  updated_ts: number;
}

export interface NewSchedule {
  name: string;
  day: number | null;
  weekdays: number | null;
  start_minute: number;
  session: NewSession;
}

export interface SchedulePatch {
  name?: string;
  enabled?: boolean;
  day?: number;
  weekdays?: number;
  start_minute?: number;
  session?: NewSession;
}

export interface ScheduleDay {
  schedule_id: number;
  day: number;
  state: "started" | "missed" | "skipped";
  session_id: number | null;
}

export interface PlannedSession {
  schedule: Schedule;
  /** The next start, null when there is none or it is turned off. */
  next_ts: number | null;
  /** The next day it would start is skipped. */
  skipped_day: number | null;
}

export type ListMode = "block" | "allow";

export interface BlockItem {
  kind: "app" | "site";
  pattern: string;
  action: "close" | "minimize";
}

export interface BlockList {
  id: number;
  name: string;
  mode: ListMode;
  items: BlockItem[];
  created_by: string;
  updated_ts: number;
}

/** An application that runs now or was used in the last days. */
export interface AppCandidate {
  exe: string;
  name: string;
  running: boolean;
}

export interface Todo {
  id: number;
  title: string;
  note: string;
  project_id: number | null;
  position: number;
  done_ts: number | null;
  deleted_ts: number | null;
  created_ts: number;
  updated_ts: number;
  change_no: number;
  reference: Reference | null;
  created_by: string;
  tracked_ms: number;
}

export interface TodoPatch {
  title?: string;
  note?: string;
  project_id?: number | null;
  done?: boolean;
  /** Put it before this to-do; null puts it last. */
  before?: number | null;
}

export interface TimeGoal {
  id: number;
  direction: "at_least" | "at_most";
  ms: number;
  per: "day" | "week";
  field: "project" | "app" | "site";
  /** Project id, executable name or host name. */
  value: string;
  block: boolean;
  enabled: boolean;
  created_by: string;
  updated_ts: number;
}

export type NewTimeGoal = Pick<TimeGoal, "direction" | "ms" | "per" | "field" | "value" | "block">;
export type TimeGoalPatch = Partial<Pick<TimeGoal, "direction" | "ms" | "per" | "block" | "enabled">>;

export interface GoalProgress {
  goal: TimeGoal;
  name: string;
  used_ms: number;
  from_ts: number;
  to_ts: number;
  reached: boolean;
}

export interface Figures {
  longest: { from_ts: number; to_ts: number; ms: number; project_id: number } | null;
  switches_per_hour: number | null;
  sessions_completed: number;
  sessions_ended_early: number;
  planned_ms: number;
  planned_focused_ms: number;
  /** 24 values. */
  focus_by_hour: number[];
}

export interface DayReview {
  day: number;
  from_ts: number;
  to_ts: number;
  active_ms: number;
  passive_ms: number;
  break_ms: number;
  unsorted_ms: number;
  entries_ms: number;
  projects: { project_id: number | null; name: string; activity_ms: number; entries_ms: number; is_break: boolean }[];
  sessions: SessionReport[];
  missed: MissedStart[];
  todos_done: Todo[];
  goals: GoalProgress[];
  figures: Figures;
}

export interface BrowserSetup {
  exe: string;
  name: string;
  installed: boolean;
  /** Endroll's helper is registered for it. */
  registered: boolean;
  connected: boolean;
}

export const focusApi = {
  /** Change the current session or start one. `session` guards against changing another one. */
  act: (change: FocusAction, session: number | null = null) => call<FocusStatus>("focus_action", { change, session }),
  /** Newest first, started in [from, to). */
  sessions: (from: number, to: number) => call<SessionReport[]>("focus_sessions", { from, to }),
  /** A finished session; the current one is changed with `act`. */
  editSession: (id: number, patch: SessionPatch) => call<Session>("focus_session_edit", { id, patch }),
  sessionGoal: (id: number, change: GoalChange) => call<Session>("focus_session_goal", { id, change }),
  deleteSession: (id: number) => call<void>("focus_session_delete", { id }),
  /** Length and options of the session started last. */
  lastSettings: () => call<{ planned_ms: number | null; options: FocusOptions } | null>("focus_last_settings"),

  planned: () => call<PlannedSession[]>("focus_schedules"),
  createSchedule: (schedule: NewSchedule) => call<Schedule>("focus_schedule_create", { schedule }),
  updateSchedule: (id: number, patch: SchedulePatch) => call<Schedule>("focus_schedule_update", { id, patch }),
  deleteSchedule: (id: number) => call<void>("focus_schedule_delete", { id }),

  lists: () => call<BlockList[]>("block_lists"),
  createList: (list: Pick<BlockList, "name" | "mode" | "items">) => call<BlockList>("block_list_create", { list }),
  updateList: (id: number, patch: Partial<Pick<BlockList, "name" | "mode" | "items">>) =>
    call<BlockList>("block_list_update", { id, patch }),
  deleteList: (id: number) => call<void>("block_list_delete", { id }),
  appCandidates: () => call<AppCandidate[]>("block_app_candidates"),

  todos: () => call<Todo[]>("todos"),
  addTodo: (todo: { title: string; note: string; project_id: number | null }) => call<Todo>("todo_add", { todo }),
  updateTodo: (id: number, patch: TodoPatch) => call<Todo>("todo_update", { id, patch }),
  deleteTodo: (id: number) => call<void>("todo_delete", { id }),
  /** The user's timer from a to-do, with its title and project. */
  startTodoTimer: (id: number) => call<void>("todo_timer_start", { id }),

  timeGoals: () => call<TimeGoal[]>("time_goals"),
  /** The enabled ones with the time used in the present day or week. */
  goalProgress: () => call<GoalProgress[]>("time_goal_progress"),
  createTimeGoal: (goal: NewTimeGoal) => call<TimeGoal>("time_goal_create", { goal }),
  updateTimeGoal: (id: number, patch: TimeGoalPatch) => call<TimeGoal>("time_goal_update", { id, patch }),
  deleteTimeGoal: (id: number) => call<void>("time_goal_delete", { id }),

  dayReview: (day: number) => call<DayReview>("day_review", { day }),
  figures: (from: number, to: number) => call<Figures>("day_figures", { from, to }),

  browsers: () => call<BrowserSetup[]>("browser_setup"),
  /** Register or remove Endroll's helper for a browser, for the current user. */
  registerBrowser: (exe: string, on: boolean) => call<BrowserSetup[]>("browser_register", { exe, on }),
  /** Show the folder to load in the browser. */
  openExtensionFolder: () => call<void>("browser_open_folder"),
};
