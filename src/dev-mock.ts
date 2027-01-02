// Sample backend for previewing the UI in a plain browser (`pnpm dev`). Never part of a
// production build: api.ts only imports it when import.meta.env.DEV is set.
import devTheme from "./dev-theme.css?raw";
import { makeFakeCall, sampleData } from "./agent-kit/models/demo";
import type { ArchiveInfo, DaySummary, Settings, Shot, Status } from "./api";
import type { Away } from "./countdown/api";
import type { CountdownAction, IndicatorStyle, PreviewVisual } from "./countdown/api";
import { THEMES, defaultCountdownSettings, mockCountdownAction, mockCountdowns, mockPreview } from "./countdown/mock";
import { mockCutRunning, mockRunningUserEntry, mockTime } from "./time/mock";
import { mockHistory, mockNote } from "./history/mock";
import { mockRequests } from "./assistant/mock";
import { mockSort } from "./review/mock";
import { mockBrowser } from "./browser/mock";
import { mockCapture, mockExport, mockKeep, mockVideos } from "./capture/mock";
import { mockDay } from "./day/mock";
import { mockLists } from "./focus/lists/mock";
import { mockFocus, mockFocusStatus } from "./focus/mock";
import { mockTodos } from "./focus/todos/mock";

const APPS: [string, string, string][] = [
  ["code.exe", "Visual Studio Code", "scheduler.rs - endroll - Visual Studio Code"],
  ["chrome.exe", "Google Chrome", "SetWindowsHookExW function (winuser.h) - Win32 apps | Microsoft Learn - Google Chrome"],
  ["windowsterminal.exe", "Windows Terminal", "PowerShell"],
  ["explorer.exe", "Windows Explorer", "Downloads"],
  ["slack.exe", "Slack", "general (Channel) - Workspace - Slack"],
  ["", "", ""],
];
const TRIGGERS = ["click", "typing_pause", "scroll", "scroll_end", "window", "action_key", "shortcut", "drag", "periodic"];

function dayNumber(d: Date): number {
  return d.getFullYear() * 10000 + (d.getMonth() + 1) * 100 + d.getDate();
}

function makeDay(offset: number, count: number): Shot[] {
  const start = new Date();
  start.setDate(start.getDate() - offset);
  start.setHours(8, 47, 0, 0);
  const shots: Shot[] = [];
  let t = start.getTime();
  for (let i = 0; i < count; i++) {
    t += 4000 + ((i * 7919) % 53) * 1000 + (i % 97 === 0 ? 45 * 60_000 : 0);
    const app = APPS[Math.floor(i / 9) % APPS.length];
    // Every application has two windows, and a few pictures are cut out of the screen.
    const second = Math.floor(i / 54) % 2 === 1 && app[0] !== "";
    const portrait = i % 40 === 13;
    shots.push({
      id: offset * 100_000 + i + 1,
      ts: t,
      trigger: TRIGGERS[i % TRIGGERS.length],
      app: app[0],
      app_name: app[1],
      title: second ? `Second window - ${app[1]}` : app[2],
      path: `images/${i}.webp`,
      width: portrait ? 2160 : 2560,
      height: portrait ? 3840 : 1600,
      bytes: 180_000 + (i % 13) * 9000,
      source: portrait ? "monitor" : i % 17 === 5 ? "screen" : "window",
      window: portrait ? 0 : 1 + 2 * (Math.floor(i / 9) % APPS.length) + (second ? 1 : 0),
      kept: false,
    });
  }
  return shots;
}

const params = new URLSearchParams(location.search);
const empty = params.has("empty");
const data = new Map<number, Shot[]>();
if (!empty) {
  [1400, 620, 12, 310, 95].forEach((count, offset) => {
    const d = new Date();
    d.setDate(d.getDate() - offset * (offset > 2 ? 9 : 1));
    data.set(dayNumber(d), makeDay(offset * (offset > 2 ? 9 : 1), count));
  });
}

let settings: Settings = {
  archive_dir: "",
  keyboard_mode: "typing_pause",
  typing_pause_ms: 1500,
  typing_max_interval_ms: 20000,
  click_delay_ms: 400,
  key_delay_ms: 400,
  window_delay_ms: 600,
  scroll_interval_ms: 500,
  scroll_settle_ms: 400,
  max_coalesce_ms: 1000,
  periodic_interval_s: 60,
  capture_scope: "active_window",
  window_method: "window",
  watched_windows: [],
  watch_interval_ms: 5000,
  window_sizes: [
    { name: "Full HD", width: 1920, height: 1080 },
    { name: "HD", width: 1280, height: 720 },
    { name: "QHD", width: 2560, height: 1440 },
    { name: "Vertical", width: 1080, height: 1920 },
  ],
  video: { fps: 30, quality: "standard", sound: false, cursor: true, fewer_screenshots: false },
  quality: 80,
  sharp_text: false,
  retention_days: 0,
  max_storage_mb: 20480,
  excluded_apps: [],
  focus_notice_min: 5,
  allow_wait_s: 5,
  breaks: { every_min: 0, length_min: 10, always: false },
  checkin_every_min: 0,
  presence: true,
  presence_limit_min: 180,
  record_sites: true,
  excluded_sites: [],
  excluded_titles: [],
  track_activity: true,
  idle_after_s: 180,
  activity_retention_days: 0,
  agent_window_titles: false,
  ai_window_titles: null,
  away_prompt: true,
  timer_hotkey: "off",
  countdown: defaultCountdownSettings(),
};
let autostart = false;
let agentAllowed = true;
const task = (name: string, description: string, preset: string) => ({ app: "endroll", name, description, starts_at: preset, needs: [], preset });
const models = makeFakeCall({
  ...sampleData(),
  tasks: {
    "endroll.assistant": task("Assistant", "Carries out what you ask and answers questions about your time", "standard"),
    "endroll.sort_activity": task("Sort activity", "Sorts activity without a project into your projects", "quick"),
  },
});
let status: Status | null = params.has("stopped")
  ? null
  : {
      pid: 4242,
      version: "0.1.0",
      paused: false,
      screenshots_paused: true,
      tracking_paused: false,
      tracking: true,
      suspended: false,
      started_ts: Date.now() - 3 * 3600_000,
      archive_dir: "C:\\Users\\me\\AppData\\Local\\Endroll\\archive",
      counters: {
        captured: 1412, stored: 1400, duplicates: 310, dropped: 2, excluded: 0, errors: 0,
        clicks: 2210, drags: 85, wheel: 9120, touchpad_scrolls: 640, touchpad_reports: 120044,
        typing_keys: 18233, action_keys: 2931, shortcuts: 804, window_changes: 512,
        spans: 498,
      },
      focus: mockFocusStatus(),
    };

// Time away while the timer ran. The real recorder reports it in `Status.away`; here it appears
// with `?away` in the address (`?away=error` makes the answer fail once), or by calling
// `mockAway()` in the console.
let away: Away | null = null;
let awayFails = false;

function mockAway(fail = false) {
  const running = mockRunningUserEntry();
  const now = Date.now();
  const from = Math.max(running ? running.start_ts + 60_000 : now - 30 * 60_000, now - 30 * 60_000);
  away = { entry_id: running?.id ?? 0, from_ts: from, to_ts: Math.min(now - 60_000, from + 27 * 60_000) };
  awayFails = fail;
}
if (params.has("away")) mockAway(params.get("away") === "error");
(globalThis as { mockAway?: typeof mockAway }).mockAway = mockAway;

/** The status as the recorder reports it, with the sample countdowns. */
function currentStatus(): Status | null {
  return status && { ...status, counters: { ...status.counters }, ...mockCountdowns(), focus: mockFocusStatus(), away: away && { ...away } };
}

// The appearance as it looks before the first change (src/dev-theme.css, written by a test in
// src-tauri/src/theme.rs). The mode can be changed here; every other setting needs the real app.
const theme = {
  mode: "system" as "system" | "light" | "dark",
  accent: "#5fd3a8",
  surface: "#1e3a30",
  radius: 17,
  field_corners: 9,
  button_corners: 10,
  panel_border: 30,
  field_border: "linked",
  button_border: 0,
  scrollbar_opacity: 55,
  scrollbar_highlight: 100,
  contrast: "standard",
  animations: "system",
  transparency: "system",
  density: "comfortable",
  font: "system",
  text_size: 100,
  zoom: 100,
};

/** The settings before each change, for its Undo. */
const themeBefore: (typeof theme)[] = [];

function mockTheme({ op, args }: { op: string; args?: Record<string, unknown> }): unknown {
  const changes = op === "patch" || op === "reset";
  if (changes) themeBefore.push({ ...theme });
  if (op === "undo") Object.assign(theme, themeBefore[args!.change as number]);
  if (op === "patch") Object.assign(theme, args?.settings);
  if (op === "reset") theme.mode = "system";
  if (op === "css") {
    // The sample follows the browser. With a fixed mode, the rules of one mode always apply.
    const always = theme.mode === "system" ? null : theme.mode;
    const css = always
      ? devTheme.replace(/\(prefers-color-scheme: (\w+)\)/g, (_, mode) => (mode === always ? "(min-width: 0)" : "(max-width: 0)"))
      : devTheme;
    return { css, version: theme.mode };
  }
  const { radius, field_corners, button_corners, panel_border, field_border, button_border } = theme;
  return {
    undo: changes ? themeBefore.length - 1 : null,
    settings: { ...theme },
    effective: { radius, field_corners, button_corners, panel_border, field_border: field_border === "linked" ? panel_border : field_border, button_border },
    preset: null,
    synced: false,
    own_colors: [],
    modified: false,
    presets: [{ id: "sample", name: "Sample preset", built_in: true, edited: false, accent: theme.accent, surface: theme.surface }],
    palette: [],
    transparency_available: true,
    zoom_available: false,
    warnings: [],
    version: theme.mode,
    paths: { settings: "appearance.toml", presets: "presets" },
  };
}

export function mockInvoke(command: string, args?: Record<string, unknown>): unknown {
  mockNote(command, args);
  if (command.startsWith("focus_")) return mockFocus(command, args);
  if (command.startsWith("block_")) return mockLists(command, args);
  if (command.startsWith("todo")) return mockTodos(command, args);
  if (command.startsWith("time_goal") || command.startsWith("day_")) return mockDay(command, args);
  if (command.startsWith("browser_")) return mockBrowser(command, args);
  if (command.startsWith("history_")) return mockHistory(command, args);
  if (command.startsWith("requests_")) return mockRequests(command, args);
  if (command.startsWith("sort_")) return mockSort(command, args);
  if (command === "theme") return mockTheme(args as { op: string; args?: Record<string, unknown> });
  const all = [...data.values()].flat();
  switch (command) {
    case "videos_list":
      return mockVideos();
    case "video_open":
      return null;
    case "video_start":
    case "video_stop":
    case "windows_list":
    case "window_size":
    case "window_restore":
    case "capture_now":
      return mockCapture(command, args ?? {}, settings, status !== null);
    case "shots_keep":
      return mockKeep(data, args!.ids as number[], args!.kept as boolean);
    case "shots_export":
      return mockExport(args!.ids as number[], args!.folder as string);
    case "get_settings":
    case "default_settings":
      return command === "default_settings" ? { ...settings, countdown: defaultCountdownSettings(), away_prompt: true, timer_hotkey: "off", ai_window_titles: null } : { ...settings };
    case "save_settings":
      settings = { ...(args!.settings as Settings) };
      if (status) status.tracking = settings.track_activity && !status.tracking_paused;
      return { ...settings };
    case "recorder_status":
      return currentStatus();
    case "recorder_command":
      if (status) {
        const [verb, part] = (args!.command as string).split("_");
        if (verb === "pause" || verb === "resume") {
          // Resume without a part leaves screenshots as they are, close enough for sample data.
          if (part === "screenshots" || (!part && verb === "pause")) status.screenshots_paused = verb === "pause";
          if (part !== "screenshots") status.tracking_paused = verb === "pause";
          status.paused = status.screenshots_paused && status.tracking_paused;
          status.tracking = settings.track_activity && !status.tracking_paused;
        }
      }
      if (args!.command === "exit") status = null;
      return currentStatus();
    case "start_recorder":
      status = {
        pid: 1, version: "0.1.0", paused: false, screenshots_paused: true, tracking_paused: false,
        tracking: true, suspended: false, started_ts: Date.now(),
        archive_dir: "", counters: Object.fromEntries(
          ["captured","stored","duplicates","dropped","excluded","errors","clicks","drags","wheel","touchpad_scrolls","touchpad_reports","typing_keys","action_keys","shortcuts","window_changes","spans"].map((k) => [k, 0]),
        ) as unknown as Status["counters"],
        focus: mockFocusStatus(),
      };
      return null;
    case "countdown_action":
      if (!status) throw "The recorder is not running. Start it to use countdowns.";
      mockCountdownAction(args!.action as CountdownAction);
      return currentStatus();
    case "resolve_away": {
      if (awayFails) {
        awayFails = false;
        throw "The recorder could not apply that. Try again.";
      }
      const fromTs = (args!.fromTs ?? args!.from_ts) as number;
      if (away && away.from_ts === fromTs) {
        if (args!.discard && !mockCutRunning(away.from_ts, away.to_ts)) throw "The timer is no longer running, so there is nothing to cut.";
        away = null;
      }
      return currentStatus();
    }
    case "indicator_themes":
      return THEMES;
    case "indicator_preview":
      return mockPreview(args!.style as IndicatorStyle, args!.visual as PreviewVisual, args!.fraction as number, args!.sizes as number[]);
    case "list_days":
      return [...data.entries()]
        .map(([day, shots]): DaySummary => ({
          day,
          count: shots.length,
          first_ts: shots[0].ts,
          last_ts: shots[shots.length - 1].ts,
          bytes: shots.reduce((n, s) => n + s.bytes, 0),
        }))
        .filter((d) => d.count > 0)
        .sort((a, b) => b.day - a.day);
    case "list_shots":
      return data.get(args!.day as number) ?? [];
    case "archive_info": {
      const info: ArchiveInfo = {
        stats: {
          count: all.length,
          bytes: all.reduce((n, s) => n + s.bytes, 0) * 14,
          kept_bytes: all.reduce((n, s) => n + (s.kept ? s.bytes : 0), 0) * 14,
          days: data.size,
          first_ts: all.length ? Math.min(...all.map((s) => s.ts)) : null,
          last_ts: all.length ? Math.max(...all.map((s) => s.ts)) : null,
          recording_ms: empty ? 0 : 37.4 * 3600_000,
        },
        archive_dir: settings.archive_dir || "C:\\Users\\me\\AppData\\Local\\Endroll\\archive",
        default_archive_dir: "C:\\Users\\me\\AppData\\Local\\Endroll\\archive",
        log_path: "C:\\Users\\me\\AppData\\Roaming\\Endroll\\recorder.log",
        version: "0.1.0",
      };
      return info;
    }
    case "delete_shot":
      for (const [day, shots] of data) data.set(day, shots.filter((s) => s.id !== args!.id));
      return true;
    case "report_missing":
      return false;
    case "models_ui":
      return models.call(args!.cmd as string, args!.args as object);
    case "agent_status":
      return { allowed: agentAllowed, failure: null };
    case "agent_access_set":
      agentAllowed = args!.allowed as boolean;
      return null;
    case "get_autostart":
      return autostart;
    case "set_autostart":
      autostart = args!.enabled as boolean;
      return null;
    default:
      // The time record has its own sample data.
      return mockTime(command, args) ?? null;
  }
}
