---
id: 2026-12-30-webp-sharp-text-grid
title: Sharp coloured text costs a fixed time and brings colour closer
date: 2026-12-30
kind: finding
summary: The full grid of WebP quality and level with sharp text off and on; on, saving takes about 60 to 200 ms longer, files grow 4 to 14 %, colour is closer. Data and scripts are kept.
tags: [codec, webp, storage, screenshots, export]
decided-by: agent
related: [2026-12-30-webp-levels-and-quality, 2026-12-30-window-screenshots]
---

# Sharp coloured text costs a fixed time and brings colour closer

## Context
The owner asked for the whole grid with the setting off and on, and then for the results and the plotting code to be
committed without the plots. The earlier record says its script was not kept; these are its successors.

## Evidence
`scripts/webp-levels/`: `results-2026-12-30.csv` (144 measurements, both settings on the same pictures),
`results-2026-12-30-first-run.csv` (the 81 behind the earlier record; the app window showed something else then),
`measure.mjs` with the example `webp_levels` (new data) and `plot.mjs` (heat maps into `tmp/`, not in Git). Median of 3.

At quality 80 and level 2, off to on:

| Window | Size, KB | Time, ms | PSNR, dB |
|---|---|---|---|
| Film frame | 170 to 178 | 50 to 135 | 34.4 to 34.9 |
| Text page | 132 to 145 | 38 to 113 | 29.8 to 30.2 |
| Claude window | 362 to 401 | 93 to 254 | 28.5 to 29.1 |

For text and the app window, quality 80 with it on is closer in colour than quality 100 with it off. Brightness detail
(SSIM) hardly changes.

## Consequences
The defaults stay: level 2, quality 80, sharp text off.

In the same change exported images got the names `endroll_00001.png` and on, instead of the number followed by the time: only
the number may differ, and it must come last, for ffmpeg and video editors to read the files as one sequence. The
times are in the table beside them. Agent's choice.
