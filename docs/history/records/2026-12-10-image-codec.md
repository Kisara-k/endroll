---
id: 2026-12-10-image-codec
title: Lossy WebP quality 80 as the only codec
date: 2026-12-10
kind: decision
summary: Screenshots are stored as lossy WebP (quality 80, method 2); JPEG was about three times faster but 50 to 100 percent larger; sharp chroma is optional.
tags: [codec, webp, storage]
decided-by: agent
---

# Lossy WebP quality 80 as the only codec

## Context
One default codec was wanted, with JPEG and WebP as candidates. Encoding is asynchronous on a
low-priority thread, so size matters more than speed as long as the queue keeps up.

## Decision
Lossy WebP through libwebp, quality 80 (configurable), method 2. Sharp chroma conversion is an
opt-in setting. Thumbnails are WebP at quality 60 stored in the database.

## Alternatives considered
Measured on a 2160 x 3840 desktop (text and UI), release build:

| Codec | Encode time | Size |
|---|---|---|
| WebP q80 method 2 | 304 to 355 ms | 699 KB |
| WebP q80 method 2, sharp chroma | 930 to 995 ms | 776 KB |
| WebP q80 method 4, sharp chroma | about 1300 ms | 752 KB |
| JPEG q80 4:4:4 | 117 to 121 ms | 1400 KB |
| JPEG q80 4:2:0 | 56 to 68 ms | 1051 KB |

- JPEG: faster, but 1.5 to 2 times the storage, and 4:2:0 blurs colored text.
- Sharp chroma by default: three times the encode time for an improvement only visible on small
  colored text. Made optional.
- Lossless WebP or PNG: several times larger for desktop content with photos or video.

## Evidence
- verified: `cargo run --release -p aa-recorder --example codec_bench`, two runs, figures above.
- verified: a 2560 x 1600 capture stores at roughly 100 to 150 KB.

## Consequences
Roughly three full-resolution captures per second can be encoded on one core at 2560 x 1600;
beyond that the bounded queue replaces intermediate frames and counts them as dropped.
