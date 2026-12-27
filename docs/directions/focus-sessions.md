# Focus sessions

Proposed by the agent, 2026-12-27. Status: possible direction, not adopted ([README](README.md)).

## The idea
One action, "focus on this for 50 minutes", that starts what are separate things today: a countdown,
a time entry for the project, and later the [block list](app-and-website-blocking.md) and
[breaks](further-ideas.md). When it ends, a short summary says how the time was actually spent.

## What exists already (verified)
- Countdowns with presets, tray indicator and notification (R32 to R37).
- The running time entry with project, description and tags (R25, R39).
- Activity periods (R20), from which the summary comes: time in the project's applications, time
  elsewhere and the number of switches, without a new measurement.

New is the session itself: a record tying a planned length to an entry, with its result.

## What others do
Comparable applications start sessions by hand or after a set amount of distracting time, block
during them, and report focus time by day and week (reported). What users think of them, and what
follows, is in [user opinions](user-opinions.md#focus-sessions).

## Points to settle
- **Overlap with Franziska Studio.** It has focus sessions of its own, each optionally linked to a
  task, and its SPEC R17 keeps them separate from Endroll (verified). Two session timers would
  give two histories of the same hour. Proposed: Endroll's becomes the one that runs when Endroll is
  available, because blocking and activity are here. That changes Franziska's specification, so it
  is the owner's decision.
- **Windows' own Focus and Do not disturb.** Starting or ending it from a program needs an unlock
  token from Microsoft (Limited Access Feature); detecting it is documented without that mark
  (verified). So Endroll could follow a Windows focus session, but should not count on starting one.
- **Owner of the state.** Proposed: the recorder, as for countdowns, so a session runs with the
  viewer closed.

## Sources
- [Windows FocusSessionManager](https://learn.microsoft.com/en-us/uwp/api/windows.ui.shell.focussessionmanager),
  [focus session guide](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/applifecycle/focus-session)
