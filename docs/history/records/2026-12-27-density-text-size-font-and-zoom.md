---
id: 2026-12-27-density-text-size-font-and-zoom
title: Density, font, text size and zoom are settings, and every size follows them
date: 2026-12-27
kind: decision
summary: theme-kit 5.2.0; the app's spacing, titles and row heights come from the kit's steps and roles, and script reads its sizes from the stylesheet.
tags: [viewer, design, theme-kit, settings, zoom]
related: [2026-12-24-appearance-from-theme-kit, 2026-12-24-library-values-everywhere]
---

# Density, font, text size and zoom are settings, and every size follows them

## Context
The owner asked for these settings in every application that uses `theme-kit`. Most of Endroll's
spacing was written in pixels, so only the kit's own controls would have followed them.

## Decision

| What | Before | Now | Why |
|---|---|---|---|
| Zoom | None | `set_zoom` of the window, in `theme::dress` | The web view's own zoom, so layouts adapt |
| Gaps, padding, margins | About 270 rules in px | The nearest `--ui-space-*` step, 1 to 4 px from before | Density shrinks them all |
| Rows and bars | Fixed `min-height` | `--app-<thing>-height` tokens, 4 to 8 px lower when compact | Compact shows more rows |
| Screenshot rows | Constants in `Timeline.tsx` beside the same numbers in the stylesheet | Tokens registered with `@property`, read by the script | One source; captions grow with the text |
| Titles | Size and weight in each rule | The kit's four roles | The same in every application |
| View headings | 17 px | Section role, 17 px | The page role (22 px) is the application's name just above them |
| Month and day headings | 12 px, months in regular weight | Group role, 11 px semibold | They are small group labels |
| Title of a review group | 14 px | Card role, 13 px | It heads a card |
| Full resolution (`Z`) | Pixel ratio read when drawn | Follows the pixel ratio while open | Zoom changes the ratio |
| Icons in the tray preview | CSS pixels, scaled by Windows and zoom | One image pixel on one screen pixel | Their real size, never blurred (R57) |
| Number fields with a set width | px | Follow the text size | Larger digits would be cut off |
| View switch below 760 px | One line | Wraps | The smallest window at zoom 150% has 506 px; it was wider than the page |

All of these are the agent's choices, within the owner's request.

## Alternatives considered
- Measuring rendered rows in the virtual list: more code, and rows jump while they are measured.
- Raising the window's minimum size with the zoom: not needed, narrow layouts exist down to a stack.

## Evidence
- `pnpm verify` and `pnpm build:all` passed; `viewer-probe.mjs` passed on the release viewer.
- Release viewer, temporary home: zoom 70 to 150% changes the page's size and pixel ratio, Ctrl with
  plus, minus and 0 work, and zoom, font, text size and density are kept after a restart. A 2560 px
  screenshot at full resolution covers 2560 screen pixels at 70, 100, 110 and 150%, also when the zoom
  changes while it is open. Rows of the screenshot list take their new heights at once.
- Every view on sample data at compact, compact with text 130%, and zoom 150 and 70%.

## Consequences
- Kept in px on purpose: pictures, charts and time lanes, dots, icons, column widths, the arrows over
  a picture, the dialog's distance from the window's edge, and offsets that are half of a size.
- On a scaled display the tray preview is smaller than before, as the real icon is.
