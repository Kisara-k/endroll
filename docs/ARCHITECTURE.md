# Architecture

How the system is built. States the current outcome only: reasoning and rejected alternatives belong
in [history/](history/README.md), required behavior in [SPEC.md](SPEC.md), upcoming work in
[PLAN.md](PLAN.md).

Status: implemented (hardware confirmation of touchpad, lock and sleep is open, see
[PLAN.md](PLAN.md))

## Context and scope
Three executables for one Windows user session, built from one Cargo workspace:
`endroll.exe` (recorder, always running, no UI toolkit), `endroll-viewer.exe` (Tauri viewer,
running only while its window is open) and `endroll-cli.exe` (agent access: an MCP server over
standard input and output, and one-shot JSON commands; runs only while an agent uses it). Outside:
the Windows input, window, session and GDI APIs, the file system, the user, and agents that start
the command-line program.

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
                   due capture: GDI BitBlt of the monitor, xxh3 hash for duplicates, foreground
                   window metadata, then a bounded queue (capacity 2); passes each window reading
                   it takes (stored, duplicate or excluded) to the tracker thread
store thread     WebP encode of the image and a thumbnail, temp file and rename, SQLite insert,
                   retention; runs with EcoQoS so it prefers efficiency cores
tracker thread   owns the Tracker (pure state machine) and the time database connection; turns
                   input, window readings and state changes into activity periods; reads the
                   foreground window itself only on a foreground change and, while screenshots
                   are paused, shortly after input; sleeps on its channel, with a timeout only
                   while a period is open (the idle deadline or that delayed read)
ipc thread       blocking named-pipe server: status, pause and resume (both, screenshots only,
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
the entry stops. Discarding cuts the entry in the recorder (`TimeDb::cut_running`).

Two stores, deliberately apart:
- The **screenshot archive** (large, expiring): `archive.db` plus image files in the archive
  directory. Written by the recorder, read and pruned by the viewer.
- The **time record** (small, lasting): `time.db` in the application home. Activity periods are
  written by the recorder; entries, projects, tags and rules by the viewer, the command-line
  program and the tray (timer start, stop, continue, and the cut around time away).
  All three open it directly (SQLite WAL allows several processes); no process needs another to be
  running. Timestamps link the two stores; neither references the other's rows.

The viewer reads both stores, loads thumbnails and images by id through its own `shot` URI scheme,
writes `settings.json`, and talks to the recorder over the named pipe. The recorder starts the
viewer by spawning the sibling executable; the Tauri single-instance plugin focuses an existing
window. Closing the window ends the viewer process and its WebView2 processes. When the recorder is
not running the viewer still browses both stores and offers to start it.

The command-line program exposes one tool registry two ways: `endroll-cli mcp` serves it as MCP
tools, `endroll-cli call <tool> [json]` runs one tool and prints its JSON result. It reads
`settings.json` for the privacy switches and never opens the screenshot archive. Its countdown
tools are the exception to "no process needs another": they go through the control pipe and say
so when the recorder is not running.

## Components
| Component | Responsibility (what it owns, and what it does not) | Location |
|---|---|---|
| `end-core` | Settings (file format, defaults, clamping), screenshot archive storage (schema, insert, queries, retention, consistency), scheduler state machine, IPC protocol and client, paths. No Win32 input or capture code, no time record. | `crates/core/` |
| `end-countdown` | Countdown engine (deadlines on a monotonic clock, saved as wall-clock times), tray indicator renderer (tiny-skia, ab_glyph), their settings, wake-up scheduling. Pure: no Win32, no files except reading the system font. Lifted from the tray-timer application. | `crates/countdown/` |
| `end-time` | The time record: schema and versioned upgrades, activity periods, projects, entries and timers, tags, rules, reports, suggestions, CSV export and import, and the redaction applied to what agents see. No Win32, no screenshots, no settings file access (callers pass switches in). | `crates/time/` |
| `end-recorder` | Process lifecycle, tray (icon, menu, notifications, shortcuts), countdown host, input hooks and key classification, touchpad Raw Input, capture, encode pipeline, activity tracker and time away, the tray's timer controls, IPC server. | `crates/recorder/` |
| `end-cli` | Tool registry over `end-time` and, for countdowns, the control pipe; MCP server (stdio), one-shot JSON commands, agent identity. No direct SQL. | `crates/cli/` |
| viewer backend | Tauri commands that wrap `end-core` and `end-time` queries, settings and the IPC client; `shot` URI scheme; autostart registry entry. No capture logic, no SQL of its own. | `src-tauri/` |
| viewer frontend | React UI: Time, Timers (countdowns and the tray icon), Screenshots, Reports and Projects views, lightbox, settings. | `src/` |

## Dependencies
- `end-core -> end-countdown` (settings section and pipe types), `end-time -> end-core` (paths and time helpers only), `end-recorder -> end-core, end-time`,
  `end-cli -> end-core, end-time`, `src-tauri -> end-core, end-time`, `src -> src-tauri` (commands
  only). The recorder, the viewer and the command-line program never depend on each other's code.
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
| Recorder command line | `crates/recorder/src/main.rs` | user, scripts, autostart | no flag: start or open the viewer; `--background`: start without the viewer; `--pause`, `--resume`, `--exit`: control the running recorder | draft |
| Agent tools | `end-cli` | MCP clients, scripts, other applications | tool names, input schemas and result shapes in `crates/cli/src/tools.rs`; `endroll-cli tools` prints them | draft |
| Tauri commands | `src-tauri/src/` | `src/api.ts`, `src/time/api.ts` | mirrored TypeScript types | draft |
| `shot` URI scheme | `src-tauri/src/lib.rs` | `src/api.ts` | `/thumb/<id>` and `/image/<id>`; ids only, no file paths | draft |

## Data and state
- App home: `%APPDATA%\Endroll\` holds `settings.json`, `recorder.log`, `time.db` and
  `countdowns.json`. The
  `ENDROLL_HOME` environment variable overrides it and also gives the recorder a separate
  instance name (mutex and pipe), so tests never touch a real recorder or the real time record.
- Archive directory (setting; default `%LOCALAPPDATA%\Endroll\archive`): `archive.db`
  (SQLite, WAL) and `images/YYYY/MM/DD/HHMMSS-mmm.webp`.
- Archive tables: `screenshots` (time, day, trigger, application, window title, image path, size),
  `thumbs` (one WebP thumbnail BLOB per screenshot, about 512 px wide) and `sessions` (recording
  duration).
- Time record tables: `spans` (activity periods: start, end, application, display name, title),
  `projects`, `entries` (start, end or none while running, project, description, owner, creator),
  `tags` with `entry_tags`, `rules`. Schema version 2. All times are Unix milliseconds in UTC; local days are computed by the reader.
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
  at capture time and stored as unnamed periods. What agents see passes one redaction function in
  `end-time`: titles removed unless the `agent_window_titles` setting is on.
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
  next deadline, the tracker's idle deadline and, while a countdown runs or blinks, the tray's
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
- UI verification: `scripts/viewer-check.ps1` drives the built viewer through WebView2's remote
  debugging port and asserts on DOM text.

## Runtime and deployment
`pnpm build:all` builds the three executables into `target/release/`. The user starts
`endroll.exe` (shortcut in the project root, optional autostart entry written by the viewer under
the user's Run key). Agents are pointed at `endroll-cli.exe mcp`. No installer.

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
- Reading or watching without input looks idle after the threshold; entries are easy to correct by
  hand instead of guessing presence.
