# Activity Archive

A lightweight Windows activity archive. A small background recorder takes a screenshot when
something happens (a click, a drag, scrolling, typing, a window change) and a viewer shows the day
in time order. It is not a video recorder and not a keylogger: the characters you type are never
stored.

## Quick start
Needs Rust (stable), Node.js with pnpm, and the WebView2 runtime that ships with Windows 11.

```powershell
pnpm install
pnpm build:all
target\release\activity-archive.exe
```

The first start shows a tray icon and opens the viewer. Development run with hot reload:
`pnpm app:dev`.

## Using it
- **Tray icon**: click to open the viewer; right-click for Open viewer, Pause or Resume, Exit. The icon shows a red dot while
  recording and a pause mark while paused.
- **Viewer**: pick a day on the left, scroll the timeline, click a screenshot for full resolution.
  In the full view: arrow keys step, `Home` and `End` jump, `Z` toggles 100%, `Delete` removes, `Esc` closes. Filter by application, text in
  the window title, or time of day. Closing the viewer does not stop recording.
- **Settings** (gear in the viewer): keyboard strategy, capture delays, scroll interval, periodic
  capture, monitor scope, quality, excluded applications, archive location, retention by age and
  size, start with Windows. Changes apply immediately.
- **Command line**: `activity-archive.exe --background` starts without opening the viewer;
  `--pause`, `--resume` and `--exit` control the running recorder.

Data: settings and log in `%APPDATA%\ActivityArchive`, archive (SQLite database and WebP images)
in `%LOCALAPPDATA%\ActivityArchive\archive` unless changed in settings.

## Limitations
- Input in windows running as administrator is not seen (Windows blocks hooks from a normal
  process), and the lock screen and UAC prompts are never captured.
- Text typed just before Enter or a click is captured on a best-effort basis: the capture races the
  application's reaction by a few tens of milliseconds.
- Changing the archive location starts a new archive there; existing files are not moved.
- Packaged (Store) applications may appear under a host name such as Application Frame Host.
- No installer. Copy both executables from `target\release` together if you move them.
- Touchpad scrolling and taps, lock and unlock, and sleep and resume are implemented but have not
  been confirmed on hardware; see `docs/HANDOFF.md`.

## Documentation
`docs/README.md` maps the documents: specification, architecture, design, plan and history.
