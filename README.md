# Endroll

A lightweight Windows time tracker, countdown timer and record of what you did. A small background
recorder takes a screenshot when something happens (a click, a drag, scrolling, typing, a window
change) and notes which application and window was in front for how long. Its tray icon doubles
as a countdown indicator: a ring (or pie, bar or tile) drains as a countdown runs. The viewer
shows the day, runs timers against projects with tags, reports totals, carries out instructions
with its own AI and can undo every change. A command-line program lets agents you trust read and
manage the time record and the countdowns, and other apps can connect to the viewer. On request
it also records one window as a video. It is not a keylogger: the characters you type are never stored. Nothing
leaves the computer unless you use an AI task with a model that runs elsewhere (see "AI, history
and connected agents").

## Quick start
Needs Rust (stable), Node.js with pnpm, and the WebView2 runtime that ships with Windows 11.

```powershell
pnpm install
pnpm build:all
target\release\endroll.exe
```

The first start shows a tray icon and opens the viewer. Development run with hot reload:
`pnpm app:dev`. Pictures and videos of how it works, on made-up data: `pnpm demo`, then open
`demo/index.html`.

## Using it
- **Tray icon**: click to open the viewer (configurable); middle-click starts or pauses the
  countdown; right-click for the menu: the countdown (start, pause, reset, add time, presets,
  which one the icon shows), the time-entry timer (start, stop, continue a recent entry), Open
  viewer, Pause or Resume recording, Take screenshots, Exit. The icon shows a red dot while recording and a pause
  mark while paused; while a countdown runs, is paused or has finished it shows that countdown.
- **Focus**: start a session with an intention, goals, a project and a length (or none), pause it, add
  time, take a break. It runs in the recorder: close the window, or restart the recorder, and it goes
  on. At the end a small prompt offers to continue or take a break. Plan sessions for a day or for
  weekdays, keep to-dos and make them goals, and set when breaks and "still on track?" are suggested.
- **Keeping distractions away**: a session can use a list of applications and websites, to block these or to
  allow only these. A listed application that is opened is asked to close as if you had clicked its
  close button; one that stays open is minimized and you are asked. What was open before is closed
  only after your yes. Choose "minimize" for an application you do not want closed. From every block
  you can allow it for five minutes or for the session. Pausing or ending lifts it all.
- **Websites** (Chrome, Edge, Brave): "Browser extension" in the settings sets up Endroll's extension, which blocks listed
  websites during a session and notes which website was in front. It is loaded from a folder with the
  browser's developer mode on.
- **Timers**: any number of named countdowns with repeat and "keep counting after zero", quick-start
  presets, and a notification with sound at zero. A running countdown survives a restart; one that
  ended while Endroll was not running is announced at the next start. The Tray icon tab sets the
  indicator (style, content, colors, warning, blink, themes, with a live preview), the click
  action, notification and sound, and two optional global shortcuts: start or pause the
  countdown, and start or stop the time-entry timer.
- **Assistant**: type what to do or ask about your time ("What did I do on Tuesday?", "Fix last
  week's timesheet"). The answer shows the application's own totals, each change has Undo, "Let me
  check first" shows changes before they are made, and it asks before deleting more than five
  things you did not name.
- **Sort**: sorts activity that no rule matched into your projects; what is not clear waits for
  your choice. Needs "window titles for Endroll's AI".
- **History**: every change to entries, projects, tags, rules, assignments, countdowns and
  settings, whoever made it, with undo of one change, several or a whole request.
- **Time**: start a timer for a project and stop it later, or add and correct entries by hand.
  Entries carry tags, and Continue restarts an earlier entry with its project, description and
  tags. If you were away while the timer ran, Endroll asks whether to keep or discard that time. The
  day's activity (applications and windows in front, gaps while you were away) and your entries
  share one time axis. Suggestions turn activity that your rules assign to a project into entries
  when you accept them. From any period you can jump to its screenshots.
- **Screenshots** are off at every start; Endroll then records only which window is in front. Turn
  them on with Take screenshots in the tray menu or the Screenshots button in the top bar; they run
  until you turn them off or the recorder restarts. To review them: pick a day on the left, scroll the timeline, click a screenshot for full
  resolution. In the full view: arrow keys step, `Home` and `End` jump, `Z` toggles 100%, `Delete`
  removes, `K` keeps, `Esc` closes. Filter by application, window, text in the window title, or time of day.
  A screenshot shows the active window alone, with its menus, also when something covers it; Settings
  offers the cut-out of the screen, both, or whole monitors instead.
- **Windows** (in Screenshots) lists what is open. Watch a window and it gets screenshots of its own
  whenever it changes; how often Endroll looks is set for all and for each window. Give it a size such as Full HD with one click, so that its screenshots fit a
  video, and put it back later. Capture now takes one at once, also while screenshots are off.
- **Video** (in Windows): Record video records one window, also while something covers it, until you choose Stop video there or in the
  tray menu, or the window closes. Screenshots go on as before. The Videos panel sets 30 or 60 frames a second, quality, the sound
  of that application (off at first) and the pointer, and lists the files (MP4, in the folder `videos` of the archive). The storage
  limits never delete them, and a recording goes on while the screen is locked.
- **Footage**: select screenshots, keep them (the storage limits then leave them alone) and export them
  as numbered images with a table of times, applications and titles: the WebP files as stored, or PNG
  copies (larger, not better) for programs that cannot open WebP.
- **Reports**: totals per project and per day from your entries, and per application from
  activity, for a day, a week, a month or any range, optionally narrowed to a tag. Agents' own
  time is listed apart from yours. Export CSV writes your entries of the range, with a tag chosen only
  those that carry it, in Toggl Track's import layout
  (set the Email column to your Toggl address before uploading there); Import CSV reads such a
  file, creates missing projects and tags and skips entries you already have.
  Its Day page looks back on one day: time per project, sessions, breaks, time goals, longest focus.
  Time goals say how much a project, application or website should get at least or at most, per day or
  week; one over its limit can be kept away for the rest of the day or week.
- **Projects**: names, colors, archiving, and rules that assign activity to a project by
  application, by text in the window title or by website. A project marked as break counts as break.
- **Settings** (gear in the top bar): keyboard strategy, capture delays, scroll interval, periodic
  capture, monitor scope, quality, excluded applications, archive location, retention by age and
  size, time tracking (on or off, idle threshold, how long activity is kept, whether agents may
  read window titles), start with Windows. Changes apply when you save.
  **Appearance** has light and dark mode, colors, corners, borders and presets; each change applies
  at once.
- Closing the viewer does not stop recording, and a running timer keeps running.
- **Command line**: `endroll.exe --background` starts without opening the viewer; `--pause`,
  `--resume` and `--exit` control the running recorder. `endroll-viewer.exe --quit` closes only the
  viewer.

## AI, history and connected agents
Models are chosen on the Models page in the settings: presets over Claude (the Claude Code program
with your subscription), OpenRouter (your key, stored by Windows) or Ollama (on this computer).
Without a model everything else works.

- **What Endroll's AI can read**: entries, projects, tags, rules, assignments, totals and
  suggestions. Window titles and application names only while you switch on "window titles for
  Endroll's AI" (off by default). Never an excluded application, never a screenshot. What it reads
  goes to the provider of the preset the task uses.
- **What it can do**: change the time record and the timer, and put Sort activity in line. It has
  no tool for settings, screenshots or erasing history.
- **What a connected agent can read**, while its switch in the settings is on: everything the window shows,
  including window titles whatever the two title switches say, the screenshot list with each image
  by the path of its file, and the excluded applications list. What it reads goes to its own model
  by its own settings.
- **What it can do**: what you can do by hand, start Sort activity and hand requests to Endroll's
  AI. Deleting screenshots, deleting more than five records at once and lowering how long things
  are kept wait for your yes in Endroll's window. The excluded applications, both title switches
  and the app's own access are changed by you only.
- The connection listens on this computer only and needs a token, which any program running as
  your Windows user can read from the registration file.

## Agents
`endroll-cli.exe` gives agents the time record (timers, entries with tags, projects, rules,
reports, activity summaries and suggestions), focus sessions, plans, lists, to-dos and time goals, and
the countdowns. Changing a running session or a countdown needs the recorder running. It never returns screenshots, returns window titles only when
you turn that on in Settings (websites go with the titles), and never names an excluded application. This is a boundary for tool
results, not protection against an agent that can read your files directly.

- As an MCP server over standard input and output: `endroll-cli.exe mcp`. For Claude Code:
  `claude mcp add endroll --scope user -- "<path>\endroll-cli.exe" --agent claude mcp`
- As one-shot commands that print JSON: `endroll-cli.exe call status`,
  `endroll-cli.exe call report "{\"range\":\"this_week\"}"`; `endroll-cli.exe tools` lists
  every tool with its arguments.
- `endroll-cli.exe call countdown_add "{\"name\":\"Tea\",\"minutes\":3,\"start\":true}"` starts a
  countdown; `call status` shows running timers and countdowns.
- An agent logs its own work under its name (`--agent <name>` or `ENDROLL_AGENT`); that time is
  never mixed with yours.

Data: settings, appearance (`appearance.toml`), log, the time record (`time.db`) and the countdowns (`countdowns.json`) in
`%APPDATA%\Endroll` (with the history of changes in `history.db` and the Assistant's requests in
`state.db`); the screenshot
archive (SQLite database and WebP images) in `%LOCALAPPDATA%\Endroll\archive` unless changed in
settings.

## Limitations
- Input in windows running as administrator is not seen (Windows blocks hooks from a normal
  process), so time there ends as idle; the lock screen and UAC prompts are never captured.
- Reading without touching the keyboard or mouse counts as idle after the threshold (3 minutes by
  default). A video or a call counts as present while a program keeps the screen on or uses the
  microphone, for three hours at most.
- Closing an application the usual way can lose what it does not ask about. Covering an open page of a
  blocked website loses what was typed on it.
- Websites are not blocked in private windows, in Firefox or in a browser without the extension; a
  notice says so once per session.
- A title change inside one window (a browser tab) is noticed at the next input, not at once.
- Text typed just before Enter or a click is captured on a best-effort basis: the capture races the
  application's reaction by a few tens of milliseconds.
- Changing the archive location starts a new archive there; existing files are not moved.
- Packaged (Store) applications may appear under a host name such as Application Frame Host.
- No installer. Copy the five executables and the folder `extension` from `target\release` together if you move them.
- No live synchronization with online time trackers: entries move as CSV files. No clients,
  billable rates or invoices.
- A timer left running across a shutdown is not offered as time away.
- The countdown notification, its sound and the global shortcuts have not been confirmed by a
  person on the desktop; see `docs/HANDOFF.md`.
- Touchpad scrolling and taps, lock and unlock, and sleep and resume are implemented but have not
  been confirmed on hardware; see `docs/HANDOFF.md`.

## Documentation
`docs/README.md` maps the documents: specification, architecture, design, plan and history.
