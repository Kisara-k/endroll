---
id: 2026-12-10-process-architecture
title: Two processes, a Win32 recorder and a separate Tauri viewer
date: 2026-12-10
kind: decision
summary: The recorder is a plain Win32 process; the Tauri viewer is a second executable it spawns, controlled over a named pipe.
tags: [architecture, recorder, viewer, ipc]
decided-by: agent
---

# Two processes, a Win32 recorder and a separate Tauri viewer

## Context
Recording must continue with no WebView alive, a second start must not create a second recorder,
and the background cost must be minimal.

## Decision
`activity-archive.exe` is a Win32 process with no UI toolkit (tray icon, hooks, capture, storage).
`activity-archive-viewer.exe` is a Tauri 2 application that exists only while its window is open.
A named mutex makes the recorder single-instance; a second start asks the running one to open the
viewer. Control is one JSON line each way over a named pipe. Both read and write the SQLite
archive directly (WAL).

## Alternatives considered
- One Tauri process that destroys its window when closed: the Tauri runtime and its tray stay
  loaded, and whether WebView2 processes end depends on runtime behavior that would need checking on
  every upgrade. Rejected for idle cost and certainty.
- Recorder as a Windows service: cannot capture the interactive desktop or hook input from
  session 0. Rejected.
- The viewer asking the recorder for all data over the pipe: more protocol for no benefit, since
  SQLite WAL already supports a second reader. Rejected.

## Evidence
- verified: `scripts/lifecycle-check.ps1` on the release build: one recorder after two starts, no
  viewer or WebView2 process after closing the window, recorder still running, `--exit` ends it.
- verified: recorder working set about 14 MB with 11 to 12 threads and no graphics modules loaded.

## Consequences
Two executables must stay side by side. The viewer cannot receive pushed events; it polls status
while its window is open.
