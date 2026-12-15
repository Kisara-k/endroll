---
id: 2026-12-10-input-mechanisms
title: Low-level hooks plus Raw Input for the touchpad
date: 2026-12-10
kind: decision
summary: Mouse and keyboard come from low-level hooks, window changes from a WinEvent hook, touchpad scrolling additionally from Raw Input HID reports.
tags: [input, hooks, touchpad]
decided-by: agent
---

# Low-level hooks plus Raw Input for the touchpad

## Context
Triggers are clicks, taps, drags, wheel and touchpad scrolling, keys and window changes, across all
applications, without storing what was typed and without delaying input.

## Decision
- `WH_MOUSE_LL` and `WH_KEYBOARD_LL` on a dedicated thread with raised priority. The callback
  classifies (a key becomes typing, action, shortcut or ignored), sends the class over a channel and
  returns.
- `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` for window changes.
- Raw Input for the Precision Touchpad collection (usage page 0x0D, usage 0x05) on its own thread:
  two or more moving contacts count as scrolling. Many applications receive touchpad scrolling as
  pointer messages that never pass the mouse hook as wheel events, so the hook alone is not enough.
- Hooks are re-installed after unlock, resume and display changes, and when window changes arrive
  with no hook events, because Windows removes a hook whose callback was too slow without notice.

## Alternatives considered
- Raw Input for everything: delivers mouse and keyboard too, but gives device-relative data and no
  simple click or drag semantics; the hooks are simpler for those. Kept only for the touchpad.
- Polling `GetAsyncKeyState` or `GetLastInputInfo`: polling is excluded by the requirements.
- UI Automation events: heavy, cross-process and slow in many applications. Rejected.

## Evidence
- verified: `cargo run -p aa-recorder --example input_smoke` with injected input: click, drag,
  wheel throttle plus final capture, typing pause, shortcut, window change; modifier-only input
  produced nothing.
- reported: Microsoft Learn, LowLevelMouseProc (hook timeout and silent removal) and the Precision
  Touchpad HID collection pages.
- unknown: the Raw Input touchpad path on real hardware; injected input cannot produce it.

## Consequences
Input in elevated windows is not seen by a non-elevated recorder (UIPI). Hook callbacks must stay
trivial.
