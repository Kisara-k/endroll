# Design

Visual decisions for the viewer. The values live in `src/styles.css` (the source of truth); this
file explains them so later work stays consistent. The direction is reference-grounded: it was
derived from captured desktop photo and timeline browsers (local notes, not committed).

## Direction
A quiet, dense desktop tool in which the screenshots carry the color. Deep charcoal dark theme with
a matching light theme, chosen by the system setting. Regions are separated by surface shade and
spacing, not by outlines.

## Tokens
- **Surfaces**: `--bg` (window), `--surface` (sidebar, bars), `--raised` (cards, dialog),
  `--stage` (behind a full-size screenshot).
- **Controls**: `--control` with `--control-hover` and `--control-pressed`; inputs add one even
  `--border`. Height `--control-h` (28 px).
- **Text**: `--text`, `--text-2` (secondary), `--text-3` (captions, hints).
- **Accent**: `--accent` for the one primary action, the selected day and focus rings;
  `--accent-soft` for selected chips. `--rec` marks active recording, `--warn` paused or degraded,
  `--danger` destructive actions.
- **Shape and space**: radii `--r-sm` 6 px (controls, thumbnails) and `--r-md` 10 px (cards,
  dialog); spacing steps 4, 8, 12, 16, 24 px (`--s1` to `--s5`).
- **Type**: Segoe UI Variable, 13 px base; 12 px captions; 15 px semibold section and dialog titles;
  tabular numbers for times and counts.
- **Motion**: `--fast` (120 ms ease-out) for hover, press and overlay fades; none for layout.

## Layout
- Sidebar (recorder state and its one action, days, archive statistics) and a main column (filter
  bar, timeline). Below 860 px the layout tightens; the timeline drops to two columns at the
  minimum window width of 760 px.
- Timeline: thumbnails grouped by hour under hour labels, rows virtualized. Each thumbnail
  shows time and application; trigger and window title are in the tooltip and the full view.
- Full view: the image on the stage, metadata bar above, filmstrip of neighbours below. Fit to
  window by default, `Z` toggles 100% with drag to pan.
- Settings: one dialog with grouped sections; numeric fields are sized to their content; Save is
  enabled only when something changed.

## Behavior
- Every action is reachable by keyboard; focus is visible; Escape closes the full view and dialogs
  and focus returns to the opener.
- Empty, loading, error and "recorder not running" states each have their own message and action.
- No em dashes in interface text.
