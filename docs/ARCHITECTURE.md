# Architecture

How the system is built. States the current outcome only: reasoning and rejected alternatives belong
in [history/](history/README.md), required behavior in [SPEC.md](SPEC.md), upcoming work in
[PLAN.md](PLAN.md).

Status: implemented

## Context and scope
Two executables for one Windows user session, built from one Cargo workspace:
`activity-archive.exe` (recorder, always running, no UI toolkit) and
`activity-archive-viewer.exe` (Tauri viewer, running only while its window is open). Outside: the
Windows input, window, session and GDI APIs, the file system, the user.

## Overview
The recorder is a plain Win32 process whose threads all block on events:

```
main thread      hidden window: tray icon and menu, session lock, power, display state, shutdown
hook thread      WH_MOUSE_LL, WH_KEYBOARD_LL, foreground WinEvent hook; raised priority;
                   classifies and sends an Event over a channel, nothing else
touchpad thread  Raw Input for the Precision Touchpad HID collection (usage page 0x0D, usage 0x05);
                   two or more moving contacts count as scrolling (taps arrive as clicks in the
                   mouse hook)
capture thread   owns the Scheduler (pure state machine) and sleeps until its next deadline; on a
                   due capture: GDI BitBlt of the monitor, xxh3 hash for duplicates, foreground
                   window metadata, then a bounded queue (capacity 2)
store thread     WebP encode of the image and a thumbnail, temp file and rename, SQLite insert,
                   retention; runs with EcoQoS so it prefers efficiency cores
ipc thread       blocking named-pipe server: status, pause, resume, reload, open viewer, exit
```

When the queue is full, a waiting intermediate frame is replaced by the newer one and counted as
dropped; nothing is recorded for a dropped frame. The capture thread checks for room before it
copies the screen.

The viewer reads the SQLite archive directly (WAL mode allows a second process), loads thumbnails
and images by id through its own `shot` URI scheme, writes `settings.json`, and talks to the recorder
over the named pipe. The recorder starts the viewer by spawning the sibling executable; the Tauri
single-instance plugin focuses an existing window. Closing the window ends the viewer process and
its WebView2 processes. When the recorder is not running the viewer still browses the archive and
offers to start it.

## Components
| Component | Responsibility (what it owns, and what it does not) | Location |
|---|---|---|
| `aa-core` | Settings (file format, defaults, clamping), archive storage (schema, insert, queries, retention, consistency), scheduler state machine, IPC protocol and client, paths. No Win32 input or capture code. | `crates/core/` |
| `aa-recorder` | Process lifecycle, tray, input hooks and key classification, touchpad Raw Input, capture, encode pipeline, IPC server. | `crates/recorder/` |
| viewer backend | Tauri commands that wrap `aa-core` queries, settings and the IPC client; `shot` URI scheme; autostart registry entry. No capture logic. | `src-tauri/` |
| viewer frontend | React UI: day list, virtualized timeline, lightbox, filters, settings, statistics. | `src/` |

## Dependencies
- `aa-recorder -> aa-core`, `src-tauri -> aa-core`, `src -> src-tauri` (commands only). The recorder
  and the viewer never depend on each other's code.
- Win32 input and GDI only in `aa-recorder`; SQLite only through `aa-core::storage`; the named pipe
  only through `aa-core::ipc` (client) and `aa-recorder::ipc_server`; libwebp only in
  `aa-recorder::encode`.

## Interfaces
| Interface | Provider | Consumers | Contract (where defined) | Stability |
|---|---|---|---|---|
| Settings file `settings.json` | `aa-core::settings` | recorder, viewer | `Settings` struct; unknown keys ignored, values clamped on load | draft |
| Archive database and image layout | `aa-core::storage` | recorder (writes), viewer (reads, deletes) | schema in `storage.rs`; images under `images/YYYY/MM/DD/` | draft |
| Control pipe `\\.\pipe\ActivityArchive.<instance>` | recorder | viewer, second recorder start, CLI flags | one JSON request line, one JSON response line; `Request`/`Response` in `aa-core::ipc` | draft |
| Recorder command line | `crates/recorder/src/main.rs` | user, scripts, autostart | no flag: start or open the viewer; `--background`: start without the viewer; `--pause`, `--resume`, `--exit`: control the running recorder | draft |
| Tauri commands | `src-tauri/src/lib.rs` | `src/api.ts` | mirrored TypeScript types in `src/api.ts` | draft |
| `shot` URI scheme | `src-tauri/src/lib.rs` | `src/api.ts` | `/thumb/<id>` and `/image/<id>`; ids only, no file paths | draft |

## Data and state
- App home: `%APPDATA%\ActivityArchive\` holds `settings.json` and `recorder.log`. The
  `ACTIVITY_ARCHIVE_HOME` environment variable overrides it and also gives the recorder a separate
  instance name (mutex and pipe), so tests never touch a real recorder.
- Archive directory (setting; default `%LOCALAPPDATA%\ActivityArchive\archive`): `archive.db`
  (SQLite, WAL) and `images/YYYY/MM/DD/HHMMSS-mmm.webp`.
- Tables: `screenshots` (time, day, trigger, application, window title, image path, size),
  `thumbs` (one WebP thumbnail BLOB per screenshot, about 512 px wide) and `sessions` (recording
  duration).
- Write order: image to `*.tmp`, rename, then insert the row with its thumbnail in one transaction.
  Deletion: row first, then file. A crash can leave an untracked file, never a row without a
  complete image. The viewer removes a row when its image turns out to be missing.
- Changing the archive location starts a new archive there; existing data is not moved.

## Cross-cutting concerns
- Errors: the recorder logs to `recorder.log` and keeps running; capture and store failures are
  counted in the status counters the viewer shows.
- Privacy: a key code is classified inside the hook callback into typing, action, shortcut or
  ignored and then discarded; only the class crosses the channel. Excluded applications are skipped
  at capture time.
- Configuration: the viewer writes `settings.json` atomically and sends `reload`.
- Suspension: session lock, sleep, display off and user pause clear the scheduler and stop capture.
  Unlock, resume and display changes re-install the hooks and request one capture. Hooks are also
  re-installed when several foreground changes arrive with no hook events in between, because
  Windows can silently remove a low-level hook.
- Timing: text typed before Enter or a click is flushed as its own capture. That capture races the
  application's reaction to the key, with a margin of roughly 10 to 30 ms, so it is best effort.

## Quality strategy
- N1: every thread blocks on a message queue, channel or pipe; the only timer is the scheduler's
  next deadline. N2: separate viewer process. N3: GDI capture, no Direct3D. N4: per-day queries,
  thumbnails from the database, virtualized grid. N5: hook callbacks classify and send only.
- Tests: scheduler, settings, storage, IPC and key classification as unit tests; pipeline saturation
  and duplicate handling with a fake screen; `examples/input_smoke.rs` injects input against the real
  recorder; `scripts/lifecycle-check.ps1`, `scripts/idle-check.ps1` and `scripts/viewer-check.ps1`
  exercise the release build. Hardware-only behavior (touchpad, lock, sleep) is checked by hand.

## Runtime and deployment
`pnpm build:all` builds both executables into `target/release/`. The user starts
`activity-archive.exe` (shortcut in the project root, optional autostart entry written by the
viewer under the user's Run key). No installer.

## Significant design decisions
Current outcome only; reasoning, alternatives and superseded decisions are in the linked records.
| Id | Decision | Status | History record |
|---|---|---|---|
| D1 | Two processes: Win32 recorder and separate Tauri viewer, named-pipe control | accepted | 2026-12-10-process-architecture |
| D2 | Low-level mouse and keyboard hooks plus Raw Input for the touchpad HID collection | accepted | 2026-12-10-input-mechanisms |
| D3 | GDI BitBlt capture, no Direct3D device | accepted | 2026-12-10-capture-api |
| D4 | Lossy WebP quality 80 as the only codec; sharp chroma conversion optional | accepted | 2026-12-10-image-codec |

## Risks and open questions
- Precision Touchpad scrolling through Raw Input, and taps through the mouse hook, have not been
  exercised on hardware.
- Input in elevated windows is invisible to hooks of a non-elevated process (Windows UIPI).
- Application names come from the executable's file description; packaged (UWP) apps may show a
  host name such as Application Frame Host.
