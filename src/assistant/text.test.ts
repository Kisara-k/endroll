import { describe, expect, it } from "vitest";
import { canStop, ownerLabel, rangeLabel } from "./text";

describe("assistant text", () => {
  it("names a day once and a range with both ends", () => {
    expect(rangeLabel({ from: "2026-12-15", to: "2026-12-15" })).toBe("Tue 15 Dec");
    expect(rangeLabel({ from: "2026-12-14", to: "2026-12-20" })).toBe("Mon 14 Dec to Sun 20 Dec");
  });

  it("offers Stop until a request has ended", () => {
    expect(canStop("working")).toBe(true);
    expect(canStop("needs_review")).toBe(true);
    expect(canStop("done")).toBe(false);
  });

  it("calls the user You", () => {
    expect(ownerLabel("user")).toBe("You");
    expect(ownerLabel("claude")).toBe("claude");
  });
});
