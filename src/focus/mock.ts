// Sample data for the interface in a plain browser. The address chooses the start:
// ?focus=running, ?focus=open, ?focus=paused, ?focus=break, ?focus=long, and ?empty for no record.
import { dateToDay } from "../format";
import type {
  FocusAction,
  FocusStatus,
  GoalChange,
  MissedStart,
  NewSchedule,
  NewSession,
  PlannedSession,
  Schedule,
  SchedulePatch,
  Session,
  SessionEvent,
  SessionPatch,
  SessionReport,
  SessionSummary,
} from "./api";

const MIN = 60_000;
const params = new URLSearchParams(typeof location === "undefined" ? "" : location.search);
const PROJECTS: Record<number, string> = { 1: "Endroll", 2: "Client website", 3: "Admin", 4: "Research" };
const LISTS = [
  { id: 1, name: "Distractions", mode: "block" as const },
  { id: 2, name: "Writing", mode: "allow" as const },
];

let nextId = 100;
let finishNo = 0;
let current: Session | null = null;
let finishedId: number | null = null;
let sessions: Session[] = [];
let events: SessionEvent[] = [];
let schedules: Schedule[] = [];
/** Day each schedule is skipped on. */
const skipped = new Map<number, number>();
let missed: MissedStart[] = [];

const options = (list_id: number | null = null, breaks = false, checkins = false) => ({
  list_id,
  break_every_ms: breaks ? 50 * MIN : null,
  break_ms: breaks ? 10 * MIN : null,
  checkin_every_ms: checkins ? 60 * MIN : null,
});

function newSession(start: number, planned_ms: number | null, more: Partial<Session> = {}): Session {
  return {
    id: nextId++,
    status: "running",
    started_ts: start,
    planned_ms,
    ends_ts: planned_ms === null ? null : start + planned_ms,
    resumed_ts: start,
    paused_ts: null,
    pause_kind: null,
    pause_until: null,
    focused_ms: 0,
    paused_left_ms: null,
    ended_ts: null,
    finish_no: null,
    intention: "",
    goals: [],
    project_id: null,
    todo_id: null,
    continues_id: null,
    schedule_id: null,
    schedule_day: null,
    options: options(),
    reference: null,
    created_by: "user",
    updated_ts: start,
    ...more,
  };
}

function addEvent(session_id: number, kind: SessionEvent["kind"], subject = "", note = "", until_ts: number | null = null, ts = Date.now()) {
  events.push({ id: nextId++, session_id, ts, kind, subject, note, until_ts });
}

const goals = (texts: string[], done: number, at: number) =>
  texts.map((text, i) => ({ id: nextId++, text, done_ts: i < done ? at : null, todo_id: null }));

/** Bring a running stretch into `focused_ms`. */
function settle(s: Session, now: number) {
  if (s.status === "running" && s.resumed_ts !== null) s.focused_ms += Math.max(0, Math.min(now, s.ends_ts ?? now) - s.resumed_ts);
  s.resumed_ts = null;
}

function finish(s: Session, at: number, early: boolean) {
  settle(s, at);
  Object.assign(s, {
    status: early ? "ended_early" : "completed",
    ended_ts: at,
    finish_no: ++finishNo,
    ends_ts: null,
    paused_ts: null,
    pause_kind: null,
    pause_until: null,
    paused_left_ms: null,
    updated_ts: at,
  });
  sessions.push(s);
  finishedId = s.id;
  current = null;
}

function seed() {
  const now = Date.now();
  const at = (daysAgo: number, hour: number, minute = 0) => {
    const d = new Date();
    d.setDate(d.getDate() - daysAgo);
    d.setHours(hour, minute, 0, 0);
    return d.getTime();
  };
  const past = (start: number, planned: number, ran: number, more: Partial<Session>) => {
    const s = newSession(start, planned * MIN, more);
    finish(s, start + ran * MIN, ran < planned);
    return s;
  };
  const a = past(at(3, 9), 50, 50, { intention: "Outline the report for the quarter", project_id: 3 });
  addEvent(a.id, "checkin", "", "on_track", null, a.started_ts + 30 * MIN);
  past(at(1, 10, 15), 90, 72, {
    intention: "Fix the timeline's row heights when the text size changes, and check every zoom level on both monitors before the release",
    project_id: 1,
    goals: goals(["Measure rows at 130 % text size", "Fix the sticky hour label", "Check 760 x 480"], 2, at(1, 11)),
    options: options(1, true),
  });
  past(at(1, 14), 25, 25, { project_id: 4 });
  if (now - at(0, 0) > 100 * MIN) {
    past(now - 90 * MIN, 50, 50, { intention: "Answer the client's questions", project_id: 2, goals: goals(["Send the estimate", "Reply about the colors"], 1, now - 50 * MIN) });
  }
  const last = past(now - 32 * MIN, 25, 25, { intention: "Write the release notes", project_id: 1, goals: goals(["Draft", "Proofread"], 1, now - 10 * MIN) });
  finishedId = last.id;

  const session = (planned_ms: number | null, intention: string, project_id: number | null, list: number | null): NewSession => ({
    planned_ms,
    intention,
    goals: [],
    project_id,
    todo_id: null,
    options: options(list),
    reference: null,
  });
  const schedule = (name: string, weekdays: number | null, day: number | null, start_minute: number, s: NewSession, enabled = true): Schedule => ({
    id: nextId++,
    name,
    enabled,
    day,
    weekdays,
    start_minute,
    from_day: dateToDay(new Date(at(5, 0))),
    session: s,
    created_by: "user",
    updated_ts: now,
  });
  schedules = [
    schedule("Deep work", 31, null, 9 * 60, session(90 * MIN, "", 1, 1)),
    schedule("Inbox and admin", 127, null, 23 * 60 + 30, session(25 * MIN, "", 3, null)),
    schedule("", null, dateToDay(new Date(at(-2, 0))), 14 * 60, session(null, "Read the papers on focus and interruptions", 4, 2), false),
  ];
  const start = now - 40 * MIN;
  missed = [{ schedule_id: schedules[0].id, day: dateToDay(new Date(start)), name: "Deep work", start_ts: start, until_ts: now + 50 * MIN }];

  const start_as = params.get("focus");
  if (!start_as) return;
  finishedId = null;
  missed = [];
  const long = start_as === "long";
  current = newSession(now - 18 * MIN, start_as === "open" ? null : 50 * MIN, {
    intention: long
      ? "Rework the way the focus view shows very long intentions so that nothing is cut off in a confusing way, also in the smallest window"
      : "Build the Focus view",
    project_id: 1,
    goals: goals(
      long
        ? Array.from({ length: 20 }, (_, i) => `Goal ${i + 1} with a rather long description that does not fit on one line of a narrow panel at all`)
        : ["Start form", "Current session", "Past sessions"],
      1,
      now - 5 * MIN,
    ),
    options: options(start_as === "open" ? 2 : 1, true),
  });
  addEvent(current.id, "blocked", "slack.exe");
  addEvent(current.id, "blocked", "youtube.com");
  addEvent(current.id, "allowed", "slack.exe", "", now + 4 * MIN);
  if (start_as === "paused") apply({ action: "pause" });
  if (start_as === "break") apply({ action: "take_break", ms: null });
}

function tick() {
  if (current?.status === "running" && current.ends_ts !== null && current.ends_ts <= Date.now()) finish(current, current.ends_ts, false);
}

function start(s: NewSession, now: number, more: Partial<Session> = {}) {
  if (current) throw new Error("A session is already running.");
  current = newSession(now, s.planned_ms, {
    intention: s.intention,
    goals: s.goals.map((g) => ({ id: nextId++, text: g.text, done_ts: null, todo_id: g.todo_id })),
    project_id: s.project_id,
    todo_id: s.todo_id,
    options: s.options,
    ...more,
  });
  finishedId = null;
}

function changeGoal(s: Session, c: GoalChange) {
  if (c.goal === "add") s.goals = [...s.goals, { id: nextId++, text: c.text, done_ts: null, todo_id: c.todo_id }];
  else if (c.goal === "remove") s.goals = s.goals.filter((g) => g.id !== c.id);
  else {
    s.goals = s.goals.map((g) =>
      g.id !== c.id ? g : c.goal === "edit" ? { ...g, text: c.text } : { ...g, done_ts: c.done ? Date.now() : null },
    );
  }
}

function patch(s: Session, p: SessionPatch) {
  if (p.intention !== undefined) s.intention = p.intention;
  if (p.project_id !== undefined) s.project_id = p.project_id;
  if (p.options !== undefined) s.options = p.options;
}

function need(): Session {
  if (!current) throw new Error("No session is running.");
  return current;
}

function apply(a: FocusAction) {
  const now = Date.now();
  const finished = sessions.find((s) => s.id === finishedId);
  switch (a.action) {
    case "start":
      return start(a.new, now);
    case "start_missed": {
      const schedule = schedules.find((s) => s.id === a.schedule_id);
      if (!schedule) throw new Error("The planned session does not exist.");
      start(schedule.session, now, { schedule_id: schedule.id, schedule_day: a.day });
      missed = missed.filter((m) => m.schedule_id !== a.schedule_id);
      return;
    }
    case "continue":
      if (!finished) throw new Error("There is no session to continue.");
      return start(
        { ...finished, goals: finished.goals.filter((g) => g.done_ts === null) },
        now,
        { continues_id: finished.id },
      );
    case "skip":
      if (a.undo) skipped.delete(a.schedule_id);
      else skipped.set(a.schedule_id, a.day);
      return;
    case "take_break":
      // After a session the break is a countdown; there is nothing to pause.
      if (!current) {
        finishedId = null;
        return;
      }
      if (current.status === "running") apply({ action: "pause" });
      current!.pause_kind = "break";
      current!.pause_until = now + (a.ms ?? current!.options.break_ms ?? 10 * MIN);
      return addEvent(current!.id, "break", "", "taken");
    case "pause": {
      const s = need();
      const left = s.ends_ts === null ? null : Math.max(0, s.ends_ts - now);
      settle(s, now);
      Object.assign(s, { status: "paused", paused_ts: now, pause_kind: "user", paused_left_ms: left, ends_ts: null });
      return addEvent(s.id, "paused");
    }
    case "resume": {
      const s = need();
      Object.assign(s, {
        status: "running",
        resumed_ts: now,
        ends_ts: s.paused_left_ms === null ? null : now + s.paused_left_ms,
        paused_ts: null,
        pause_kind: null,
        pause_until: null,
        paused_left_ms: null,
      });
      return addEvent(s.id, "resumed");
    }
    case "end": {
      const s = need();
      return finish(s, s.paused_ts ?? now, s.planned_ms !== null);
    }
    case "add_time": {
      const s = need();
      if (s.planned_ms !== null) s.planned_ms += a.ms;
      if (s.ends_ts !== null) s.ends_ts += a.ms;
      if (s.paused_left_ms !== null) s.paused_left_ms += a.ms;
      return;
    }
    case "set_end": {
      const s = need();
      const focused = s.focused_ms + (s.resumed_ts === null ? 0 : now - s.resumed_ts);
      s.planned_ms = a.ends_ts === null ? null : focused + a.ends_ts - now;
      if (s.status === "running") s.ends_ts = a.ends_ts;
      else s.paused_left_ms = a.ends_ts === null ? null : a.ends_ts - now;
      return;
    }
    case "edit":
      return patch(need(), a.patch);
    case "goal":
      return changeGoal(need(), a.change);
    default:
      throw new Error("The sample data cannot do that.");
  }
}

function summary(s: Session): SessionSummary {
  const now = Date.now();
  const own = events.filter((e) => e.session_id === s.id);
  const focused = s.focused_ms + (s.status === "running" && s.resumed_ts !== null ? now - s.resumed_ts : 0);
  const count = (kind: SessionEvent["kind"]) => own.filter((e) => e.kind === kind).length;
  return {
    planned_ms: s.planned_ms,
    elapsed_ms: (s.ended_ts ?? now) - s.started_ts,
    focused_ms: focused,
    goals_done: s.goals.filter((g) => g.done_ts !== null).length,
    goals_total: s.goals.length,
    in_project_ms: Math.round(focused * 0.78),
    elsewhere_ms: Math.round(focused * 0.16),
    away_ms: Math.round(focused * 0.06),
    switches: Math.round(focused / (4 * MIN)),
    blocked: count("blocked"),
    allowed: count("allowed"),
    breaks: count("break"),
    break_ms: count("break") * 10 * MIN,
    on_track: own.filter((e) => e.note === "on_track").length,
    sidetracked: own.filter((e) => e.note === "sidetracked").length,
  };
}

const report = (s: Session): SessionReport => ({ session: s, events: events.filter((e) => e.session_id === s.id), summary: summary(s) });

/** The next start of a schedule, leaving out a skipped day. */
function nextStart(s: Schedule): number | null {
  const now = new Date();
  for (let i = 0; i < 15; i++) {
    const at = new Date(now.getFullYear(), now.getMonth(), now.getDate() + i, Math.floor(s.start_minute / 60), s.start_minute % 60);
    const day = dateToDay(at);
    const applies = s.weekdays !== null ? (s.weekdays & (1 << ((at.getDay() + 6) % 7))) !== 0 : s.day === day;
    if (applies && at > now && skipped.get(s.id) !== day) return at.getTime();
  }
  return null;
}

const planned = (): PlannedSession[] =>
  schedules.map((schedule) => ({
    schedule,
    next_ts: schedule.enabled ? nextStart(schedule) : null,
    skipped_day: skipped.get(schedule.id) ?? null,
  }));

if (!params.has("empty") || params.has("focus")) seed();

/** The `focus` part of the sample recorder's status. */
export function mockFocusStatus(): FocusStatus {
  tick();
  const now = Date.now();
  const s = current as Session | null;
  const list = LISTS.find((l) => l.id === s?.options.list_id) ?? null;
  const finished = sessions.find((x) => x.id === finishedId);
  const next = planned()
    .filter((p) => p.next_ts !== null)
    .sort((a, b) => a.next_ts! - b.next_ts!)[0];
  return structuredClone({
    current: s && {
      session: s,
      left_ms: s.status === "paused" ? s.paused_left_ms : s.ends_ts === null ? null : s.ends_ts - now,
      focused_ms: summary(s).focused_ms,
      project: s.project_id === null ? null : (PROJECTS[s.project_id] ?? null),
      list,
      break_due_ts: null,
    },
    finished: !s && finished && now - finished.ended_ts! < 15 * MIN ? finished : null,
    missed,
    next: next
      ? {
          schedule_id: next.schedule.id,
          day: dateToDay(new Date(next.next_ts!)),
          name: next.schedule.name || next.schedule.session.intention || "Focus",
          start_ts: next.next_ts!,
        }
      : null,
    limited: [],
    browsers: [],
  });
}

function past(id: number): Session {
  const s = sessions.find((x) => x.id === id);
  if (!s) throw new Error("The session does not exist.");
  return s;
}

function answer(command: string, args: Record<string, unknown>): unknown {
  const id = args.id as number;
  switch (command) {
    case "focus_action":
      apply(args.change as FocusAction);
      return mockFocusStatus();
    case "focus_sessions":
      return [...sessions, ...(current ? [current] : [])]
        .filter((s) => s.started_ts >= (args.from as number) && s.started_ts < (args.to as number))
        .sort((a, b) => b.started_ts - a.started_ts)
        .map(report);
    case "focus_session_edit":
      patch(past(id), args.patch as SessionPatch);
      return past(id);
    case "focus_session_goal":
      changeGoal(past(id), args.change as GoalChange);
      return past(id);
    case "focus_session_delete":
      past(id);
      sessions = sessions.filter((s) => s.id !== id);
      if (finishedId === id) finishedId = null;
      return null;
    case "focus_last_settings": {
      const s = [...sessions, ...(current ? [current] : [])].sort((a, b) => b.started_ts - a.started_ts)[0];
      return s ? { planned_ms: s.planned_ms, options: s.options } : null;
    }
    case "focus_schedules":
      return planned();
    case "focus_schedule_create": {
      const made: Schedule = {
        ...(args.schedule as NewSchedule),
        id: nextId++,
        enabled: true,
        from_day: dateToDay(new Date()),
        created_by: "user",
        updated_ts: Date.now(),
      };
      schedules.push(made);
      return made;
    }
    case "focus_schedule_update": {
      const p = args.patch as SchedulePatch;
      const s = schedules.find((x) => x.id === id);
      if (!s) throw new Error("The planned session does not exist.");
      if (p.day !== undefined) s.weekdays = null;
      if (p.weekdays !== undefined) s.day = null;
      Object.assign(s, p);
      return s;
    }
    case "focus_schedule_delete":
      schedules = schedules.filter((s) => s.id !== id);
      missed = missed.filter((m) => m.schedule_id !== id);
      return null;
    default:
      throw new Error(`${command} has no sample data`);
  }
}

export function mockFocus(command: string, args: Record<string, unknown> = {}): unknown {
  tick();
  return structuredClone(answer(command, args));
}
