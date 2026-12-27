// The shapes of `crates/core/src/browser.rs`.

export interface AllowedSite {
  site: string;
  until_ts: number | null;
}

export interface SitePolicy {
  mode: "block" | "allow" | null;
  sites: string[];
  limited: string[];
  allowed: AllowedSite[];
  ends_ts: number | null;
  intention: string;
  left: string[];
  allow_wait_s: number;
}

export type ToBrowser = { type: "policy"; policy: SitePolicy } | { type: "recorder_gone" };

export type FromBrowser =
  | { type: "tab"; title: string; host: string }
  | { type: "blurred" }
  | { type: "blocked"; host: string }
  | { type: "allow"; host: string; minutes: number | null };

/** From the block page to the background worker. */
export type PageRequest =
  | { type: "info"; url: string }
  | { type: "allow"; url: string; minutes: number | null }
  | { type: "back" };

export interface PageInfo {
  host: string;
  intention: string;
  left: string[];
  /** Blocked for its time limit, not by the session's list. */
  limit: boolean;
  wait_s: number;
  /** No recorder: nothing can be asked for, the block lifts by itself. */
  lost: boolean;
}

export const FREE: SitePolicy = {
  mode: null,
  sites: [],
  limited: [],
  allowed: [],
  ends_ts: null,
  intention: "",
  left: [],
  allow_wait_s: 0,
};
