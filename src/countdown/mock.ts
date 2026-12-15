// Sample countdowns for the browser preview (`pnpm dev`): a small in-memory engine that follows
// the rules of the recorder closely enough for the screens to behave, and a canvas drawing that
// approximates the Rust indicator renderer. Only src/dev-mock.ts imports this, so it is never
// part of a production build.
import type {
  CountdownAction,
  CountdownSettings,
  CountdownView,
  IndicatorStyle,
  Preview,
  PreviewVisual,
  Rgba,
  TimerCommand,
  Theme,
} from "./api";

const MIN = 60_000;
const MAX_DURATION = 99 * 3_600_000 + 59 * 60_000 + 59_000;

export const DEFAULT_INDICATOR: IndicatorStyle = {
  style: "ring",
  content: "time",
  time_format: "compact",
  custom_text: "",
  progress_mode: "remaining",
  progress_color: [0x4c, 0xc2, 0xff, 255],
  track_color: [255, 255, 255, 0x38],
  background_color: [0x20, 0x20, 0x20, 255],
  text_color: [255, 255, 255, 255],
  paused_color: [0xff, 0xb9, 0x00, 255],
  finished_color: [0x6c, 0xcb, 0x5f, 255],
  warning_color: [0xff, 0x6b, 0x6b, 255],
  background_shape: "circle",
  corner_radius: 0.28,
  thickness: 0.15,
  padding: 0,
  line_cap: "flat",
  start_angle: 0,
  direction: "clockwise",
  text_auto_size: true,
  text_scale: 0.5,
  text_bold: true,
  warning_enabled: true,
  warning_kind: "percent",
  warning_value: 10,
  blink_finished: true,
};

export function defaultCountdownSettings(): CountdownSettings {
  const preset = (name: string, minutes: number) => ({ name, duration_ms: minutes * MIN });
  return {
    indicator: { ...DEFAULT_INDICATOR },
    presets: [preset("Focus", 25), preset("Short break", 5), preset("Long break", 15), preset("Tea", 3), preset("Quick", 1)],
    left_click: "open_window",
    notifications: true,
    sound: true,
    hotkey: "off",
  };
}

export const THEMES: Theme[] = [
  { name: "Windows blue ring", style: { ...DEFAULT_INDICATOR } },
  {
    name: "Minimal ring",
    style: { ...DEFAULT_INDICATOR, background_shape: "none", thickness: 0.14, padding: 1, track_color: [0x80, 0x80, 0x80, 0x60] },
  },
  {
    name: "Bold pie",
    style: {
      ...DEFAULT_INDICATOR,
      style: "pie",
      content: "none",
      progress_color: [0xff, 0x8a, 0x3d, 255],
      track_color: [255, 255, 255, 0x28],
      padding: 3,
    },
  },
  {
    name: "Bar with minutes",
    style: {
      ...DEFAULT_INDICATOR,
      style: "bar_horizontal",
      background_shape: "rounded_square",
      thickness: 0.22,
      padding: 2,
      progress_color: [0x6c, 0xcb, 0x5f, 255],
    },
  },
  {
    name: "Filling tile",
    style: {
      ...DEFAULT_INDICATOR,
      style: "fill",
      background_shape: "rounded_square",
      corner_radius: 0.22,
      progress_mode: "elapsed",
      progress_color: [0x9b, 0x6b, 0xff, 255],
      track_color: [0x40, 0x40, 0x48, 255],
    },
  },
];

type State =
  | { phase: "idle" }
  | { phase: "running"; ends: number }
  | { phase: "paused"; remaining: number }
  | { phase: "finished"; ends: number };

interface Item {
  id: number;
  name: string;
  duration_ms: number;
  repeat: boolean;
  overtime: boolean;
  state: State;
}

const params = typeof location === "undefined" ? new URLSearchParams() : new URLSearchParams(location.search);
let nextId = 4;
let shownId = 1;
const items: Item[] = params.has("nocountdowns")
  ? []
  : [
      { id: 1, name: "Focus", duration_ms: 25 * MIN, repeat: false, overtime: false, state: { phase: "running", ends: Date.now() + 17 * MIN + 23_000 } },
      { id: 2, name: "Tea", duration_ms: 3 * MIN, repeat: false, overtime: true, state: { phase: "paused", remaining: 95_000 } },
      { id: 3, name: "A very long name for a timer that goes on", duration_ms: 90 * MIN + 30_000, repeat: true, overtime: false, state: { phase: "idle" } },
    ];

/** Move running countdowns that reached zero on: repeat restarts them, others finish. */
function settle(now: number) {
  for (const it of items) {
    if (it.state.phase !== "running" || it.state.ends > now) continue;
    if (it.repeat) {
      let ends = it.state.ends;
      while (ends <= now) ends += it.duration_ms;
      it.state = { phase: "running", ends };
    } else {
      it.state = { phase: "finished", ends: it.state.ends };
    }
  }
}

function view(it: Item, now: number): CountdownView {
  const s = it.state;
  const base = { id: it.id, name: it.name, duration_ms: it.duration_ms, repeat: it.repeat, overtime: it.overtime, shown: it.id === shownId };
  switch (s.phase) {
    case "idle":
      return { ...base, phase: "idle", remaining_ms: it.duration_ms, ends_ts: null };
    case "paused":
      return { ...base, phase: "paused", remaining_ms: s.remaining, ends_ts: null };
    case "running":
      return { ...base, phase: "running", remaining_ms: s.ends - now, ends_ts: s.ends };
    case "finished":
      return { ...base, phase: "finished", remaining_ms: it.overtime ? s.ends - now : 0, ends_ts: s.ends };
  }
}

export function mockCountdowns(): { now_ts: number; countdowns: CountdownView[] } {
  const now = Date.now();
  settle(now);
  return { now_ts: now, countdowns: items.map((it) => view(it, now)) };
}

function find(id: unknown): Item {
  const it = items.find((i) => i.id === id);
  if (!it) throw new Error(`There is no countdown ${id}.`);
  return it;
}

function command(it: Item, cmd: TimerCommand, now: number) {
  const s = it.state;
  const full = it.duration_ms;
  if (typeof cmd === "object") {
    if (s.phase === "running" || s.phase === "finished") it.state = { ...s, ends: s.ends + cmd.add_time };
    if (s.phase === "finished") it.state = { phase: "running", ends: now + cmd.add_time };
    if (s.phase === "paused") it.state = { phase: "paused", remaining: s.remaining + cmd.add_time };
    return;
  }
  switch (cmd) {
    case "start":
      if (s.phase === "paused") it.state = { phase: "running", ends: now + s.remaining };
      else if (s.phase !== "running") it.state = { phase: "running", ends: now + full };
      break;
    case "resume":
      if (s.phase === "paused") it.state = { phase: "running", ends: now + s.remaining };
      break;
    case "pause":
      if (s.phase === "running") it.state = { phase: "paused", remaining: Math.max(0, s.ends - now) };
      break;
    case "reset":
      if (s.phase === "running") it.state = { phase: "running", ends: now + full };
      else if (s.phase === "paused") it.state = { phase: "paused", remaining: full };
      else it.state = { phase: "idle" };
      break;
    case "restart":
      it.state = { phase: "running", ends: now + full };
      break;
    case "stop":
      it.state = { phase: "idle" };
      break;
  }
}

export function mockCountdownAction(action: CountdownAction) {
  const now = Date.now();
  settle(now);
  switch (action.action) {
    case "add": {
      const it: Item = {
        id: nextId++,
        name: action.name.trim().slice(0, 40),
        duration_ms: Math.min(MAX_DURATION, Math.max(1000, action.duration_ms)),
        repeat: false,
        overtime: false,
        state: { phase: "idle" },
      };
      items.push(it);
      if (action.start) {
        command(it, "start", now);
        shownId = it.id;
      }
      break;
    }
    case "update": {
      const it = find(action.id);
      const duration = Math.min(MAX_DURATION, Math.max(1000, action.duration_ms));
      if (duration !== it.duration_ms) it.state = { phase: "idle" };
      Object.assign(it, { name: action.name.trim().slice(0, 40), duration_ms: duration, repeat: action.repeat, overtime: action.overtime });
      break;
    }
    case "remove": {
      const it = find(action.id);
      items.splice(items.indexOf(it), 1);
      if (shownId === it.id) shownId = items[0]?.id ?? 0;
      break;
    }
    case "command":
      command(find(action.id), action.command, now);
      break;
    case "show":
      shownId = find(action.id).id;
      break;
  }
}

// Indicator preview: an approximation of the Rust renderer, enough to see every setting act.

const css = (c: Rgba, alpha = 1) => `rgb(${c[0]} ${c[1]} ${c[2]} / ${(c[3] / 255) * alpha})`;
const SAMPLE = 25 * MIN;

function labelFor(style: IndicatorStyle, visual: PreviewVisual, remaining: number, frac: number): string {
  switch (style.content) {
    case "time": {
      const total = Math.ceil(Math.max(0, remaining) / 1000);
      if (style.time_format === "clock") return total >= 3600 ? `${Math.floor(total / 3600)}:${String(Math.floor(total / 60) % 60).padStart(2, "0")}` : `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
      return total < 60 ? String(total) : total < 99 * 60 ? String(Math.ceil(total / 60)) : String(Math.ceil(total / 3600));
    }
    case "percent":
      return `${Math.round(frac * 100)}`;
    case "custom":
      return style.custom_text;
    case "symbol":
      return visual === "paused" ? "II" : visual === "finished" ? "OK" : ">";
    default:
      return "";
  }
}

function drawOne(style: IndicatorStyle, visual: PreviewVisual, fraction: number, size: number): number[] {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const g = canvas.getContext("2d");
  if (!g) return new Array(size * size * 4).fill(0);
  const remaining = visual === "idle" ? SAMPLE : visual === "finished" ? 0 : SAMPLE * fraction;
  const left = visual === "idle" ? 1 : visual === "finished" ? 0 : fraction;
  const drawn = visual === "finished" ? 1 : style.progress_mode === "remaining" ? left : 1 - left;
  const warn =
    visual === "running" &&
    style.warning_enabled &&
    (style.warning_kind === "percent" ? left * 100 <= style.warning_value : remaining <= style.warning_value * MIN);
  const color = visual === "paused" ? style.paused_color : visual === "finished" ? style.finished_color : warn ? style.warning_color : style.progress_color;
  const s = size;
  const pad = (style.padding * s) / 32;
  const c = s / 2;
  const t = Math.max(1, style.thickness * s);

  const rr = (x: number, y: number, w: number, h: number, r: number) => {
    g.beginPath();
    g.roundRect(x, y, w, h, Math.min(r, w / 2, h / 2));
  };
  if (style.background_shape !== "none" && style.style !== "fill") {
    g.fillStyle = css(style.background_color);
    if (style.background_shape === "circle") {
      g.beginPath();
      g.arc(c, c, s / 2, 0, Math.PI * 2);
    } else rr(0, 0, s, s, style.corner_radius * s);
    g.fill();
  }
  const cw = style.direction === "clockwise";
  const start = (style.start_angle - 90) * (Math.PI / 180);
  if (style.style === "ring" || style.style === "pie") {
    const sweep = (cw ? 1 : -1) * Math.PI * 2 * drawn;
    if (style.style === "ring") {
      const r = Math.max(1, s / 2 - pad - t / 2);
      g.lineWidth = t;
      g.strokeStyle = css(style.track_color);
      g.beginPath();
      g.arc(c, c, r, 0, Math.PI * 2);
      g.stroke();
      if (drawn > 0) {
        g.strokeStyle = css(color);
        g.lineCap = style.line_cap === "round" ? "round" : "butt";
        g.beginPath();
        g.arc(c, c, r, start, start + sweep, !cw);
        g.stroke();
      }
    } else {
      const r = Math.max(1, s / 2 - pad);
      g.fillStyle = css(style.track_color);
      g.beginPath();
      g.arc(c, c, r, 0, Math.PI * 2);
      g.fill();
      if (drawn > 0) {
        g.fillStyle = css(color);
        g.beginPath();
        g.moveTo(c, c);
        g.arc(c, c, r, start, start + sweep, !cw);
        g.closePath();
        g.fill();
      }
    }
  } else {
    const horizontal = style.style === "bar_horizontal";
    const inner = s - 2 * pad;
    g.save();
    if (style.background_shape === "circle") {
      g.beginPath();
      g.arc(c, c, s / 2, 0, Math.PI * 2);
      g.clip();
    } else if (style.background_shape === "rounded_square") {
      rr(0, 0, s, s, style.corner_radius * s);
      g.clip();
    }
    if (style.style === "fill") {
      g.fillStyle = css(style.track_color);
      g.fillRect(0, 0, s, s);
      g.fillStyle = css(color);
      g.fillRect(0, s * (1 - drawn), s, s * drawn);
    } else if (horizontal) {
      const y = c - t / 2;
      g.fillStyle = css(style.track_color);
      g.fillRect(pad, y, inner, t);
      g.fillStyle = css(color);
      g.fillRect(cw ? pad : pad + inner * (1 - drawn), y, inner * drawn, t);
    } else {
      const x = c - t / 2;
      g.fillStyle = css(style.track_color);
      g.fillRect(x, pad, t, inner);
      g.fillStyle = css(color);
      g.fillRect(x, pad + inner * (1 - drawn), t, inner * drawn);
    }
    g.restore();
  }
  const text = labelFor(style, visual, remaining, left);
  if (text) {
    const px = style.text_auto_size ? (text.length > 2 ? s * 0.34 : s * 0.5) : style.text_scale * s;
    g.font = `${style.text_bold ? "700" : "400"} ${px}px "Segoe UI", sans-serif`;
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.fillStyle = css(style.text_color);
    g.fillText(text, c, c + px * 0.04, s * 0.9);
  }
  return Array.from(g.getImageData(0, 0, s, s).data);
}

export function mockPreview(style: IndicatorStyle, visual: PreviewVisual, fraction: number, sizes: number[]): Preview[] {
  return sizes.map((size) => ({ size, rgba: drawOne(style, visual, fraction, size) }));
}

