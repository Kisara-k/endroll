import { describe, expect, it } from "vitest";
import manifest from "../manifest.json";
import { effective, lost, nextChange, received, START } from "../src/lift.js";
import { matches, verdict } from "../src/match.js";
import { FREE, type SitePolicy } from "../src/messages.js";
import { tabMessage } from "../src/report.js";
import { rulesFor } from "../src/rules.js";

const policy = (over: Partial<SitePolicy>): SitePolicy => ({ ...FREE, ...over });
const url = (text: string) => new URL(text);

describe("matching", () => {
  it("takes a site with its subdomains and no look-alike", () => {
    expect(matches(url("https://m.example.com/a"), "example.com")).toBe(true);
    expect(matches(url("https://example.com./"), "example.com")).toBe(true);
    expect(matches(url("https://notexample.com/"), "example.com")).toBe(false);
    expect(matches(url("https://example.com.evil.org/"), "example.com")).toBe(false);
  });

  it("takes the beginning of a path, whatever the case and port", () => {
    expect(matches(url("http://www.a.test:81/Shorts/1"), "a.test/shorts")).toBe(true);
    expect(matches(url("http://a.test/watch?next=/shorts"), "a.test/shorts")).toBe(false);
  });

  it("decides a list, a limit and an exception", () => {
    const block = policy({ mode: "block", sites: ["a.test"] });
    const allow = policy({ mode: "allow", sites: ["a.test"] });
    expect(verdict("http://a.test/", block, 0)).toBe("listed");
    expect(verdict("http://b.test/", block, 0)).toBe("free");
    expect(verdict("http://a.test/", allow, 0)).toBe("free");
    expect(verdict("http://b.test/", allow, 0)).toBe("listed");
    expect(verdict("chrome://newtab/", allow, 0)).toBe("free");
    const limited = policy({ limited: ["b.test"], allowed: [{ site: "b.test", until_ts: 10 }] });
    expect(verdict("http://b.test/", limited, 9)).toBe("free");
    expect(verdict("http://b.test/", limited, 10)).toBe("limited");
  });
});

describe("rules", () => {
  it("makes nothing of a free policy", () => {
    expect(rulesFor(FREE, 0)).toEqual([]);
  });

  it("blocks hosts together, paths one by one and lets exceptions win", () => {
    const rules = rulesFor(
      policy({
        mode: "block",
        sites: ["a.test", "b.test", "c.test/x.y"],
        allowed: [
          { site: "a.test", until_ts: null },
          { site: "b.test", until_ts: 1 },
        ],
      }),
      5,
    );
    expect(rules.map((r) => [r.priority, r.action.type, r.condition.requestDomains])).toEqual([
      [2, "block", ["a.test", "b.test"]],
      [2, "block", ["c.test"]],
      [4, "allow", ["a.test"]],
    ]);
    expect(rules[1].condition.regexFilter).toBe("^https?://[^/]+/x\\.y");
    expect(new Set(rules.map((r) => r.id)).size).toBe(3);
  });

  it("blocks all websites but those of an allow list", () => {
    const rules = rulesFor(policy({ mode: "allow", sites: ["a.test"], limited: ["a.test"] }), 0);
    expect(rules.map((r) => [r.priority, r.action.type])).toEqual([
      [1, "block"],
      [2, "allow"],
      [3, "block"],
    ]);
  });
});

describe("lifting", () => {
  const blocking = policy({ mode: "block", sites: ["a.test"], limited: ["b.test"], ends_ts: 1000 });

  it("lifts the list at the end and keeps limits", () => {
    const state = received(blocking);
    expect(effective(state, 999, 60).mode).toBe("block");
    expect(effective(state, 1000, 60)).toMatchObject({ mode: null, sites: [], limited: ["b.test"] });
    expect(nextChange(state, 0, 60)).toBe(1000);
  });

  it("lifts everything a while after the first loss, and a new policy ends that", () => {
    const state = lost(lost(received(blocking), 100), 150);
    expect(effective(state, 159, 60).mode).toBe("block");
    expect(nextChange(state, 100, 60)).toBe(160);
    expect(effective(state, 160, 60)).toBe(FREE);
    expect(effective(received(blocking), 160, 60).mode).toBe("block");
    expect(effective(lost(START, 0), 0, 60)).toBe(FREE);
  });
});

describe("report", () => {
  it("sends the host name only", () => {
    expect(tabMessage("https://www.a.test/private?q=1", "A page", false)).toEqual({
      type: "tab",
      title: "A page",
      host: "a.test",
    });
    expect(tabMessage("https://www.a.test/private", "www.a.test/private", false)).toEqual({
      type: "tab",
      title: "www.a.test",
      host: "a.test",
    });
    expect(tabMessage("chrome://settings/", "Settings", false)).toMatchObject({ host: "" });
  });
});

// The registration allows exactly this id (`end_core::browser::EXTENSION_ID`).
describe("id", () => {
  it("comes from the key of the manifest", async () => {
    const bytes = Uint8Array.from(atob(manifest.key), (c) => c.charCodeAt(0));
    const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
    const id = [...hash.slice(0, 16)]
      .flatMap((b) => [b >> 4, b & 15])
      .map((n) => String.fromCharCode(97 + n))
      .join("");
    const core = (await import("../../crates/core/src/browser.rs?raw" as string)).default;
    expect(core).toContain(`EXTENSION_ID: &str = "${id}"`);
  });
});
