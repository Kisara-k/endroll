import { describe, expect, it } from "vitest";
import { hostName, parseLines, parseSites } from "./logic";

describe("hostName", () => {
  it("keeps only the host", () => {
    expect(hostName(" https://user@WWW.GitHub.com:443/a?b#c ")).toBe("www.github.com");
    expect(hostName("youtube.com/watch?v=1")).toBe("youtube.com");
    expect(hostName("example.org.")).toBe("example.org");
  });
  it("is empty for text with spaces or nothing", () => {
    expect(hostName("two words")).toBe("");
    expect(hostName("  ")).toBe("");
  });
});

describe("excluded lists", () => {
  it("splits and cleans websites", () => {
    expect(parseSites("a.com, https://b.com/x\nA.com;  c.com")).toEqual(["a.com", "b.com", "c.com"]);
  });
  it("keeps commas in title texts", () => {
    expect(parseLines(" Salary, 2026 \n\nDiary\nDiary")).toEqual(["Salary, 2026", "Diary"]);
  });
});
