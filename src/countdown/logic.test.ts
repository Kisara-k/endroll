import { describe, expect, it } from "vitest";
import type { CountdownView } from "./api";
import {
  NEW_DRAFT,
  draftChanged,
  draftDuration,
  draftError,
  draftOf,
  durationError,
  elapsedShare,
  formatCountdown,
  formatSpan,
  fromPicker,
  hotkeysCollide,
  joinDuration,
  parseField,
  parseHex,
  pickerValue,
  pollInterval,
  primaryCommand,
  remainingAt,
  resetsOnSave,
  reusableFor,
  splitDuration,
  toHex,
} from "./logic";

function view(patch: Partial<CountdownView> = {}): CountdownView {
  return {
    id: 1,
    name: "Tea",
    duration_ms: 180_000,
    repeat: false,
    overtime: false,
    phase: "idle",
    remaining_ms: 180_000,
    ends_ts: null,
    shown: false,
    ...patch,
  };
}

describe("durations", () => {
  it("splits and joins", () => {
    expect(splitDuration(3_725_000)).toEqual({ h: 1, m: 2, s: 5 });
    expect(joinDuration({ h: 1, m: 2, s: 5 })).toBe(3_725_000);
    expect(splitDuration(99 * 3_600_000 + 59 * 60_000 + 59_000)).toEqual({ h: 99, m: 59, s: 59 });
    expect(splitDuration(-5)).toEqual({ h: 0, m: 0, s: 0 });
  });

  it("reads whole numbers within a limit", () => {
    expect(parseField(" 12 ", 99)).toBe(12);
    expect(parseField("", 99)).toBeNull();
    expect(parseField("-1", 99)).toBeNull();
    expect(parseField("1.5", 99)).toBeNull();
    expect(parseField("100", 99)).toBeNull();
  });

  it("limits to one second up to 99:59:59", () => {
    expect(durationError(0)).not.toBe("");
    expect(durationError(1000)).toBe("");
    expect(durationError(100 * 3_600_000)).not.toBe("");
  });

  it("reads as 1 h 05 min or 12 min", () => {
    expect(formatSpan(3_900_000)).toBe("1 h 05 min");
    expect(formatSpan(12 * 60_000)).toBe("12 min");
    expect(formatSpan(90_000)).toBe("1 min 30 s");
    expect(formatSpan(45_000)).toBe("45 s");
    expect(formatSpan(2 * 3_600_000)).toBe("2 h");
    expect(formatSpan(0)).toBe("0 s");
  });
});

describe("the countdown display", () => {
  it("counts in H:MM:SS and rounds seconds up", () => {
    expect(formatCountdown(25 * 60_000)).toBe("0:25:00");
    expect(formatCountdown(1_500)).toBe("0:00:02");
    expect(formatCountdown(0)).toBe("0:00:00");
    expect(formatCountdown(3_661_000)).toBe("1:01:01");
  });

  it("marks time past zero", () => {
    expect(formatCountdown(-5_400)).toBe("+0:00:05");
    expect(formatCountdown(-300)).toBe("0:00:00");
  });

  it("counts down from the end time between polls", () => {
    const running = view({ phase: "running", remaining_ms: 10_000, ends_ts: 100_000 });
    expect(remainingAt(running, 95_000)).toBe(5_000);
    expect(remainingAt(running, 100_000 + 4_000)).toBe(0);
    expect(remainingAt({ ...running, overtime: true }, 104_000)).toBe(-4_000);
  });

  it("uses the stored time when it does not run", () => {
    expect(remainingAt(view({ phase: "paused", remaining_ms: 42_000 }), 5)).toBe(42_000);
    expect(remainingAt(view(), 5)).toBe(180_000);
    expect(remainingAt(view({ phase: "finished", ends_ts: 10, remaining_ms: 0 }), 99_999)).toBe(0);
  });

  it("measures progress", () => {
    const running = view({ phase: "running", duration_ms: 100_000, ends_ts: 100_000, remaining_ms: 100_000 });
    expect(elapsedShare(running, 0)).toBe(0);
    expect(elapsedShare(running, 25_000)).toBe(0.25);
    expect(elapsedShare(running, 500_000)).toBe(1);
    expect(elapsedShare(view({ phase: "finished" }), 0)).toBe(1);
    expect(elapsedShare(view(), 0)).toBe(0);
  });

  it("polls fast only while something runs", () => {
    expect(pollInterval([])).toBe(3000);
    expect(pollInterval([view({ phase: "paused" })])).toBe(3000);
    expect(pollInterval([view(), view({ phase: "running" })])).toBe(1000);
  });

  it("offers the command that fits the state", () => {
    expect(primaryCommand("idle").command).toBe("start");
    expect(primaryCommand("finished").command).toBe("start");
    expect(primaryCommand("running").command).toBe("pause");
    expect(primaryCommand("paused").command).toBe("resume");
  });
});

describe("starting a preset", () => {
  it("reuses an idle or finished countdown with the same name and duration", () => {
    const list = [view({ id: 1, phase: "running" }), view({ id: 2, phase: "finished" }), view({ id: 3 })];
    expect(reusableFor(list, "Tea", 180_000)).toBe(2);
    expect(reusableFor([view({ id: 3 })], "Tea", 180_000)).toBe(3);
  });

  it("adds a copy when the match is running or paused, or differs", () => {
    expect(reusableFor([view({ phase: "running" }), view({ id: 2, phase: "paused" })], "Tea", 180_000)).toBeNull();
    expect(reusableFor([view()], "Tea", 240_000)).toBeNull();
    expect(reusableFor([view()], "Coffee", 180_000)).toBeNull();
  });
});

describe("the editor draft", () => {
  it("starts equal to its countdown", () => {
    const c = view();
    expect(draftChanged(draftOf(c), c)).toBe(false);
    expect(draftDuration(draftOf(c))).toBe(180_000);
  });

  it("notices every change", () => {
    const c = view();
    expect(draftChanged({ ...draftOf(c), name: "Tea 2" }, c)).toBe(true);
    expect(draftChanged({ ...draftOf(c), m: "4" }, c)).toBe(true);
    expect(draftChanged({ ...draftOf(c), repeat: true }, c)).toBe(true);
    expect(draftChanged({ ...draftOf(c), overtime: true }, c)).toBe(true);
    expect(draftChanged({ ...draftOf(c), name: "  Tea " }, c)).toBe(false);
  });

  it("explains what cannot be saved", () => {
    expect(draftError(NEW_DRAFT)).toBe("");
    expect(draftError({ ...NEW_DRAFT, name: "  " })).toMatch(/name/);
    expect(draftError({ ...NEW_DRAFT, m: "x" })).toMatch(/whole/);
    expect(draftError({ ...NEW_DRAFT, m: "0" })).toMatch(/one second/);
    expect(draftError({ ...NEW_DRAFT, h: "99", m: "59", s: "60" })).toMatch(/99:59:59/);
  });

  it("warns that a new duration stops a running countdown", () => {
    const running = view({ phase: "running" });
    expect(resetsOnSave({ ...draftOf(running), m: "4" }, running)).toBe(true);
    expect(resetsOnSave({ ...draftOf(running), name: "x" }, running)).toBe(false);
    expect(resetsOnSave({ ...draftOf(view()), m: "4" }, view())).toBe(false);
  });
});

describe("colors", () => {
  it("reads #RGB, #RRGGBB and #RRGGBBAA like the recorder", () => {
    expect(parseHex("#4CC2FF")).toEqual([0x4c, 0xc2, 0xff, 255]);
    expect(parseHex("4cc2ff80")).toEqual([0x4c, 0xc2, 0xff, 0x80]);
    expect(parseHex("#fa0")).toEqual([255, 170, 0, 255]);
    expect(parseHex("#12")).toBeNull();
    expect(parseHex("#GG0000")).toBeNull();
    expect(parseHex("#1234567")).toBeNull();
    expect(parseHex("")).toBeNull();
  });

  it("writes hex with alpha only when it is not opaque", () => {
    expect(toHex([1, 2, 3, 255])).toBe("#010203");
    expect(toHex([1, 2, 3, 4])).toBe("#01020304");
    expect(pickerValue([0xab, 0xcd, 0xef, 0x10])).toBe("#abcdef");
  });

  it("keeps the alpha when a color is picked", () => {
    expect(fromPicker("#ff0000", [0, 0, 0, 0x38])).toEqual([255, 0, 0, 0x38]);
    expect(fromPicker("nope", [0, 0, 0, 0])).toBeNull();
  });
});

describe("shortcuts", () => {
  it("lets only a key that is on collide", () => {
    expect(hotkeysCollide("off", "off")).toBe(false);
    expect(hotkeysCollide("ctrl_alt_t", "ctrl_alt_t")).toBe(true);
    expect(hotkeysCollide("ctrl_alt_t", "ctrl_alt_s")).toBe(false);
  });
});
