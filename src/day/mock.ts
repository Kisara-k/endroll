// Sample data for the interface in a plain browser: time goals and the day review, counted from the
// sample time record so that the numbers agree with the Time and Reports views.
import type { DayReview, Figures, GoalProgress, NewTimeGoal, SessionReport, TimeGoal, TimeGoalPatch, Todo } from "../focus/api";
import { dateToDay, dayToDate } from "../format";
import type { Entry, Project, Span } from "../time/api";
import { USER } from "../time/api";
import { type Range, clippedMs, dayRange, shiftDay } from "../time/logic";
import { mockTime } from "../time/mock";

const MIN = 60_000;
const HOUR = 60 * MIN;
const empty = new URLSearchParams(location.search).has("empty");

const goal = (id: number, g: Omit<TimeGoal, "id" | "created_by" | "updated_ts" | "enabled">, enabled = true): TimeGoal => ({
  id, ...g, enabled, created_by: "viewer", updated_ts: Date.now(),
});
let goals: TimeGoal[] = empty
  ? []
  : [
      goal(1, { direction: "at_least", ms: 3 * HOUR, per: "day", field: "project", value: "1", block: false }),
      goal(2, { direction: "at_most", ms: 10 * MIN, per: "day", field: "site", value: "youtube.com", block: true }),
      goal(3, { direction: "at_most", ms: 5 * HOUR, per: "week", field: "app", value: "slack.exe", block: false }),
      goal(4, { direction: "at_least", ms: 8 * HOUR, per: "week", field: "project", value: "2", block: false }, false),
    ];
let nextId = 10;

const spansIn = (r: Range) => mockTime("time_spans", { ...r }) as Span[];
const projectList = () => mockTime("time_projects", { include_archived: true }) as Project[];
const sum = (spans: Span[], r: Range) => spans.reduce((n, s) => n + clippedMs(s.start_ts, s.end_ts, r), 0);
const siteMatches = (site: string, value: string) => site === value || site.endsWith(`.${value}`);

function periodRange(per: TimeGoal["per"], day: number): Range {
  if (per === "day") return dayRange(day);
  const monday = shiftDay(day, -((dayToDate(day).getDay() + 6) % 7));
  return { from: dayRange(monday).from, to: dayRange(shiftDay(monday, 6)).to };
}

function progress(day: number): GoalProgress[] {
  const projects = projectList();
  return goals
    .filter((g) => g.enabled)
    .map((g) => {
      const period = periodRange(g.per, day);
      const until = { from: period.from, to: Math.min(period.to, dayRange(day).to) };
      const matching = spansIn(until).filter((s) =>
        g.field === "project" ? s.project_id === Number(g.value) : g.field === "app" ? s.app === g.value : siteMatches(s.site, g.value),
      );
      const used = sum(matching, until);
      const name =
        g.field === "project" ? (projects.find((p) => p.id === Number(g.value))?.name ?? "A deleted project")
        : g.field === "app" ? (matching[0]?.app_name ?? g.value)
        : g.value;
      return { goal: g, name, used_ms: used, from_ts: period.from, to_ts: period.to, reached: used >= g.ms };
    });
}

/** Sessions of a day, laid over the first of the user's finished entries. */
function sessions(day: number): SessionReport[] {
  const range = dayRange(day);
  const entries = (mockTime("time_entries", { ...range }) as Entry[])
    .filter((e) => e.owner === USER && e.end_ts !== null && e.end_ts - e.start_ts > 40 * MIN)
    .slice(0, 2);
  return entries.map((e, i): SessionReport => {
    const id = day * 10 + i;
    const planned = i === 0 ? 50 * MIN : 90 * MIN;
    const length = Math.min(i === 0 ? planned + 10 * MIN : e.end_ts! - e.start_ts, e.end_ts! - e.start_ts);
    const end = e.start_ts + length;
    const breakAt = e.start_ts + 25 * MIN;
    const breakMs = i === 0 ? Math.min(10 * MIN, length - 25 * MIN) : 0;
    const focused = Math.min(planned, length - breakMs);
    const window = { from: e.start_ts, to: end };
    const spans = spansIn(window);
    const inProject = sum(spans.filter((s) => s.project_id === e.project_id), window);
    const goalTexts =
      i === 0
        ? ["Finish the day review page", "Write down why the hour chart counts only time inside sessions, so that nobody changes it by accident"]
        : ["Answer the staging comments"];
    const events: SessionReport["events"] = [];
    const event = (ts: number, kind: SessionReport["events"][number]["kind"], subject = "", note = "", until: number | null = null) =>
      events.push({ id: id * 10 + events.length, session_id: id, ts, kind, subject, note, until_ts: until });
    if (breakMs > 0) {
      event(breakAt, "paused", "", "break", breakAt + breakMs);
      event(breakAt + breakMs, "resumed");
    }
    if (i === 0) event(end - 5 * MIN, "checkin", "", "on_track");
    else {
      event(e.start_ts + 30 * MIN, "checkin", "", "sidetracked");
      event(e.start_ts + 36 * MIN, "blocked", "youtube.com");
    }
    const complete = focused >= planned;
    return {
      session: {
        id,
        status: complete ? "completed" : "ended_early",
        started_ts: e.start_ts,
        planned_ms: planned,
        ends_ts: null,
        resumed_ts: null,
        paused_ts: null,
        pause_kind: null,
        pause_until: null,
        focused_ms: focused,
        paused_left_ms: null,
        ended_ts: end,
        finish_no: i + 1,
        intention: i === 0 ? "Get the review page into a state worth showing" : "Client feedback",
        goals: goalTexts.map((text, n) => ({ id: id * 10 + n, text, done_ts: n === 0 && complete ? end : null, todo_id: null })),
        project_id: e.project_id,
        todo_id: null,
        continues_id: null,
        schedule_id: null,
        schedule_day: null,
        options: { list_id: null, break_every_ms: null, break_ms: null, checkin_every_ms: null },
        reference: null,
        created_by: "viewer",
        updated_ts: end,
      },
      events,
      summary: {
        planned_ms: planned,
        elapsed_ms: length,
        focused_ms: focused,
        goals_done: complete ? 1 : 0,
        goals_total: goalTexts.length,
        in_project_ms: inProject,
        elsewhere_ms: Math.max(0, sum(spans, window) - inProject),
        away_ms: Math.max(0, length - breakMs - sum(spans, window)),
        switches: Math.max(0, spans.length - 1),
        blocked: i === 0 ? 0 : 1,
        allowed: 0,
        breaks: breakMs > 0 ? 1 : 0,
        break_ms: breakMs,
        on_track: i === 0 ? 1 : 0,
        sidetracked: i === 0 ? 0 : 1,
      },
    };
  });
}

function figures(spans: Span[], reports: SessionReport[]): Figures {
  const byHour = Array<number>(24).fill(0);
  for (const { session, events } of reports) {
    const pauses = events.filter((e) => e.kind === "break");
    for (let at = session.started_ts; at < session.ended_ts!; at += MIN) {
      if (!pauses.some((p) => at >= p.ts && at < p.until_ts!)) byHour[new Date(at).getHours()] += MIN;
    }
  }
  let longest: Figures["longest"] = null;
  let run: { from: number; to: number; project: number } | null = null;
  let switches = 0;
  const ordered = [...spans].sort((a, b) => a.start_ts - b.start_ts);
  ordered.forEach((s, i) => {
    if (i > 0 && ordered[i - 1].app !== s.app) switches++;
    if (s.project_id === null) return;
    if (run && run.project === s.project_id && s.start_ts - run.to <= MIN) run.to = s.end_ts;
    else run = { from: s.start_ts, to: s.end_ts, project: s.project_id };
    if (!longest || run.to - run.from > longest.ms) longest = { from_ts: run.from, to_ts: run.to, ms: run.to - run.from, project_id: run.project };
  });
  const active = ordered.reduce((n, s) => n + s.end_ts - s.start_ts, 0);
  return {
    longest,
    switches_per_hour: active > 0 ? switches / (active / HOUR) : null,
    sessions_completed: reports.filter((r) => r.session.status === "completed").length,
    sessions_ended_early: reports.filter((r) => r.session.status === "ended_early").length,
    planned_ms: reports.reduce((n, r) => n + (r.session.planned_ms ?? 0), 0),
    planned_focused_ms: reports.reduce((n, r) => n + r.session.focused_ms, 0),
    focus_by_hour: byHour,
  };
}

function review(day: number): DayReview {
  const range = dayRange(day);
  const spans = spansIn(range);
  const projects = projectList();
  const entries = (mockTime("time_entries", { ...range }) as Entry[]).filter((e) => e.owner === USER);
  const isBreak = (id: number | null) => projects.find((p) => p.id === id)?.is_break === true;
  const ids = [...new Set([...spans.map((s) => s.project_id), ...entries.map((e) => e.project_id)])];
  const shares = ids.map((id) => ({
    project_id: id,
    name: projects.find((p) => p.id === id)?.name ?? "No project",
    activity_ms: sum(spans.filter((s) => s.project_id === id), range),
    entries_ms: entries.filter((e) => e.project_id === id).reduce((n, e) => n + clippedMs(e.start_ts, e.end_ts ?? Date.now(), range), 0),
    is_break: isBreak(id),
  }));
  const work = spans.filter((s) => !isBreak(s.project_id));
  const reports = sessions(day);
  const today = dateToDay(new Date());
  const done: Todo[] = reports.length === 0 ? [] : [
    {
      id: 1, title: "Send the proposal", note: "", project_id: 2, position: 0, done_ts: reports[0].session.ended_ts, deleted_ts: null,
      created_ts: range.from, updated_ts: range.from, change_no: 1, reference: null, created_by: "viewer", tracked_ms: 0,
    },
  ];
  return {
    day,
    from_ts: range.from,
    to_ts: range.to,
    active_ms: sum(work, range),
    passive_ms: sum(work.filter((s) => s.passive), range),
    break_ms: sum(spans, range) - sum(work, range),
    unsorted_ms: sum(spans.filter((s) => s.project_id === null), range),
    entries_ms: shares.reduce((n, p) => n + p.entries_ms, 0),
    projects: shares.sort((a, b) => b.activity_ms - a.activity_ms),
    sessions: reports,
    missed: day === today && !empty ? [{ schedule_id: 1, day, name: "Weekly planning", start_ts: range.from + 8 * HOUR, until_ts: range.from + 8.5 * HOUR }] : [],
    todos_done: done,
    goals: spans.length > 0 || day === today ? progress(day) : [],
    figures: figures(work, reports),
  };
}

function find(id: number): TimeGoal {
  const found = goals.find((g) => g.id === id);
  if (!found) throw new Error("This item no longer exists.");
  return found;
}

export function mockDay(command: string, args: Record<string, unknown> = {}): unknown {
  switch (command) {
    case "time_goals":
      return goals.map((g) => ({ ...g }));
    case "time_goal_progress":
      return progress(dateToDay(new Date()));
    case "time_goal_create": {
      const made: TimeGoal = { ...(args.goal as NewTimeGoal), id: nextId++, enabled: true, created_by: "viewer", updated_ts: Date.now() };
      goals.push(made);
      return { ...made };
    }
    case "time_goal_update": {
      const found = find(args.id as number);
      Object.assign(found, args.patch as TimeGoalPatch, { updated_ts: Date.now() });
      return { ...found };
    }
    case "time_goal_delete":
      goals = goals.filter((g) => g.id !== args.id);
      return null;
    case "day_review":
      return review(args.day as number);
    case "day_figures": {
      const range = { from: args.from as number, to: args.to as number };
      const days: SessionReport[] = [];
      for (let day = dateToDay(new Date(range.from)); dayRange(day).from < range.to; day = shiftDay(day, 1)) days.push(...sessions(day));
      return figures(spansIn(range), days);
    }
    default:
      throw new Error(`${command} has no sample data`);
  }
}
