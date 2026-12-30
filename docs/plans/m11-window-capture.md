---
status: active
milestone: M11
updated: 2026-12-30
---

# M11: window screenshots, watched windows, window sizes and footage

Covers S19, R85 to R89, N13 and AC51 to AC55 of [../SPEC.md](../SPEC.md). For the owner the screenshots are also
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

**Queue.** The two places for captures that follow input stay. Watched pictures have one place of their own, taken only
when no other job waits; the watcher waits until it is free, so it drops nothing. `both` is one job with two pictures.
**Changed** for a watched window: more than 16 blocks of 8 x 8 pixels differ from the last stored picture of that
window (a blinking caret touches at most 12). After input the exact rule of R12 stays, per window.
**Failure to store** clears the ledger.

## Tasks
- [x] A0 Trial
- [ ] A1 Shared base: settings, pipe, columns, frontend types, mount points - verify: `cargo check`, `pnpm typecheck`
- [ ] B1 [P] Recorder: window capture, ledger, watcher, pipeline - needs: A1; owns: `crates/recorder/src/{capture,window_capture,ledger,watcher,pipeline,app,shared}.rs`, `crates/recorder/examples/window_trial.rs`, `crates/recorder/Cargo.toml`
- [ ] B2 [P] Interface: Windows page, settings, selection, keep, export - needs: A1; owns: `src/` except `src/api.ts`
- [ ] B3 [P] Coordinator: sizing, pipe handlers, tray item, storage, export, agent texts - needs: A1; owns: `crates/core/`, `crates/recorder/src/{sizing,windows,ipc_server,tray}.rs`, `src-tauri/`
- [ ] C1 Integrate, full check, release build, `scripts/window-check.ps1`, walk, documents - needs: B1 to B3

## Parallel work and ownership
Two workers in worktrees and the coordinator in the main checkout. Not more: earlier work on one application with many
Rust targets filled the drive, and capture, ledger and watcher share the pipeline. The interface worker needs no Rust build.
Integration branch: `feat/window-capture`. Base and branches: see the end of this file.

## Risks
- `PrintWindow` waits for the other program. A hung one is skipped (`IsHungAppWindow`, then a message with a 200 ms
  limit); one that hangs in between can still hold up its thread.
- A program can print black (protected content, some games): then the screen is cut out if the window is in front.
- Some programs refuse a size (own minimum or fixed). The real size is shown.
