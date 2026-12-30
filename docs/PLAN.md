---
status: active
updated: 2026-12-27
---

# Plan

The current implementation plan: milestones and the tasks of the current milestone. Requirements are
in [SPEC.md](SPEC.md) and design in [ARCHITECTURE.md](ARCHITECTURE.md). Detailed plans for a milestone
go in [plans/](plans/README.md); finished ones move to `plans/archive/`. Completed work is recorded in
[HANDOFF.md](HANDOFF.md) and `history/`, not kept here.

## Milestones
| Id | Goal | Covers | Status | Detailed plan |
|---|---|---|---|---|
| M1 | Recorder and viewer built and tested end to end | R1-R19, AC1-AC7 | done | none |
| M2 | Behavior that needs a person at the machine is confirmed | AC7 (rest), AC8, AC9 | planned | none (tasks below) |
| M3 | Time tracking, glass interface and agent access | R20-R31, N6, N7, AC10-AC14 | done (AC13 and AC14 have manual steps open) | [plans/m3-time-tracking.md](plans/m3-time-tracking.md) |
| M4 | Endroll: countdowns from tray-timer, tracker features, Franziska Studio | R32-R43, N8, AC15-AC22 | done (AC18 and AC21 have manual steps open) | [plans/archive/m4-endroll.md](plans/archive/m4-endroll.md) |
| M5 | Instruction box with Endroll's own AI, history with undo, models as settings, interface for Franziska | S9-S13, R44-R56, N9, AC23-AC33 | active | [plans/m5-assistant.md](plans/m5-assistant.md) |
| M6 | Focus sessions with intention and goals, planned sessions, full control by agents | S14, R58-R65, R79 (window), N10, AC35-AC39 | done (AC39 has a manual step open) | [plans/archive/m6-focus-sessions.md](plans/archive/m6-focus-sessions.md) |
| M7 | Applications blocked during sessions, by block or allow list | S15, R66-R70, R79, N11, AC40-AC42 | done (AC42 open) | [plans/archive/m7-app-blocking.md](plans/archive/m7-app-blocking.md) |
| M8 | Browser extension: websites in the time record and blocked | R70-R74, N12, AC43-AC45 | done (AC45 open) | [plans/archive/m8-browser.md](plans/archive/m8-browser.md) |
| M9 | Videos and calls count as present; breaks and check-ins | S16, R75-R79, AC46, AC47 | done (AC46 has manual steps open) | [plans/archive/m9-presence-breaks.md](plans/archive/m9-presence-breaks.md) |
| M10 | To-dos, time goals and limits, figures and day review | S17, S18, R80-R84, AC48-AC50 | done | [plans/archive/m10-todos-goals-review.md](plans/archive/m10-todos-goals-review.md) |
| M11 | Screenshots of windows, watched windows, window sizes, footage | S19, R85-R89, N13, AC51-AC55 | done (AC53 has a manual step open) | [plans/archive/m11-window-capture.md](plans/archive/m11-window-capture.md) |
| M12 | Video of a window beside its screenshots | R90, R91, AC56, AC57 | done | none ([record](history/records/2026-12-30-window-video-recording.md)) |

Status: `planned`, `active`, `done`. Each milestone leaves the repository working and demonstrable.

## Waiting: the focus suite (M6 to M10)
Built and checked on 2026-12-27. What remains needs a person, a real browser or a second monitor.
- [ ] T15 AC45 - done when: Endroll's extension is set up in Edge and Brave (and Chrome) from the settings, a website shows in the Time view, a listed one is blocked and a private window brings the notice; verify: by hand, with Endroll started from the shortcut
- [ ] T16 AC42 - done when: an editor with unsaved text, a chat program that hides, a Store application and a program running as administrator were each blocked once; verify: by hand
- [ ] T17 Rest of AC39 - done when: the tray icon with a session, its menu and the prompt window were seen on a real screen, also over a full-screen program, on a second monitor and after a change of scale; verify: by hand
- [ ] T18 Rest of AC46 - done when: a video, music only, and a call with and without video were recorded as the specification says; verify: by hand
- [ ] T19 A session through sleep and resume, and a planned one while the computer sleeps; verify: by hand
- [ ] T20 Rest of AC53 (M11) - done when: a window on a monitor with another scale takes on exactly the size asked for; verify: `scripts/window-check.mjs` with such a second monitor
- Afterwards, in Franziska's repository: [follow-up](plans/archive/m6-focus-sessions.md#follow-up-for-franziska).

## Current milestone: M5
Tasks, owned paths, waves and risks are in [plans/m5-assistant.md](plans/m5-assistant.md); the list
here only tracks progress. [ARCHITECTURE.md](ARCHITECTURE.md) describes what is built.
- [x] A0 Library, migration 3 and the sorter - verify: `cargo test -p end-time sorter_`, `pnpm verify`
- [x] A1 [P] Journal below the time record - needs: A0; verify: `cargo test -p end-time history_`
- [x] A2 [P] Viewer engine and background start - needs: A0; verify: `pnpm verify`, `scripts/lifecycle-check.ps1`
- [x] B1 [P] Models - needs: A2; verify: `cargo test -p endroll-viewer models_`
- [x] B2 [P] History in the viewer - needs: A1, A2; verify: `cargo test -p endroll-viewer history_`
- [x] B3 [P] Countdown definitions in the history - needs: A1; verify: `cargo test -p end-recorder countdown`
- [x] B4 [P] Totals from the counting code in the views - needs: A0, A2; verify: `pnpm test`
- [x] C1 Requests and Assistant - needs: B1, B2; verify: `cargo test -p endroll-viewer assistant_`, `cargo test -p endroll-viewer requests_`
- [x] D1 [P] Sort activity - needs: C1; verify: `cargo test -p endroll-viewer sort_`
- [x] D2 [P] Connection for Franziska - needs: C1; verify: `cargo test -p endroll-viewer connect_`
- [ ] E1 Live walk, release build and documents - needs: D1, D2, B3, B4; verify: runtime walks, `pnpm build:all`
  (built, walked on seeded data and documented on 2026-12-22; what is left is T12 and T13 below)

## Waiting: M5
- [ ] T12 Rest of AC32 - done when: Sort activity is run and its review answered on a real day of recorded activity; verify: by hand in the built viewer, titles allowed
- [ ] T13 AC33 - done when: Franziska starts Endroll when closed without a window, starts a timer, hands over "fix last week's timesheet" and opens the History view; verify: runtime walk with both applications
- [ ] T14 Filter what agents get - done when: window titles and screenshots reach agents only filtered, over the viewer's connection (`link`, unfiltered today) and over MCP (no screenshots today), and SPEC R31 and R52 say so; verify: tests of both interfaces

M4 is built and checked. What remains of it needs a person at the machine and is listed below.

## Waiting: M4
- [ ] T9 AC18 on the real desktop - done when: the tray icon shows the indicator while a countdown runs, the menu controls countdowns and the time-entry timer, a notification with sound appears at zero and both shortcuts work; verify: by hand, with a tray screenshot
- [ ] T10 Rest of AC21 in the built viewer - done when: a countdown is created, edited and deleted, an indicator change shows in the preview and in the tray, a real absence brings the away prompt and discard cuts the entry, and a CSV file is exported and imported through the file dialogs; verify: by hand
- [ ] T11 CSV against Toggl Track - done when: an exported file, with the Email column set to the account's address, imports into a Toggl Track workspace; verify: by hand with an account

## Waiting: M2
These need a person at the machine and were not started before M3.
- [ ] T1 Idle cost on an untouched machine - done when: CPU time over 60 s is near zero with no captures; verify: `scripts/idle-check.ps1` without touching the machine
- [ ] T2 Touchpad - done when: two-finger scrolling and taps on the built-in touchpad produce scroll and click entries; verify: use the touchpad, read triggers in the viewer and counters in settings
- [ ] T3 Lock, sleep, display off - done when: no entries and no activity periods appear while locked or asleep and one `resume` entry follows; verify: lock and unlock, sleep and wake, then read the timeline and `recorder.log`
- [ ] T4 Rest of AC7 in the real viewer - done when: the time filter narrows the day and a changed setting is applied by the running recorder; verify: by hand in the built viewer
- [ ] T5 Autostart - done when: the settings switch adds and removes the Run entry and the recorder starts at sign-in without the viewer; verify: toggle, sign out and in

## Open questions
- See [plans/m5-assistant.md](plans/m5-assistant.md), "Open questions and risks", and SPEC "Open
  questions".
