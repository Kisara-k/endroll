---
id: 2026-12-30-webp-levels-and-quality
title: Slower WebP levels save little below quality 100
date: 2026-12-30
kind: finding
summary: Measured on a film frame, a text page and an app window; the encoder's level changes size by a few percent and never the likeness, except at quality 100, where level 4 halves text and app windows.
tags: [codec, webp, storage, screenshots]
decided-by: agent
related: [2026-12-10-image-codec, 2026-12-30-window-screenshots]
---

# Slower WebP levels save little below quality 100

## Context
The owner asked whether a slower encoder setting would give better pictures or smaller files, at other qualities and for
other kinds of windows than one page at quality 80.

## Evidence
Size in KB and time in ms (median of 3), one core, sharp text off. Film: a live-action frame of Tears of Steel, 1904 x 1072. Text: a page
of plain text, 1904 x 1072. App: the Claude window, 2560 x 1515. Script not kept.

| Quality | Film, level 2 | level 4 | level 6 | Text, level 2 | level 4 | level 6 | App, level 2 | level 4 | level 6 |
|---|---|---|---|---|---|---|---|---|---|
| 50 | 96, 47 | 90, 108 | 86, 182 | 100, 44 | 97, 85 | 96, 143 | 241, 86 | 233, 173 | 230, 308 |
| 65 | 117, 49 | 110, 111 | 105, 198 | 110, 42 | 107, 87 | 106, 145 | 268, 86 | 261, 178 | 257, 315 |
| 80 | 170, 56 | 162, 124 | 149, 241 | 134, 44 | 131, 91 | 129, 149 | 325, 93 | 317, 184 | 314, 322 |
| 90 | 340, 72 | 340, 153 | 316, 376 | 172, 46 | 170, 94 | 169, 156 | 428, 102 | 421, 198 | 418, 340 |
| 95 | 560, 95 | 569, 186 | 542, 484 | 207, 60 | 204, 100 | 203, 161 | 513, 125 | 504, 207 | 501, 342 |
| 100 | 1016, 119 | 766, 208 | 757, 595 | 538, 67 | 247, 102 | 247, 166 | 1350, 143 | 617, 218 | 615, 372 |

Likeness (SSIM of brightness) of the film frame at level 2: 0.942, 0.949, 0.959, 0.979, 0.990, 0.995 from quality 50 to 100; text and app
are above 0.994 at every quality. At one quality the levels differ by 0.004 at most.

## Consequences
Level 2 stays. Nothing in the app was changed. Level 4 would pay only at quality 100.
