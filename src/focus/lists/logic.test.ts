import { describe, expect, it } from "vitest";
import { addSites, cleanExe, cleanSite, glance } from "./logic";

describe("cleanSite", () => {
  it("keeps the host and the beginning of a path", () => {
    expect(cleanSite(" https://www.YouTube.com:443/Shorts/?a=1#x ")).toBe("youtube.com/Shorts");
    expect(cleanSite("*.reddit.com/")).toBe("reddit.com");
    expect(cleanSite("localhost:3000")).toBe("localhost");
    expect(cleanSite("bücher.de")).toBe("bücher.de");
  });
  it("refuses what is no address", () => {
    for (const text of ["", "youtube", "a..com", "mailto:someone", "exa mple.com"]) expect(cleanSite(text)).toBeNull();
  });
});

describe("cleanExe", () => {
  it("takes the file name in lower case and adds .exe", () => {
    expect(cleanExe('"C:\\Games\\Steam\\Steam.exe"')).toBe("steam.exe");
    expect(cleanExe("Discord")).toBe("discord.exe");
  });
  it("refuses empty and impossible names", () => {
    expect(cleanExe("  ")).toBeNull();
    expect(cleanExe("a|b")).toBeNull();
  });
});

describe("addSites", () => {
  it("adds each once and returns the rest", () => {
    const { items, rejected } = addSites([], "youtube.com,\nwww.youtube.com nope; reddit.com");
    expect(items.map((i) => i.pattern)).toEqual(["youtube.com", "reddit.com"]);
    expect(rejected).toEqual(["nope"]);
  });
});

describe("glance", () => {
  it("names applications before websites", () => {
    const items = [
      { kind: "site", pattern: "reddit.com", action: "close" },
      { kind: "app", pattern: "steam.exe", action: "close" },
    ] as const;
    expect(glance([...items], [{ exe: "steam.exe", name: "Steam", running: true }])).toBe("Steam, reddit.com");
  });
});
