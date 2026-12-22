import { describe, expect, it } from "vitest";
import { dayHeading, fieldName, fieldValue, whoLabel } from "./text";

describe("history words", () => {
  it("names who made a change", () => {
    expect(whoLabel({ kind: "you", name: "" })).toBe("You");
    expect(whoLabel({ kind: "app_ai", name: "" })).toBe("Endroll's AI");
    expect(whoLabel({ kind: "agent", name: "claude" })).toBe("claude");
  });

  it("heads days relative to now", () => {
    const now = new Date(2026, 11, 22, 12);
    expect(dayHeading(new Date(2026, 11, 22, 1).toISOString(), now)).toBe("Today");
    expect(dayHeading(new Date(2026, 11, 21, 23).toISOString(), now)).toBe("Yesterday");
    expect(dayHeading(new Date(2025, 0, 2, 12).toISOString(), now)).toContain("2025");
  });

  it("writes the values of a conflict for a person", () => {
    expect(fieldName("project_id")).toBe("Project");
    expect(fieldName("image quality")).toBe("Image quality");
    expect(fieldValue({ name: "end_ts" }, null)).toBe("Still running");
    expect(fieldValue({ name: "tag_ids" }, ["a", "b"])).toBe("a, b");
    expect(fieldValue({ name: "enabled" }, false)).toBe("Off");
    expect(fieldValue({ name: "description" }, "")).toBe("Not set");
  });
});
