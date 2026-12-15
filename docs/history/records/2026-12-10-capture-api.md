---
id: 2026-12-10-capture-api
title: Capture with GDI BitBlt, no Direct3D device
date: 2026-12-10
kind: decision
summary: Screens are copied with GDI BitBlt into a DIB section; Windows.Graphics.Capture and DXGI duplication were rejected for cost and GPU use.
tags: [capture, gdi, gpu]
decided-by: agent
---

# Capture with GDI BitBlt, no Direct3D device

## Context
A capture happens at most a few times per second, usually far less. The machine has an integrated
and a dedicated GPU, and the dedicated one must stay asleep.

## Decision
Copy the active monitor (or all monitors) with `BitBlt` from the screen DC into a 32-bit DIB
section, in a per-monitor-v2 DPI-aware process so pixels are native.

## Alternatives considered
- Windows.Graphics.Capture: needs a Direct3D device and a frame pool held open, shows a capture
  border unless disabled on recent builds, and adds WinRT machinery. Better for streams, not for
  occasional stills.
- DXGI Desktop Duplication: also needs a Direct3D device per adapter, must be recreated on mode
  changes and lock, and its dirty-rectangle benefits do not matter at this rate.
Both risk creating a device on the wrong adapter; GDI creates none.

## Evidence
- verified: `codec_bench` example: a 2160 x 3840 monitor is captured in about 100 ms; the
  2560 x 1600 panel produces 2560 x 1600 images.
- verified: `scripts/idle-check.ps1` lists no d3d, dxgi or vendor graphics module in the recorder.

## Consequences
Content protected from capture and some hardware overlays (protected video) appear black. The
secure desktop cannot be captured, which is intended.
