// Pure logic of the tracker features added in M4: tag names, the away notice, and the words and
// file name of the CSV export and import. No React and no backend calls, so it is unit tested.
import { formatClock } from "../format";
import type { Away } from "../countdown/api";
import type { ImportReport, Tag } from "./api";
import { type Range, dateInputValue, formatLength } from "./logic";

/** Longest tag name, in characters (the record's limit). */
export const MAX_TAG_CHARS = 40;

export type TagCheck = { ok: true; name: string } | { ok: false; error: string };

/** A typed tag name as the record keeps it: trimmed, 1 to 40 characters, no comma. */
export function checkTag(raw: string): TagCheck {
  const name = raw.trim();
  if (name === "") return { ok: false, error: "A tag needs a name." };
  if (name.includes(",")) return { ok: false, error: "A tag name cannot contain a comma." };
  if ([...name].length > MAX_TAG_CHARS) return { ok: false, error: `A tag name has at most ${MAX_TAG_CHARS} characters.` };
  return { ok: true, name };
}

/** Tag names compare without regard to case. */
export const sameTag = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/**
 * `tags` with the typed name added. A name that is already there (any case) changes nothing and
 * is not an error; an invalid name gives the reason and leaves the list.
 */
export function addTag(tags: string[], raw: string): { tags: string[]; error: string } {
  const checked = checkTag(raw);
  if (!checked.ok) return { tags, error: checked.error };
  if (tags.some((t) => sameTag(t, checked.name))) return { tags, error: "" };
  return { tags: [...tags, checked.name], error: "" };
}

export const removeTag = (tags: string[], name: string) => tags.filter((t) => !sameTag(t, name));

/** Existing tags not yet chosen whose name contains the typed text, most used first, at most `limit`. */
export function suggestTags(all: Tag[], chosen: string[], typed: string, limit = 8): Tag[] {
  const needle = typed.trim().toLowerCase();
  return all
    .filter((t) => !chosen.some((c) => sameTag(c, t.name)))
    .filter((t) => needle === "" || t.name.toLowerCase().includes(needle))
    .sort((a, b) => b.entries - a.entries || a.name.localeCompare(b.name))
    .slice(0, limit);
}

/** "You were away from 10:05 to 10:32 (27 min) while the timer ran." */
export function awayText(away: Pick<Away, "from_ts" | "to_ts">): string {
  const length = formatLength(Math.max(0, away.to_ts - away.from_ts));
  return `You were away from ${formatClock(away.from_ts)} to ${formatClock(away.to_ts)} (${length}) while the timer ran.`;
}

/**
 * "endroll-2026-12-07_2026-12-13.csv" for a range of whole days (`to` is exclusive); with a tag,
 * "endroll-2026-12-07_2026-12-13-Client.csv". What Windows allows in no file name becomes "-".
 */
export function exportFileName(range: Range, tag: string): string {
  const last = Math.max(range.from, range.to - 1);
  const tagged = tag && `-${tag.replace(/[\\/:*?"<>|]/g, "-")}`;
  return `endroll-${dateInputValue(range.from)}_${dateInputValue(last)}${tagged}.csv`;
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** The line shown after an export. */
export const exportSummary = (rows: number, tag: string) =>
  `Exported ${plural(rows, "entry", "entries")}${tag && ` tagged ${tag}`}`;

/** The lines shown after an import: what was added and skipped, what was created, the row errors apart. */
export function importSummary(report: ImportReport): { lines: string[]; errors: string[] } {
  const lines = [`Added ${plural(report.added, "entry", "entries")}.`];
  if (report.skipped > 0) lines.push(`Skipped ${plural(report.skipped, "entry", "entries")} you already have.`);
  const created: string[] = [];
  if (report.projects_created > 0) created.push(plural(report.projects_created, "project", "projects"));
  if (report.tags_created > 0) created.push(plural(report.tags_created, "tag", "tags"));
  if (created.length > 0) lines.push(`Created ${created.join(" and ")}.`);
  return { lines, errors: report.errors };
}
