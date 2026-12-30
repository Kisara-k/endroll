import { describe, expect, it } from "vitest";
import type { Shot } from "./api";
import {
  NO_FILTERS,
  applyFilters,
  buildRows,
  countApps,
  dateToDay,
  dayToDate,
  formatBytes,
  formatDayShort,
  formatDuration,
  hasFilters,
  triggerLabel,
} from "./format";

function shot(id: number, hour: number, minute: number, app = "code.exe", title = "main.rs"): Shot {
  return {
    id,
    ts: new Date(2026, 11, 10, hour, minute, 0).getTime(),
    trigger: "click",
    app,
    app_name: app === "code.exe" ? "Visual Studio Code" : "",
    title,
    path: "",
    width: 2560,
    height: 1600,
    bytes: 1,
    source: "window",
    window: 1,
    kept: false,
  };
}

describe("formatting", () => {
  it("formats sizes and durations", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(20 * 1024 ** 3)).toBe("20.0 GB");
    expect(formatBytes(150 * 1024 ** 2)).toBe("150 MB");
    expect(formatDuration(20_000)).toBe("less than a minute");
    expect(formatDuration(35 * 60_000)).toBe("35 min");
    expect(formatDuration((14 * 60 + 5) * 60_000)).toBe("14 h 05 min");
  });

  it("round-trips day numbers and names recent days", () => {
    const now = new Date(2026, 11, 10, 12);
    expect(dateToDay(dayToDate(20261210))).toBe(20261210);
    expect(formatDayShort(20261210, now)).toBe("Today");
    expect(formatDayShort(20261209, now)).toBe("Yesterday");
    expect(formatDayShort(20261130, now)).toBe("Mon, Nov 30");
  });

  it("labels triggers, falling back to the raw value", () => {
    expect(triggerLabel("scroll_end")).toBe("Scroll end");
    expect(triggerLabel("future_thing")).toBe("future_thing");
  });
});

describe("filters", () => {
  const shots = [
    shot(1, 9, 5),
    shot(2, 9, 40, "chrome.exe", "Docs - Chrome"),
    shot(3, 11, 0),
    shot(4, 14, 30, "chrome.exe", "Mail"),
  ];

  it("passes everything through without filters", () => {
    expect(hasFilters(NO_FILTERS)).toBe(false);
    expect(applyFilters(shots, NO_FILTERS)).toBe(shots);
  });

  it("filters by application, time of day and text", () => {
    const ids = (f: Partial<typeof NO_FILTERS>) =>
      applyFilters(shots, { ...NO_FILTERS, ...f }).map((s) => s.id);
    expect(ids({ apps: new Set(["chrome.exe"]) })).toEqual([2, 4]);
    expect(ids({ from: "09:30", to: "11:00" })).toEqual([2, 3]);
    expect(ids({ from: "12:00" })).toEqual([4]);
    expect(ids({ query: "docs" })).toEqual([2]);
    expect(ids({ query: "visual studio" })).toEqual([1, 3]);
    expect(ids({ apps: new Set(["chrome.exe"]), to: "10:00" })).toEqual([2]);
  });

  it("counts applications, most used first", () => {
    expect(countApps([...shots, shot(5, 15, 0)]).map((a) => [a.app, a.count])).toEqual([
      ["code.exe", 3],
      ["chrome.exe", 2],
    ]);
    expect(countApps([shot(1, 9, 0, "", "")])[0].label).toBe("Unknown application");
  });
});

describe("timeline rows", () => {
  it("groups by hour and wraps to the column count", () => {
    const shots = [shot(1, 9, 0), shot(2, 9, 1), shot(3, 9, 2), shot(4, 10, 0)];
    const rows = buildRows(shots, 2);
    expect(rows.map((r) => (r.kind === "hour" ? `h${r.hour}:${r.count}` : r.shots.length))).toEqual([
      "h9:3",
      2,
      1,
      "h10:1",
      1,
    ]);
    const second = rows[2];
    expect(second.kind === "shots" && second.start).toBe(2);
    expect(buildRows([], 4)).toEqual([]);
    expect(buildRows(shots, 0).filter((r) => r.kind === "shots")).toHaveLength(4);
  });
});
