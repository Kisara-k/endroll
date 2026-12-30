// Mirrors the Tauri commands in src-tauri/src/commands (settings, recorder, archive, link), the
// events of src-tauri/src/engine and the types of crates/core. Change both sides together.
import { invoke } from "@tauri-apps/api/core";
import type { FocusStatus } from "./focus/api";
import type { Away, CountdownSettings, CountdownView, Hotkey } from "./countdown/api";

export interface Shot {
  id: number;
  /** Capture time, Unix milliseconds. */
  ts: number;
  trigger: string;
  /** Executable name, lower case. */
  app: string;
  app_name: string;
  title: string;
  path: string;
  width: number;
  height: number;
  bytes: number;
  /** What it shows: monitors, a window drawn by itself, or a window cut out of the screen. */
  source: "monitor" | "window" | "screen";
  /** Tells the windows of one application apart; 0 for monitors. */
  window: number;
  /** Never removed by the age and size limits. */
  kept: boolean;
}

export interface DaySummary {
  /** Local day as YYYYMMDD. */
  day: number;
  count: number;
  first_ts: number;
  last_ts: number;
  bytes: number;
}

export interface Stats {
  count: number;
  bytes: number;
  /** The part of `bytes` in kept screenshots, which the limits do not count. */
  kept_bytes: number;
  days: number;
  first_ts: number | null;
  last_ts: number | null;
  recording_ms: number;
}

export type KeyboardMode = "typing_pause" | "every_key" | "action_keys";
export type CaptureScope = "active_window" | "active_monitor" | "all_monitors";
/** `window`: the window draws itself; `screen`: cut out of the screen; `both`: both are stored. */
export type WindowMethod = "window" | "screen" | "both";

/** Of a picture, in pixels. */
export interface Size {
  width: number;
  height: number;
}

export interface WindowSize extends Size {
  name: string;
}

/** Windows that get screenshots of their own whenever they change. */
export interface WatchRule {
  /** Executable name, lower case. */
  app: string;
  /** Only windows whose title contains this; empty means all. */
  title: string;
  on: boolean;
  /** Given once to a window of this rule when it is first seen. */
  size: Size | null;
  /** Milliseconds between two looks; null is the default of the settings. */
  interval_ms: number | null;
}

export interface WindowInfo extends Size {
  hwnd: number;
  app: string;
  app_name: string;
  title: string;
  minimized: boolean;
  /** Runs as administrator: its size cannot be changed. */
  elevated: boolean;
  /** Never captured. */
  excluded: boolean;
  /** A rule that is on watches it. */
  watched: boolean;
  /** It can go back to its size and place from before. */
  restorable: boolean;
  /** The video being recorded of it. Absent from a recorder without videos. */
  video?: Recording | null;
}

export interface Recording {
  started_ts: number;
  /** Being finished. */
  stopping: boolean;
}

export interface VideoSettings {
  fps: number;
  quality: "standard" | "high";
  sound: boolean;
  cursor: boolean;
  /** A watched window that is recorded is looked at every five seconds at most. */
  fewer_screenshots: boolean;
}

/** A finished video: its file name and size. */
export interface Video {
  name: string;
  bytes: number;
}

export type CaptureTarget = { target: "monitor" } | { target: "all_monitors" } | { target: "window"; hwnd: number };

export interface Exported {
  files: number;
  missing: number;
  folder: string;
}

export interface Settings {
  archive_dir: string;
  keyboard_mode: KeyboardMode;
  typing_pause_ms: number;
  typing_max_interval_ms: number;
  click_delay_ms: number;
  key_delay_ms: number;
  window_delay_ms: number;
  scroll_interval_ms: number;
  scroll_settle_ms: number;
  max_coalesce_ms: number;
  periodic_interval_s: number;
  capture_scope: CaptureScope;
  window_method: WindowMethod;
  watched_windows: WatchRule[];
  /** Milliseconds between two looks at a watched window without an interval of its own. */
  watch_interval_ms: number;
  window_sizes: WindowSize[];
  video: VideoSettings;
  quality: number;
  sharp_text: boolean;
  retention_days: number;
  max_storage_mb: number;
  excluded_apps: string[];
  track_activity: boolean;
  idle_after_s: number;
  activity_retention_days: number;
  agent_window_titles: boolean;
  /** Endroll's AI may read window titles; `null` until the user was asked, which means no. */
  ai_window_titles: boolean | null;
  /** Offer to discard time away while the user's timer ran. */
  away_prompt: boolean;
  /** Starts or stops the user's timer; never equal to the countdown shortcut unless off. */
  timer_hotkey: Hotkey;
  countdown: CountdownSettings;
  /** Minutes of notice before a planned session; 0 is off. */
  focus_notice_min: number;
  /** Seconds before something blocked can be allowed. */
  allow_wait_s: number;
  /** Suggested breaks; every_min 0 is off. */
  breaks: { every_min: number; length_min: number; always: boolean };
  /** 0 is off. */
  checkin_every_min: number;
  /** A video or a call counts as being there without input. */
  presence: boolean;
  presence_limit_min: number;
  record_sites: boolean;
  excluded_sites: string[];
  excluded_titles: string[];
}

export interface Counters {
  captured: number;
  stored: number;
  duplicates: number;
  dropped: number;
  excluded: number;
  errors: number;
  clicks: number;
  drags: number;
  wheel: number;
  touchpad_scrolls: number;
  touchpad_reports: number;
  typing_keys: number;
  action_keys: number;
  shortcuts: number;
  window_changes: number;
  spans: number;
}

export interface Status {
  pid: number;
  version: string;
  /** Screenshots and time tracking are both paused. */
  paused: boolean;
  screenshots_paused: boolean;
  tracking_paused: boolean;
  /** An activity period can be recorded right now. */
  tracking: boolean;
  suspended: boolean;
  started_ts: number;
  archive_dir: string;
  counters: Counters;
  /** When the status was taken. */
  now_ts?: number;
  /** Absent from a recorder without countdowns. */
  countdowns?: CountdownView[];
  away?: Away | null;
  focus: FocusStatus;
}

export interface ArchiveInfo {
  stats: Stats;
  archive_dir: string;
  default_archive_dir: string;
  log_path: string;
  version: string;
}

/** `pause` and `resume` act on screenshots and time tracking together. */
export type RecorderCommand =
  | "pause"
  | "resume"
  | "pause_screenshots"
  | "resume_screenshots"
  | "pause_tracking"
  | "resume_tracking"
  | "exit";

// Unit tests import this module without a window.
export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Run a backend command; in the browser preview during development, its sample counterpart. */
export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (inTauri) return invoke<T>(command, args);
  if (import.meta.env.DEV) {
    // Browser preview during development: sample data instead of the Rust backend.
    const mock = await import("./dev-mock");
    return mock.mockInvoke(command, args) as T;
  }
  throw new Error("The viewer backend is not available.");
}

/** What a `data-changed` event says has changed. */
export type DataKind =
  | "entries"
  | "projects"
  | "tags"
  | "rules"
  | "assignments"
  | "screenshots"
  | "countdowns"
  | "recorder"
  | "sessions"
  | "schedules"
  | "block_lists"
  | "todos"
  | "time_goals";

/** Payload of `data-changed`, sent after a change made through the viewer. */
export interface DataChanged {
  what: DataKind[];
}

/** Payload of `settings-changed`. */
export interface SettingsChanged {
  what: "settings" | "autostart" | "agent_access";
}

export interface AgentStatus {
  allowed: boolean;
  /** Why agents cannot reach Endroll although they are allowed to. */
  failure: string | null;
}

export const api = {
  getSettings: () => call<Settings>("get_settings"),
  defaultSettings: () => call<Settings>("default_settings"),
  saveSettings: (settings: Settings) => call<Settings>("save_settings", { settings }),
  recorderStatus: () => call<Status | null>("recorder_status"),
  recorderCommand: (command: RecorderCommand) =>
    call<Status | null>("recorder_command", { command }),
  startRecorder: () => call<void>("start_recorder"),
  listDays: () => call<DaySummary[]>("list_days"),
  listShots: (day: number) => call<Shot[]>("list_shots", { day }),
  archiveInfo: () => call<ArchiveInfo>("archive_info"),
  deleteShot: (id: number) => call<boolean>("delete_shot", { id }),
  reportMissing: (id: number) => call<boolean>("report_missing", { id }),
  getAutostart: () => call<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => call<void>("set_autostart", { enabled }),
  agentStatus: () => call<AgentStatus>("agent_status"),
  setAgentAccess: (allowed: boolean) => call<void>("agent_access_set", { allowed }),
  windows: () => call<WindowInfo[]>("windows_list"),
  /** Resolves to the size the window really has now. */
  sizeWindow: (hwnd: number, size: Size) => call<Size>("window_size", { hwnd, width: size.width, height: size.height }),
  restoreWindow: (hwnd: number) => call<Size>("window_restore", { hwnd }),
  captureNow: (target: CaptureTarget) => call<void>("capture_now", { target }),
  /** Resolves once the first frame is recorded. */
  startVideo: (hwnd: number) => call<void>("video_start", { hwnd }),
  stopVideo: (hwnd: number) => call<void>("video_stop", { hwnd }),
  videos: () => call<Video[]>("videos_list"),
  /** Play it in the user's player, or show it in its folder. */
  openVideo: (name: string, folder: boolean) => call<void>("video_open", { name, folder }),
  keepShots: (ids: number[], kept: boolean) => call<number>("shots_keep", { ids, kept }),
  exportShots: (ids: number[], folder: string, format: "png" | "webp") =>
    call<Exported>("shots_export", { ids, folder, format }),
  openArchiveFolder: () => call<void>("open_archive_folder"),
  pickFolder: async (title = "Choose the archive folder"): Promise<string | null> => {
    if (!inTauri) return null;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ directory: true, title });
    return typeof picked === "string" ? picked : null;
  },
};

function mockImage(shot: Shot, small: boolean): string {
  const hue = (shot.id * 47) % 360;
  const [w, h] = small ? [512, 320] : [shot.width, shot.height];
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 512 320">` +
    `<rect width="512" height="320" fill="hsl(${hue} 30% 22%)"/>` +
    `<rect x="24" y="28" width="464" height="36" rx="6" fill="hsl(${hue} 30% 32%)"/>` +
    `<rect x="24" y="84" width="300" height="200" rx="6" fill="hsl(${hue} 25% 28%)"/>` +
    `<rect x="340" y="84" width="148" height="200" rx="6" fill="hsl(${hue} 25% 36%)"/>` +
    `<text x="36" y="52" fill="#fff" font-family="sans-serif" font-size="16">${shot.app_name} #${shot.id}</text></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

// The capture time in the URL is only a cache key: row ids can be reused after deletion.
export const thumbUrl = (shot: Shot) =>
  inTauri ? `http://shot.localhost/thumb/${shot.id}?t=${shot.ts}` : mockImage(shot, true);
export const imageUrl = (shot: Shot) =>
  inTauri ? `http://shot.localhost/image/${shot.id}?t=${shot.ts}` : mockImage(shot, false);
