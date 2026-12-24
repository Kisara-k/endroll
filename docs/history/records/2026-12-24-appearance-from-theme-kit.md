---
id: 2026-12-24-appearance-from-theme-kit
title: Appearance and controls come from theme-kit
date: 2026-12-24
kind: decision
summary: Settings gets the shared Appearance panel, the window follows it in light and dark, and every control is the shared library's.
tags: [viewer, design, settings, theme-kit]
decided-by: agent
---

# Appearance and controls come from theme-kit

## Context
The viewer was dark only, with its own buttons, lists and colors, and native dropdowns, number,
date, time, range and color inputs. The workspace has a library for all of this, `theme-kit`.
The owner approved the change as a whole: "Then take these into the library and make the changes in
the other applications as well." (2026-12-24)

## Decision
`theme-kit` 4.0.0 is copied into `crates/theme-kit` and `src/theme-kit`. Its panel is the Appearance
part of the Settings dialog; its stylesheet, controls and tokens draw the whole window.
`theme-kit.json` holds the first look: today's tint, accent and corners.
The agent chose:
- General and Appearance are two parts of one dialog. Appearance applies at once, and Save and
  Cancel belong to General only. An unsaved General draft survives a look at Appearance.
- Controls take the kit's heights (30 and 26 px, before 38 and 36), and buttons its accent fill.
- Panels are drawn in the kit's way; the drop shadow and the top sheen are gone.
- `appearance.toml` lies in the application home. A debug build without `ENDROLL_HOME` uses
  `%APPDATA%\Endroll.dev`, so trying a look there leaves the real one alone.
- The tray icon, its two taskbars and the screenshots keep their own colors.
- A rule's priority is saved half a second after the last change, and no longer on leaving the field.
- "Idle after" takes whole minutes or whole seconds; half a minute is 30 seconds.
- A choice that cannot be made is left out of its list, where it was shown disabled before.

## Alternatives considered
- A view of its own for Appearance: the other settings are in the dialog, and a second place would
  have to be learned.
- Appearance inside the General form: its changes apply at once, beside a Save that means nothing to
  them.
- Keeping the old control heights through the kit's tokens: possible, but Endroll would stay the
  application with the large controls.

## Evidence
Verified 2026-12-24: `cargo test --workspace`; `viewer-check` and `lifecycle-check` on a release build
that differed only in a fixed start position; every view and the main dialogs on sample data in
light and dark, and at corners 0 and 20 with borders 100 and 0. In the release viewer with a private
home: Light changed the window at once, was in `appearance.toml` and opened light the next time, and
a change made by hand in that file arrived while the window was open. The window was white for
0.2 s when it opened, so it is now created hidden and shown with its colors.

## Consequences
SPEC R57, AC34. Changes to controls go into the library first. The Models page is `agent-kit`'s and
still has native dropdowns, styled to match. The appearance is not part of `settings.json`, so it is
not in the history of changes and Franziska's settings function does not list it.
