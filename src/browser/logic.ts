// Website names and the excluded lists of the settings, as they are stored.

/** "https://www.GitHub.com/a?b" becomes "github.com"; "" for text that names no host. */
export function hostName(text: string): string {
  const host = text
    .trim()
    .toLowerCase()
    .replace(/^[a-z][a-z0-9+.-]*:\/\//, "")
    .split(/[/?#]/)[0]
    .split("@")
    .pop()!
    .replace(/:\d*$/, "")
    .replace(/\.$/, "")
    .replace(/^www\./, "");
  return /\s/.test(host) ? "" : host;
}

const once = (list: string[]) => [...new Set(list.filter(Boolean))];

/** Hosts from a field: separated by new lines, commas, semicolons or spaces. */
export const parseSites = (text: string) => once(text.split(/[\s,;]+/).map(hostName));

/** Title texts, one per line: a title may hold commas. */
export const parseLines = (text: string) => once(text.split("\n").map((s) => s.trim()));
