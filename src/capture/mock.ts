// Sample windows for the interface in a plain browser. Notepad refuses large sizes; `?missing` in
// the address makes an export miss an image.
import type { CaptureTarget, Exported, Settings, Shot, Size, WindowInfo } from "../api";
import { coversWindow } from "./logic";

type Sample = Omit<WindowInfo, "watched" | "restorable">;

const sample = (hwnd: number, app: string, app_name: string, title: string, width: number, height: number, over: Partial<Sample> = {}): Sample => ({
  hwnd,
  app,
  app_name,
  title,
  width,
  height,
  minimized: false,
  elevated: false,
  excluded: false,
  ...over,
});

const windows: Sample[] = [
  sample(101, "code.exe", "Visual Studio Code", "scheduler.rs - endroll - Visual Studio Code", 1920, 1080),
  sample(102, "chrome.exe", "Google Chrome", "SetWindowsHookExW function (winuser.h) - Win32 apps | Microsoft Learn - Google Chrome", 1456, 939),
  sample(103, "chrome.exe", "Google Chrome", "Inbox - Google Chrome", 1280, 720),
  sample(104, "notepad.exe", "Notepad", "notes.txt - Notepad", 1200, 700),
  sample(105, "explorer.exe", "Windows Explorer", "Downloads", 1100, 640, { minimized: true }),
  sample(106, "taskmgr.exe", "Task Manager", "Task Manager", 900, 700, { elevated: true }),
  sample(107, "keepass.exe", "KeePass", "Passwords.kdbx - KeePass", 800, 560, { excluded: true }),
];
const before = new Map<number, Size>();

function find(hwnd: number): Sample {
  const found = windows.find((w) => w.hwnd === hwnd);
  if (!found) throw "That window is no longer open.";
  return found;
}

export function mockCapture(command: string, args: Record<string, unknown>, settings: Settings, running: boolean): unknown {
  if (!running) throw "The recorder is not running. Start recording first.";
  switch (command) {
    case "windows_list":
      return windows.map((w): WindowInfo => ({
        ...w,
        watched: settings.watched_windows.some((r) => r.on && coversWindow(r, w)),
        restorable: before.has(w.hwnd),
      }));
    case "window_size": {
      const w = find(args.hwnd as number);
      if (!before.has(w.hwnd)) before.set(w.hwnd, { width: w.width, height: w.height });
      const refuses = w.app === "notepad.exe" && (args.width as number) > 1600;
      if (!refuses) Object.assign(w, { width: args.width, height: args.height, minimized: false });
      return { width: w.width, height: w.height };
    }
    case "window_restore": {
      const w = find(args.hwnd as number);
      const size = before.get(w.hwnd);
      if (!size) throw "There is no earlier size to go back to.";
      before.delete(w.hwnd);
      Object.assign(w, size);
      return size;
    }
    case "capture_now": {
      const target = args.target as CaptureTarget;
      if (target.target === "window") find(target.hwnd);
      return null;
    }
    default:
      throw new Error(`${command} has no sample data`);
  }
}

export function mockKeep(data: Map<number, Shot[]>, ids: number[], kept: boolean): number {
  const chosen = new Set(ids);
  let n = 0;
  for (const [day, shots] of data) {
    data.set(
      day,
      shots.map((s) => (chosen.has(s.id) ? (n++, { ...s, kept }) : s)),
    );
  }
  return n;
}

export function mockExport(ids: number[], folder: string): Exported {
  const missing = new URLSearchParams(location.search).has("missing") ? 1 : 0;
  return { files: ids.length - missing, missing, folder: `${folder}\\Endroll 2026-12-30 14-05-09` };
}
