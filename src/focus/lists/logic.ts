// How entries of a list are stored and described. Mirrors `clean_item` of crates/core/src/block.rs,
// so that the editor can show the stored form before saving.
import type { AppCandidate, BlockItem, ListMode } from "../api";

export const MODES: { value: ListMode; label: string }[] = [
  { value: "block", label: "Keeps these away" },
  { value: "allow", label: "Only these are allowed" },
];

export const modeLabel = (mode: ListMode) => MODES.find((m) => m.value === mode)!.label;

/** A host, optionally with the beginning of a path; null when the text is no website address. */
export function cleanSite(text: string): string | null {
  const bare = text
    .trim()
    .replace(/^[a-z][a-z0-9+.-]*:\/\//i, "")
    .split(/[?#]/)[0];
  const slash = bare.indexOf("/");
  const host = (slash < 0 ? bare : bare.slice(0, slash))
    .replace(/^.*@/, "")
    .replace(/:\d*$/, "")
    .toLowerCase()
    .replace(/^\*\./, "")
    .replace(/\.$/, "")
    .replace(/^www\./, "");
  if (host !== "localhost" && !/^[\p{L}\p{N}_-]+(\.[\p{L}\p{N}_-]+)+$/u.test(host)) return null;
  const path = slash < 0 ? "" : bare.slice(slash).replace(/\/+$/, "");
  return /\s/.test(path) ? null : host + path;
}

/** An executable name in lower case, from a typed name or a path; null when there is none. */
export function cleanExe(text: string): string | null {
  const name = text.trim().replace(/^"|"$/g, "").split(/[\\/]/).pop()!.trim().toLowerCase();
  if (!name || name === ".exe" || /[<>:"|?*]/.test(name)) return null;
  return name.endsWith(".exe") ? name : `${name}.exe`;
}

/** The entries of typed or pasted text: separated by spaces, lines, commas or semicolons. */
export const splitEntries = (text: string) => text.split(/[\s,;]+/).filter(Boolean);

/** Add websites; what can not be read is returned, so that it can stay in the field. */
export function addSites(items: BlockItem[], text: string): { items: BlockItem[]; rejected: string[] } {
  const next = [...items];
  const rejected: string[] = [];
  for (const entry of splitEntries(text)) {
    const pattern = cleanSite(entry);
    if (!pattern) rejected.push(entry);
    else if (!next.some((i) => i.kind === "site" && i.pattern === pattern)) next.push({ kind: "site", pattern, action: "close" });
  }
  return { items: next, rejected };
}

export const appName = (apps: AppCandidate[], exe: string) => apps.find((a) => a.exe === exe)?.name ?? exe;

/** What a list holds, in one line: applications first. */
export function glance(items: BlockItem[], apps: AppCandidate[]): string {
  return [...items]
    .sort((a, b) => Number(a.kind === "site") - Number(b.kind === "site"))
    .map((i) => (i.kind === "app" ? appName(apps, i.pattern) : i.pattern))
    .join(", ");
}
