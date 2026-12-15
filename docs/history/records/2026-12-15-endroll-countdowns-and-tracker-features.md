---
id: 2026-12-15-endroll-countdowns-and-tracker-features
title: Renamed Endroll; countdowns from tray-timer and tracker features built in, no online tracker
date: 2026-12-15
kind: decision
summary: Chronicle becomes Endroll, takes tray-timer's countdowns into the recorder, and gains tags, continue, away handling and CSV exchange instead of a Toggl API link.
tags: [naming, countdown, tray, time-tracking, toggl, franziska]
decided-by: owner
owner-words: "Add the tray-timer application functionality into the existing Chronicle application. ... Rename it (Chronicle) to Endroll, both the folder (endroll) and the project name (Endroll). ... It should be a complete, useful time tracking and management application that works with Franziska Studio. ... We also need some Toggl ... like approach." (2026-12-15)
related: [2026-12-10-time-tracking-in-one-app, 2026-12-10-process-architecture]
commits: [6688d1f]
---

# Renamed Endroll; countdowns from tray-timer and tracker features built in, no online tracker

## Context
The owner asked for the tray-timer application's functionality inside Chronicle, the name Endroll
for folder and project, a complete time tracking and management application that works with
Franziska Studio, and a Toggl-like approach, leaving to the agent whether to integrate with Toggl
or build its features in. Chronicle already had projects, a timer, entries, rules, suggestions,
reports and agent tools. It had never held real data on the owner's machine.

## Decision
- Owner: the rename, the merge of tray-timer's functionality, and the aim (Toggl-like, works with
  Franziska Studio).
- Agent: countdowns are owned by the recorder and reached over the control pipe; tray-timer's pure
  modules are lifted into a crate, its Slint window is rebuilt in the viewer; one tray icon that
  switches between the recording icon and the countdown indicator; the notification uses the tray
  balloon.
- Agent: no Toggl API link. Tags, continuing an entry, tray and shortcut control of the timer,
  handling of time away, and CSV export and import in Toggl Track's format are built in.
- Agent: Franziska Studio uses the existing command-line program; Endroll gets no interface made
  for her.

## Alternatives considered
- Live sync with Toggl Track: its API quota is 30 requests per hour per user on the free plan
  (240 on Starter) and webhooks need a publicly reachable URL, so a local tool could neither poll
  nor be pushed to; it would also put a cloud account between the user and their own record, which
  the 2026-12-10 record already rejected.
- Countdown state in the time database, changed by any process: keeps the "no process needs
  another" rule, but every command becomes a read, change and write across processes racing the
  recorder's own finish and repeat handling, for a feature that does nothing without the recorder.
- A second tray icon for the countdown: both states always visible, at the cost of two icons for
  one application.
- Keeping tray-timer's Slint window as a fourth executable: no rebuild, but a second UI toolkit,
  its licence notice and a second look.
- Clients, billable rates, a mini timer window, goals and reminders: left out as not needed by one
  person; the tray menu and shortcuts cover the mini window's purpose.

## Evidence
- Toggl Track API documentation (engineering.toggl.com/docs/track, read 2026-12-15): base
  `api.track.toggl.com/api/v9`; quotas per plan; webhook URL validation.
- tray-timer at 4df9393: `src/lib.rs` exposes timer, indicator, settings, scheduler and persist
  without Slint or Windows dependencies; 42 of its tests pass unchanged in the new crate.
- `%APPDATA%\Chronicle` and `%LOCALAPPDATA%\Chronicle` did not exist and no Run entry was set when
  the rename was made.

## Consequences
- Countdown tools and views need the recorder running; the time record still does not.
- N1 now allows the recorder a wake-up schedule while a countdown runs or blinks.
- `Apps/tray-timer` stays as it is; retiring it is the owner's decision. Its saved timers are not
  imported.
