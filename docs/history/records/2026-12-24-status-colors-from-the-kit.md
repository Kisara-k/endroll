---
id: 2026-12-24-status-colors-from-the-kit
title: Error, warning and recording colors come from one place in theme-kit
date: 2026-12-24
kind: decision
summary: With theme-kit 5.0.0 every error, warning and recording color of the window follows the kit's four named colors; the tray icon and the program icon keep theirs.
tags: [viewer, design, theme-kit, tray]
decided-by: agent
---

# Error, warning and recording colors come from one place in theme-kit

## Context
The owner asked for it (2026-12-24): "Don't call it red. Instead, call it like what it's used for.
... if I think that okay, I don't really like red, I should be able to tell you to just change the
value in the that one CSS, and it's you no longer see that red thing anywhere." `theme-kit` 5.0.0
holds these colors at the top of `src/theme-kit/ui/tokens.css`.

## Decision
All uses in the window read `--ui-danger` and `--ui-warning` (Endroll shows no other status color of
its own). The agent chose:
- Recording is `--app-recording`, which refers to `--ui-danger`, with a pale ring in
  `--app-recording-subtle`. Paused is `--ui-warning`. A recording color of its own is a change of
  these two lines in `src/tokens.css`.
- The dot of the tray icon keeps its red (`MARK_RECORDING` in `crates/recorder/src/tray.rs`). It is
  the application's mark, the same as in `public/icon.svg` and the program icons, and the recorder
  reads no stylesheet.
- The countdown indicator's colors stay as they are: the user picks them under Timers, Tray icon.
- Project and application colors stay: they only tell things apart.

With the number field's decimals, "Idle after" takes half minutes again, and the size limit and the
longest typing time take one decimal. This replaces the choice of whole numbers in
[the appearance record](2026-12-24-appearance-from-theme-kit.md).

## Alternatives considered
- Reading the kit's value into the recorder when it is built: the dot would then differ from the
  program icon beside it, whose image files would have to be drawn again.

## Evidence
Verified 2026-12-24 on sample data in headless Edge, dark and light: with `--ui-danger-color` set to
violet, no red was left in any view, the settings dialog, the Models page's errors and a delete
question, except two project color swatches.

## Consequences
Changing the red of the window does not change the tray icon or the program icon. The failed import
or export message is in the error color again; it had lost it with the move to `theme-kit`.
