# Architecture

How the system is built. States the current outcome only: reasoning and rejected alternatives belong
in [history/](history/README.md), required behavior in [SPEC.md](SPEC.md), upcoming work in
[PLAN.md](PLAN.md).

Status: implemented (hardware confirmation of touchpad, lock and sleep is open, see
[PLAN.md](PLAN.md))

## Context and scope
Five executables for one Windows user session, built from one Cargo workspace, and a browser extension:
`endroll.exe` (recorder, always running, no UI toolkit), `endroll-viewer.exe` (Tauri viewer and
the home of Endroll's AI and of the connection for agents; runs while its window is open, while
a request is working or while it was started for it) and `endroll-cli.exe` (agent access: an MCP
server over standard input and output, and one-shot JSON commands; runs only while an agent uses
it) and `endroll-browser.exe` (started by a browser for the extension; passes messages between it and
the recorder), and `endroll-video.exe` (records one window as a video; the recorder starts one for each
recording). Outside: the Windows input, window, session and GDI APIs, the file system, the user, agents
that start the command-line program, a connected agent over the local connection, and the model providers
of the user's presets (the Claude Code program, OpenRouter, Ollama).

## Overview
The recorder is a plain Win32 process whose threads all block on events:

```
main thread      hidden window: tray icon and menu, countdown ticks on a one-shot window timer,
                   notifications, global shortcuts, session lock, power, display state, shutdown
hook thread      WH_MOUSE_LL, WH_KEYBOARD_LL, foreground WinEvent hook; raised priority;
                   classifies and sends an Event to the capture channel and, while activity
                   tracking is on, "input" or "foreground changed" to the tracker channel;
                   nothing else
touchpad thread  Raw Input for the Precision Touchpad HID collection (usage page 0x0D, usage 0x05);
                   two or more moving contacts count as scrolling (taps arrive as clicks in the
                   mouse hook)
capture thread   owns the Scheduler (pure state machine) and sleeps until its next deadline; on a
                   due capture: the active window printed with its menus and dialogs laid over it, or
                   GDI BitBlt of the window's area or the monitors; xxh3 hash per window for
                   duplicates, window metadata, then a bounded queue (capacity 2); passes each window reading
                   it takes (stored, duplicate or excluded) to the tracker thread
watcher thread   while screenshots are on and windows are watched: looks at each every few seconds,
                   gives a new one its size, and queues it when it changed, in a place of its own
                   that is taken only when nothing else waits
print thread     runs `PrintWindow`, which waits for the other program; after 500 ms it is left behind and
                   replaced, and that window is passed over until it answers
store thread     WebP encode of the image and a thumbnail, temp file and rename, SQLite insert,
                   retention; runs with EcoQoS so it prefers efficiency cores
tracker thread   owns the Tracker (pure state machine) and the time database connection; turns
                   input, window readings and state changes into activity periods; reads the
                   foreground window itself only on a foreground change and, while screenshots
                   are paused, shortly after input; sleeps on its channel, with a timeout only
                   while a period is open (the idle deadline or that delayed read)
focus thread     owns the focus session (pure state machine), planned sessions, blocks, breaks,
                   check-ins and time limits, and a time database connection; sleeps on its channel
                   until the next moment something is due
browser threads  a second named pipe for the helpers of browsers: one thread accepts, two per
                   helper read and write; they pass the website in front to the tracker and
                   push what is kept away to the extension
ipc thread       blocking named-pipe server: status, pause and resume (all, screenshots only,
                   tracking only), reload, open viewer, exit, countdown changes, the answer to
                   time away
```

When the queue is full, a waiting intermediate frame is replaced by the newer one and counted as
dropped; nothing is recorded for a dropped frame. The capture thread checks for room before it
copies the screen.

Countdowns live in the recorder alone. A host (`countdown.rs`: the `end-countdown` engine, its
clock, the blink state and queued announcements) sits behind a mutex in the shared state. The
pipe thread and the tray apply changes under the lock, release it, save `countdowns.json` and
ask the tray to refresh; the tray thread then ticks the engine, announces what finished, renders
the indicator (skipping an unchanged image) and arms one window timer for the next moment the
icon would change. Nothing that can block (the notification area, a file, the time record, a
menu) runs while the lock is held, and the hook thread never touches it. No tick runs while the
machine is marked asleep; on resume the engine resynchronizes first, and a wall-clock change
triggers a tick. While the session is locked or the display is off the icon is not redrawn.

Time away is found by the tracker as an input gap of at least the idle threshold, whatever caused
it. If the user's timer ran through the gap, the tracking thread stores the absence in the shared
state; the tray announces it and the status carries it until it is answered (`resolve_away`) or
the entry stops. Discarding cuts the entry in the recorder (`TimeDb::cut_running`, or `cut_ended` for
the entry of a session that ended meanwhile). At the idle deadline the tracker asks Windows whether a
program keeps the display on or uses the microphone (`presence.rs`); if so a period marked as without
input begins, asked about again once a minute, and time away counts from its end.

### Focus sessions
The recorder owns the running session and its record is in `time.db`. Changes come as `Request::Focus`
over the control pipe, from the tray, and from the prompt window; reading goes to the database.
- `focus/machine.rs` decides (wall clock in, commands out, next wake-up); `focus/thread.rs` carries it out
  through two traits, `Record` (database) and `World` (Windows), so it is tested with a fake clock and
  fake windows. `planned.rs` starts planned sessions, `texts.rs` holds every prompt as data.
- Every step of a session is one transaction with its entry and the day of its plan. A request has one
  claim: the thread takes it right before writing, or the caller after 700 ms, which then says "busy"
  and nothing happens later. An end that cannot be written is kept and tried again.
- The size of a clock change is measured against a clock that counts sleep; ends move by it.
- **Applications**: while a list or a used-up limit names some, the hook thread also passes the window that
  came to the front. `Policy` (`end-core::block`) says whether it is allowed, `focus/blocker.rs` what happens:
  one close request, a look after five seconds, minimize, then the user is asked. `windows.rs` is the only
  code that touches other programs' windows, and never waits for them or ends a process.
- **Websites**: the same `Policy` goes to the extension as a list of hosts. The extension blocks by
  session rules of the browser and by a look at each tab's address, covers the tab with its own page, and
  lifts everything by itself when the end time passes or the recorder is gone for a minute. A website is
  attached to a browser's period only when the reported tab title begins the title Windows gives.
- **Breaks and check-ins**: `breaks.rs` and `checkins.rs` are pure clocks over time worked; a break is a pause
  of the session with an end.
- **Prompts**: one topmost window that never takes the keyboard, on the tray's thread (`prompt.rs`). It shows
  one prompt at a time; blocks at once, breaks and check-ins at a pause in input within five minutes, looked
  for every two seconds while one waits. The tray menu offers the same buttons.

Two stores, deliberately apart:
- The **screenshot archive** (large, expiring): `archive.db` plus image files in the archive
  directory. Written by the recorder, read and pruned by the viewer.
- The **time record** (small, lasting): `time.db` in the application home. Activity periods are
  and the running focus session are written by the recorder; entries, projects, tags, rules, planned
  and finished sessions, lists, to-dos and time goals by the viewer, the command-line program and, for
  the timer and time away, the tray. After a change of what the recorder uses they send `reload`.
  All three open it directly (SQLite WAL allows several processes); no process needs another to be
  running. Timestamps link the two stores; neither references the other's rows.

The viewer reads both stores, loads thumbnails and images by id through its own `shot` URI scheme,
writes `settings.json`, and talks to the recorder over the named pipe. The recorder starts the
viewer by spawning the sibling executable; the Tauri single-instance plugin focuses an existing
window. When the recorder is not running the viewer still browses both stores and offers to start
it.

The window is created in code, not in `tauri.conf.json`. A normal start creates it; `--background`
creates none, and `open` on the connection or a second normal start creates it. Closing destroys it,
with its WebView2 processes. The process then ends, unless a request is working or it was started
with `--background`; then it ends after ten minutes without a window, a call or a running request.
`endroll-viewer.exe --quit` closes the window of a running viewer and ends it, after the running
request if there is one; without a running viewer it ends at once, starting nothing. The recorder is
not affected.
The connection's registration is cleared on exit.

Inside the viewer, everything goes through one `engine` (settings, the two stores, the history, the
models, the recorder pipe), which knows nothing of Tauri. The window's commands, the Assistant's
tools and the connection's functions are three callers of its methods. It announces changes with
the events `data-changed` (which kinds of record changed), `settings-changed`, `history-changed`
and `requests-changed`.

### Requests, the Assistant and Sort activity
`requests` is a saved queue in `state.db`, written by the viewer program only. One request runs at
a time, in the order handed over; states are `waiting`, `working`, `needs_answer`,
`needs_approval`, `needs_review`, `done`, `stopped` and `failed`, and a request that waits for the
user does not hold up the next. A request found `working` when the queue opens was cut off and
becomes `stopped`. Every tool call is saved before it runs, so a continued request is told what was
done and does not repeat it. A request is either an instruction to the Assistant
(`ai::assistant`) or a sort job (`ai::sort`).

The Assistant is a tool loop over `engine`. Its changes join one request in the history. Tool
results are marked as content; window titles and application names are in them only while the user
allows it, and excluded applications never. The guard in `engine::guard`, not the prompt, holds a
deletion of more than five things the user's words did not name until the window's yes. "Let me
check first" notes changes down and makes them after the review. Its `sort_activity` tool puts a
sort job in the queue instead of assigning activity itself.

Sort activity sends the unmatched activity of a range, grouped by application and title, to a model
once with a fixed answer form and no tools. Sure groups become assignments marked as made by AI,
the rest wait in a saved review; `state.db` remembers what it made, what was dismissed and which
days are sorted, so an undone sorting is not made again, and the same sorting on three days adds a
rule. It runs when asked (Sort view, the Assistant's tool, the connection's workflow) and, for
finished days not yet sorted, at the start of the viewer program.

### The connection for agents
`link` serves the nine functions of `agent-kit`'s `connect` on 127.0.0.1 with a token, and writes
the registration `<shared folder>/apps/endroll.json` (`endroll.dev` in `<ENDROLL_HOME>/shared` when
`ENDROLL_HOME` is set and no shared folder is named). It runs while the switch "Connected agents can use
Endroll" is on (kept in `viewer.json`); switched off, the server stops and the registration file is
removed. It is split by function: `functions` (the nine, progress, `open`, the `sort_activity`
workflow), `read` (the kinds of `read`), `actions` (what the agent does directly), `settings`
(`settings` and `history`) and `approval`. What needs the owner's yes (deleting a screenshot,
deleting more than five records, lowering a retention limit) is saved as a request in
`needs_approval` holding the one call; only the window's approval command reaches it, and the call
is then made without any model. `progress` refuses an answer to an approval.

The command-line program exposes one tool registry two ways: `endroll-cli mcp` serves it as MCP
tools, `endroll-cli call <tool> [json]` runs one tool and prints its JSON result. It reads
`settings.json` for the privacy switches and never opens the screenshot archive. Its countdown
tools and changes of the running session are the exception to "no process needs another": they go
through the control pipe and say so when the recorder is not running.

## Components
| Component | Responsibility (what it owns, and what it does not) | Location |
|---|---|---|
| `end-core` | Settings (file format, defaults, clamping), screenshot archive storage (schema, insert, queries, retention, consistency), scheduler state machine, IPC protocol and client, paths, the types of focus sessions, planned start times, what is kept away (`block`) and the messages of the browser extension. No Win32 input or capture code, no time record. | `crates/core/` |
| `end-countdown` | Countdown engine (deadlines on a monotonic clock, saved as wall-clock times), tray indicator renderer (tiny-skia, ab_glyph), their settings, wake-up scheduling. Pure: no Win32, no files except reading the system font. Lifted from the tray-timer application. | `crates/countdown/` |
| `end-time` | The time record: schema and versioned upgrades, activity periods, projects, entries and timers, tags, rules, assignments, the sorter that decides a period's project, focus sessions and plans, lists, to-dos, time goals, figures and the day review, the journal of changes, reports, suggestions, CSV export and import, and the redaction applied to what agents see. No Win32, no screenshots, no settings file access (callers pass switches in). | `crates/time/` |
| `agent-kit` | Copied shared library (never edited here): model presets and providers, the history journal, the connection protocol and server, the Models page. | `crates/agent-kit/`, `src/agent-kit/` |
| `theme-kit` | Copied shared library (never edited here): appearance settings and presets, the stylesheet made from them, the web controls and the Appearance panel. | `crates/theme-kit/`, `src/theme-kit/` |
| `end-recorder` | Process lifecycle, tray (icon, menu, notifications, shortcuts), countdown host, input hooks and key classification, touchpad Raw Input, capture, encode pipeline, activity tracker, presence and time away, focus sessions with blocks, breaks and check-ins, the prompt window, the tray's timer controls, IPC server, browser pipe. | `crates/recorder/` |
| `end-browser` | The helper a browser starts: native messages to pipe lines and back, and the registration of itself for the current user. No decisions, no database. | `crates/browser/` |
| extension | Rules and block page for listed websites, the website in front. Sees tab addresses, never page contents; only host names and titles leave it. | `extension/` |
| `end-cli` | Tool registry over `end-time` and, for countdowns, the control pipe; MCP server (stdio), one-shot JSON commands, agent identity. Changes of the running session go through the control pipe. No direct SQL. | `crates/cli/` |
| viewer backend | `engine` (every operation, over `end-core` and `end-time`), `requests` (queue and its `state.db`), `ai` (model seam, Assistant, Sort activity), `link` (connection for agents), thin Tauri `commands`, `shot` URI scheme, window lifecycle, autostart. No capture logic; its only SQL is `state.db`. | `src-tauri/` |
| viewer frontend | React UI: Assistant, Focus (sessions, plans, lists, to-dos), Sort, Time, Timers (countdowns and the tray icon), Screenshots, Reports (with the day review), Projects and History views, lightbox, settings with the Models page. | `src/` |

## Dependencies
- `end-core -> end-countdown` (settings section and pipe types), `end-time -> end-core` (paths and time helpers only), `end-time -> agent-kit` (feature `history` only),
  `end-recorder -> end-core, end-time`, `end-cli -> end-core, end-time`,
  `end-browser -> end-core`, `src-tauri -> end-core, end-time, end-browser` (registration only), `src-tauri -> agent-kit` (all features), `src-tauri -> theme-kit`, `src -> src-tauri` (commands and
  events only). The recorder, the viewer and the command-line program never depend on each other's
  code. The recorder links no async runtime, HTTP or MCP code.
- Inside the viewer: `commands`, `link`, `ai` -> `engine` -> `requests`, `ai::model`. Only
  `commands`, `lib.rs` and the event sink touch Tauri (`link` has two commands of its own).
- Win32 input and GDI only in `end-recorder`; the archive database only through
  `end-core::storage`; the time database only through `end-time`; the named pipe only through
  `end-core::ipc` (client) and `end-recorder::ipc_server`; libwebp only in `end-recorder::encode`; the
  MCP library only in `end-cli`.

## Interfaces
| Interface | Provider | Consumers | Contract (where defined) | Stability |
|---|---|---|---|---|
| Settings file `settings.json` | `end-core::settings` | recorder, viewer, command-line program | `Settings` struct; unknown keys ignored, values clamped on load | draft |
| Archive database and image layout | `end-core::storage` | recorder (writes), viewer (reads, deletes) | schema in `storage.rs`; images under `images/YYYY/MM/DD/` | draft |
| Time record `time.db` | `end-time` | recorder (periods), viewer, command-line program | `TimeDb` API in `crates/time/src/lib.rs`; schema version in `PRAGMA user_version` | draft |
| Countdown state `countdowns.json` | `end-recorder::countdown` | recorder only | a `PersistedEngine` as JSON, written through a temporary file; unreadable files are kept as `.bad` and replaced by the two starter countdowns | draft |
| Control pipe `\\.\pipe\Endroll.<instance>` | recorder | viewer, command-line program (status, countdowns), second recorder start, CLI flags | one JSON request line, one JSON response line; `Request`/`Response` in `end-core::ipc` | draft |
| Video program | `end-video` | recorder | command line in `crates/video/src/main.rs`; JSON lines `HelperLine` in `end-core::recording`; closing its standard input ends the recording | draft |
| Browser pipe `\\.\pipe\Endroll.<instance>.browser` | recorder | `endroll-browser.exe`, and through it the extension | JSON lines, one connection per direction; `end-core::browser`, mirrored in `extension/src/messages.ts` | draft |
| Recorder command line | `crates/recorder/src/main.rs` | user, scripts, autostart | no flag: start or open the viewer; `--background`: start without the viewer; `--pause`, `--resume`, `--exit`: control the running recorder | draft |
| Agent tools | `end-cli` | MCP clients, scripts, other applications | tool names, input schemas and result shapes in `crates/cli/src/tools.rs`; `endroll-cli tools` prints them | draft |
| Tauri commands and events | `src-tauri/src/commands/` | the `api.ts` file of each view folder, `src/api.ts` | mirrored TypeScript types | draft |
| History `history.db` | `end-time` (with `agent-kit` history) | recorder (tray, pipe), viewer, command-line program | targets `entry`, `project`, `tag`, `rule`, `assignment`, `countdown`, `setting`, `session`, `schedule`, `block_list`, `todo`, `time_goal`; `crates/time/src/changes.rs` | draft |
| Connection for agents | `src-tauri/src/link/` | A connected agent | `agent-kit` `connect::protocol`; `describe` lists reads, the workflow, actions and settings | draft |
| Appearance `appearance.toml`, command `theme`, event `theme-version` | `src-tauri/src/theme.rs` (with `theme-kit`) | `src/appearance.ts` | operations of `theme_kit::service`; first look in `theme-kit.json`; presets in the shared folder, or `AGENTIC_PRESETS_DIR` | draft |
| `shot` URI scheme | `src-tauri/src/lib.rs` | `src/api.ts` | `/thumb/<id>` and `/image/<id>`; ids only, no file paths | draft |

## Data and state
- App home: `%APPDATA%\Endroll\` holds `settings.json`, `appearance.toml`, `recorder.log`, `time.db`,
  `countdowns.json`, `history.db`, `state.db` (requests, reviews, Sort activity's memory),
  `viewer.json` (the switch for connected agents) and `countdown-ids.json`. The
  `ENDROLL_HOME` environment variable overrides it and also gives the recorder a separate
  instance name (mutex and pipe), so tests never touch a real recorder or the real time record.
- Archive directory (setting; default `%LOCALAPPDATA%\Endroll\archive`): `archive.db`
  (SQLite, WAL) and `images/YYYY/MM/DD/HHMMSS-mmm.webp`.
- Archive tables: `screenshots` (time, day, trigger, application, window title, image path, size,
  what it shows, window handle, kept),
  `thumbs` (one WebP thumbnail BLOB per screenshot, about 512 px wide) and `sessions` (recording
  duration).
- Time record tables: `spans` (activity periods: start, end, application, display name, title, website,
  whether without input),
  `projects`, `entries` (start, end or none while running, project, description, owner, creator),
  `tags` with `entry_tags`, `rules` (with a start time and who made them), `assignments`
  (a time range, an application, optionally a text in the title, a website, a project); `focus_sessions`
  with `focus_goals` and `focus_events`, `focus_schedules` with `focus_schedule_days`, `block_lists` with
  `block_items`, `todos` (deleted ones stay as rows), `time_goals`, and `counters` for numbers that only
  grow (finished sessions, changes of to-dos). Schema version 9; an
  older build refuses a newer file, so all three programs are rebuilt together. All times are Unix
  milliseconds in UTC; local days are computed by the reader.
- History: `history.db` beside `time.db`. Every write of the time record records the row before and
  after inside its own transaction, before the commit; a change that cannot be recorded is not
  made. Each program names who it is once; a scope groups several writes into one request. Undo
  runs in the viewer program. Activity periods and screenshots are not recorded. Screenshot
  retention never touches it.
- Journal modes: `time.db` and `archive.db` use WAL; `history.db` uses TRUNCATE with
  `secure_delete` (set by the library) so an erased change does not linger; `state.db` uses
  SQLite's default rollback journal.
- `countdown-ids.json`: the recorder never reuses a countdown id, so an undo that brings a removed
  countdown back gets a new one; this file maps the history's id to the current one.
- `com.endroll.browser.json` in the app home and one registry value per browser under the user's
  `Software\...\NativeMessagingHosts` exist only while the user has connected that browser.
- Owners: `user` is the person; any other owner is an agent's name and marks that agent's own
  work. `created_by` says who wrote the entry (`viewer`, `tray`, or an agent's name), whoever owns it.
- Write order for screenshots: image to `*.tmp`, rename, then insert the row with its thumbnail in
  one transaction. Deletion: row first, then file. A crash can leave an untracked file, never a row
  without a complete image. The viewer removes a row when its image turns out to be missing.
- An activity period is inserted once it has lasted 2 s (seen at the next input or at its end;
  shorter ones are dropped) and its end is moved forward at least every 30 s while input arrives,
  so a crash loses at most that. Only input counts as presence: starting, unlocking or a window
  change alone opens nothing, and a period that ends by idling ends at the last input.
- Changing the archive location starts a new archive there; existing data is not moved. The time
  record does not move with it.

## Cross-cutting concerns
- Errors: the recorder logs to `recorder.log` and keeps running; capture and store failures are
  counted in the status counters the viewer shows. A time database that cannot be opened disables
  tracking and is logged; screenshots continue.
- Privacy: a key code is classified inside the hook callback into typing, action, shortcut or
  ignored and then discarded; only the class crosses the channel. Excluded applications are skipped
  at capture time and stored as unnamed periods; so is time on an excluded website or with an excluded
  text in the title. Host names count as titles. While the extension is connected, a browser window it
  does not cover is stored without its title. What agents see passes one redaction function in
  `end-time`: titles removed unless the `agent_window_titles` setting is on. Endroll's AI gets
  titles and application names only while `ai_window_titles` is on, and no screenshot ever.
  A connected agent reads everything the window shows, titles and screenshot file paths included; the two
  title switches do not limit it. It cannot change them, the excluded list or its own access.
- Configuration: the viewer writes `settings.json` atomically and sends `reload`.
- Suspension: session lock, sleep, display off and pausing everything clear the scheduler, stop
  capture and close the open period. Pausing screenshots alone keeps the hooks and the tracker;
  pausing tracking alone closes the open period and keeps capture. Unlock, resume and display
  changes re-install the hooks and request one capture. Hooks are also re-installed when several
  foreground changes arrive with no hook events in between, because Windows can silently remove a
  low-level hook.
- Timing: text typed before Enter or a click is flushed as its own capture. That capture races the
  application's reaction to the key, with a margin of roughly 10 to 30 ms, so it is best effort.

## Quality strategy
- N1: every thread blocks on a message queue, channel or pipe; the only timers are the scheduler's
  next deadline, the tracker's idle deadline, the focus thread's next due moment and, while a countdown runs or blinks, the tray's
  one-shot timer (N8). N2: separate viewer process. N3: GDI capture, no
  Direct3D. N4: per-day queries, thumbnails from the database, virtualized grid. N5: hook callbacks
  classify and send only. N6, N7: the tracker is a pure state machine tested with a fake clock.
- Tests: scheduler, settings, storage, IPC, key classification, tracker and the whole of `end-time`
  as unit tests; pipeline saturation and duplicate handling with a fake screen; the command-line
  program driven over standard input and output; `examples/input_smoke.rs` injects input against
  the real recorder; the countdown engine, renderer (reference images) and scheduling in
  `end-countdown`; the countdown host, menu model, icon conversion and time away in the recorder;
  the scripts in `scripts/` exercise the release build (`countdown-check.ps1` for countdowns). Hardware-only behavior
  (touchpad, lock, sleep) is checked by hand.
- The AI parts are tested with a scripted model on a temporary home; the connection with the
  library's client against the real server on a free port.
- UI verification: `scripts/viewer-check.ps1` drives the built viewer through WebView2's remote
  debugging port and asserts on DOM text. `scripts/lifecycle-check.ps1` also covers the background
  start, `open` and the idle exit.

## Runtime and deployment
`pnpm build:all` builds the five executables and the extension's folder into `target/release/`. The user starts
`endroll.exe` (shortcut in the project root, optional autostart entry written by the viewer under
the user's Run key). Agents are pointed at `endroll-cli.exe mcp`. No installer.

## Videos of windows
`endroll-video.exe` holds everything that needs a graphics driver, so the recorder stays small and a driver crash
takes only the video with it. Windows Graphics Capture sends pictures only when the window changes; the newest is
kept as a texture (`capture.rs`). `pace.rs` says which frames are due on an even grid, and an unchanged picture is
sent again. `gpu.rs` fits it into the size of the video and converts it to NV12 on the chip; `encoder.rs` gives it to
Media Foundation's sink writer, by quality where the encoder can, else by bits. Chips are tried in the order Windows lists them, the
processor last. `sound.rs` records the application's processes and fills silence, so that both tracks advance together.
While recording the file is a fragmented MP4 (`.partial.mp4`), playable up to the last fragment; at the end its
contents are copied into an ordinary MP4. `recorder::video` starts and stops the programs, and at each start finishes files left behind.

## Significant design decisions
Current outcome only; reasoning, alternatives and superseded decisions are in the linked records.
| Id | Decision | Status | History record |
|---|---|---|---|
| D1 | Two processes: Win32 recorder and separate Tauri viewer, named-pipe control | accepted | 2026-12-10-process-architecture |
| D2 | Low-level mouse and keyboard hooks plus Raw Input for the touchpad HID collection | accepted | 2026-12-10-input-mechanisms |
| D3 | GDI BitBlt capture, no Direct3D device | accepted | 2026-12-10-capture-api |
| D4 | Lossy WebP quality 80 as the only codec; sharp chroma conversion optional | accepted | 2026-12-10-image-codec |
| D6 | Countdowns owned by the recorder, reached over the control pipe; one tray icon; tracker features built in with CSV exchange instead of an online tracker's API | accepted | 2026-12-15-endroll-countdowns-and-tracker-features |
| D5 | Time tracking lives in this application, in its own database, written by the existing recorder; agents reach it through a separate command-line program; no online tracker | accepted | 2026-12-10-time-tracking-in-one-app |
| D7 | The viewer program hosts the AI, the requests and the connection; the recorder gets no network code | accepted | 2026-12-22-viewer-hosts-the-assistant |
| D8 | The change journal sits below `TimeDb`; schema 3 adds assignments and rule start times | accepted | 2026-12-22-journal-below-the-time-record |
| D9 | Every change is recorded and can be undone | accepted | 2026-12-22-track-and-undo |
| D10 | Two AI tasks; titles only when allowed, never excluded applications or screenshots | accepted | 2026-12-22-ai-tasks-and-what-a-model-sees |
| D11 | Models are user presets over three providers | accepted | 2026-12-22-models-are-settings |
| D12 | An interface for connected agents with everything the user can read | accepted | 2026-12-22-franziska-full-access |
| D13 | Appearance and controls come from theme-kit | accepted | 2026-12-24-appearance-from-theme-kit |

| D15 | A window's own print is the default screenshot; watched windows get their own; sizes are those of the picture | accepted | 2026-12-30-window-screenshots |
| D16 | Videos of windows by a helper program with Media Foundation; screenshots stay the default | accepted | 2026-12-30-window-video-recording |
| D14 | Focus sessions belong to the recorder and are recorded in `time.db`; Endroll keeps its own to-dos and synchronizes nothing | accepted | 2026-12-27-focus-suite-scope |

## Risks and open questions
- The countdown notification, its sound, the indicator at the real tray size and the global
  shortcuts have not been looked at by a person (AC18).
- A timer left running across a shutdown is not offered as time away: the last input is not kept
  across a restart.
- The CSV layout follows Toggl Track's import page; the detailed export's exact columns and
  formats are not documented by Toggl and were not tested against a Toggl account.
- Precision Touchpad scrolling through Raw Input, and taps through the mouse hook, have not been
  exercised on hardware.
- Input in elevated windows is invisible to hooks of a non-elevated process (Windows UIPI), so time
  in an elevated window ends as idle after the threshold.
- Application names come from the executable's file description; packaged (UWP) apps may show a
  host name such as Application Frame Host.
- Reading without input looks idle after the threshold unless something keeps the display on; a
  program that keeps it on for no reason counts as presence for three hours at most.
- Covering a tab that shows a page opened before the block loses what was typed on it.
- An application that asks about unsaved work inside its own window is taken as refusing to close.
