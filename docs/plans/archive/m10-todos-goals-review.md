---
status: done
milestone: M10
updated: 2026-12-27
---

# M10: to-dos, time goals and day review

Covers S17, S18, R80 to R84 and AC48 to AC50 of [../SPEC.md](../../SPEC.md). To-dos need [M6](m6-focus-sessions.md)
only; limits need [M7](m7-app-blocking.md), for websites also [M8](m8-browser.md); the review uses all.
Research: [to-dos](../../directions/todos-with-franziska.md), [goals and review](../../directions/further-ideas.md#goals-and-limits).

## Settled decisions
All are the agent's.
- **Endroll's own list, no synchronizing.** Replaces the proposal of a copy of Franziska's list.
- **Deleted to-dos stay as rows** with a deletion time, so agents see them; undo brings them back.
- **To-dos are written to the database by whoever changes them**, like entries; no recorder needed.
- **A goal made from a to-do points at it and stores no state of its own**: done is read from the to-do and
  ticking the goal writes the to-do. So there are never two writers of one fact.
- **Figures are computed when asked** from periods and sessions. Nothing is stored.
- **A reached limit uses the same `Policy` as a session list**, as a second source. Rejected: its own blocker.
- **No score and no streaks.**

## Design
Two database steps, so to-dos can come alone. First `todos(id, title, note, project_id NULL, position, done_ts NULL, deleted_ts NULL, created_ts,
updated_ts, change_no UNIQUE, ref_source, ref_id, created_by)`; `entries.todo_id`, `focus_sessions.todo_id`,
`focus_goals.todo_id`. Then `time_goals(id, direction at_least|at_most, ms, per day|week, field
project|app|site, value, block, enabled, created_by, updated_ts)`. History targets `todo`, `time_goal`.

- `change_no` comes from the counter table in every write to a to-do, undo included. Undoing "added" sets the
  deletion time instead of removing the row. The history reads a deleted to-do as absent and leaves out
  `change_no` and `updated_ts`, so undoing that undo works too and clears the deletion time.
- The new entry field is added to the history's row shape.
- `end_time::figures`. Longest stretch: periods sorted to one project, other activity of up to one minute
  in between allowed, ended by time away. Switches: consecutive periods of different applications, per hour
  of active time. Focus by hour: time without pauses by local hour.
- `end_time::goals::progress(goal, now)` for all callers. Without the recorder a limit blocks nothing (R70); at
  its next start it applies again. In the recorder a limit is looked at when a
  matching period opens; its next wake-up is when the limit would be reached (N10).
- Weeks start on Monday, days at local midnight, as in Reports.
- `end_time::review::day(day)` returns everything the page shows; the page, the connection and the
  command-line program use it.
- UI: to-dos as a panel in the Focus view; time goals in Projects and Reports; the day review as the "Day"
  page of Reports.
- Agents: `todos {after_no | open}`, `todo_create`, `todo_update`, `todo_delete`, `time_goals`, `time_goal_*`,
  `day_review {day}`.

## Tasks
- [x] A0 Shared base for to-dos: first step, history kind, types, names - owns: all shared files
- [x] A0b The same for time goals and review: second step - needs: A0
- [x] A1 [P] To-dos: record, agents, panel - needs: A0; verify: AC48
- [x] A2 [P] Figures, time goals, review in `end-time` - needs: A0b; verify: AC49 first half
- [x] B1 [P] Limits in the recorder - needs: A2; verify: AC49 second half
- [x] B2 [P] Goals and Day page - needs: A2; verify: AC50
- [x] C1 Walk, release build, documents

## Risks
- An item in both lists can drift apart; the rule for that is Franziska's follow-up.
- The to-do list attracts features. Due dates and subtasks stay out (SPEC R80).
