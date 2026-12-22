---
id: 2026-12-22-track-and-undo
title: Every change to the time record and settings is recorded and can be undone
date: 2026-12-22
kind: decision
summary: A history file beside time.db records each change with before, after and who made it, from all three programs; undo by change or request.
tags: [history, undo, time-tracking]
decided-by: owner
owner-words: "changes in memory and state for the user should also be tracked" (2026-12-22)
related: [2026-12-22-assistant-does-the-work, 2026-12-22-journal-below-the-time-record]
---

# Every change to the time record and settings is recorded and can be undone

## Context
An AI that edits entries without a review needs a way back. The owner also said: "undo should be
easily possible as well" (2026-12-22). Endroll had no record of changes: an edited or deleted
entry was gone.

## Decision
Every change to entries, projects, tags, rules, assignments, countdown definitions and settings is
recorded and can be undone, whoever made it and in whichever of the three programs.
The agent chose what is left out (activity periods, screenshots and the running state of
countdowns, as dated records of their own; a deleted screenshot cannot be undone) and how it is
built ([2026-12-22-journal-below-the-time-record](2026-12-22-journal-below-the-time-record.md)).

## Alternatives considered
- Undo only for what the AI changed: does not cover "state for the user", and the tray and the
  command-line program change the same record.
- Soft delete flags in each table: no before and after for edits, and no grouping by request.

## Evidence
Reported: `agent-kit` `docs/INTERFACES.md`, section 3 (version 0.1.1).

## Consequences
SPEC R48 and S11. A second file, `history.db`, grows with every edit; nothing prunes it in this
milestone except erasing single changes.
