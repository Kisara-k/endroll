---
status: done
milestone: M11
updated: 2026-12-30
---

# M11: window screenshots, watched windows, window sizes and footage

Covers S19, R85 to R89, N13 and AC51 to AC55 of [../SPEC.md](../../SPEC.md). For the owner the screenshots are also
footage for videos.

## Trial (2026-12-30, script on the owner's machine, not kept)
| Question | Result |
|---|---|
| `PrintWindow` with `PW_RENDERFULLCONTENT` (2) on six open windows (Brave, Claude, File Explorer) | All worked, 20 to 41 ms (screen copy of the same area: 27 to 61 ms). Uncovered windows differed from the screen in 0.2 to 1.0 % of pixels; covered ones came out whole |
| A fully covered Edge window with a running page, 1 to 10 s covered | Keeps changing in the print |
| An open menu (`#32768`, not owned by the window, same thread) | Missing in the window's print (18.6 % differs); printed by itself and laid over it, the result differs from the screen in 0.8 % |

`PW_RENDERFULLCONTENT` is not on Microsoft's `PrintWindow` page; Windows 8.1 and later have it. No Direct3D device is
created by the recorder (N3 holds).

## Settled decisions
All by the agent unless marked.
- Owner: the window first, the whole screen second; both methods available, one or both kept.
- **The window's own picture with its menus and dialogs laid over it is the default** (`window`), for focused and
  covered windows alike. The owner's idea, screen copy when focused and window print otherwise, is not needed:
  the print shows menus too, and nothing that lies over the window gets in. The copy cut out of the screen stays as
  a choice (`screen`), as the second picture (`both`) and as the way out when a program prints nothing.
- **Rejected: Windows.Graphics.Capture** (needs a Direct3D device, border; see D3).
- **The size asked for is the size of the picture**: the visible frame, without the invisible borders.
- **Watching runs only while screenshots are on** (R22) and has its own thread, so it never delays a capture that
  follows input.
- **Kept screenshots do not count towards the size limit**; otherwise much kept footage would push out everything else.
- Exports are PNG by default: common video editors do not read WebP.

## Design
| Component | Responsibility | Location |
|---|---|---|
| `Settings` | `capture_scope: active_window` (new default), `window_method`, `watched_windows`, `watch_interval_s`, `window_sizes` | `crates/core/src/settings.rs` |
| `ipc` | `windows`, `size_window`, `restore_window`, `capture`; replies `windows` and `sized` | `crates/core/src/ipc.rs` |
| `storage` | Columns `source`, `window`, `kept`; keep; retention that spares kept ones | `crates/core/src/storage.rs` |
| `window_capture` | A window's picture: print, own popups laid over it, crop to the visible frame, screen cut-out | `crates/recorder/src/window_capture.rs` |
| `ledger` | Last stored picture per window: exact hash and a coarse signature | `crates/recorder/src/ledger.rs` |
| `watcher` | Thread: every interval looks at each watched window and queues it when it changed | `crates/recorder/src/watcher.rs` |
| `sizing` | List of windows, set size, restore | `crates/recorder/src/sizing.rs` |
| `footage` (viewer backend) | Keep, export | `src-tauri/src/engine/footage.rs` |
| Windows page, footage controls | UI | `src/capture/` |

**Target.** The window handle is chosen once per capture: the root owner (`GA_ROOTOWNER`) of the foreground window, so a
dialog is laid over its main window. Picture, title, program and exclusion all come from that handle; the tracker keeps
getting its own later reading. The program is the one `windows::describe` finds (inside the frame of a Store application),
everywhere. Desktop, taskbar and other shell windows give no picture.

**What is laid over it**, bottom to top, each cut to its visible frame and to the target's: visible, uncloaked
windows whose owner chain leads to the target, and an unowned `#32768` menu only when `GetGUIThreadInfo().hwndMenuOwner`
belongs to the target. Not: `WS_EX_TRANSPARENT` windows and `SysShadow`. Layered ones by their alpha if the trial shows it is needed.

**Screen cut-out.** Before and after the copy the windows above the target are looked at: a visible, uncloaked one of
an excluded application that touches the area means no cut-out.

**Printing** happens on a helper thread with its own DC and bitmap; the caller waits 500 ms at most. On a timeout the helper
is left behind, never joined, a new one takes over, and that window is passed over until the old call returns. Before that
the cheap checks: `IsHungAppWindow`, a `WM_NULL` with 200 ms.

**Ledger.** Keyed by window and source (0 for monitors). Compare and record under one lock before the push, never while printing or
pushing. A job that is replaced, refused or not stored takes its entry back, but only if the entry still holds its hash.

**Watcher.** Its own channel; a plain `recv()` while screenshots are off or no rule is on. It waits for its place in the queue
(a second condition variable) before printing, and pushes only when screenshots are still on and the epoch is the same. Exit
stops it, also while it waits, and joins it before the queue closes. A rule's size is applied once per window (handle and
process) for as long as the recorder runs.

**By hand** (`Msg::Capture`): not in a recording session, no duplicate check, never replaced; what fails is counted.

**Agents** cannot change `watched_windows` (it decides what is recorded, like the exclusions).

**Queue.** The two places for captures that follow input stay. Watched pictures have one place of their own, taken only
when no other job waits; the watcher waits until it is free, so it drops nothing. `both` is one job with two pictures.
**Changed** for a watched window: more than 16 blocks of 8 x 8 pixels differ from the last stored picture of that
window (a blinking caret touches at most 12). After input the exact rule of R12 stays, per window.
**Failure to store** takes back the entry of that picture only.

## Tasks
- [x] A0 Trial
- [x] A1 Shared base: settings, pipe, columns, frontend types, mount points - verify: `cargo check`, `pnpm typecheck`
- [x] B1 [P] Recorder: window capture, ledger, watcher, pipeline - needs: A1; owns: `crates/recorder/src/{capture,window_capture,ledger,watcher,pipeline,app,shared}.rs`, `crates/recorder/examples/window_trial.rs`, `crates/recorder/Cargo.toml`
- [x] B2 [P] Interface: Windows page, settings, selection, keep, export - needs: A1; owns: `src/` except `src/api.ts`
- [x] B3 [P] Coordinator: sizing, pipe handlers, tray item, storage, export, agent texts - needs: A1; owns: `crates/core/`, `crates/recorder/src/{sizing,windows,ipc_server,tray}.rs`, `src-tauri/`
- [x] C1 Integrate, full check, release build, `scripts/window-check.mjs`, walk, documents - needs: B1 to B3

## Parallel work and ownership
Two workers in worktrees and the coordinator in the main checkout. Not more: earlier work on one application with many
Rust targets filled the drive, and capture, ledger and watcher share the pipeline. The interface worker needs no Rust build.
Integration branch: `feat/window-capture`. Base and branches: see the end of this file.

## Risks
- A change of 16 blocks or fewer (a small counter) never gets a watched window its own picture. Input in that window does.
- A program that hangs while it prints costs one abandoned thread until it answers or ends.
- A program can print black (protected content, some games): then the screen is cut out if the window is in front.
- Some programs refuse a size (own minimum or fixed). The real size is shown.

## Outcome (2026-12-30)
Base of both workers: `9c9d9355eaa95ca139346de1d98473b2f9d72a3e`. B1 `9e3852e` (merged in `0f06680`), B2 `5a4a33e` (merged in
`c3d755d`), no conflicts; worktrees and branches removed. Decided by the agent while building:
- A Store application counts as the program inside its frame, not `applicationframehost.exe`, in the time record too.
- A window that is not in front is always drawn by itself, whatever the setting: a cut-out would show what covers it.
- Full screen by hand means all monitors, from the tray and the viewer.
- The storage meter leaves out kept screenshots, as the limit does.

Measured with an Edge window of 1280 x 720 whose text changes: watching every 5 s took 0.7 % of one core, 0 ms while screenshots were
off. Its own right-click menu was whole in both kinds of picture.

Not tried: monitors with different scales (both here are at 125 %), administrator windows, games and protected video, popups
that paint their own transparency (edges could be dark), programs that are not aware of scaling.

## Intervals from 10 ms (2026-12-30, asked for by the owner)
`watch_interval_ms` (default 5000) replaces `watch_interval_s`; each rule may have its own `interval_ms`. Both 10 ms to 1 h. Looks never pile
up: a late one is not made up for, and nothing is drawn while a picture waits for the encoder. Open windows are listed once a
second at most.

One look, median of 30 (`cargo run --release -p end-recorder --example watch_cost`), Edge with a page of text:

| Window | List windows | Draw | Compare | Encode and thumbnail (only when changed) | Image |
|---|---|---|---|---|---|
| 1264 x 712 | 1.8 ms | 25 ms | 0.8 ms | 22 ms | 77 KB |
| 1904 x 1072 | 1.5 ms | 23 ms | 2.0 ms | 41 ms | 128 KB |
| 2109 x 1430 | 1.5 ms | 36 ms | 2.6 ms | 59 ms | 178 KB |

The recorder watching one window of 1920 x 1080, 4 s each, percent of one core (20 threads here):

| Interval | Changing all the time: saved per second | Processor | Storage | Still: processor |
|---|---|---|---|---|
| 10 ms | 22.8 | 128 % | 11.6 GB/h | 38 % |
| 50 ms | 16.0 | 91 % | 8.2 GB/h | 18 % |
| 100 ms | 9.1 | 52 % | 4.6 GB/h | not measured |
| 250 ms | 4.1 | 24 % | 2.1 GB/h | 4.2 % |
| 1 s | 0.9 | 3.9 % | 0.5 GB/h | 1.8 % |

Drawing and encoding are the limit: below about 40 ms nothing is gained. Open risk: at short intervals a busy window reaches the storage limit
(20 GB by default) within hours, and the oldest screenshots that are not kept are then deleted. The Windows page says so.
