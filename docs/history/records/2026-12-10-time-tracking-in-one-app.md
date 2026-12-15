---
id: 2026-12-10-time-tracking-in-one-app
title: Time tracking inside the application, renamed Chronicle
date: 2026-12-10
kind: decision
summary: Time tracking and agent access are built into the former Activity Archive, in a separate database written by the existing recorder; an online tracker and a separate application were rejected; the application is renamed Chronicle.
tags: [architecture, time-tracking, agents, mcp, naming]
decided-by: owner
owner-words: "That is fine. Activity Archive was built today, after all." (2026-12-10)
---

# Time tracking inside the application, renamed Chronicle

## Context
The user wanted productivity tracking and logging that agents can manage, considered the online
tracker Toggl and its MCP server, and asked whether this should be a separate application or grow
out of the screenshot archive, which had been built the same day.

## Decision
- Time tracking is part of this application. The recorder, which already sees every foreground
  change and all input, also writes activity periods. Projects, time entries, rules and reports
  live in a new crate, `ch-time`.
- The time record has its own database (`time.db` in the application home), apart from the
  screenshot archive, because screenshots are large and expire while time entries are small and
  should last.
- Agents reach the time record through a third executable, `chronicle-cli`, as an MCP server over
  standard input and output and as one-shot JSON commands. They never get screenshots; window
  titles only when the user allows it.
- The specification's objective, scenarios S4 to S6, requirements R20 to R31, N6, N7 and criteria
  AC10 to AC14 were added with the user's agreement. No earlier requirement was replaced; R15 was
  extended, and "AI analysis" in Out of scope was narrowed to analysis inside the application.
- The application and its folder are renamed from Activity Archive to Chronicle, since it is no
  longer only an archive. Executables, crates (`aa-*` to `ch-*`), the home folder, the pipe and the
  `CHRONICLE_HOME` variable follow. No data existed under the old name, so nothing is converted.
- Who chose what: the owner approved building time tracking into this application; the separate
  database, the agent program and the name Chronicle were the agent's, the rename being left to it
  ("if appropriate").

## Alternatives considered
- Toggl as the store, through its official MCP server: a cloud dependency, 30 API requests an hour
  and 30 report requests a month on the free plan, and no documented API for its automatic
  timeline, so agents could not use the activity data. Rejected as the main store; an export is
  left out of scope for now.
- A separate time-tracking application reading the archive database: it would need its own day
  timeline, filters, exclusions and settings, and would depend on a schema that has no version.
  Rejected.
- ActivityWatch as the activity source: a third program watching windows with no link to the
  screenshots. Rejected.
- Activity periods in the archive database: retention and a changed archive location would remove
  or hide them. Rejected.

## Evidence
- reported: Toggl limits and MCP scope from Toggl's documentation and support pages, read
  2026-12-10.
- verified: the recorder's foreground WinEvent hook and input events already exist
  (`crates/recorder/src/input.rs`); the archive rows alone cannot give durations because duplicate
  screens, excluded applications and idle time leave gaps (`crates/recorder/src/pipeline.rs`).

## Consequences
The recorder gains a thread and a second database connection. The viewer becomes the main
interface for two kinds of data. Earlier records in this folder keep the old names.
