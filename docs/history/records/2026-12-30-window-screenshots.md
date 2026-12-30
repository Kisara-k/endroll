---
id: 2026-12-30-window-screenshots
title: A window's own picture is the default screenshot
date: 2026-12-30
kind: decision
summary: Screenshots show the active window by printing it with its menus laid over it; watched windows get their own; the screen cut-out and whole monitors stay as choices.
tags: [screenshots, capture, windows, footage]
decided-by: owner
owner-words: "keeping it at like a secondary level and primarily having it screenshot just the window" (2026-12-30)
related: [2026-12-10-capture-api, 2026-12-23-screenshots-off-by-default]
---

# A window's own picture is the default screenshot

## Context
The owner uses screenshots as footage for videos and wants clean pictures of one window, of several windows
independently, and standard window sizes. Windows often lie partly under others. The owner asked to test both ways of
taking a window and to be able to keep one or both.

## Decision
The owner chose the window first and the whole screen second. The agent chose the rest: `PrintWindow` with
`PW_RENDERFULLCONTENT`, with the window's open menus and dialogs printed and laid over it, for focused and covered windows alike; the
cut-out of the screen as a setting, as a second picture, and as the way out when a program prints nothing; watching only
while screenshots are on; sizes meant as the size of the picture; kept screenshots neither removed nor counted by
the limits; agents cannot change which windows are watched.

## Alternatives considered
- Cut out of the screen when focused, print otherwise (the owner's idea): menus are in the picture either way, but anything on top,
  such as a notification, gets into the cut-out.
- Windows.Graphics.Capture: needs a Direct3D device (N3) and draws a border unless allowed otherwise.
- Resizing by a separate tool (Sizer, PowerToys FancyZones): the sizes and the list of watched windows belong together.

## Evidence
Trial of 2026-12-30 on six open windows, a covered browser window and an open menu:
[plan of M11](../../plans/archive/m11-window-capture.md#trial-2026-12-30-script-on-the-owners-machine-not-kept).

## Consequences
SPEC R85 to R89. `PrintWindow` waits for the other program, so it runs on a thread that can be left behind. The flag is
missing from Microsoft's page of the function. Protected content stays black.
