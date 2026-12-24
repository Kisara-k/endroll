---
id: 2026-12-24-library-values-everywhere
title: The viewer shows the shared library's own values
date: 2026-12-24
kind: decision
summary: Endroll no longer restyles theme-kit's text size, chips, badges, fields or the Models page; the look is the same as in the other applications.
tags: [viewer, design, theme-kit, agent-kit]
decided-by: owner
owner-words: "Keep the library as is and consistently apply it to all applications." (2026-12-24)
related: [2026-12-24-appearance-from-theme-kit, 2026-12-24-status-colors-from-the-kit]
---

# The viewer shows the shared library's own values

## Context
The move to `theme-kit` kept some of Endroll's earlier values on top of the kit: a smaller text size
for the window, smaller chips, lighter badges, its own labelled fields. The Models page was styled by
the app, with native dropdowns. The owner also asked to "give the models page the shared controls as
well" (2026-12-24).

## Decision
The app sets no other value for a token or class of the kit across the whole window.
`agent-kit` 0.2.0 draws the Models page with the same controls. The agent chose what falls under this:
- Removed: the 13 px window text (now 14 px; tables stay at the kit's 13 px), the 12 px chips and top
  bar buttons, the badge weight, the app's `label.field`, all styles of the Models page.
- Followed: parts that imitate a control of the kit (view switch, preset chips, groups of fields) take
  its exact sizes.
- Kept: layout, `--app-*` tokens, dialog widths, badges and buttons that stay on one line, and the
  first look in `theme-kit.json`.

## Alternatives considered
- Setting `--ui-text-base` to 13 px: the same difference from the other applications by another way.

## Evidence
Verified 2026-12-24 in headless Edge on sample data: every view before and after, dark and light, at
1400 px and at the smallest window width (760 px), with nothing newly cut off; the Models page at both widths
with its lists open, errors, saved presets and "All apps".

## Consequences
A change of these values belongs in the library. This replaces the native dropdowns named in the
appearance record's consequences.
