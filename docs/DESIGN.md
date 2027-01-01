# Design

Visual decisions for the viewer. Shared values and controls come from `theme-kit` (copied into
`src/theme-kit/`, never edited here); the app's own values are in `src/tokens.css` and its rules in
`src/styles.css` and the stylesheet of each view.

## Direction
Quiet panels over a softly tinted background: regions (top bar, sidebar, panels, dialogs) are
panels with a hairline border, and screenshots and project colors carry the color. Light and dark
are equal; every surface must be readable in both. The first look is dark, green and round, and is
defined in `theme-kit.json`. The user changes all of it under Settings, Appearance.

Some things ignore the appearance on purpose: the tray icon, the prompt window and the block page (below), the two taskbars in its preview
(they imitate Windows), and the screenshots. A screenshot at 100% and the icons in the preview put one
image pixel on one screen pixel at every zoom.

## Tokens
- `--t-*`: colors, corners and borders made from the user's settings. `--ui-*`: the kit's sizes,
  spacing, type and motion. `--app-*`: what only Endroll has (selection, time axis, meters,
  recording, taskbars).
- The app never gives a `--t-*` or `--ui-*` token or a class of the kit another look for the whole
  window; one place may set a token, such as a dialog its width.
- No raw color, text size, corner or duration in the app's rules. A new value goes into
  `src/tokens.css` and must work in both modes.
- **Surfaces**: `--t-panel` for panels, `--t-raised` for groups inside a panel, `--t-input` for
  fields, lanes and picture areas, `--t-overlay` for lists, tooltips and dialogs.
- **State**: `--t-accent` for the main action; `--app-selected` with `--app-selected-line` for the
  current item; `--ui-danger` for errors and
  deleting, `--app-recording` (the same color) for recording, `--ui-warning` for paused. Their values
  are at the top of the kit's `tokens.css`, never in the app.
- **Type**: the kit's sizes: 14 px base, 13 px controls and tables, 12 px captions, tabular numbers for times and counts.
- **Titles** by role, as whole `font` values: `--ui-title-page` for the application's name and empty
  views, `--ui-title-section` for a view's heading, dialogs and report groups, `--ui-title-card` for
  panels, hours and settings groups, `--ui-title-group` for months and days in lists. What the user
  asked the Assistant keeps the text size.
- **Spacing**: every gap, padding and margin is a `--ui-space-*` step, which the Density setting
  shrinks. Rows and bars with a minimum height have an `--app-<thing>-height` token that shrinks too.
  Pictures, charts, dots and column widths keep their size. A list's indent follows its text (`em`).
- **Sizes used by script**: `Timeline.tsx` reads its row heights and gap from tokens registered with
  `@property`, so the stylesheet is their one source, and reads them again when the settings change.
- **Layers**: `@layer ui-kit, app, theme, user`. Every rule of the app is inside `@layer app`.

## Components
- From the kit: buttons (`.btn`, one `.primary` per view), fields, dropdowns, number, date and time
  fields, sliders, switches, toggle bars, chips, badges, dialogs, color pickers, tooltips, the search
  field, the view buttons (`.nav-tabs`), messages in the page (`.notice`), notifications with Undo
  (`toast`), empty states, dots, progress bars and shortened text (`.truncate`). No
  control is drawn by the browser. The Models page is `agent-kit`'s and uses the same controls; the
  app only places it (`src/models/panel.css`).
- `src/ui.tsx` holds the thin wrappers: `IconButton`, `Switch`, `ErrorNotice` (what went wrong, with
  Dismiss or Try again), and `Choice` (a dropdown that gets a
  search field when the list is long).
- The app's own, on tokens: the tag field, the time axis (`.axis-seg`), and
  presets in two parts. Charts keep their own bars (`.bar-track`).
- A change made in the viewer shows a notification with Undo. The next one takes its place, as older
  changes are in History. In lists of changes Undo is the kit's `UndoButton`; Redo and "Undo all" look like it.
- Deleting one thing that Undo brings back completely asks nothing first. A question stays for a
  project, a tag on several entries, a countdown that runs or is paused, a screenshot, and erasing for good.
- Lists: rows on a transparent ground, `--t-raised` on hover.

## Layout
- Every scrolling page ends with `--app-notice-room` of free space, so that a notice never keeps its
  last row covered and the page does not move when one comes or goes.
- A top bar (brand, view switch, recorder state and its actions) above a two-column layout: a
  sidebar (days and storage in Screenshots; projects and totals in Time) and the main area,
  with `--app-gutter` between panels and on every side of the window.
- **Time**: the running timer across the top of the main area, then the day on one horizontal
  time axis (activity periods colored by application or project, entries on a second lane), then
  the entry list and suggestions.
- **Screenshots**: thumbnails grouped by hour under hour labels, rows virtualized. Each thumbnail
  shows time and application; trigger and window title are in the tooltip and the full view. Full
  view: the image on a `--app-stage-bg` stage, metadata bar above, filmstrip of neighbours below. Fit to
  window by default, `Z` toggles 100% with drag to pan.
  A bar above switches between Archive and Windows and holds what applies to the chosen screenshots
  (keep, export). A check in a thumbnail's corner selects it, Shift a range, Ctrl+A all shown, Esc none; kept
  ones carry a bookmark, and `K` keeps the one in the full view.
- **Windows** (in Screenshots): open windows on the left, one row each with Watch, size and Capture now;
  watched windows and the sizes on offer in a column beside it, below it when narrow. What a window
  refused, or why something is not offered, is a line in its row.
- **Focus**: the start form or the current session is the largest panel, left; to-dos, planned sessions
  and lists in a column beside it; past sessions by day below. What waits for an answer (missed, just
  finished) is a line above the form with its buttons.
- **Prompt window** of the recorder: one panel centered on the monitor in use, over everything, that never
  takes the keyboard. Title, one or two lines, goals to tick, buttons: the main one at the bottom right,
  plain ones beside it, "allow" and "skip" quiet at the left. It uses the first look of Endroll in Windows'
  light or dark, not the user's appearance, because the recorder has no theme code.
- **Block page** in the browser: the same look and order as the prompt window, with the intention, the
  goals left and when the session ends.
- **Timers**: two sections on one switch. Timers: presets as chips above the countdown list (name,
  state and a thin progress line per row, the one shown in the tray marked "In tray"), with the
  editor of the selected countdown beside it. Tray icon: the preview on the left, drawn by the
  recorder's own renderer at 16 to 32 px on a dark and a light taskbar, and the settings in
  grouped panels on the right; Save and Revert sit in the header and act on the whole tab.
- **Tags**: small chips, in the timer bar, the entry dialog and under an entry's
  description; one tag field everywhere (a comma or Enter ends a tag, suggestions below).
- **Time away**: a notice above the timer bar with the two choices, keep or discard; it never
  opens a dialog on its own.
- **Day** (in Reports): one line of totals, then panels in a grid; each panel that shows something editable
  elsewhere has a quiet button to that place. Breaks stand under work, never added to it.
- **Reports**: range presets, totals as horizontal bars with the value at the end, user time and
  agent time in separate groups.
- **Projects**: the project list with color and archive state, and the rules of the selected
  project.
- **Settings**: one dialog with two parts. General has grouped sections, and Save is enabled only
  when something changed. Appearance applies and saves every change at once and has no Save.
- Below 1120 px side panels move under the main content; below 760 px everything stacks and the
  page scrolls.

## Behavior
- Every action is reachable by keyboard; focus is visible (the kit's focus ring); Escape closes the
  full view and dialogs and focus returns to the opener.
- Empty, loading, error and "recorder not running" states each have their own message and action.
- Durations read as `1 h 05 min` or `12 min`; a running timer counts in `H:MM:SS`.
- A countdown counts in `H:MM:SS` from the recorder's clock, so the window and the tray agree.
- No em dashes in interface text.
