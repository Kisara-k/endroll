import { describe, expect, it } from "vitest";
import type { Settings, Shot, WatchRule } from "../api";
import { NO_FILTERS, applyFilters, hasFilters } from "../format";
import {
  addSize,
  changeRule,
  exportText,
  intervalText,
  clockText,
  keepWindowSettings,
  videoName,
  presetValue,
  refusal,
  ruleKey,
  selectRange,
  shortestInterval,
  toggleSelected,
  watchWindow,
  watchingRule,
  windowChoices,
} from "./logic";

const rule = (app: string, title = "", on = true): WatchRule => ({ app, title, on, size: null, interval_ms: null });
const win = (title: string) => ({ app: "Code.exe", title });
const shot = (id: number, over: Partial<Shot> = {}): Shot => ({
  id,
  ts: id * 1000,
  trigger: "click",
  app: "code.exe",
  app_name: "Code",
  title: "a",
  path: "",
  width: 100,
  height: 100,
  bytes: 1,
  source: "window",
  window: 1,
  kept: false,
  ...over,
});

describe("watched windows", () => {
  it("adds a rule for the application, and switches it off and on again", () => {
    const on = watchWindow([], win("main.rs"), true);
    expect(on).toEqual([rule("code.exe")]);
    const off = watchWindow(on, win("main.rs"), false);
    expect(off).toEqual([rule("code.exe", "", false)]);
    expect(watchWindow(off, win("main.rs"), true)).toEqual(on);
  });

  it("matches the title text without regard to case", () => {
    const rules = [rule("code.exe", "Endroll")];
    expect(watchingRule(rules, win("x - ENDROLL"))).toBeDefined();
    expect(watchingRule(rules, win("other"))).toBeUndefined();
    expect(watchWindow(rules, win("other"), true)).toHaveLength(2);
  });

  it("refuses a change that makes two rules the same", () => {
    const rules = [rule("code.exe", "a"), rule("code.exe", "b")];
    expect(changeRule(rules, ruleKey(rules[1]), { title: " A " })).toBeNull();
    expect(changeRule(rules, ruleKey(rules[1]), { title: " c " })?.[1].title).toBe("c");
  });
});

describe("sizes and messages", () => {
  it("says when a size was not taken", () => {
    expect(refusal("Notepad", { width: 1920, height: 1080 }, { width: 1200, height: 700 })).toBe(
      "Notepad is now 1200 x 700. It does not allow 1920 x 1080.",
    );
    expect(refusal("Notepad", { width: 1, height: 2 }, { width: 1, height: 2 })).toBeNull();
  });

  it("finds the preset of a size and names new ones apart", () => {
    const sizes = [{ name: "HD", width: 1280, height: 720 }];
    expect(presetValue(sizes, { width: 1280, height: 720 })).toBe("0");
    expect(presetValue(sizes, { width: 1, height: 1 })).toBe("");
    expect(addSize(addSize(sizes)).map((s) => s.name)).toEqual(["HD", "My size", "My size 2"]);
  });

  it("reports an export", () => {
    expect(exportText({ files: 1, missing: 0, folder: "D:\\v" })).toBe("Exported 1 image to D:\\v.");
    expect(exportText({ files: 3, missing: 2, folder: "D:\\v" })).toBe("Exported 3 images to D:\\v. 2 images were missing.");
  });

  it("keeps the settings of the Windows page when a draft is saved", () => {
    const draft = { quality: 50, watch_interval_ms: 5000, watched_windows: [], window_sizes: [] } as unknown as Settings;
    const now = { quality: 80, watch_interval_ms: 9000, watched_windows: [rule("a.exe")], window_sizes: [] } as unknown as Settings;
    expect(keepWindowSettings(draft, now)).toMatchObject({ quality: 50, watch_interval_ms: 9000, watched_windows: [rule("a.exe")] });
  });
});

describe("videos", () => {
  it("reads the file name", () => {
    expect(videoName("2020-03-04 14-05-09 Node.js 2.mp4").app).toBe("Node.js 2");
    expect(videoName("2020-03-04 14-05-09 Edge.mp4").when).toContain("14:05");
    expect(videoName("holiday.mp4")).toEqual({ app: "holiday.mp4", when: "" });
  });

  it("shows how long it runs", () => {
    expect([-5, 5_900, 760_000, 3_725_000].map(clockText)).toEqual(["0:00", "0:05", "12:40", "1:02:05"]);
  });
});

describe("selection", () => {
  it("toggles and selects ranges in the order shown", () => {
    expect([...toggleSelected(new Set([1]), 1)]).toEqual([]);
    expect([...selectRange(new Set([9]), [5, 4, 3, 2], 5, 3)].sort()).toEqual([3, 4, 5, 9]);
    expect([...selectRange(new Set(), [5, 4], null, 4)]).toEqual([4]);
    expect([...selectRange(new Set(), [5, 4], 77, 4)]).toEqual([4]);
  });
});

describe("filters", () => {
  const shots = [shot(1), shot(2, { window: 2, title: "b", kept: true }), shot(3, { title: "a2" })];

  it("offers windows by their latest title only when there are several", () => {
    expect(windowChoices(shots, "code.exe")).toEqual([
      { window: 1, label: "a2" },
      { window: 2, label: "b" },
    ]);
    expect(windowChoices([shots[0]], "code.exe")).toEqual([]);
  });

  it("filters kept ones and one window", () => {
    expect(applyFilters(shots, { ...NO_FILTERS, kept: true }).map((s) => s.id)).toEqual([2]);
    expect(applyFilters(shots, { ...NO_FILTERS, window: 1 }).map((s) => s.id)).toEqual([1, 3]);
    expect(hasFilters({ ...NO_FILTERS, window: 1 })).toBe(true);
    expect(hasFilters(NO_FILTERS)).toBe(false);
  });
});

describe("intervals", () => {
  it("are written in the unit that fits", () => {
    expect([10, 250, 1000, 1500, 60_000, 90_000].map(intervalText)).toEqual(["10 ms", "250 ms", "1 s", "1.5 s", "1 min", "90 s"]);
  });
  it("of rules that are off do not count, and the default stands in", () => {
    const fast = { ...rule("a.exe"), interval_ms: 50 };
    expect(shortestInterval({ watch_interval_ms: 5000, watched_windows: [rule("b.exe"), fast] })).toBe(50);
    expect(shortestInterval({ watch_interval_ms: 5000, watched_windows: [rule("b.exe"), { ...fast, on: false }] })).toBe(5000);
    expect(shortestInterval({ watch_interval_ms: 5000, watched_windows: [] })).toBeNull();
  });
});
