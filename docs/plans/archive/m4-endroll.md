---
status: done
updated: 2026-12-15
milestone: M4
---

# M4: Endroll, countdowns and tracker features

Implementation part only. Requirements and acceptance criteria: [../SPEC.md](../../SPEC.md) (R32 to
R43, N8, AC15 to AC22). Design as built goes to [../ARCHITECTURE.md](../../ARCHITECTURE.md) at the end.
Decision record: [2026-12-15-endroll-countdowns-and-tracker-features](../../history/records/2026-12-15-endroll-countdowns-and-tracker-features.md).

## Settled decisions
- Renamed to Endroll (done, 6688d1f). No data existed under the old name; nothing is migrated.
- The countdown engine, indicator renderer, their settings and the wake-up scheduling are lifted
  unchanged from `Apps/tray-timer` (commit 4df9393) into a new pure crate `end-countdown`, with
  their tests and reference images. Its Slint window, tray-icon wrapper and TOML persistence are
  not taken: the viewer (React) replaces the window, the recorder's Win32 tray replaces the
  wrapper, and settings live in `settings.json`.
- The recorder owns the countdowns (one `Engine` in one process). Viewer and command-line program
  reach them over the control pipe. This differs from the time record (which every process opens)
  on purpose: a countdown is useless without the process that shows the icon and the
  notification, and one owner means no cross-process races on deadlines.
- One tray icon. It shows the countdown indicator while the chosen countdown is running, paused
  or finished, else the recording icon.
- Notification through the tray icon's own balloon (`NIF_INFO`), which Windows 10 and 11 show as
  a toast: no new dependency, no AppUserModelID registration. Sound is the notification's own;
  `NIIF_NOSOUND` silences it.
- Shortcuts through `RegisterHotKey` on the tray window, from a fixed list (no key capture UI).
- No online tracker API. Toggl Track's API allows 30 requests per hour on the free plan and its
  webhooks need a public URL (engineering.toggl.com/docs/track, read 2026-12-15), so live sync is
  not practical for a local tool; files are exchanged instead (R42). Clients, billable rates and
  team features are left out as unnecessary for one person.
- Left out of the tray-timer feature set: the double-click action (it delays every single click)
  and undo of a deleted countdown.
- Franziska Studio reaches Endroll only through `endroll-cli call`; Endroll gains nothing
  Franziska-specific. Her side is a small extension in her own repository (task T8).

## Frozen interfaces
Committed before workers start. A worker that needs one changed reports it; it does not change it.

### `end-countdown` (crates/countdown)
`timer::{Engine, Timer, TimerSpec, TimerState, TimerCommand, TimerEvent, PersistedEngine, Clock,
SystemClock, ManualClock}`, `indicator::{render, IndicatorInput, Visual, Fonts}`,
`settings::{CountdownSettings, IndicatorStyle, Preset, ClickAction, Hotkey}`,
`scheduler::{next_wakeup_ms, WakeInputs}`, `fonts::load()`. `render` returns straight-alpha RGBA,
size x size.

### Settings (`end-core::settings::Settings`, mirrored in `src/api.ts`)
| Field | Type | Default | Meaning |
|---|---|---|---|
| `away_prompt` | bool | true | Offer to discard time away while the user's timer ran (R41) |
| `timer_hotkey` | `Hotkey` | `off` | Start or stop the user's timer; turned off on load when equal to the countdown shortcut |
| `countdown` | `CountdownSettings` | defaults | `indicator`, `presets`, `left_click`, `notifications`, `sound`, `hotkey` |

### Paths
`end_core::paths::countdowns_path()` is `home_dir()/countdowns.json`: a `PersistedEngine` as
JSON, written atomically by the recorder only.

### Control pipe (`end-core::ipc`)
- `Request::Countdown { action }` with `CountdownAction::{Add, Update, Remove, Command, Show}`
  (wire: `{"cmd":"countdown","action":"command","id":3,"command":"start"}`,
  `"command":{"add_time":60000}`), and `Request::ResolveAway { from_ts, discard }`.
- Every reply is still `Response::Ok { status }` or `Response::Error { message }`. `Status` adds
  `now_ts`, `countdowns: Vec<CountdownView>` and `away: Option<Away>`. A `CountdownView` has `id`,
  `name`, `duration_ms`, `repeat`, `overtime`, `phase` (`idle`, `running`, `paused`, `finished`),
  `remaining_ms`, `ends_ts` and `shown`.
- An action on an unknown id answers `Error` with a sentence. A command that changes nothing
  (pause on an idle countdown) answers `Ok` with the unchanged status. `Add` answers with the
  list; the new countdown has the highest id. Names are cut to 40 characters. `Update` with a
  changed duration puts the countdown back to idle (the engine's rule).
- `Away` is `{ entry_id, from_ts, to_ts }`; only the latest absence is kept and it is not
  persisted. `ResolveAway` is compare-and-clear on `from_ts`; with `discard` the recorder itself
  cuts the entry (`cut_running`) before clearing, so there is one step and no race with a second
  absence.
- A client that gets `Error` "unknown request" for a countdown request is talking to an older
  recorder and says so.

### Time record (`end-time`), schema version 2
Tables `tags(id, name, name_key UNIQUE)` and `entry_tags(entry_id, tag_id)`, both foreign keys
cascading. Additions (names fixed, bodies the worker's):

```rust
pub struct Entry { /* existing fields */ pub tags: Vec<String> }      // sorted by name
// NewEntry, NewTimer: `pub tags: Vec<String>`; EntryPatch: `pub tags: Option<Vec<String>>`
impl TimeDb {
    pub fn tags(&self) -> Result<Vec<Tag>>;                            // Tag { id, name, entries: u64 }
    pub fn tag_rename(&self, id: i64, name: &str) -> Result<Tag>;      // onto an existing name: merge
    pub fn tag_delete(&self, id: i64) -> Result<bool>;
    pub fn entry_continue(&self, id: i64, created_by: &str, now: i64) -> Result<Entry>; // new timer, same owner, project, description, tags
    pub fn recent_distinct(&self, owner: &str, limit: usize) -> Result<Vec<Entry>>;     // newest first, one per (project, description, tags), finished entries only
    pub fn cut_running(&self, owner: &str, from: i64, to: i64, now: i64) -> Result<Option<(Entry, Entry)>>; // end the running entry at `from`, start a like one at `to`; None when none runs or it started after `from`
    pub fn export_csv(&self, from: i64, to: i64, out: &mut dyn std::io::Write) -> Result<u64>;  // user's finished entries overlapping the range, local times
    pub fn import_csv(&self, input: &mut dyn std::io::Read, created_by: &str, now: i64) -> Result<ImportReport>; // ImportReport { added, skipped, projects_created, tags_created, errors: Vec<String> }
}
```
`entry_tags` has `PRIMARY KEY(entry_id, tag_id)` and an index on `tag_id`. Tag names are trimmed,
1 to 40 characters, contain no comma (the CSV separates tags by comma) and compare without case.
`cut_running` takes the creator's name for the new entry as a parameter added by the worker.

CSV rules: times are local, whole seconds; the end is start plus duration; an ambiguous local
time (autumn) takes the earlier offset and a non-existent one (spring) moves forward; a row whose
end is before its start is reported in `errors` and skipped. An imported row is a duplicate, and
skipped, when the user already has an entry with the same start and end truncated to the second,
the same trimmed description and the same project name without case; rows repeated inside one
file count as duplicates too. Column names follow Toggl Track's CSV import as its current help
page states them (the worker reads the page and cites it in the module). Reports and `entries_between`
gain an optional tag filter through a new `EntryFilter { owner: OwnerFilter, tag: Option<String> }`
or an added parameter, the worker's choice, reported back.

### Agent tools (`end-cli`)
New: `countdown_list`, `countdown_add` (`name`, `minutes` or `seconds`, `start`),
`countdown_control` (`id` or `name`, `command`: `start`, `pause`, `resume`, `reset`, `restart`,
`stop`, `add_time` with `minutes`), `countdown_remove`, `entry_continue`, `tags_list`. Changed:
`timer_start`, `entry_add`, `entry_update` accept `tags`; entries return `tags`; `entries_list` and
`report` accept `tag`; `status` adds `countdowns` (null with `recorder_running: false`). Countdown
tools answer with a plain error when the recorder is not running.

### Tauri commands (viewer backend)
`countdown_action(action) -> Status`, `resolve_away(from_ts, discard) -> Status`,
`indicator_preview(style, visual, fraction, sizes) -> Vec<Preview { size, rgba }>` (drawn on a
canvas; no image dependency), `time_tags`, `time_tag_rename`, `time_tag_delete`,
`time_entry_continue`, `time_export_csv(from, to, path)`,
`time_import_csv(path) -> ImportReport`.

## Design notes
- Recorder: `countdown.rs` holds `Host { engine, clock, blink }` behind a mutex in `Shared`. The
  pipe thread applies an action under the lock, saves the state file, releases, and posts the
  existing refresh message to the tray window. The tray thread, on refresh and on its one-shot
  `SetTimer`, ticks the engine, announces finished countdowns, renders the icon (skipping an
  unchanged image), and re-arms the timer from `scheduler::next_wakeup_ms`. Resume from sleep
  calls `Engine::resume_from_suspend`. No lock is held across the menu or a notification. The
  hook thread never touches any of it.
- Away: an absence is an input gap of at least the idle threshold, whatever caused it (idling,
  lock, sleep); the tracker computes it at the next input whether or not a period is open, and
  the hooks send input to the tracker when `track_activity` or `away_prompt` is on. The tracking
  thread asks the time record whether the user's timer has been running since before the gap
  and, if so and `away_prompt` is on, stores `Away` in `Shared` and asks the tray for a
  notification. The viewer shows it from `Status` and answers with `resolve_away`. A timer left
  running across a shutdown is not detected (the last input is not persisted).
- Sleep and clock changes: no tick runs while the machine is marked asleep; on resume the engine
  resynchronizes before the first tick; `WM_TIMECHANGE` also ticks. While the session is locked
  or the display is off the icon is not redrawn and the timer is armed for deadlines only.
- Start-up: the host is loaded before the pipe thread starts, the state file is saved right after
  the restore, and announcements wait until the tray icon exists (also after `TaskbarCreated`).
- Lock rule: nothing that can block (`Shell_NotifyIconW`, a file save, a database call, a menu)
  runs while the host lock is held; take what is needed, release, then act.
- Tray menu: status line, countdown controls for the shown countdown, add time, presets, the
  shown-countdown choice, then the timer (start or stop, continue recent), then Open viewer,
  Pause or Resume recording, Exit. The tray thread opens the time record only while building the
  menu and for the timer shortcut.
- Viewer: a Timers view (countdown list, editor, presets) and an Indicator section with the live
  preview; tags, continue, the away banner and CSV in the Time and Reports views.

## Amendments from the design review
The independent review (2026-12-15) found the wave split coupled through `end-time` and the away
handshake without identity. Adopted: the tray's timer controls and the discard half of
`ResolveAway` move to wave 2 (T2b) because they need T3's code; `ClearAway` and the viewer-side
cut are replaced by `ResolveAway`; away is an input gap independent of `track_activity`; the
sleep, start-up, lock and CSV rules above; a lenient `countdown` settings section. Rejected: a
protocol version number (the "unknown request" error already tells an old recorder apart), and a
spike on whether the monotonic clock counts sleep (both guards are cheap, so they are built).

## Tasks
- [x] T0 Rename (6688d1f).
- [x] T1 Foundations (a2846f3): `end-countdown` crate, settings, paths, pipe types, this plan. Done when
  `pnpm verify` passes.
- [x] T2 Recorder, countdowns: host, tray icon, countdown menu, notification, countdown shortcut,
  away detection and `ResolveAway` without discard. Verify: `cargo test -p end-recorder`, AC20.
- [x] T2b Recorder, timer (wave 2, coordinator): tray start, stop and continue, timer shortcut,
  `ResolveAway` with discard, short busy timeout for tray reads.
- [x] T3 Time record and agent tools: tags, continue, cut, CSV, new tools. Verify: AC19, AC22
  (tests).
- [x] T4 Viewer, countdowns: Timers view, indicator settings with preview, behavior settings.
  Verify: typecheck, vitest, browser preview with mock data.
- [x] T5 Viewer, tracker features: tags, continue, away banner, CSV export and import, tag filter
  in reports. After T3. Verify as T4.
- [x] T6 Scripts and release checks: `scripts/countdown-check.ps1`, updates to the mcp and viewer
  checks, release build, shortcut. AC17, AC21, AC22.
- [x] T7 Documents: ARCHITECTURE, DESIGN, README, AGENTS, HANDOFF, workspace index.
- [x] T8 Franziska Studio: `endroll` extension in her repository calling `endroll-cli`.

## Parallelism and ownership
Wave 1 runs T2, T3 and T4 together on the T1 commit: their paths are disjoint
(`crates/recorder`; `crates/time` plus `crates/cli`; `src` plus `src-tauri`) and they meet only at
the frozen interfaces above; none of them calls code another one writes. Wave 2 is T2b and T5
(both need T3's code; disjoint paths) and T8 (another repository). The
coordinator owns the root `Cargo.toml`, `Cargo.lock`, `package.json`, `crates/core`,
`crates/countdown`, `scripts/` and every document; a worker adds a dependency to its own crate's
manifest and reports it. Worktrees are created by hand under `.claude/worktrees/`.

| Dispatch | Base commit | Worker | Tasks | Branch |
|---|---|---|---|---|
| wave 1 | a2846f34d6ebb510f1609ed0ca89893cd290bf36 | recorder | T2 (owns `crates/recorder`) | `feat/m4-recorder` |
| wave 1 | a2846f34d6ebb510f1609ed0ca89893cd290bf36 | time | T3 (owns `crates/time`, `crates/cli`) | `feat/m4-time` |
| wave 1 | a2846f34d6ebb510f1609ed0ca89893cd290bf36 | viewer | T4 (owns `src`, `src-tauri`, `index.html`) | `feat/m4-viewer` |
| wave 2 | 80e65153e86b18825da6bfe8912408d1b21c0d62 | viewer | T5 | merged |

All wave 1 workers committed on the branches their tool-made worktrees had (`worktree-agent-*`), not the planned names; all are merged and removed. T2b was done by the coordinator on main. T6 and T7 were finished by the coordinator on main afterwards: the viewer check now covers tags, Continue, a preset start and the drawn preview, and it fails on its own instead of only printing.

## Verification map
| Criterion | Check |
|---|---|
| AC15, AC16 | `cargo test -p end-countdown` |
| AC17 | `scripts/countdown-check.ps1` |
| AC18 | human; tray screenshot as supporting evidence |
| AC19 | `cargo test -p end-time` |
| AC20 | `cargo test -p end-recorder away` |
| AC21 | `scripts/viewer-check.ps1`; remaining steps by hand |
| AC22 | `cargo test -p end-cli`; `scripts/mcp-check.ps1` |
| AC1 to AC14 (regression) | `pnpm verify`, `scripts/lifecycle-check.ps1` |

## Open questions
- None blocking. Whether Franziska's own activity recorder and focus timer should give way to
  Endroll's is the owner's call and not part of this milestone.
