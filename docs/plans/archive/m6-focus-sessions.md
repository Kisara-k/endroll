---
status: done
milestone: M6
updated: 2026-12-27
---

# M6: focus sessions and schedules

Covers S14, R58 to R65, the prompt window of R79, N10 and AC35 to AC39 of [../SPEC.md](../../SPEC.md). It
also holds the design the later milestones share. Why: [../directions/focus-sessions.md](../../directions/focus-sessions.md).

## Context
Verified in the code on 2026-12-27 (`6b5d160`).
- Countdowns are the model for state owned by the recorder: `Request::Countdown` in
  `crates/core/src/ipc.rs`, host in `crates/recorder/src/countdown.rs`, `engine/countdowns.rs`, `link`,
  `crates/cli/src/tools/countdown.rs`. They are kept in `countdowns.json`, not in `time.db`.
- The pipe server answers one request at a time and refuses more than 4096 bytes; twenty goals do not
  fit.
- The tray's main thread has the only window and message loop. Its menu opens `time.db` for the moment.
- `cut_running` ends the user's entry at the last input and starts a like one (time away).
- `MIGRATIONS` is append-only and positional; an older program refuses a newer file, so recorder,
  viewer and command-line program are always built together.
- The list of command-line tools (23) is pinned in `crates/cli/src/tools.rs`, `crates/cli/tests/cli.rs`
  and `scripts/mcp-probe.mjs`. The owner-only settings are listed twice (`engine/settings.rs`,
  `link/settings.rs`).
- On Windows a timed wait does not count sleep (documented since Windows 8), so waiting for a wall-clock
  moment needs a new look after resume.

## Settled decisions
All are the agent's unless marked. Lasting ones: [record](../../history/records/2026-12-27-focus-suite-scope.md).
- **The recorder owns the session; the record is in `time.db`.** Every change goes over the pipe, also
  from agents. Reading goes to the database directly. Rejected: a file as for countdowns (reports,
  agents and entries need the rows), and the viewer as owner (must run closed).
- **One new thread, "focus"**, with a pure state machine and a fake clock in tests, like the tracker. It
  later carries blocking, breaks and limits. Rejected: the tray thread (a menu or the database would
  delay blocks) and the tracker thread (it stops when tracking is off).
- **A session is no countdown.** Its end moves with breaks and time given, and it has a record.
  Rejected: a countdown with extras. The tray icon draws it with the same renderer.
- **Times are wall-clock milliseconds.** The state machine gets `now` and is told of resume, unlock and a
  clock change with its size, by which it moves the end. Rejected: the monotonic clock of the
  countdowns: agents and schedules need wall time.
- **One database transaction per transition**: session, its entry and the schedule day change together or
  not at all, in one function of `end-time`. An entry is stopped only when it names this session.
- **Windows' own time of the last input** (`GetLastInputInfo`) is asked once when something is due: the start
  of a schedule, the 15 minutes of an open session. The tracker reports absence only on return, and
  nothing at all when it is off. It also counts pointer movement, which is right here.
- **Completed at the end, then "continue" as a new session** that begins at the old end. Rejected:
  keeping the old one open until answered; agents would not know whether it finished.
- **Growing numbers instead of times for "what is new"**: `finish_no` on sessions, `change_no` on to-dos
  (M10), from a stored counter inside the write transaction. Times can repeat; "highest plus one"
  repeats after a deletion.
- **Running sessions are not in the change history; later edits and deletions are.** An undo of
  "paused at 10:14" means nothing.
- **Schedules are kept as local wall time**; the next start is computed again after each wake. No wake-up
  of the computer and no Windows Task Scheduler: that would need the recorder to be off to be useful.
- **Prompts are one own small window** in the recorder. Rejected: a Windows notification with buttons
  (needs registration of the program and a COM server, may be hidden by Do not disturb), a system
  dialog (takes the keyboard), the viewer (may be closed, slow to start).
- **No compatibility code** beyond the append-only database steps, which keep the owner's record.

## Design

### Components
| Component | Responsibility | Location |
|---|---|---|
| `end_time::focus` | Sessions, goals, events, schedules: rows, rules of the record, summary | `crates/time/src/focus.rs`, `schedules.rs` |
| `focus::Machine` | Pure: state, events in, commands out, next wake-up. No Win32, no database | `crates/recorder/src/focus/machine.rs` |
| `focus::plan` | Pure: next occurrence of a schedule, missed or due | `crates/recorder/src/focus/plan.rs` |
| `focus` thread | Channel, database connection, carries commands out | `crates/recorder/src/focus/mod.rs` |
| `prompt` | The window: queue of one shown prompt, drawing, answers | `crates/recorder/src/prompt.rs`, on the main thread |
| engine, link, commands, CLI | One operation per action over the pipe; reads from `end-time` | `engine/focus.rs`, `link/focus.rs`, `commands/focus.rs`, `cli/src/tools/focus.rs` |
| Focus view | Start form, current session, schedules, past sessions | `src/focus/` |

Dependencies stay: the recorder uses `end-core` and `end-time`; nothing depends on the recorder's code.

### Data (one database step)
Steps are numbered when they are merged, so milestones can change order.
```
focus_sessions(id PK AUTOINCREMENT, status running|paused|completed|ended_early,
  started_ts, planned_ms NULL, ends_ts NULL, resumed_ts NULL, paused_ts NULL,
  pause_kind NULL user|away|break, pause_until NULL, focused_ms, ended_ts NULL, finish_no NULL UNIQUE,
  intention, project_id NULL, continues_id NULL, schedule_id NULL, schedule_day NULL,
  last_seen_ts, options JSON, ref_source NULL, ref_id NULL, created_by, updated_ts)
  one row at most with status running or paused (unique index, as for running entries)
focus_goals(id, session_id, position, text, done_ts NULL)
focus_events(id, session_id, ts, kind, subject, note, until_ts NULL)
  kind: paused resumed time_changed blocked allowed break checkin away
focus_schedules(id, name, enabled, day NULL, weekdays NULL, start_minute, planned_ms NULL, intention,
  goals JSON, project_id NULL, options JSON, ref_source, ref_id, created_by, updated_ts)
focus_schedule_days(schedule_id, day, state started|missed|skipped, session_id NULL, PK(schedule_id, day))
entries.session_id NULL    projects.why TEXT DEFAULT ''
counters(name PK, value)
```
- `options` is one struct used by the start call, schedules and "last settings": `list_id`,
  `break_every_ms`, `break_ms`, `checkin_every_ms`. Later milestones add fields, not columns.
- Deleting a project clears it from sessions, as for entries. Deleting a session keeps its entries.
- History targets: `session` (finished only: row, goals and events as one object), `schedule`.
- The history's own row shapes in `changes.rs` (entry, project) get the new fields with defaults, so an undo
  keeps them and older history still reads; deleting a project also names its sessions and schedules.
  "Continue" on an entry (R40) drops the session.
- An undo or edit of schedules (later lists, goals) makes the viewer send `Reload`; the focus thread also
  reads schedules again at each wake.
- A day in `focus_schedule_days` is written in the transaction that starts the session, so a start
  happens once.

### Pipe
`MAX_REQUEST` becomes 64 KB. `Request::Focus { action }` with `FocusAction`:
`start{session, reference, by}`, `pause`, `resume`, `set_end{ends_ts | add_ms | open}`, `end`,
`continue`, `take_break`, `edit{intention, project, options}`, `goal_add`, `goal_edit`, `goal_done`,
`goal_remove`, `start_missed{schedule, day}`, `skip{schedule, day}`. Later: `allow`, `answer_checkin`,
`postpone_break`. Every action except `start` may carry the session id and is refused when it is no longer
the current one. The answer is the current session. The pipe thread sends the action to the focus
thread. Each action has one claim, taken once: by the focus thread when it starts writing, or by the pipe
thread after 700 ms, which then answers "busy, nothing changed", and the action is dropped. A started
action is always waited for. The focus thread waits 250 ms for a lock on `time.db`; the
history's own wait of 5 s is fixed inside `agent-kit` and stays, which is safe because a started action is
always waited for. Clients of the pipe wait 2 s for every request, since a focus action can hold it up. `Status.focus` carries the current session with
goals. Schedules are written to the database by the viewer or the command-line program, which then send
`Reload`.

### Machine
Events: `Action`, `Wake`, `Input`, `Away{from}`, `Back`, `Suspended`, `Resumed`, `ClockChanged{by}`,
`Reload`, `PromptAnswer`. Commands: `Transition` (session, entry and day in one transaction), `Event`, `Prompt`,
`ClosePrompt`, `Notice`, `RefreshTray`. `next_wake()` is the earliest of: end of the session, pause
limit while away, end of a paused session, notice and start of the next schedule. The size of a clock
change is measured against a clock that counts sleep; the end and `resumed_ts` move by it.

| State | pause | resume | end | end time reached | away 15 min | paused 4 h or midnight | start |
|---|---|---|---|---|---|---|---|
| none | refused | refused | refused | - | - | - | running |
| running, length | paused, time left kept | refused | ended early | completed | stays | stays | refused |
| running, open | paused | refused | completed | - | paused (away) at the last input | stays | refused |
| paused | refused | running, end = now + time left | ended at the pause (early; open: completed) | cannot happen | stays | ended at the pause | refused |

- A planned start in any state but "none" is missed. `set_end` works in both active states.
- At the start of the recorder and after resume, in this order: `now`, the 15-minute rule from
  `last_seen_ts` or the last activity period, due ends (dated to `ends_ts`), midnight, then schedules.
  `last_seen_ts` is saved with every transition and every look.
- `Back` comes from the tracker while it runs, else from the first input: input is also passed on while a
  pause through absence or a missed start waits for the user, whatever is turned off.
- A transition writes the entry with the inner parts of the timer functions, inside its own transaction,
  with `created_by` "focus" (or the agent), so it is in the history. Starting replaces the user's running
  timer; ending checks `session_id` first. `cut_running` copies `session_id`. The question about
  time away (R41) also covers a session's entry that has ended: discarding then trims it and starts nothing
  new, and the question stays after the session's end. In an open session the pause after 15 minutes
  replaces the question.
- Continue: the entry begins at the later of the old end and the end of the user's last entry,
  or at the click when the break was chosen.
- Break at the end: starts a countdown "Break" of 10 minutes (existing quick start). M9 replaces it.
- `focused_ms` grows by each stretch without pause, up to the end.

### Prompt window
`WS_POPUP` with topmost, tool window and no-activate styles, shown without activation, on the monitor of
the window in front, centered; buttons and tick boxes drawn and tested for clicks by the window itself, light or dark like
Windows, per-monitor scaling. Content is data (`PromptModel`: title, lines, tickable rows, buttons), so
texts and rules are tested without a window. `prompt_offer` decides at once, later or never from: kind,
last input, call or full screen, another prompt. It asks for full screen and microphone only at the moment
a waiting prompt could show (input pause, window change).

### Agents
Reads: `focus`, `focus_sessions {from, to | after_no}`, `focus_schedules`. Actions and tools, same names
in both: `focus_start`, `focus_control {do}`, `focus_edit`, `focus_goal {do}`, `schedule_create`,
`schedule_update`, `schedule_delete`, `schedule_skip`. `open` gets the target `focus`. One shared file of
argument and result shapes (`end_core::focus`) keeps both interfaces the same. Session text is no window
title and is not limited; application names in events follow the title switches.

### Interface
A Focus entry in the top bar, first after Assistant. Start form: length (last used, presets, "no end"),
intention, project; goals, list, breaks and check-ins behind "More". The running session shows time
left, intention, goals to tick, and Pause, +5 min, End. Past sessions by day with their summary. Planned
sessions as a list with next start, on or off, "Skip today". Load the `ui-design` skill; kit controls only.

## Tasks
- [x] A0 Shared base: database step, `end_core::focus` types, pipe variants, `Kind` and `Data` entries, view
  id, empty modules in every program - owns: all shared files, among them
  `changes.rs`, `entries.rs`, `projects.rs`, `tracker.rs`, `tracking.rs`, `shared.rs` (history fields, session on
  entries, away and back to the focus thread), `input.rs`; the lock option in
  `agent-kit`; done when: everything compiles, old tests
  pass, the pipe answers "not available"; verify: `pnpm verify`
- [x] A1 [P] Record: sessions, goals, schedules, entries by session, summary, history - needs: A0; owns:
  `crates/time/src/{focus,schedules}.rs`; verify: AC36
- [x] A2 [P] Machine, plan and focus thread - needs: A0 (writes against the functions A0 declares); owns:
  `crates/recorder/src/focus/`; verify: AC35, AC37
- [x] A3 [P] Prompt window and `prompt_offer` - needs: A0; owns: `crates/recorder/src/prompt.rs`, an
  example that shows every prompt; verify: unit tests, a look at both monitors
- [x] A4 [P] Focus view on mock data - needs: A0; owns: `src/focus/`; verify: `pnpm test`, seen in the browser
- [x] B1 Tray: icon, menu, prompts, wiring - needs: A1, A2, A3; owns: `tray.rs`, `app.rs`, `ipc_server.rs`;
  verify: `cargo test -p end-recorder`
- [x] B2 [P] Engine, commands, connection - needs: A1; owns: `engine/focus.rs`, `link/focus.rs`,
  `commands/focus.rs`; verify: AC38 first half
- [x] B3 [P] Command-line tools - needs: A1; owns: `cli/src/tools/focus.rs` and the pinned lists; verify:
  AC38 second half
- [x] C1 Whole: `scripts/focus-check.ps1`, walk, release build, documents - needs: all; verify: AC39,
  `pnpm verify`, `pnpm build:all`, `scripts/{lifecycle,countdown,tracking,mcp}-check.ps1`

## Parallelism
Changed on 2026-12-27: the base (A0) was built for M6 to M10 at once, so that parts of every milestone can be
built side by side. Shared types are in `crates/core/src/{focus,browser,block,plan}.rs`, the functions of the
record are declared in `crates/time/src/{focus,schedules,lists,todos,goals,review}.rs`, the recorder's seams in
`crates/recorder/src/{shared,prompt,windows,browser,presence}.rs` and `focus/`, the viewer's in `src/focus/api.ts`.
The project "Break" is given by the recorder at its first start instead of the database step.
Testing happens after each wave on the integrated result; workers run only the tests of their own part.

Wave 1 (base: the commit that adds this table; integration branch `main`):

| Worker | Task | Owns |
|---|---|---|
| T1 | Sessions, schedules, `plan` | `crates/time/src/{focus,schedules,entries}.rs`, `crates/core/src/plan.rs` |
| T2 | Lists, `block`, to-dos, time goals, figures, review | `crates/time/src/{lists,todos,goals,review}.rs`, `crates/core/src/block.rs` |
| T3 | Websites and breaks in rules, reports and redaction | other files of `crates/time/src` except `changes*`, `db.rs`, `lib.rs` |
| R1 | Session machine and focus thread | `crates/recorder/src/focus/{mod,machine}.rs` |
| R2 | Blocker, other programs' windows, trial for M7 | `focus/blocker.rs`, `windows.rs`, `examples/block_*` |
| R3 | Prompt window, tray | `prompt.rs`, `tray.rs`, `examples/prompt_*` |
| R4 | Presence, websites in the tracker, break and check-in clocks, trial for M9 | `tracker.rs`, `tracking.rs`, `presence.rs`, `focus/{breaks,checkins}.rs`, `examples/presence_*` |
| R5 | Extension, helper, browser pipe, trial for M8 | `extension/`, `crates/browser/`, `crates/recorder/src/browser.rs` |
| U1 | Focus view | `src/focus/*` |
| U2 | Lists and to-dos | `src/focus/lists/`, `src/focus/todos/` |
| U3 | Day page, time goals, browser setup, settings, projects and rules | `src/day/`, `src/browser/`, `src/time/`, `src/SettingsDialog.tsx` |

Wave 2, after T1 to T3 are in: the viewer's engine, commands and connection (`src-tauri`), the command-line
tools (`crates/cli`), and the focus thread with everything it carries. Then the coordinator tests the whole.

## Verification that needs a person
Sleep and resume with a session running; a planned session while the computer sleeps; the prompt over a
full-screen program and on the second monitor.

## Risks
- A write waits for the database while an agent imports: actions answer "busy" and change nothing. The machine keeps a completed end in memory and writes it when it can.
- The recorder's memory (N1, under 30 MB) grows with a thread and a connection: measured in C1.
- An exact end needs the recorder running. If it is off, the session completes at its next start, dated
  to its real end.

## Follow-up for Franziska
Not part of M6 to M10 and nothing in her repository changes here. Once M6 is in use:
- Delete her focus timer with its storage and past sessions, completely (owner). SPEC R02 and R17 change.
- Her ways to start a session (talking, shortcuts, wheel, widget, automations) stay and call Endroll.
- Her timer widget shows Endroll's current session with pause and stop and keeps no copy; between looks it
  counts down from `ends_ts`.
- "Session completed" rules and her remark ask for `focus_sessions {after_no}`; focus time per task uses the
  session's reference.
- Endroll missing or switched off: she says so and offers a reminder.
