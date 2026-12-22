---
status: active
milestone: M5
updated: 2026-12-22
---

# M5: instructions, undo, models and Franziska

Covers S9-S13, R44-R56, N9 and AC23-AC33 of [../SPEC.md](../SPEC.md), with the in-place refinements
of R2, R15, R23, R26-R28 and R31. Cross-application design:
`C:\Dev\Agentic\Reports\agent-backbone.md`. Shared code: the `agent-kit` library
(`C:\Dev\Agentic\Libraries\agent-kit`, contract in its `docs/INTERFACES.md`, version 0.1.3 with the
Cargo features `models`, `history`, `connect` and the origin `Agent`). The pattern was built first in Engram
(`Apps/engram/docs/plans/m4-assistant.md`).

## Context
Verified in the code on 2026-12-22 unless marked.
- Three programs open `time.db` directly through `end_time::TimeDb`: the recorder (tray timer,
  time away, activity periods), the viewer and the command-line program. There is no single
  process that sees every write, so a journal above `TimeDb` would miss the tray and the CLI.
- `TimeDb` methods take no caller context. `created_by` is a string on entries only.
- Rules are applied when reading (`match_activity`, called from `time_commands.rs`, `reports.rs`,
  `suggest.rs` and the CLI). Nothing stores a one-off assignment, and a new rule re-sorts all past
  activity.
- `MIGRATIONS` in `crates/time/src/db.rs` is append-only at version 2; `SCHEMA_VERSION` is its
  length and tests assert it. All three programs must be rebuilt together after a new step, since
  an older build refuses a newer file.
- The viewer's logic sits in `#[tauri::command]` functions (`lib.rs`, `time_commands.rs`,
  `countdown_commands.rs`) with private state. The window is declared in `tauri.conf.json`, so a
  WebView exists whenever the process runs.
- `Settings::load_from` falls back to defaults on a parse error; `save_to` is already atomic.
- `ReportsView.tsx` sums range totals itself (`sum`, `reduce`).
- The workspace has one `Cargo.lock`. The CLI asks for `rmcp` 3.13 and the library for 3.16; both
  resolve to one 3.16 or newer. `rusqlite` is 0.37 with `bundled`, inside the library's range.
- `agent-kit` history is synchronous and needs only `rusqlite` and `similar`. Its `Journal` uses
  one connection, rollback journal mode and a 5 s busy timeout, so several processes can share one
  file. `Origin` gains `Agent` (stored as
  "agent", the agent's name leads the label) in 0.1.3, added by the coordinator before A1 starts.
- Countdown definitions live in the recorder (`countdowns.json`) and are changed by the tray, the
  pipe and the CLI.
- History: [2026-12-15-endroll-countdowns-and-tracker-features](../history/records/2026-12-15-endroll-countdowns-and-tracker-features.md)
  is superseded in one line (no interface for Franziska) by
  [2026-12-22-franziska-full-access](../history/records/2026-12-22-franziska-full-access.md).
  [2026-12-10-process-architecture](../history/records/2026-12-10-process-architecture.md) stays:
  the recorder remains a plain Win32 process.

## Settled decisions
Owner decisions are in the four owner records of 2026-12-22; the rest are the agent's and are in
the three agent records of the same day.
- The viewer program hosts everything new. Rejected: the recorder (N1, no UI, no async runtime) and
  a fourth program (one more thing to keep running).
- The journal sits below `TimeDb`, in `history.db` beside `time.db`, using `agent-kit` with only
  the `history` feature. Rejected: recording in the viewer's engine only (misses tray and CLI
  writes), and SQLite triggers (no actor, no request, no shared undo code).
- Method signatures of `TimeDb` stay. Each program names its actor once after opening
  (`set_actor`), and a scope groups writes into a request (`in_request`). Rejected: a context
  argument on every method, which touches every caller for no gain.
- A write whose change cannot be recorded fails. Rejected: writing anyway, which breaks "every
  change".
- Migration 3 adds `assignments` and a start time and a source on rules. Rejected: writing one-off
  sortings as rules (they would re-sort the past and pile up).
- One sorter decides the project of a period (`end_time::Sorter`): assignment first, then the
  first enabled rule whose start time is not after the period's start. Every caller uses it.
- Requests, questions, reviews and Sort activity's memory are saved in `state.db` beside `time.db`,
  written by the viewer program only.
- Tasks: `endroll.assistant` (starts at Standard; needs tools) and `endroll.sort_activity` (starts
  at Quick; needs a fixed form, no tools).
- Totals: tools that count return the figures from `end-time`; the request result carries them as
  `figures` and the UI renders them. The model's words are shown beside them, never instead.
- Destructive guard in the engine, not in the prompt (R49).
- One setting `ai_window_titles` (default off) gates titles for Endroll's AI and Sort activity.
  This follows the cross-application plan ("off until you turn it on") over the coordinator's
  shorter note that the AI may see titles.
- With `ENDROLL_HOME` set and `AGENTIC_SHARED_DIR` not set, the shared folder is
  `<ENDROLL_HOME>\shared` and the registered name is `endroll.dev`, so scripts and dev runs never
  touch real presets, keys or the real registration.

## Design
| Component | Responsibility | Location |
|---|---|---|
| `agent-kit` | Copied library: models, history, connect; web Models page | `crates/agent-kit/` (workspace member), `src/agent-kit/models/` |
| `end_time::changes` | The journal seam: actor, request scope, `record` and `retract` around each write, row snapshots as JSON, `TimeApplier` (current, apply, field merge) | `crates/time/src/changes.rs` |
| `end_time::assignments`, `Sorter` | Assignments table and the one place that decides a period's project | `crates/time/src/{assignments,sorter}.rs` |
| `engine` | State (time record, archive, settings, journal, models, requests, pipe client) and every operation; emits `data-changed`, `settings-changed`, `requests-changed`, `history-changed` | `src-tauri/src/engine/` (one file per area) |
| `requests` | Saved queue, one at a time, states, questions, approvals, follow-ups, resume | `src-tauri/src/requests/` |
| `ai::model` | Seam to `agent-kit` models; scripted model for tests | `src-tauri/src/ai/model.rs` |
| `ai::assistant` | Prompt, tools over `engine`, the run loop for one request | `src-tauri/src/ai/assistant.rs` |
| `ai::sort` | Sort activity: groups, fixed form, apply, saved review, rule after repetition, memory of what was undone | `src-tauri/src/ai/sort.rs` |
| `link` | The nine functions over `engine`; registration; `--background`; idle exit | `src-tauri/src/link.rs`, `src-tauri/src/link/*.rs` |
| `commands` | Thin Tauri commands, one file per area | `src-tauri/src/commands/*.rs` |
| UI | Instruction box and requests, sort review, History view, Models page | `src/{assistant,review,history,models}/`, each with its own `api.ts` |

Dependencies: `commands`, `link`, `ai::*` -> `engine` -> `requests`, `ai::model`, `end-time`,
`end-core`; `end-time` -> `agent-kit` (feature `history` only); `src-tauri` -> `agent-kit` (all
features). `end-recorder` and `end-cli` reach the journal only through `end-time`. Only
`commands`, `lib.rs` and the event callback touch Tauri.

### The journal seam in `end-time`
- `TimeDb::open(path)` also opens `history.db` in the same folder. `set_actor(Actor { origin, name })`
  is called once: viewer `User/"viewer"`, tray `User/"tray"`, CLI origin `Agent` with the
  agent's name leading the label (`Franziska` when the name is `franziska`), Assistant
  `AppAi`, the connection `Franziska`.
- `in_request(text, |db| ...)` begins a journal request and attaches every change inside; the
  viewer's requests pass their own id with `with_request(id, ...)`. A write outside any scope with
  more than one effect opens its own request.
- Each write computes before and after inside its `BEGIN IMMEDIATE` transaction, records, then
  commits; a failed commit retracts. Activity periods (`span_*`, `prune_spans`) are not recorded.
- Targets: `entry/<id>`, `project/<id>`, `tag/<id>`, `rule/<id>`, `assignment/<id>`, each a JSON
  object merged by field (`Merge::Fields`); entries hold project and tag ids. In the viewer also
  `setting/<key>` and `countdown/<id>`.
- Order inside a multi-row request: dependants first, the deleted parent last, so undo (newest
  first) recreates the parent before the rows that point at it. Deleted rows come back with their
  old id.
- `TimeApplier` reads and writes rows without recording. Undo runs in the viewer program, which
  holds its write lock for the whole call and combines `TimeApplier` with appliers for settings
  (file) and countdowns (control pipe; needs the recorder running, otherwise the undo says so).

### Sorting (migration 3)
`assignments(id, start_ts, end_ts, app, title, project_id, source, created_ts)`; `title` null means
any title, otherwise a text the title must contain, ignoring case. `rules` gain `from_ts` (null
means always) and `source`. A period belongs to an assignment when its start lies in the range and
the application matches. Reports, suggestions, the viewer and the CLI ask the `Sorter`.

### Assistant tools
All call `engine`; none holds SQL. Reading: `overview` (a day or range: entries, activity groups,
totals), `report`, `entries`, `projects`, `tags`, `rules`, `assignments`, `problems` (overlaps,
gaps inside a working stretch, entries without a project, entries running too long; computed by
the application), `suggestions`. Changing: `timer_start`, `timer_stop`, `entry_add`,
`entry_update`, `entry_delete`, `project_*`, `tag_*`, `rule_create` (with `from`: now, a date or
always), `rule_update`, `rule_delete`, `assign_activity`, `suggestion_accept`, `sort_activity`,
`ask_user`. Titles appear in results only while `ai_window_titles` is on; excluded periods are
always unnamed (`end_time::redact`).

### Franziska's functions
`read` kinds: `status`, `entries`, `projects`, `tags`, `rules`, `assignments`, `activity`,
`activity_summary`, `report`, `daily_totals`, `suggestions`, `countdowns`, `screenshots` (time,
application, title, trigger and the local path of the image file; nothing is uploaded), `settings`, `requests`, `history`. `workflow`:
`sort_activity {from, to}`. `action`: the changing operations above plus `entry_continue`,
countdown control, recorder pause and resume, `export_csv`, `import_csv`, `resolve_away`,
`delete_screenshot` (always `needs_approval`). `open`: a day, an entry, a screenshot, a review, a
setting, the history, a request. `settings`: every key of `settings.json` and each task's preset;
`excluded_apps` is readable like any other; `set` is refused for `excluded_apps`, `agent_window_titles`
and `ai_window_titles`.

### Viewer lifecycle
The window is created in code, not in `tauri.conf.json`. A normal start creates it. `--background`
creates none; `open` or a second normal start creates it. Closing destroys it (no WebView2). The
process then ends unless a request is working or it was started with `--background`; in those
cases it ends after ten idle minutes. The registration is cleared on exit.

## Affected files
| Path | Change |
|---|---|
| `Cargo.toml`, `Cargo.lock` | member `crates/agent-kit`; workspace dependency |
| `crates/agent-kit/**`, `src/agent-kit/models/**` | library copy (project-sync, never edited here) |
| `crates/time/src/db.rs` | migration 3; open `history.db` |
| `crates/time/src/{changes,assignments,sorter}.rs` | new |
| `crates/time/src/{entries,projects,tags,rules,csv,reports,suggest,model,lib}.rs` | record changes; use the sorter; range totals |
| `crates/core/src/{paths,settings}.rs` | `history_db_path`, `state_db_path`; `ai_window_titles`; a broken settings file is an error when saving over it |
| `crates/recorder/src/{timer,ipc_server,tray,countdown,shared}.rs` | actor; countdown definition changes recorded |
| `crates/cli/src/tools.rs`, `tools/*.rs` | actor from the agent name; sorter |
| `src-tauri/src/**`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` | engine, commands, requests, ai, link, lifecycle |
| `src/{assistant,review,history,models}/**`, `src/App.tsx`, `src/TopBar.tsx`, `src/SettingsDialog.tsx`, `src/time/ReportsView.tsx` | new views and their entry points |
| `scripts/lifecycle-check.ps1`, `scripts/viewer-check.ps1` | background start; new views |

## Tasks
- [x] A0 Library, migration 3 and the sorter - needs: agent-kit 0.1.3; owns: `Cargo.toml`, `Cargo.lock`, `crates/agent-kit/**`, `src/agent-kit/**`, `crates/time/Cargo.toml`, `crates/time/src/{db,model,lib,rules,assignments,sorter,reports,suggest}.rs`, the `match_activity` call sites in `src-tauri/src/time_commands.rs` and `crates/cli/src/tools/activity.rs`; done when: the library is a workspace member, `end-time` takes it with `history` only, AC23 holds, range totals come from `reports.rs`, behaviour is otherwise unchanged; verify: `cargo test -p end-time sorter_`, `cargo test -p end-time upgrade`, `pnpm verify`
- [x] A1 [P] Journal below the time record - needs: A0; owns: `crates/time/src/{changes,entries,projects,tags,csv}.rs`, the write methods in `rules.rs` and `assignments.rs`, the open path in `db.rs`, `crates/core/src/paths.rs`, `crates/recorder/src/{timer,ipc_server}.rs`, `crates/cli/src/tools.rs`; done when: the time record parts of AC24 hold and `TimeApplier` passes them; verify: `cargo test -p end-time history_`, `cargo test -p end-cli history_`, `cargo test -p end-recorder history_`, `cargo tree -p end-recorder` (N9), `pnpm verify`
- [x] A2 [P] Viewer engine and background start - needs: A0; owns: `src-tauri/**` except `crates`, `src/api.ts`, `src/time/api.ts`, `scripts/lifecycle-check.ps1`; done when: commands are thin files under `commands/`, every operation is an `engine` method that emits its event, the window is created in code, `--background` starts without a window, close and idle exit behave as designed, the app registers and serves `describe` only, the lifecycle part of AC31 holds, `pnpm verify` passes with unchanged behaviour; verify: `pnpm verify`, `scripts/lifecycle-check.ps1` on the release build
- [x] B1 [P] Models - needs: A2; owns: `src-tauri/src/ai/model.rs`, `src-tauri/src/commands/models.rs`, `src/models/**`, `src/SettingsDialog.tsx`, `crates/core/src/settings.rs`; done when: AC26; the Models page is in the settings with the `--ak-*` variables mapped; `ai_window_titles` exists with its sentence about where titles go and is asked once at first setup; verify: `cargo test -p endroll-viewer models_`, `pnpm verify`
- [x] B2 [P] History in the viewer - needs: A1, A2; owns: `src-tauri/src/engine/{history,settings}.rs`, `src-tauri/src/commands/history.rs`, `src/history/**`; done when: AC25 for settings and erase; the History view lists changes and requests with who made them and undoes one change, several or a request, showing conflicts; every change made in the viewer shows an Undo notice; verify: `cargo test -p endroll-viewer history_`, `pnpm verify`
- [x] B3 [P] Countdown definitions in the history - needs: A1; owns: `crates/recorder/src/{countdown,shared,tray}.rs`, `crates/cli/src/tools/countdown.rs`, `src-tauri/src/engine/countdowns.rs`; done when: adding, editing and removing a countdown from the tray, the pipe and the CLI is recorded with its actor, and the viewer's applier undoes it through the pipe; starting and pausing are not recorded; N8 tests still pass; verify: `cargo test -p end-recorder countdown`, `cargo test -p endroll-viewer history_countdown`
- [x] B4 [P] Totals from the counting code in the views - needs: A0, A2; owns: `src/time/ReportsView.tsx`, `src/time/logic.ts`, `src-tauri/src/engine/reports.rs`, `src-tauri/src/commands/reports.rs`; done when: no view adds up durations itself and the Reports view shows the range totals of `reports.rs`; verify: `pnpm test`, `cargo test -p endroll-viewer reports_`
- [x] C1 Requests and Assistant (own requests queue, modelled on Engram's `src-tauri/src/requests/`, no shared code yet) - needs: B1, B2; owns: `src-tauri/src/requests/**`, `src-tauri/src/ai/assistant.rs`, `src-tauri/src/engine/guard.rs`, `src-tauri/src/commands/requests.rs`, `src/assistant/**`; done when: AC27, AC28; the instruction box shows waiting, working, question, approval, result with figures, and Undo per change and per request; verify: `cargo test -p endroll-viewer assistant_`, `cargo test -p endroll-viewer requests_`, `pnpm verify`
- [x] D1 [P] Sort activity - needs: C1; owns: `src-tauri/src/ai/sort.rs`, `src-tauri/src/commands/sort.rs`, `src/review/**`; done when: AC29; the review lists unsure groups with their time and a project picker; the catch-up run at start is queued as a request; verify: `cargo test -p endroll-viewer sort_`, `pnpm verify`
- [x] D2 [P] Connection for Franziska - needs: C1; owns: `src-tauri/src/link.rs`; done when: AC30; verify: `cargo test -p endroll-viewer connect_`, `pnpm verify`
- [ ] E1 Live walk, release build and documents - needs: D1, D2, B3, B4; owns: `docs/**`, `AGENTS.md`, `scripts/viewer-check.ps1`, the root `.lnk`; done when: AC32 observed, AC33 with Franziska, `pnpm build:all` run and the shortcut refreshed, [ARCHITECTURE.md](../ARCHITECTURE.md) and [HANDOFF.md](../HANDOFF.md) brought up to date in one pass; verify: runtime walks, `pnpm verify`, `scripts/*-check.ps1`

## Parallelism and ownership
| Wave | Tasks | Notes |
|---|---|---|
| 1 | A0 | Alone. Freezes the schema, the sorter and the lockfile |
| 2 | A1, A2 | A1 stays out of `src-tauri`; A2 owns `src-tauri/Cargo.toml` and the lockfile in this wave |
| 3 | B1, B2, B3, B4 | B1 is the only one in `crates/core/src/settings.rs` and `SettingsDialog.tsx` |
| 4 | C1 | Alone |
| 5 | D1, D2 | |
| 6 | E1 | Coordinator |

From wave 3 on the coordinator owns the shared files: `Cargo.toml`, `Cargo.lock`,
`src-tauri/Cargo.toml`, `package.json`, `pnpm-lock.yaml`, `src-tauri/src/lib.rs` (command
registration), `src-tauri/src/engine/mod.rs`, `src/App.tsx`, `src/TopBar.tsx`, `src/api.ts`,
`src/styles.css`, `crates/time/src/db.rs` (no further migration is planned) and `docs/**`. A worker
puts commands in its own `commands/<area>.rs`, UI calls in its own `api.ts`, styles in its own
folder, and reports the lines it needs in a shared file. Interfaces frozen before a wave starts:
after A0 the `Sorter` and the schema; after wave 2 the `changes` API of `end-time` and the `engine`
method list; after C1 the request states and the review table. Dispatches are recorded below.

## Integration order and checkpoints
Merge in task order inside a wave; `pnpm verify` must pass on main after each wave. After wave 2
all three programs are rebuilt together (`pnpm build:all`) before any is run on real data, because
of the schema step. The release build and the shortcut refresh happen once, at E1.

## Verification
AC23 to AC30 by the named `cargo test` filters with a scripted model and temporary home and shared
folders. AC31 by `scripts/lifecycle-check.ps1` on the release build and `cargo tree`. AC32 and
AC33 by runtime walks with a live model on the Claude provider (subscription). OpenRouter and
Ollama are covered by the library's tests against stand-in servers only: no key is available to
agents and Ollama is not installed. Existing checks stay: `idle-check.ps1` for N1 with the journal
in the recorder.

## Open questions and risks
Open questions:
- None. Settled by the coordinator on 2026-12-22: other agents on the command line are recorded
  with the library's origin `Agent` (0.1.3); C1 writes Endroll's own requests queue, reading
  Engram's `src-tauri/src/requests/` as the pattern, and shares no code with it yet.

Open risks, none accepted by the owner, none yet told to the owner unless noted:
- Franziska's requests need the viewer program running in the background; it holds no WebView
  then, but it is one more process, and it ends itself after ten idle minutes.
- Sort activity "after each day" happens only at the next start of the viewer program.
- A damaged or locked `history.db` blocks edits, tray timer included, because an unrecorded write
  is refused. The busy wait is 5 s.
- A crash between recording and committing leaves a history row for a change that never happened;
  undoing it does nothing, but it is listed.
- All three programs must be rebuilt together for migration 3; an old recorder left running
  refuses the upgraded file and stops tracking until restarted.
- Window titles are text from strangers (a page title can hold an instruction). With titles
  allowed, a title could cause a wrong assignment or edit without a question; it shows in the
  history and can be undone. Told to the owner in general terms for all applications on
  2026-12-22 ("a malicious email could occasionally cause a wrong edit").
- With titles allowed and a preset on Claude or OpenRouter, titles (document names, mail subjects)
  leave the computer. The switch says so; nothing blocks it.
- Any program running as this Windows user can read the connection token from the registration
  file (the library's stated risk).
- What Franziska reads (window titles, screenshot images by path, the excluded applications
  list) goes to her own model, and she reads titles whatever `ai_window_titles` and
  `agent_window_titles` say; those two switches do not limit her.
- Undo of a countdown definition needs the recorder running.
- The recorder gained `agent-kit` history (`rusqlite` it already had, plus `similar`). Measured
  at E1 (2026-12-22) against the build before M5: no difference, idle or capturing.
- The rule after three days of the same sorting is the application's rule of thumb; a wrong rule
  sorts later activity until it is undone.

## Dispatches
The tasks A0 to D2 were built and merged on 2026-12-22 (git history). E1 ran the same day: AC23 to
AC31 are ticked in SPEC; AC32 and AC33 stay open ([../PLAN.md](../PLAN.md), "Waiting: M5").
