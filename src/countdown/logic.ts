// Pure logic of the Timers view and the tray indicator settings: durations, the countdown
// display, hex colors and shortcut rules. No React and no backend calls, so it is unit tested.
import {
  type CountdownView,
  type Hotkey,
  MAX_DURATION_MS,
  MAX_NAME,
  MIN_DURATION_MS,
  type Phase,
  type Rgba,
} from "./api";

const pad = (n: number) => String(n).padStart(2, "0");

export interface Parts {
  h: number;
  m: number;
  s: number;
}

/** Hours, minutes and seconds of a duration (hours may exceed 23). */
export function splitDuration(ms: number): Parts {
  const total = Math.max(0, Math.round(ms / 1000));
  return { h: Math.floor(total / 3600), m: Math.floor(total / 60) % 60, s: total % 60 };
}

/** Milliseconds of hours, minutes and seconds; fields may be out of range. */
export function joinDuration({ h, m, s }: Parts): number {
  return Math.round((h * 3600 + m * 60 + s) * 1000);
}

/** A number typed in an h, m or s field: whole, not negative, at most `max`; else `null`. */
export function parseField(text: string, max: number): number | null {
  if (!/^\d{1,4}$/.test(text.trim())) return null;
  const n = Number(text.trim());
  return n <= max ? n : null;
}

/** Why a duration cannot be used, or an empty string. */
export function durationError(ms: number): string {
  if (ms < MIN_DURATION_MS) return "Choose at least one second.";
  if (ms > MAX_DURATION_MS) return "The longest countdown is 99:59:59.";
  return "";
}

/** "1 h 05 min", "12 min", "1 min 30 s", "45 s". */
export function formatSpan(ms: number): string {
  const { h, m, s } = splitDuration(ms);
  const parts: string[] = [];
  if (h > 0) parts.push(`${h} h`);
  if (h > 0 || m > 0) parts.push(h > 0 ? `${pad(m)} min` : `${m} min`);
  if (s > 0) parts.push(h > 0 || m > 0 ? `${pad(s)} s` : `${s} s`);
  // Whole hours read without the empty minutes.
  if (h > 0 && m === 0 && s === 0) return `${h} h`;
  return parts.length === 0 ? "0 s" : parts.join(" ");
}

/**
 * A countdown as "0:04:09". Seconds round up so it shows the full time at the start; past
 * zero it reads "+0:00:05".
 */
export function formatCountdown(ms: number): string {
  const negative = ms < 0;
  const total = negative ? Math.floor(-ms / 1000) : Math.ceil(ms / 1000);
  const text = `${Math.floor(total / 3600)}:${pad(Math.floor(total / 60) % 60)}:${pad(total % 60)}`;
  return negative && total > 0 ? `+${text}` : text;
}

/**
 * Time left at `now`, counted from the end time while it runs. Negative only when it counts
 * past zero.
 */
export function remainingAt(c: CountdownView, now: number): number {
  if ((c.phase === "running" || c.phase === "finished") && c.ends_ts !== null) {
    const left = c.ends_ts - now;
    return c.overtime ? left : Math.max(0, left);
  }
  if (c.phase === "finished") return c.overtime ? Math.min(0, c.remaining_ms) : 0;
  if (c.phase === "idle") return c.duration_ms;
  return c.remaining_ms;
}

/** Share of the duration that has passed, 0 to 1. */
export function elapsedShare(c: CountdownView, now: number): number {
  if (c.duration_ms <= 0) return 0;
  if (c.phase === "finished") return 1;
  return Math.min(1, Math.max(0, 1 - remainingAt(c, now) / c.duration_ms));
}

const PHASE_LABELS: Record<Phase, string> = {
  idle: "Ready",
  running: "Running",
  paused: "Paused",
  finished: "Finished",
};
export const phaseLabel = (phase: Phase) => PHASE_LABELS[phase];

/** How often to read the status: fast only while something counts. */
export function pollInterval(countdowns: CountdownView[]): number {
  return countdowns.some((c) => c.phase === "running") ? 1000 : 3000;
}

/**
 * The countdown a preset starts again instead of adding a copy: same name and duration, and
 * neither running nor paused. The tray menu follows the same rule in the recorder.
 */
export function reusableFor(countdowns: CountdownView[], name: string, duration_ms: number): number | null {
  const found = countdowns.find(
    (c) => c.name === name && c.duration_ms === duration_ms && (c.phase === "idle" || c.phase === "finished"),
  );
  return found ? found.id : null;
}

/** What the main button of a countdown does. */
export function primaryCommand(phase: Phase): { command: "start" | "pause" | "resume"; label: string } {
  switch (phase) {
    case "running":
      return { command: "pause", label: "Pause" };
    case "paused":
      return { command: "resume", label: "Resume" };
    default:
      return { command: "start", label: "Start" };
  }
}

export interface Draft {
  name: string;
  /** What is typed in the hour, minute and second fields. */
  h: string;
  m: string;
  s: string;
  repeat: boolean;
  overtime: boolean;
}

export function draftOf(c: Pick<CountdownView, "name" | "duration_ms" | "repeat" | "overtime">): Draft {
  const { h, m, s } = splitDuration(c.duration_ms);
  return { name: c.name, h: String(h), m: String(m), s: String(s), repeat: c.repeat, overtime: c.overtime };
}

export const NEW_DRAFT: Draft = { name: "New timer", h: "0", m: "5", s: "0", repeat: false, overtime: false };

/** The duration typed in a draft; `null` while a field is not a valid number. */
export function draftDuration(d: Draft): number | null {
  const h = parseField(d.h, 99);
  const m = parseField(d.m, 9999);
  const s = parseField(d.s, 9999);
  if (h === null || m === null || s === null) return null;
  return joinDuration({ h, m, s });
}

/** A reason the draft cannot be saved, or an empty string. */
export function draftError(d: Draft): string {
  if (d.name.trim() === "") return "Give the timer a name.";
  const ms = draftDuration(d);
  if (ms === null) return "Hours, minutes and seconds are whole numbers.";
  return durationError(ms);
}

/** The draft differs from the saved countdown (the name compared as it will be saved). */
export function draftChanged(d: Draft, c: CountdownView): boolean {
  return (
    d.name.trim().slice(0, MAX_NAME) !== c.name ||
    draftDuration(d) !== c.duration_ms ||
    d.repeat !== c.repeat ||
    d.overtime !== c.overtime
  );
}

/** Saving would change the duration, which puts a running or paused countdown back to idle. */
export function resetsOnSave(d: Draft, c: CountdownView): boolean {
  return c.phase !== "idle" && draftDuration(d) !== c.duration_ms;
}

// Colors

/** `#RGB`, `#RRGGBB` or `#RRGGBBAA`, the `#` optional. Mirrors `parse_hex` in the Rust crate. */
export function parseHex(text: string): Rgba | null {
  const h = text.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]+$/.test(h)) return null;
  if (h.length === 3) {
    const [r, g, b] = [...h].map((c) => Number.parseInt(c + c, 16));
    return [r, g, b, 255];
  }
  if (h.length !== 6 && h.length !== 8) return null;
  const v = (i: number) => Number.parseInt(h.slice(i, i + 2), 16);
  return [v(0), v(2), v(4), h.length === 8 ? v(6) : 255];
}

export function toHex(c: Rgba): string {
  const hex = (n: number) => n.toString(16).toUpperCase().padStart(2, "0");
  return `#${hex(c[0])}${hex(c[1])}${hex(c[2])}${c[3] === 255 ? "" : hex(c[3])}`;
}

/** The color of a picker (`#rrggbb`) with the alpha of `keep`. */
export function fromPicker(picked: string, keep: Rgba): Rgba | null {
  const rgb = parseHex(picked);
  return rgb ? [rgb[0], rgb[1], rgb[2], keep[3]] : null;
}

/** `#rrggbb` of a color for a color picker, which has no alpha. */
export const pickerValue = (c: Rgba) => toHex([c[0], c[1], c[2], 255]).toLowerCase();

// Shortcuts

export const HOTKEYS: { id: Hotkey; label: string }[] = [
  { id: "off", label: "Off" },
  { id: "ctrl_alt_space", label: "Ctrl+Alt+Space" },
  { id: "ctrl_alt_t", label: "Ctrl+Alt+T" },
  { id: "ctrl_shift_f9", label: "Ctrl+Shift+F9" },
  { id: "ctrl_alt_s", label: "Ctrl+Alt+S" },
  { id: "ctrl_shift_f10", label: "Ctrl+Shift+F10" },
];

/** Two shortcuts that are both on may not be the same key. */
export const hotkeysCollide = (a: Hotkey, b: Hotkey) => a !== "off" && a === b;
