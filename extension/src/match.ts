import type { SitePolicy } from "./messages.js";

/** `path` is empty for a whole site, otherwise the lower-case beginning of a path. */
export interface Entry {
  host: string;
  path: string;
}

/** The address when it is a website's, else null. */
export function webUrl(address: string | undefined): URL | null {
  if (!address) return null;
  try {
    const url = new URL(address);
    return url.protocol === "http:" || url.protocol === "https:" ? url : null;
  } catch {
    return null;
  }
}

const bareHost = (host: string) => host.toLowerCase().replace(/\.$/, "");

/** The host name that leaves the extension. */
export const hostOf = (url: URL) => bareHost(url.hostname).replace(/^www\./, "");

/** A list entry `host` or `host/path-beginning`, encoded as addresses are. */
export function entry(text: string): Entry | null {
  const url = webUrl(`http://${text.trim()}`);
  if (!url) return null;
  const path = (url.pathname + url.search).toLowerCase();
  return { host: bareHost(url.hostname), path: path === "/" ? "" : path };
}

export function matches(url: URL, text: string): boolean {
  const e = entry(text);
  if (!e) return false;
  const host = bareHost(url.hostname);
  return (
    (host === e.host || host.endsWith(`.${e.host}`)) &&
    (url.pathname + url.search).toLowerCase().startsWith(e.path)
  );
}

export type Verdict = "free" | "listed" | "limited";

export function verdict(address: string | undefined, policy: SitePolicy, now: number): Verdict {
  const url = webUrl(address);
  if (!url) return "free";
  const on = (site: string) => matches(url, site);
  if (policy.allowed.some((a) => (a.until_ts === null || a.until_ts > now) && on(a.site))) return "free";
  if (policy.limited.some(on)) return "limited";
  if (policy.mode === "block" && policy.sites.some(on)) return "listed";
  if (policy.mode === "allow" && !policy.sites.some(on)) return "listed";
  return "free";
}
