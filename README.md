# Chronicle

A lightweight Windows record of what you did and where your time went. A small background recorder
takes a screenshot when something happens (a click, a drag, scrolling, typing, a window change) and
notes which application and window was in front for how long. The viewer shows the day, runs
timers against projects and reports totals. A command-line program lets agents you trust read and
manage the time record. It is not a video recorder and not a keylogger: the characters you type
are never stored, and nothing leaves the computer.

## Quick start
Needs Rust (stable), Node.js with pnpm, and the WebView2 runtime that ships with Windows 11.

```powershell
pnpm install
pnpm build:all
target\release\chronicle.exe
```

The first start shows a tray icon and opens the viewer. Development run with hot reload:
`pnpm app:dev`.

## Using it
- **Tray icon**: click to open the viewer; right-click for Open viewer, Pause or Resume, Exit. The
  icon shows a red dot while recording and a pause mark while paused.
- **Time**: start a timer for a project and stop it later, or add and correct entries by hand. The
  day's activity (applications and windows in front, gaps while you were away) and your entries
  share one time axis. Suggestions turn activity that your rules assign to a project into entries
  when you accept them. From any period you can jump to its screenshots.
- **Screenshots**: pick a day on the left, scroll the timeline, click a screenshot for full
  resolution. In the full view: arrow keys step, `Home` and `End` jump, `Z` toggles 100%, `Delete`
  removes, `Esc` closes. Filter by application, text in the window title, or time of day.
- **Reports**: totals per project and per day from your entries, and per application from
  activity, for a day, a week, a month or any range. Agents' own time is listed apart from yours.
- **Projects**: names, colors, archiving, and rules that assign activity to a project by
  application or by text in the window title.
- **Settings** (gear in the top bar): keyboard strategy, capture delays, scroll interval, periodic
  capture, monitor scope, quality, excluded applications, archive location, retention by age and
  size, time tracking (on or off, idle threshold, how long activity is kept, whether agents may
  read window titles), start with Windows. Changes apply immediately.
- Closing the viewer does not stop recording, and a running timer keeps running.
- **Command line**: `chronicle.exe --background` starts without opening the viewer; `--pause`,
  `--resume` and `--exit` control the running recorder.

## Agents
`chronicle-cli.exe` gives agents the time record: timers, entries, projects, rules, reports,
activity summaries and suggestions. It never returns screenshots, returns window titles only when
you turn that on in Settings, and never names an excluded application. This is a boundary for tool
results, not protection against an agent that can read your files directly.

- As an MCP server over standard input and output: `chronicle-cli.exe mcp`. For Claude Code:
  `claude mcp add chronicle --scope user -- "<path>\chronicle-cli.exe" --agent claude mcp`
- As one-shot commands that print JSON: `chronicle-cli.exe call status`,
  `chronicle-cli.exe call report "{\"range\":\"this_week\"}"`; `chronicle-cli.exe tools` lists
  every tool with its arguments.
- An agent logs its own work under its name (`--agent <name>` or `CHRONICLE_AGENT`); that time is
  never mixed with yours.

Data: settings, log and the time record (`time.db`) in `%APPDATA%\Chronicle`; the screenshot
archive (SQLite database and WebP images) in `%LOCALAPPDATA%\Chronicle\archive` unless changed in
settings.

## Limitations
- Input in windows running as administrator is not seen (Windows blocks hooks from a normal
  process), so time there ends as idle; the lock screen and UAC prompts are never captured.
- Reading or watching without touching the keyboard or mouse counts as idle after the threshold
  (3 minutes by default). Correct such time by hand.
- A title change inside one window (a browser tab) is noticed at the next input, not at once.
- Text typed just before Enter or a click is captured on a best-effort basis: the capture races the
  application's reaction by a few tens of milliseconds.
- Changing the archive location starts a new archive there; existing files are not moved.
- Packaged (Store) applications may appear under a host name such as Application Frame Host.
- No installer. Copy the three executables from `target\release` together if you move them.
- No synchronization with online time trackers.
- Touchpad scrolling and taps, lock and unlock, and sleep and resume are implemented but have not
  been confirmed on hardware; see `docs/HANDOFF.md`.

## Documentation
`docs/README.md` maps the documents: specification, architecture, design, plan and history.
