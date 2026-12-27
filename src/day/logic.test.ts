import { describe, expect, it } from "vitest";
import type { GoalProgress, TimeGoal } from "../focus/api";
import { chartMax, checkins, goalLength, goalRule, goalShare, goalState, goalTimeProblem, hourSpan } from "./logic";

const H = 3_600_000;
const M = 60_000;
const goal: TimeGoal = {
  id: 1, direction: "at_least", ms: 2 * H, per: "day", field: "project", value: "1", block: false, enabled: true, created_by: "viewer", updated_ts: 0,
};
const progress = (patch: Partial<TimeGoal>, used: number): GoalProgress => ({
  goal: { ...goal, ...patch }, name: "x", used_ms: used, from_ts: 0, to_ts: 1, reached: used >= (patch.ms ?? goal.ms),
});

describe("time goals", () => {
  it("words the rule", () => {
    expect(goalLength(90 * M)).toBe("1 h 30 min");
    expect(goalRule(goal)).toBe("At least 2 h per day");
    expect(goalRule({ direction: "at_most", ms: 45 * M, per: "week" })).toBe("At most 45 min per week");
  });
  it("states what is left without judging", () => {
    expect(goalState(progress({}, H))).toBe("1 h 00 min to go");
    expect(goalState(progress({}, 3 * H))).toBe("Reached");
    expect(goalState(progress({ direction: "at_most" }, H))).toBe("1 h 00 min left");
    expect(goalState(progress({ direction: "at_most", block: true }, 2 * H))).toBe("Used up, kept away until the day ends");
  });
  it("fills the bar up to the goal", () => {
    expect(goalShare(H, 2 * H)).toBe(50);
    expect(goalShare(5 * H, 2 * H)).toBe(100);
  });
  it("refuses no time and more than the period holds", () => {
    expect(goalTimeProblem(0, 0, "day")).not.toBe("");
    expect(goalTimeProblem(24, 1, "day")).toBe("A day has 24 hours.");
    expect(goalTimeProblem(30, 0, "week")).toBe("");
  });
});

describe("sessions and hours", () => {
  it("reads check-in answers", () => {
    const event = { id: 1, session_id: 1, ts: 5, kind: "checkin" as const, subject: "sidetracked", note: "", until_ts: null };
    expect(checkins([event, { ...event, id: 2, kind: "break" }])).toEqual([{ id: 1, ts: 5, answer: "Sidetracked", note: "" }]);
  });
  it("scales the chart to round steps", () => {
    expect(chartMax([0, 0])).toBe(15 * M);
    expect(chartMax([20 * M])).toBe(30 * M);
    expect(chartMax([61 * M])).toBe(2 * H);
    expect(hourSpan(9)).toBe("09:00 to 10:00");
  });
});
