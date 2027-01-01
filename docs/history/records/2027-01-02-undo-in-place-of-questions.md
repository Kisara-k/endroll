---
id: 2027-01-02-undo-in-place-of-questions
title: Undo takes the place of the question before a single deletion
date: 2027-01-02
kind: decision
summary: Single deletions ask nothing and show Undo; dismissing and discarding time away get Undo; deleted screenshots stay final.
tags: [viewer, undo, history, screenshots, countdown]
related: [2026-12-22-track-and-undo, 2027-01-01-kit-elements-replace-own]
---

# Undo takes the place of the question before a single deletion

## Context
The owner asked for Undo wherever it is reasonable, with familiar words, and left the choice of places
to the agent. The history already undid nearly everything; some screens still asked first, and the
question for a countdown said wrongly that it cannot be undone. The choices below are the agent's.

## Decision
| What | Before | Now | Why |
|---|---|---|---|
| Delete an entry, a past session, a planned session, a tag on at most one entry, a countdown that is not running | Question, then Undo | Undo only | Undo brings all of it back |
| Delete a countdown that runs or is paused | "This cannot be undone" | Question that says it comes back stopped with its full time | The time left is not recorded |
| Delete a project, or a tag on several entries | Question, then Undo | Unchanged | Touches many entries |
| Dismiss a group in Sort | Final | Undo | It was never asked about again |
| Dismiss a suggestion | Until the next start | Undo | Easy to press by mistake beside Accept |
| "Discard that time" after an absence | Only in History | Undo in the notification too | The recorder writes it, so the viewer reads the change from the history |
| Delete a screenshot | Question, final | Unchanged | People delete them because they must be gone; SPEC R48 and R49 say so |

"Put back" on a window's size stays: it is that control's own way back.

## Alternatives considered
- Keep the file of a deleted screenshot while the notification shows: it would also have to survive a
  closed application, for a picture that should be gone.
- Record the time left of a countdown: needs a change in the recorder, for a rare case the question covers.

## Consequences
- A restored countdown comes at the end of the list and is not the one shown in the tray any more, as
  the recorder gives it a new id.
