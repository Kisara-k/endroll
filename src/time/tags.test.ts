import { describe, expect, it } from "vitest";
import { dateToDay } from "../format";
import { dayRange } from "./logic";
import {
  MAX_TAG_CHARS,
  addTag,
  awayText,
  checkTag,
  exportFileName,
  exportSummary,
  importSummary,
  removeTag,
  suggestTags,
} from "./tags";

const at = (hour: number, minute = 0, day = 10) => new Date(2026, 11, day, hour, minute).getTime();

describe("tag names", () => {
  it("are trimmed and checked like the record does", () => {
    expect(checkTag("  Client work ")).toEqual({ ok: true, name: "Client work" });
    expect(checkTag("   ")).toMatchObject({ ok: false });
    expect(checkTag("a,b")).toMatchObject({ ok: false, error: "A tag name cannot contain a comma." });
    expect(checkTag("x".repeat(MAX_TAG_CHARS))).toMatchObject({ ok: true });
    expect(checkTag("x".repeat(MAX_TAG_CHARS + 1))).toMatchObject({ ok: false });
    // Characters, not UTF-16 units.
    expect(checkTag("\u{1F600}".repeat(MAX_TAG_CHARS))).toMatchObject({ ok: true });
  });

  it("are added once, whatever the case, and removed without regard to case", () => {
    const one = addTag([], " Client ");
    expect(one).toEqual({ tags: ["Client"], error: "" });
    expect(addTag(one.tags, "client")).toEqual({ tags: ["Client"], error: "" });
    expect(addTag(one.tags, "a,b")).toMatchObject({ tags: ["Client"], error: expect.any(String) });
    expect(removeTag(["Client", "Deep"], "CLIENT")).toEqual(["Deep"]);
  });

  it("are suggested from the existing ones: not yet chosen, matching, most used first", () => {
    const all = [
      { id: 1, name: "Client", entries: 5 },
      { id: 2, name: "Deep work", entries: 9 },
      { id: 3, name: "Admin", entries: 2 },
      { id: 4, name: "Clean-up", entries: 2 },
    ];
    expect(suggestTags(all, ["deep work"], "").map((t) => t.name)).toEqual(["Client", "Admin", "Clean-up"]);
    expect(suggestTags(all, [], "cl").map((t) => t.name)).toEqual(["Client", "Clean-up"]);
    expect(suggestTags(all, [], "zzz")).toEqual([]);
    expect(suggestTags(all, [], "", 2)).toHaveLength(2);
  });
});

describe("away notice", () => {
  it("names the times and the length", () => {
    expect(awayText({ from_ts: at(10, 5), to_ts: at(10, 32) })).toBe(
      "You were away from 10:05 to 10:32 (27 min) while the timer ran.",
    );
    expect(awayText({ from_ts: at(9, 0), to_ts: at(10, 5) })).toBe(
      "You were away from 09:00 to 10:05 (1 h 05 min) while the timer ran.",
    );
  });

  it("has no em dash", () => {
    expect(awayText({ from_ts: 0, to_ts: 1 })).not.toContain("—");
  });
});

describe("CSV", () => {
  it("names the file after the first and the last day of the range", () => {
    expect(exportFileName({ from: dayRange(20261207).from, to: dayRange(20261213).to }, "")).toBe("endroll-2026-12-07_2026-12-13.csv");
    const day = dayRange(dateToDay(new Date(2026, 0, 5)));
    expect(exportFileName(day, "")).toBe("endroll-2026-01-05_2026-01-05.csv");
    expect(exportFileName(day, "Client A/B: 50%?")).toBe("endroll-2026-01-05_2026-01-05-Client A-B- 50%-.csv");
  });

  it("words the export result", () => {
    expect(exportSummary(12, "")).toBe("Exported 12 entries");
    expect(exportSummary(1, "")).toBe("Exported 1 entry");
    expect(exportSummary(0, "")).toBe("Exported 0 entries");
    expect(exportSummary(1, "Client")).toBe("Exported 1 entry tagged Client");
  });

  it("words the import result, leaving out what did not happen", () => {
    expect(importSummary({ added: 3, skipped: 0, projects_created: 0, tags_created: 0, errors: [] })).toEqual({
      lines: ["Added 3 entries."],
      errors: [],
    });
    const full = importSummary({
      added: 1,
      skipped: 2,
      projects_created: 1,
      tags_created: 4,
      errors: ["Row 7: the end is before the start."],
    });
    expect(full.lines).toEqual(["Added 1 entry.", "Skipped 2 entries you already have.", "Created 1 project and 4 tags."]);
    expect(full.errors).toHaveLength(1);
  });
});
