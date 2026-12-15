// Mirrors the Tauri commands in src-tauri/src/countdown_commands.rs and the shapes in
// crates/core/src/ipc.rs and crates/countdown/src/settings. Change both sides together.
// Times are Unix milliseconds unless a name says otherwise.
import { call } from "../api";

export type Phase = "idle" | "running" | "paused" | "finished";

/** One countdown as the recorder reports it. */
export interface CountdownView {
  id: number;
  name: string;
  duration_ms: number;
  repeat: boolean;
  /** Keep counting past zero. */
  overtime: boolean;
  phase: Phase;
  /** Time left when the status was taken; negative while counting past zero. */
  remaining_ms: number;
  /** When it reaches (or reached) zero; only while running or finished. */
  ends_ts: number | null;
  /** The tray icon shows this countdown. */
  shown: boolean;
}

/** Time the user was away while their timer kept running. */
export interface Away {
  entry_id: number;
  from_ts: number;
  to_ts: number;
}

export type TimerCommand =
  | "start"
  | "pause"
  | "resume"
  | "reset"
  | "restart"
  | "stop"
  | { add_time: number };

export type CountdownAction =
  | { action: "add"; name: string; duration_ms: number; start: boolean }
  | {
      action: "update";
      id: number;
      name: string;
      duration_ms: number;
      repeat: boolean;
      overtime: boolean;
    }
  | { action: "remove"; id: number }
  | { action: "command"; id: number; command: TimerCommand }
  | { action: "show"; id: number };

/** Limits of a countdown, from crates/countdown/src/timer. */
export const MIN_DURATION_MS = 1_000;
export const MAX_DURATION_MS = 99 * 3_600_000 + 59 * 60_000 + 59_000;
export const MAX_NAME = 40;
export const MAX_PRESETS = 20;

export type Rgba = [number, number, number, number];

export type ProgressStyle = "ring" | "pie" | "bar_horizontal" | "bar_vertical" | "fill";
export type Content = "none" | "time" | "percent" | "symbol" | "custom";
export type TimeFormat = "compact" | "clock";
export type ProgressMode = "remaining" | "elapsed";
export type BackgroundShape = "none" | "circle" | "rounded_square";
export type LineCap = "round" | "flat";
export type Direction = "clockwise" | "counter_clockwise";
export type WarningKind = "percent" | "minutes";

export interface IndicatorStyle {
  style: ProgressStyle;
  content: Content;
  time_format: TimeFormat;
  /** Up to 3 characters, used by `content: "custom"`. */
  custom_text: string;
  progress_mode: ProgressMode;
  progress_color: Rgba;
  track_color: Rgba;
  background_color: Rgba;
  text_color: Rgba;
  paused_color: Rgba;
  finished_color: Rgba;
  warning_color: Rgba;
  background_shape: BackgroundShape;
  /** Fraction of the icon size, 0 to 0.5. */
  corner_radius: number;
  /** Fraction of the icon size, 0.04 to 0.5. */
  thickness: number;
  /** Pixels at 32 px, 0 to 8. */
  padding: number;
  line_cap: LineCap;
  /** Degrees clockwise from 12 o'clock, 0 to 360 (exclusive). */
  start_angle: number;
  direction: Direction;
  text_auto_size: boolean;
  /** Fraction of the icon size, 0.2 to 1. */
  text_scale: number;
  text_bold: boolean;
  warning_enabled: boolean;
  warning_kind: WarningKind;
  /** 1 to 99 percent, or 1 to 999 minutes. */
  warning_value: number;
  blink_finished: boolean;
}

export type ClickAction = "open_window" | "toggle_start_pause" | "show_menu" | "none";

export type Hotkey = "off" | "ctrl_alt_space" | "ctrl_alt_t" | "ctrl_shift_f9" | "ctrl_alt_s" | "ctrl_shift_f10";

export interface Preset {
  name: string;
  duration_ms: number;
}

export interface CountdownSettings {
  indicator: IndicatorStyle;
  presets: Preset[];
  left_click: ClickAction;
  notifications: boolean;
  sound: boolean;
  /** Starts or pauses the countdown shown in the tray. */
  hotkey: Hotkey;
}

export type PreviewVisual = "idle" | "running" | "paused" | "finished";

export interface Preview {
  size: number;
  /** Straight-alpha RGBA, `size` x `size` pixels, row by row. */
  rgba: number[];
}

export interface Theme {
  name: string;
  style: IndicatorStyle;
}

export const countdownApi = {
  action: (action: CountdownAction) => call<import("../api").Status>("countdown_action", { action }),
  resolveAway: (fromTs: number, discard: boolean) =>
    call<import("../api").Status>("resolve_away", { fromTs, discard }),
  indicatorPreview: (style: IndicatorStyle, visual: PreviewVisual, fraction: number, sizes: number[]) =>
    call<Preview[]>("indicator_preview", { style, visual, fraction, sizes }),
  indicatorThemes: () => call<Theme[]>("indicator_themes"),
};
