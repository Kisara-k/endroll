---
id: 2026-12-30-window-video-recording
title: Windows are recorded by a program of their own, with Media Foundation after wcap
date: 2026-12-30
kind: decision
summary: A window can be recorded as a video beside its screenshots, which stay the default; a helper program ported from wcap and displayrecorder does it, with OBS Studio's behaviour as the model.
tags: [video, capture, windows, footage, dependencies]
decided-by: owner
related: [2026-12-30-window-video-cost, 2026-12-30-window-screenshots]
---

# Windows are recorded by a program of their own, with Media Foundation after wcap

## Context
The owner asked for video recording with screenshots staying "the main and default functionality", and to look at open
source recorders first and copy what works instead of building from scratch. Everything below that is the agent's choice.

## Options considered
Read in source, not run:
- **[wcap](https://github.com/mmozeiko/wcap)** (public domain, aa25ccb): small, records a window with the system's own encoder
  and the sound of one application. Chosen as the base.
- **[displayrecorder](https://github.com/robmikh/displayrecorder)** (MIT, 8c93e54): Rust; scaling and colours by the chip's video part. Chosen for that.
- **[OBS Studio](https://github.com/obsproject/obs-studio)** (GPL-2.0, e34d7ce): cannot be copied into an MIT program. Copied as behaviour: an even
  frame rate with repeated pictures, a file that survives a crash, encoding by quality. Controlling an installed OBS needs it installed.
- **[windows-capture](https://github.com/NiiightmareXD/windows-capture)** 2.0.1: queues surfaces the system reuses and ignores sound times. Rejected.
- **ffmpeg**: large, no sound of one application, sends no frames for a still window. Rejected.
- **[Cap](https://github.com/CapSoftware/Cap)**: AGPL. Rejected.

## Decision
- `endroll-video.exe` (crate `end-video`), one for each recording: the recorder keeps its memory and loads no graphics driver.
- 30 frames a second, quality Standard (quantizer 23; High is 19), no sound, with the pointer, unless set otherwise.
- Independent of the screenshots switch, of Pause and of the locked screen: it runs from click to click. Screenshots are not changed by it;
  an option looks at a recorded window every 5 s at most.
- Not touched by the storage limits. No deletion in the viewer: it shows the file in its folder.
- Agents cannot start one or change its settings.

## Evidence
Core Ultra 7 255HX with Intel graphics and an RTX 5060 Laptop, Edge with a page that counts its frames, one run each:
- 1906 x 992: 4.8 % of a core at 30 and 6.2 % at 60 a second on the Intel chip, 5.9 and 8.0 % on NVIDIA; no frame left out; 167 MB (at 1266 x 712).
- Sound 26 to 64 ms before the picture. Colours off by 8 of 255 at most, on both chips and the processor.
- 40 screenshots drawn from the same window during a video: every frame in its place, none repeated.
- NVIDIA's encoder accepts settings after its input type is set but then writes a broken file: they go in with the type.

## Consequences
Open risks: videos fill the disk until the user deletes them; finishing one needs its size again for a moment; a video goes on while the screen is locked.
Not tested: HDR, Store applications, sleep in the middle, hours of recording, other computers.
