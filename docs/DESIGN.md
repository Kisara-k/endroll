# Design

Visual decisions for the viewer. The values live in `src/styles.css` (the source of truth); this
file explains them so later work stays consistent.

## Direction
Dark frosted glass over a softly tinted backdrop. The window background is near-black green-grey
with two large, faint radial tints (the surface tint top left, the accent bottom right). Regions
(top bar, sidebar, panels, dialogs) are glass panels: a translucent fill with a 16 px backdrop
blur, a hairline light border, a soft drop shadow and a faint top sheen. The hairline borders are
part of the look and stay. Screenshots and project colors carry the color; the chrome stays quiet.
One theme: dark. There is no light variant.

## Tokens
Defined on `.workspace`, the root element of the viewer.
- **Tint and accent**: `--base-tint` (#1e3a30) and `--accent-choice` (#5fd3a8) are the two inputs.
  `--surface-tint`, `--accent` (text and focus rings), `--accent-fill` (selected and primary
  fills) and `--selected-line` are mixed from them, so changing the two inputs recolors the whole
  interface.
- **Surfaces**: `--shell` (opaque panel color) and `--glass-fill` (its translucent form) for glass
  panels; `--card` for items inside a panel; `--well` for inputs, stages and empty image areas.
- **Controls**: `--control` (resting fill of grouped controls), `--hover`, `--pressed`; `--line`
  for hairline borders and dividers.
- **Text**: `--text`, `--muted`; `--danger` for errors and destructive actions; `--rec` for active
  recording, `--warn` for paused or degraded.
- **Shape and space**: `--radius` 17 px for glass panels, 12 px for cards and stages, 10 px for
  buttons, 9 px for inputs; `--gutter` (14 to 32 px with the window width) between panels;
  `--shadow` under glass.
- **Type**: Segoe UI, 13 px base; 12 px captions and field labels; 17 px semibold panel titles;
  21 px brand and empty-state titles; tabular numbers for times, durations and counts.
- **Motion**: 140 ms ease for hover, press and selection; 170 ms for a dialog entering; none for
  layout. `prefers-reduced-motion` removes all of it.

## Components
- `.glass`: the panel. Without `backdrop-filter` support, with `data-solid="true"` on the root, or
  with `prefers-reduced-transparency`, it falls back to the opaque `--shell`.
- Buttons: `.primary-button` (accent fill, one per view), `.soft-button` (default), `.quiet-button`
  (text only until hovered), `.icon-button` (32 px square). Toggles use `aria-pressed` and take the
  accent fill with `--selected-line`.
- `.segmented`: a group of exclusive choices (the view switch, range presets).
- `.field`: label above an input or select on `--well` with a `--line` border that takes the
  accent on focus.
- Lists: rows on a transparent ground, `--hover` on hover, `--accent-fill` with `--selected-line`
  for the current item.
- Dialogs: a glass panel on a dark scrim, entering with a short rise.
- Scrollbars: thin, translucent white thumb, transparent track.

## Layout
- A top bar (brand, view switch, recorder state and its actions) above a two-column layout: a
  glass sidebar (days and storage in Screenshots; projects and totals in Time) and the main area,
  with `--gutter` between panels and around the window.
- **Time**: the running timer across the top of the main area, then the day on one horizontal
  time axis (activity periods colored by application or project, entries on a second lane), then
  the entry list and suggestions.
- **Screenshots**: thumbnails grouped by hour under hour labels, rows virtualized. Each thumbnail
  shows time and application; trigger and window title are in the tooltip and the full view. Full
  view: the image on a `--well` stage, metadata bar above, filmstrip of neighbours below. Fit to
  window by default, `Z` toggles 100% with drag to pan.
- **Timers**: two sections on one switch. Timers: presets as chips above the countdown list (name,
  state and a thin progress line per row, the one shown in the tray marked "In tray"), with the
  editor of the selected countdown beside it. Tray icon: the preview on the left, drawn by the
  recorder's own renderer at 16 to 32 px on a dark and a light taskbar, and the settings in
  grouped panels on the right; Save and Revert sit in the header and act on the whole tab.
- **Tags**: small outlined chips, in the timer bar, the entry dialog and under an entry's
  description; one tag field everywhere (a comma or Enter ends a tag, suggestions below).
- **Time away**: a banner above the timer bar with the two choices, keep or discard; it never
  opens a dialog on its own.
- **Reports**: range presets, totals as horizontal bars with the value at the end, user time and
  agent time in separate groups.
- **Projects**: the project list with color and archive state, and the rules of the selected
  project.
- Settings: one dialog with grouped sections; Save is enabled only when something changed.
- Below 1120 px side panels move under the main content; below 760 px everything stacks and the
  page scrolls.

## Behavior
- Every action is reachable by keyboard; focus is visible (2 px accent outline); Escape closes the
  full view and dialogs and focus returns to the opener.
- Empty, loading, error and "recorder not running" states each have their own message and action.
- Durations read as `1 h 05 min` or `12 min`; a running timer counts in `H:MM:SS`.
- A countdown counts in `H:MM:SS` from the recorder's clock, so the window and the tray agree.
- No em dashes in interface text.
