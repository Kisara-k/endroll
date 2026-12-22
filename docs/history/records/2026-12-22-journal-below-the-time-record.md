---
id: 2026-12-22-journal-below-the-time-record
title: The change journal sits below TimeDb; migration 3 adds assignments and rule start times
date: 2026-12-22
kind: decision
summary: end-time records every write into history.db with agent-kit's history feature only; time.db version 3 adds explicit assignments and a start time on rules.
tags: [history, undo, time-tracking, schema]
decided-by: agent
related: [2026-12-22-track-and-undo, 2026-12-10-time-tracking-in-one-app]
---

# The change journal sits below TimeDb; migration 3 adds assignments and rule start times

## Context
The viewer, the tray and the command-line program all write `time.db` directly through
`end_time::TimeDb`; no process sees every write. Rules were applied when reading, so a one-off
sorting had nowhere to be stored and a new rule re-sorted all past activity, which made "from now
on" impossible to express.

## Decision
The agent chose:
- The journal is opened by `TimeDb` itself, as `history.db` beside `time.db`, using the shared
  library with only its `history` feature, so every program records without network code. Method
  signatures stay; a program names its actor once and scopes group writes into a request. A write
  that cannot be recorded fails. Undo runs in the viewer program.
- A change with several effects is one request, with the parent row recorded last so undo
  recreates it first.
- Migration 3: a table of assignments (time range, application, optional title text, project,
  who made it) that decide before rules, and on rules an optional start time and who made it. One
  sorter is the only place that decides a period's project.

## Alternatives considered
- Recording in the viewer only: misses the tray and the command-line program.
- SQLite triggers: no actor, no request, and undo code of our own instead of the shared one.
- One-off sortings as rules: they would re-sort the past and accumulate.
- A context argument on every `TimeDb` method: every caller changes for no gain.

## Evidence
Verified in code 2026-12-22: `MIGRATIONS` has two steps; `match_activity` is called from
`reports.rs`, `suggest.rs`, `src-tauri/src/time_commands.rs` and `crates/cli/src/tools/activity.rs`;
`agent-kit` 0.1.2 `history` needs `rusqlite` and `similar` only and its journal uses a 5 s busy
timeout.

## Consequences
SPEC R46, R48, R23 refined, AC23, AC24. Open risks, not accepted by the owner: all three programs
must be rebuilt together; a damaged or locked `history.db` blocks edits, tray timer included; a
crash between recording and committing leaves a listed change that never happened; the recorder's
working set with the journal is unmeasured. Other agents on the command line are recorded with
the library's origin `Agent`, added in 0.1.3.
