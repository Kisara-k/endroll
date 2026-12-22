// The words of the History view: who, when, and the values of a conflict.
import type { FieldView, Who } from "./api";

const WHO: Record<Exclude<Who["kind"], "agent">, string> = {
  you: "You",
  tray: "Tray",
  app_ai: "Endroll's AI",
  franziska: "Franziska",
};

export const whoLabel = (who: Who) => (who.kind === "agent" ? who.name : WHO[who.kind]);

const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();

/** The heading of the day a change was made on. */
export function dayHeading(at: string, now = new Date()): string {
  const date = new Date(at);
  if (sameDay(date, now)) return "Today";
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (sameDay(date, yesterday)) return "Yesterday";
  return date.toLocaleDateString("en-GB", {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: date.getFullYear() === now.getFullYear() ? undefined : "numeric",
  });
}

export const clock = (at: string) =>
  new Date(at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });

const FIELDS: Record<string, string> = {
  start_ts: "Start",
  end_ts: "End",
  from_ts: "Applies from",
  project_id: "Project",
  tag_ids: "Tags",
  app: "Application",
  title: "Window title",
};

export function fieldName(name: string): string {
  const known = FIELDS[name];
  if (known) return known;
  const words = name.replace(/_/g, " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function fieldValue({ name }: Pick<FieldView, "name">, value: unknown): string {
  if (value === null || value === undefined || value === "") return name === "end_ts" ? "Still running" : "Not set";
  if (typeof value === "boolean") return value ? "On" : "Off";
  if (typeof value === "number" && name.endsWith("_ts"))
    return new Date(value).toLocaleString("en-GB", { dateStyle: "medium", timeStyle: "medium" });
  if (Array.isArray(value)) return value.length ? value.join(", ") : "None";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
}
