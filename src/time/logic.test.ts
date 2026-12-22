import { describe, expect, it } from "vitest";
import { EXCLUDED_APP } from "./api";
import {
  PALETTE,
  appColor,
  axisRange,
  barShare,
  clippedMs,
  customRange,
  dateInputValue,
  dayFigures,
  dayRange,
  daysIn,
  formatElapsed,
  formatLength,
  formatRange,
  hourTicks,
  place,
  presetRange,
  shiftDay,
  suggestionKey,
  timeInputValue,
  withTime,
} from "./logic";

const HOUR = 3_600_000;
const MIN = 60_000;
const at = (hour: number, minute = 0, day = 10) => new Date(2026, 11, day, hour, minute).getTime();

describe("durations", () => {
  it("reads as hours and minutes, minutes, or seconds below a minute", () => {
    expect(formatLength(65 * MIN)).toBe("1 h 05 min");
    expect(formatLength(12 * MIN)).toBe("12 min");
    expect(formatLength(12 * MIN + 59_000)).toBe("12 min");
    expect(formatLength(40_000)).toBe("40 s");
    expect(formatLength(0)).toBe("0 min");
    expect(formatLength(59_600)).toBe("59 s");
    expect(formatLength(26 * HOUR)).toBe("26 h 00 min");
  });

  it("counts a running timer as H:MM:SS", () => {
    expect(formatElapsed(0)).toBe("0:00:00");
    expect(formatElapsed(4 * MIN + 9_000)).toBe("0:04:09");
    expect(formatElapsed(12 * HOUR + 30 * MIN + 999)).toBe("12:30:00");
    expect(formatElapsed(-5000)).toBe("0:00:00");
  });
});

describe("days and ranges", () => {
  it("turns a day number into its local midnights", () => {
    expect(dayRange(20261210)).toEqual({ from: at(0), to: at(0, 0, 11) });
  });

  it("steps over month and year ends", () => {
    expect(shiftDay(20261231, 1)).toBe(20270101);
    expect(shiftDay(20260301, -1)).toBe(20260228);
    expect(shiftDay(20261210, 0)).toBe(20261210);
  });

  it("lists the days a range touches", () => {
    expect(daysIn({ from: at(0, 0, 8), to: at(0, 0, 11) })).toEqual([20261208, 20261209, 20261210]);
    expect(daysIn({ from: at(23, 0, 9), to: at(1, 0, 10) })).toEqual([20261209, 20261210]);
    expect(daysIn({ from: at(5), to: at(5) })).toEqual([]);
  });

  it("shows the counted figures of each day and zeros for the others", () => {
    const counted = { day: 20261209, active_ms: 5 * MIN, user_ms: 3 * MIN, agent_ms: MIN, entered_ms: 4 * MIN };
    const empty = { active_ms: 0, user_ms: 0, agent_ms: 0, entered_ms: 0 };
    expect(dayFigures({ from: at(0, 0, 8), to: at(0, 0, 11) }, [counted])).toEqual([
      { day: 20261208, ...empty },
      counted,
      { day: 20261210, ...empty },
    ]);
  });

  it("clips a period to a range", () => {
    const range = { from: at(9), to: at(10) };
    expect(clippedMs(at(8, 30), at(9, 30), range)).toBe(30 * MIN);
    expect(clippedMs(at(9, 10), at(9, 20), range)).toBe(10 * MIN);
    expect(clippedMs(at(10), at(11), range)).toBe(0);
  });

  it("gives every preset whole local days", () => {
    // Thursday, December 10, 2026.
    const now = new Date(2026, 11, 10, 15, 30);
    expect(presetRange("today", now)).toEqual({ from: at(0), to: at(0, 0, 11) });
    expect(presetRange("yesterday", now)).toEqual({ from: at(0, 0, 9), to: at(0) });
    expect(presetRange("this_week", now)).toEqual({ from: at(0, 0, 7), to: at(0, 0, 11) });
    expect(presetRange("last_7_days", now)).toEqual({ from: at(0, 0, 4), to: at(0, 0, 11) });
    expect(presetRange("this_month", now)).toEqual({ from: at(0, 0, 1), to: at(0, 0, 11) });
  });

  it("starts the week on Monday, also on a Sunday and a Monday", () => {
    const monday = new Date(2026, 11, 7).getTime();
    expect(presetRange("this_week", new Date(2026, 11, 13, 9)).from).toBe(monday);
    expect(presetRange("this_week", new Date(2026, 11, 7, 0, 1)).from).toBe(monday);
  });

  it("builds a custom range that includes its last day", () => {
    expect(customRange("2026-12-08", "2026-12-10")).toEqual({ from: at(0, 0, 8), to: at(0, 0, 11) });
    expect(customRange("2026-12-10", "2026-12-10")).toEqual({ from: at(0), to: at(0, 0, 11) });
    expect(customRange("2026-12-10", "2026-12-08")).toBeNull();
    expect(customRange("", "2026-12-08")).toBeNull();
    expect(customRange("2026-02-31", "2026-03-02")).toBeNull();
  });

  it("names a range by its days", () => {
    expect(formatRange({ from: at(0), to: at(0, 0, 11) })).toBe("Dec 10, 2026");
    expect(formatRange({ from: at(0, 0, 7), to: at(0, 0, 11) })).toBe("Dec 7 to Dec 10, 2026");
    expect(formatRange({ from: new Date(2025, 11, 30).getTime(), to: at(0, 0, 2) })).toBe("Dec 30, 2025 to Dec 1, 2026");
  });

  it("converts times for date and time inputs", () => {
    expect(dateInputValue(at(9, 5))).toBe("2026-12-10");
    expect(timeInputValue(at(9, 5))).toBe("09:05");
    expect(withTime(at(9, 5), "14:30")).toBe(at(14, 30));
    expect(withTime(at(23, 59), "00:00")).toBe(at(0));
    expect(withTime(at(9), "24:00")).toBeNull();
    expect(withTime(at(9), "soon")).toBeNull();
  });
});

describe("the day axis", () => {
  const day = dayRange(20261210);

  it("spans the first to the last item, rounded outwards to hours", () => {
    const items = [
      { start: at(8, 40), end: at(9, 10) },
      { start: at(16, 20), end: at(17, 11) },
    ];
    expect(axisRange(items, day)).toEqual({ from: at(8), to: at(18) });
  });

  it("is at least eight hours long", () => {
    expect(axisRange([{ start: at(10, 15), end: at(11) }], day)).toEqual({ from: at(10), to: at(18) });
    // Late in the day the start moves back instead.
    expect(axisRange([{ start: at(22, 15), end: at(23, 30) }], day)).toEqual({ from: at(16), to: day.to });
  });

  it("shows working hours for a day without items and never leaves the day", () => {
    expect(axisRange([], day)).toEqual({ from: at(9), to: at(17) });
    const overnight = [{ start: at(22, 0, 9), end: at(1, 30) }, { start: at(23), end: at(2, 0, 11) }];
    expect(axisRange(overnight, day)).toEqual(day);
    // Items of other days do not count.
    expect(axisRange([{ start: at(8, 0, 9), end: at(9, 0, 9) }], day)).toEqual({ from: at(9), to: at(17) });
  });

  it("marks hours and thins them out on a long axis", () => {
    const short = hourTicks({ from: at(8), to: at(16) });
    expect(short.map((t) => t.label)).toEqual(["08:00", "09:00", "10:00", "11:00", "12:00", "13:00", "14:00", "15:00", "16:00"]);
    expect(short[0].at).toBe(0);
    expect(short[4].at).toBe(50);
    expect(short[8].at).toBe(100);
    const whole = hourTicks(day);
    expect(whole.map((t) => t.label)).toEqual(["00:00", "03:00", "06:00", "09:00", "12:00", "15:00", "18:00", "21:00", "24:00"]);
    expect(hourTicks({ from: at(7), to: at(20) }).map((t) => t.label)).toEqual(["08:00", "10:00", "12:00", "14:00", "16:00", "18:00", "20:00"]);
  });

  it("places and clips blocks on the axis", () => {
    const axis = { from: at(8), to: at(16) };
    expect(place(at(10), at(12), axis)).toEqual({ left: 25, width: 25 });
    expect(place(at(7), at(9), axis)).toEqual({ left: 0, width: 12.5 });
    expect(place(at(15), at(18), axis)).toEqual({ left: 87.5, width: 12.5 });
    expect(place(at(6), at(8), axis)).toBeNull();
    expect(place(at(16), at(17), axis)).toBeNull();
    // A period that has only just opened still gets a place.
    expect(place(at(12), at(12), axis)).toEqual({ left: 50, width: 0 });
  });
});

describe("colors and bars", () => {
  it("keeps the color of an application stable", () => {
    expect(appColor("code.exe")).toBe(appColor("code.exe"));
    expect(appColor("Code.exe")).toBe(appColor("code.exe"));
    expect(appColor("code.exe")).toMatch(/^hsl\(\d+ 42% (58|68)%\)$/);
  });

  it("tells common applications apart and greys unnamed periods", () => {
    const apps = ["code.exe", "chrome.exe", "slack.exe", "windowsterminal.exe", "excel.exe", "winword.exe", "explorer.exe"];
    expect(new Set(apps.map(appColor)).size).toBe(apps.length);
    expect(appColor(EXCLUDED_APP)).toBe(appColor(""));
    expect(appColor(EXCLUDED_APP)).toMatch(/^#/);
  });

  it("offers ten distinct project colors", () => {
    expect(new Set(PALETTE).size).toBe(10);
    for (const color of PALETTE) expect(color).toMatch(/^#[0-9a-f]{6}$/);
  });

  it("sizes bars against the longest and keeps small ones visible", () => {
    expect(barShare(50, 100)).toBe(50);
    expect(barShare(100, 100)).toBe(100);
    expect(barShare(1, 10_000)).toBe(1);
    expect(barShare(0, 100)).toBe(0);
    expect(barShare(5, 0)).toBe(0);
  });

  it("keys a suggestion by project and times", () => {
    expect(suggestionKey({ project_id: 2, start_ts: 10, end_ts: 20 })).toBe("2:10:20");
  });
});
