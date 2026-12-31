---
id: 2027-01-01-kit-elements-replace-own
title: The kit's notices, navigation and Undo notifications replace Endroll's own
date: 2027-01-01
kind: decision
summary: With theme-kit 5.13.0 Endroll drops its own banners, notices, view switch, search field, empty states, dots, progress lines and Undo stack.
tags: [viewer, design, theme-kit, undo]
related: [2026-12-25-undo-notice-as-a-kit-toast, 2026-12-24-library-values-everywhere]
---

# The kit's notices, navigation and Undo notifications replace Endroll's own

## Context
theme-kit 5.6 to 5.13 gained what several apps had each written. The owner asked for all apps to be
updated and left what stays in each app to the agent. The choices below are the agent's.

## Decision
| What | Before | Now | Why |
|---|---|---|---|
| Undo notice | A toast stack of its own | `toast()` with `undo` | The kit's toasts take a button now. One change at a time, as before |
| Result of a decision in Sort | A line in the page until the next action | A notification with Undo | News of an action. Undo stays in History |
| Errors, time away, missed and finished sessions, export and import results | Five looks | `.notice` with an icon | One look by meaning |
| Views in the top bar | Look of a toggle bar | `.nav-tabs` | Same in every app. No icons, as the views had none |
| Search, empty states, dots, progress lines, shortened text | Own rules | The kit's | Same look, and text is no longer cut at large sizes |

Endroll keeps its chart bars, time axis, tag field, two-part presets, the question about window
titles, and the ring around the recording dot. Small notes keep their stronger text color.

## Consequences
- A notification shows its whole text instead of two lines, so a very long one can cover the end of a
  page until it closes.
- Escape in a dialog ignores open notifications: they are popovers, and had blocked it.
