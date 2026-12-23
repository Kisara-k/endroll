---
id: 2026-12-23-screenshots-off-by-default
title: Screenshots are optional and off at every start
date: 2026-12-23
kind: decision
summary: The recorder starts with time tracking only; screenshots run when turned on by hand, until turned off or the recorder ends.
tags: [screenshots, recorder, privacy, tray]
decided-by: owner
owner-words: "by default keep it off" (2026-12-23)
related: [2026-12-10-time-tracking-in-one-app]
---

# Screenshots are optional and off at every start

## Context
Screenshots and time tracking both ran from the start. The owner wants the lightweight window
tracking always, and screenshots only at specific times when something important is being done.

## Decision
The recorder starts with screenshots off. "Take screenshots" in the tray menu and the Screenshots
button in the top bar turn them on.
The agent chose: the choice is not saved, so a restart turns screenshots off again; Pause stops
both, and Resume brings screenshots back only when that pause stopped them; the pipe and CLI names
(`pause_screenshots`, `screenshots_paused`) stay.

## Alternatives considered
- A saved setting: screenshots turned on once and forgotten would continue for weeks.
- A separate program or build feature: the switch already existed and costs nothing while off.

## Evidence
Verified 2026-12-23: `pnpm verify`; on the release build `viewer-check`, `tracking-check`,
`lifecycle-check` and `idle-check` (30 s: 0 captures, 0 ms CPU, 16 MB working set); `input_smoke` on
the debug build. The tray menu item is covered by a unit test only.

## Consequences
SPEC R22. A recorder restart during important work stops screenshots without a notice; the tray
tooltip and the top bar show the state. Existing screenshots and retention are unchanged.
