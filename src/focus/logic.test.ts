import { describe, expect, it } from "vitest";
import type { Session, SessionReport } from "./api";
import {
  dayText,
  draftFrom,
  extrasText,
  focusedAt,
  groupByDay,
  leftAt,
  minuteOf,
  parseLength,
  sessionFrom,
  stateText,
  weekdaysText,
} from "./logic";

const MIN = 60_000;
const at = (d: number, h: number, m = 0) => new Date(2026, 11, d, h, m).getTime();

const running = {
  status: "running",
  ends_ts: at(27, 10, 50),
  resumed_ts: at(27, 10),
  focused_ms: 5 * MIN,
  paused_left_ms: null,
  paused_ts: null,
  pause_kind: null,
  pause_until: null,
} as Session;

describe("lengths", () => {
  it("reads the common ways to write one", () => {
    expect(["45", "45 min", "1h", "1h30", "1 h 30 min", "1:30"].map(parseLength)).toEqual(
      [45, 45, 60, 90, 90, 90].map((m) => m * MIN),
    );
  });
  it("refuses what is no length or out of range", () => {
    for (const text of ["", "0", "abc", "1:75", "601", "11h"]) expect(parseLength(text)).toBeNull();
  });
});

describe("a session's times", () => {
  it("counts from ends_ts and resumed_ts", () => {
    expect(leftAt(running, at(27, 10, 20))).toBe(30 * MIN);
    expect(focusedAt(running, at(27, 10, 20))).toBe(25 * MIN);
    expect(focusedAt(running, at(27, 12))).toBe(55 * MIN);
  });
  it("stands still while paused", () => {
    const paused = { ...running, status: "paused", paused_left_ms: 7 * MIN, paused_ts: at(27, 10, 5) } as Session;
    expect(leftAt(paused, at(27, 12))).toBe(7 * MIN);
    expect(focusedAt(paused, at(27, 12))).toBe(5 * MIN);
    expect(stateText({ ...paused, pause_kind: "break", pause_until: at(27, 10, 15) }, at(27, 10, 10))).toBe("On a break until 10:15");
    expect(stateText({ ...paused, pause_kind: "break", pause_until: at(27, 10, 15) }, at(27, 10, 20))).toBe("The break is over");
    expect(stateText({ ...paused, pause_kind: "away" }, at(27, 11))).toBe("Paused, you have been away since 10:05");
  });
});

describe("the start form", () => {
  it("starts from the last settings", () => {
    const d = draftFrom({ planned_ms: 45 * MIN, options: { list_id: 1, break_every_ms: 50 * MIN, break_ms: 10 * MIN, checkin_every_ms: null } });
    expect([d.length, d.own, d.breaks, d.checkins]).toEqual(["own", "45", true, false]);
    expect(sessionFrom(d)?.planned_ms).toBe(45 * MIN);
    expect(extrasText(d, [{ id: 1, name: "Writing", mode: "allow" } as never])).toEqual(["Only allowed: Writing", "Break every 50 min"]);
  });
  it("keeps no end, and offers 25 minutes without a last session", () => {
    expect(draftFrom({ planned_ms: null }).length).toBe("open");
    expect(sessionFrom(draftFrom(null))?.planned_ms).toBe(25 * MIN);
    expect(sessionFrom({ ...draftFrom(null), length: "own", own: "x" })).toBeNull();
  });
});

describe("days and schedules", () => {
  it("groups finished sessions by day, newest first", () => {
    const report = (start: number, ended: number | null) =>
      ({ session: { started_ts: start, ended_ts: ended }, summary: { focused_ms: MIN } }) as SessionReport;
    const days = groupByDay([report(at(26, 9), at(26, 10)), report(at(27, 9), at(27, 10)), report(at(27, 11), null), report(at(27, 8), at(27, 9))]);
    expect(days.map((d) => [d.day, d.reports.length, d.focused_ms])).toEqual([
      [20261227, 2, 2 * MIN],
      [20261226, 1, MIN],
    ]);
  });
  it("names days and times", () => {
    expect([127, 31, 96, 5].map(weekdaysText)).toEqual(["Every day", "Weekdays", "Weekends", "Mon, Wed"]);
    expect(dayText(20270101, new Date(2026, 11, 31))).toBe("Tomorrow");
    expect([minuteOf("09:30"), minuteOf("24:00"), minuteOf("")]).toEqual([570, null, null]);
  });
});
