---
id: 2026-12-30-window-video-cost
title: Video of a window costs less than frequent screenshots
date: 2026-12-30
kind: finding
summary: Recording one window at 30 frames a second on the graphics chip takes 1 to 6 % of a core and, for text, the disk space of a screenshot every 5 s, at equal or better likeness; it needs 200 to 430 MB.
tags: [video, capture, storage, performance, export]
decided-by: agent
related: [2026-12-30-window-screenshots, 2026-12-30-webp-sharp-text-grid]
---

# Video of a window costs less than frequent screenshots

## Context
The owner asked to compare the overhead, size and quality of recording an app as video with taking screenshots of it.

## Evidence
`scripts/video-cost/`: `measure.mjs`, `live-2026-12-30.csv`, `quality-2026-12-30.csv`. Edge at 1920 x 1080 on the second monitor;
the release recorder against ffmpeg 9.0.2 (`gfxcapture`, Windows Graphics Capture). Core Ultra 7 255HX, RTX 5060 Laptop,
Intel graphics. One run of 6 s for each figure (20 s at 5 s intervals), so small differences mean nothing.

| Method | Processor, % of one core: film, typing | GB an hour: film, typing | Memory, MB |
|---|---|---|---|
| Screenshot every 5 s | 1.6, 3.4 | 0.10, 0.11 | 6 to 8 |
| every 1 s | 8.3, 7.2 | 0.42, 0.61 | 8 to 16 |
| every 0.1 s | 61, 32 | 3.3, 1.7 (small changes are left out) | 9 to 27 |
| Video, 30 a second, Intel chip | 6.1, 1.5 | 1.5, 0.16 | about 220 |
| Video, 30 a second, NVIDIA chip | 1.3, 1.0 | 3.0, 0.28 | 400 to 420 |
| Video, 30 a second, processor (x264) | 84, 42 | 1.2, 0.17 | about 1000 |

The chips' video part is 20 to 27 % busy at 30 a second. From the same lossless frames, PSNR over the colours: WebP
quality 80 35.9 (film) and 30.7 dB (typing); H.264 at quality 23 on the Intel chip 38.4 and 30.8, with 12 and 1.1 KB a frame against
97 and 145 KB. A window in which nothing changes sends no frames, so a recorder must repeat the last one itself.

Not measured: battery and heat, other computers, long recordings, windows that change size, protected video, Endroll's own
code doing this.

## Consequences
Nothing is built. Proposed: screenshots stay for the record of the day; footage of a window is recorded as video on demand.

In the same change the export offers the stored WebP files first and calls PNG a copy: the owner found the PNG choice
misleading. It stays (agent's choice) because WebP support in Premiere Pro could not be confirmed, and in DaVinci
Resolve only from 20.1 (reported, not in Blackmagic's list for 20).
