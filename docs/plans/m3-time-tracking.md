---
status: done
updated: 2026-12-10
milestone: M3
---

# M3: time tracking and agent access

Implementation part only. Requirements and acceptance criteria: [../SPEC.md](../SPEC.md) (R20 to
R31, N6, N7, AC10 to AC14). Design: [../ARCHITECTURE.md](../ARCHITECTURE.md). Visual direction:
[../DESIGN.md](../DESIGN.md).

## Settled decisions
- One application, two stores, three executables (D5).
- MCP through the official Rust SDK (`rmcp`), stdio transport, in `ch-cli` only. The worker
  confirms the current version and API before writing code and records it here: `rmcp` 3.13.0
  (features `server`, `transport-io`; API read from the published crate source), with a
  hand-written `ServerHandler` over the tool registry instead of the macros.
- No chart library: bars and the day axis are plain CSS and SVG.
- No online tracker in this milestone (out of scope in SPEC).

## Frozen interfaces
These are committed before workers start. A worker that needs one changed reports it; it does not
change it.

### Settings (`ch-core::settings::Settings`, mirrored in `src/api.ts`)
| Field | Type | Default | Range | Meaning |
|---|---|---|---|---|
| `track_activity` | bool | true | | Record activity periods |
| `idle_after_s` | u32 | 180 | 30 to 3600 | No input for this long ends the open period at the last input |
| `activity_retention_days` | u32 | 0 | 0 to 36500 | Delete periods older than this; 0 keeps them. Entries, projects and rules are never deleted by retention |
| `agent_window_titles` | bool | false | | Agents may read window titles |

### Paths (`ch-core::paths`)
`time_db_path()` is `home_dir()/time.db`. `CLI_EXE` is `chronicle-cli.exe`.

### Control pipe (`ch-core::ipc`)
- `Request` adds `PauseScreenshots`, `ResumeScreenshots`, `PauseTracking`, `ResumeTracking`
  (wire names `pause_screenshots` and so on). `Pause` and `Resume` act on both.
- `Status` adds `screenshots_paused: bool`, `tracking_paused: bool` and `tracking: bool` (a period
  can currently be recorded: setting on, not paused, not suspended, database open). `paused` stays
  and means both are paused.
- `Counters` adds `spans: u64` (periods opened since start).

### Time record (`ch-time`)
Times are Unix milliseconds, UTC, `i64`. Structs that cross a process boundary derive `Serialize`
and `Deserialize`. Errors are one `ch_time::Error` enum (`Db`, `Io`, `Invalid(String)`,
`NotFound`), with `Display` messages a person can read.

```rust
pub const USER: &str = "user";            // owner of the person's own time
pub const EXCLUDED_APP: &str = "(excluded)"; // app of an unnamed period; app_name "Excluded", title ""

pub struct TimeDb { /* one rusqlite connection */ }
impl TimeDb {
    pub fn open(path: &Path) -> Result<Self>;   // create, upgrade by PRAGMA user_version, WAL, busy_timeout 5 s
    pub fn open_default() -> Result<Self>;      // ch_core::paths::time_db_path()
    pub fn open_read_only(path: &Path) -> Result<Self>; // fails if missing or older than this build's version

    // Activity periods (written by the recorder)
    pub fn span_open(&self, s: &NewSpan) -> Result<i64>;        // end_ts = start_ts
    pub fn span_touch(&self, id: i64, end_ts: i64) -> Result<()>; // end only moves forward
    pub fn spans_between(&self, from: i64, to: i64) -> Result<Vec<Span>>; // overlapping [from, to), by start; not clipped
    pub fn prune_spans(&self, before_ts: i64) -> Result<u64>;

    // Projects
    pub fn projects(&self, include_archived: bool) -> Result<Vec<Project>>;
    pub fn project_create(&self, name: &str, color: Option<&str>, now: i64) -> Result<Project>;
    pub fn project_update(&self, id: i64, patch: &ProjectPatch) -> Result<Project>;
    pub fn project_delete(&self, id: i64) -> Result<bool>;      // entries keep, project_id becomes NULL; its rules go

    // Entries and timers
    pub fn timer_start(&self, t: &NewTimer, now: i64) -> Result<Entry>;     // stops that owner's running entry at `now` first
    pub fn timer_stop(&self, owner: &str, now: i64) -> Result<Option<Entry>>;
    pub fn running(&self) -> Result<Vec<Entry>>;                 // at most one per owner
    pub fn entry_add(&self, e: &NewEntry, now: i64) -> Result<Entry>;
    pub fn entry_update(&self, id: i64, patch: &EntryPatch, now: i64) -> Result<Entry>;
    pub fn entry_delete(&self, id: i64) -> Result<bool>;
    pub fn entry(&self, id: i64) -> Result<Option<Entry>>;
    pub fn entries_between(&self, from: i64, to: i64, owner: &OwnerFilter) -> Result<Vec<Entry>>; // overlapping, running included

    // Rules
    pub fn rules(&self) -> Result<Vec<Rule>>;                    // priority order
    pub fn rule_create(&self, r: &NewRule) -> Result<Rule>;
    pub fn rule_update(&self, id: i64, patch: &RulePatch) -> Result<Rule>;
    pub fn rule_delete(&self, id: i64) -> Result<bool>;

    // Reports (periods and entries clipped to [from, to); running entries end at `now`)
    pub fn activity_summary(&self, from: i64, to: i64, by: ActivityGroup) -> Result<Vec<ActivityTotal>>;
    pub fn entry_summary(&self, from: i64, to: i64, owner: &OwnerFilter, now: i64) -> Result<Vec<EntryTotal>>;
    pub fn daily_totals(&self, from: i64, to: i64, now: i64) -> Result<Vec<DayTotal>>; // per local day
    pub fn suggest(&self, from: i64, to: i64, now: i64, opts: &SuggestOptions) -> Result<Vec<Suggestion>>;
}

pub fn match_rule<'a>(rules: &'a [Rule], app: &str, title: &str) -> Option<&'a Rule>; // first enabled match
pub fn redact(spans: Vec<Span>, titles: bool) -> Vec<Span>;       // titles emptied unless allowed; adjacent equal periods merged
pub fn local_day_range(day: u32) -> (i64, i64);                    // YYYYMMDD in local time to [start, end)
```

Data shapes:
- `Span { id, start_ts, end_ts, app, app_name, title }`; `NewSpan { start_ts, app, app_name, title }`.
  `app` is the executable file name in lower case, as in the screenshot archive.
- `Project { id, name, color, archived, created_ts }`: `name` unique ignoring case; `color` is
  `#rrggbb`, chosen from a fixed palette when not given.
- `Entry { id, start_ts, end_ts: Option<i64>, project_id: Option<i64>, description, owner,
  created_by, created_ts, updated_ts }`. `NewEntry` and `NewTimer` carry the same fields without
  ids and stamps (`NewTimer` has no times). `EntryPatch` can set start, end, description and can
  set or clear the project.
- `OwnerFilter`: `User`, `Agents` (everyone but the user), `Owner(String)`, `All`.
- `Rule { id, project_id, field: App | Title, pattern, priority, enabled }`: `pattern` matches as a
  case-insensitive substring of the executable name or display name (App) or the title (Title);
  lower `priority` first, then lower id.
- `ActivityGroup`: `App`, `Title` (application plus title), `Project` (by rules; unmatched time
  under no project). `ActivityTotal { key, label, app, project_id, ms }`, longest first.
- `EntryTotal { project_id, owner, ms, count }`. `DayTotal { day, active_ms, user_ms, agent_ms }`
  (`active_ms` from periods, the others from entries).
- `SuggestOptions { merge_gap_ms (default 5 min), min_ms (default 5 min), owner (default user) }`.
  `Suggestion { start_ts, end_ts, project_id, active_ms, apps: Vec<String> }`: runs of periods that
  rules give the same project, merged across gaps up to `merge_gap_ms`, minus time the owner's
  entries already cover, dropped when shorter than `min_ms`.

Invariants enforced in `ch-time`, not by callers: one running entry per owner; `end_ts >= start_ts`;
a project referenced by an entry or rule exists; owner and `created_by` are non-empty, trimmed, at
most 64 characters.

### Agent tools (`ch-cli`)
One registry, served by `chronicle-cli mcp` and by `chronicle-cli call <tool> [json]`;
`chronicle-cli tools` prints names, descriptions and input schemas. Agent name: `--agent <name>`,
else `CHRONICLE_AGENT`, else the MCP client's reported name, else `agent`.

| Tool | Purpose |
|---|---|
| `status` | Running timers, today's totals, whether the recorder is running and tracking |
| `timer_start`, `timer_stop` | For `owner`: `user` (default) or `self` (the agent's own work) |
| `entries_list`, `entry_add`, `entry_update`, `entry_delete` | Entries in a range; `created_by` is always the agent |
| `projects_list`, `project_create`, `project_update` | Projects (update covers rename, color, archive) |
| `rules_list`, `rule_create`, `rule_delete` | Rules |
| `activity_summary` | Time per application, window or rule project for a range |
| `activity_timeline` | Periods of a range in order, redacted |
| `report` | Entry totals per project and per day, user and agents apart |
| `suggest_entries` | Suggestions for a range |

Times in tool input are RFC 3339 strings or local `YYYY-MM-DD` / `YYYY-MM-DDTHH:MM`; ranges also
accept `today`, `yesterday`, `this_week`, `last_7_days`. Results give every time both as
`*_ts` (milliseconds) and as a local RFC 3339 string, and durations as milliseconds plus a
readable form. Names over ids: tools accept a project by name and return project names.

## Amendments from the design review
Binding; where they differ from the text above, these apply. Review by the architecture critic,
2026-12-10; every finding was accepted except where noted.

Time record (`ch-time`):
- **Several processes write this database.** Every read-then-write (timer start and stop, entry
  changes, project deletion, schema creation and upgrade) runs in a `BEGIN IMMEDIATE` transaction.
  The schema has `UNIQUE INDEX ... ON entries(owner) WHERE end_ts IS NULL`, so a second running
  entry cannot exist whatever the callers do. The upgrade re-reads `user_version` inside its
  transaction. `open` refuses a database newer than the build (`Error::Invalid`). AC11 includes a
  test with two connections racing `timer_start`, and two racing `open` on a new file.
- `open_read_only` is dropped.
- `NewTimer` has `start_ts: Option<i64>` ("I started at 9:00"; default `now`). `timer_start` and
  `timer_stop` end the previous entry at `max(now, its start)`.
- `entry_add` requires an end; a running entry is created only by `timer_start`. `EntryPatch`
  cannot clear an end (a stopped entry is restarted with `timer_start`); it can set the end of a
  running entry, which stops it.
- Entries of one owner may overlap. Sums per project count each entry in full;
  `DayTotal.user_ms` and `agent_ms` count the union of covered time per owner, so a day never
  exceeds 24 hours.
- `entry_summary_by_day(from, to, owner, now) -> Vec<DayProjectTotal { day, project_id, owner, ms }>`
  for week and month reports.
- `redact(spans, titles: bool, excluded: &[String])`: also turns periods of applications that are
  excluded now into unnamed periods, so adding an exclusion hides earlier periods from agents.
  `redact_totals(totals, titles, excluded)` does the same for `ActivityTotal` (with titles off, a
  `Title` grouping collapses to applications).
- `prune_spans` is called by the recorder when the tracker starts and when a period opens on a new
  local day.

Recorder (T4):
- Flags are split: screenshots paused, tracking paused, suspended. The hooks stay installed while
  either screenshots or tracking is running. The hook callbacks send to the tracker's channel
  directly as well as to the capture channel (two sends, no I/O), so tracking does not depend on
  the capture thread. The hook-liveness check keeps running while screenshots are paused.
- **Titles are read after the change, not before it.** The capture thread already reads the
  foreground window 400 to 600 ms after a click, key or window change, also for duplicate screens;
  it forwards that reading to the tracker as an observation. The tracker reads the foreground
  itself only for a foreground-change event and, while screenshots are paused or excluded,
  on input (at most once per second, after a short delay taken from the click delay setting).
- A period is inserted once it has lasted 2 s, so cycling through windows leaves no rows.
- Lock, sleep and pause end the open period at that moment, or at the idle deadline if that came
  first. A foreground change while idle opens nothing; the first input after idle reads the
  foreground again. A reload that changes the exclusion list or `track_activity` closes the open
  period and starts over.
- A time database that cannot be opened (or is newer than the build) is retried on reload and on
  every activation, not only at start.
- Tray: Pause and Resume act on both; the tooltip says what is paused when only one is.
- AC10 covers all of the above cases.

Agent tools (T5):
- Settings are read on every tool call. With `agent_window_titles` off: `activity_timeline` and
  `activity_summary` carry no titles, grouping by window is answered by application with a note,
  title rules are not listed and cannot be created (an agent could otherwise probe titles through
  a rule). `status` never includes the archive location.
- `owner: self` needs an explicit agent name (`--agent`, `CHRONICLE_AGENT` or the tool's `agent`
  argument); the MCP client's reported name is used for `created_by` only. Two sessions of one
  client would otherwise stop each other's timers. Tool descriptions steer agents to log their own
  finished work with `entry_add`.
- Listing tools take `limit` (default 200, most recent first when cut) and a default range of
  today; `activity_timeline` takes `min_ms` (default 60 s) to leave out short periods.

Left as they are, for the user to change later: activity periods (with their titles) are kept
until the user sets a retention; agents may edit and delete the user's entries; redaction is a
courtesy boundary for tool results, not protection against an agent with shell access to the files.

## Tasks
`needs` lists task ids that must finish first; `[P]` tasks run in parallel in their own worktree.
- [x] T0 Rename to Chronicle - needs: -; owner: coordinator; done when: no old name in code, scripts and configuration, `pnpm verify` passes
- [x] T1 Foundations - needs: T0; owner: coordinator; the frozen settings, paths and pipe types above with placeholder handling in the recorder, empty `crates/time` and `crates/cli` in the workspace, DESIGN.md for the glass direction; verify: `pnpm verify`
- [x] T2 [P] Time record - needs: T1; owns: `crates/time/**`; done when: AC11; verify: `cargo test -p ch-time`, clippy and fmt for the crate
- [x] T3 [P] Glass theme and application shell - needs: T1; owns: `src/**`, `index.html`; done when: the existing screens use the DESIGN.md tokens, a navigation switches between Time, Screenshots, Reports and Projects (the three new ones as empty states), nothing of AC7's covered behavior is lost; verify: `pnpm typecheck`, `pnpm test`, the browser preview (`pnpm dev`) looked at in both the dense and the narrow layout
- [x] T4 [P] Activity tracker in the recorder - needs: T2; owns: `crates/recorder/**`, `crates/core/src/ipc.rs`; done when: AC10, the pause variants work, `Status` is truthful; verify: `cargo test -p ch-recorder`, `cargo test -p ch-core`, clippy, a run of the debug recorder against a temporary home that leaves periods in `time.db`
- [x] T5 [P] Agent access - needs: T2; owns: `crates/cli/**`; done when: AC12 except the release-build script; verify: `cargo test -p ch-cli`, clippy
- [x] T6 [P] Time, Reports and Projects in the viewer - needs: T2, T3; owns: `src/**`, `src-tauri/**`; done when: R29 and the new settings of R15 work against the backend and in the browser preview with sample data, separate pause controls; verify: `pnpm typecheck`, `pnpm test`, `cargo clippy -p chronicle-viewer`, `pnpm tauri build --no-bundle`
- [x] T7 Release checks and scripts - needs: T4, T5, T6; owner: coordinator; `build:all` builds three executables; `scripts/tracking-check.ps1`, `scripts/mcp-check.ps1`, Time and Reports steps in `scripts/viewer-check.ps1`; done when: AC12, AC13 and the scripted part of AC14 pass on the release build
- [x] T8 Documents and workspace index - needs: T7; owner: coordinator; README, AGENTS.md, HANDOFF, history record, `PROJECTS.md`, root shortcut

## Checkpoints
- C1 after T1: base for wave 1. C2 after T2 and T3 are merged: base for wave 2. C3 after T4 to T6
  are merged and `pnpm verify` passes. C4 after T7: acceptance criteria ticked in SPEC.md.

## Parallelism and ownership
Two waves. Wave 1 (T2, T3) shares nothing: a Rust crate and the frontend. Wave 2 (T4, T5, T6)
starts only when the time record exists, because all three build on its real code; their paths are
disjoint (`crates/recorder` plus `ipc.rs`, `crates/cli`, `src` plus `src-tauri`). `Cargo.toml` at
the root, `Cargo.lock`, `package.json`, `pnpm-lock.yaml`, `crates/core` (except `ipc.rs` for T4),
`scripts/` and every document belong to the coordinator; a worker that needs a dependency adds it
to its own crate's `Cargo.toml` and lets `Cargo.lock` change, and the coordinator regenerates the
lock file on a conflict. A worker that needs a new frontend package reports it instead of adding it.

| Dispatch | Base commit | Worker | Tasks | Branch |
|---|---|---|---|---|
| wave 1 | 7d375af | shell | T3 | `feat/m3-shell` (merged ef18209) |
| wave 1 | 5cc003b (after the review amendments) | time | T2 | `feat/m3-time` (merged 36e8c8f) |
| wave 2 | 36e8c8f | tracker | T4 | `feat/m3-tracker` |
| wave 2 | 36e8c8f | cli | T5 | `feat/m3-cli` |
| wave 2 | 36e8c8f | views | T6 | `feat/m3-views` |

Worktrees are created by hand under `.claude/worktrees/` (the workspace root is not a repository,
so the agent tool's own isolation is unavailable). The time record's API as merged is the code in
`crates/time/src/`; it added `ActivityTotal.app_name`, `match_activity` (rules against executable
and display name) and `redact_suggestions` to the list above.

## Verification map
| Criterion | Check |
|---|---|
| AC10 | `cargo test -p ch-recorder tracker` |
| AC11 | `cargo test -p ch-time` |
| AC12 | `cargo test -p ch-cli`; `scripts/mcp-check.ps1` |
| AC13 | `scripts/tracking-check.ps1` |
| AC14 | `scripts/viewer-check.ps1`; remaining steps by hand |
| AC1 to AC6 (regression) | `pnpm verify`, `scripts/lifecycle-check.ps1` |

## Open questions
- None.
