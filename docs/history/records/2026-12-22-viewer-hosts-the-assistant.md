---
id: 2026-12-22-viewer-hosts-the-assistant
title: The viewer program hosts the AI, the requests and the connection
date: 2026-12-22
kind: decision
summary: Everything new runs in endroll-viewer.exe, which gains a windowless background start; the recorder gets no network code.
tags: [architecture, viewer, recorder, franziska]
decided-by: agent
related: [2026-12-10-process-architecture, 2026-12-22-franziska-full-access]
---

# The viewer program hosts the AI, the requests and the connection

## Context
Endroll has three programs. The recorder is a plain Win32 process with no async runtime and an
idle-cost limit (N1); the command-line program runs only while an agent uses it; the viewer ran
only while its window was open (R2, N2). The shared library needs tokio, HTTP and a window to open.

## Decision
The agent chose the viewer program as the host of the Assistant, the models, the requests, the
Models page, the History view and the connection for Franziska, because it already has the UI and
an async runtime and the recorder must stay lean. It gains `--background`: no window and no
WebView until something is to be shown; it registers itself for Franziska and ends after ten idle
minutes. With a window closed it stays only while a request is working or it was started for her.

## Alternatives considered
- The recorder as host: always running, but breaks N1 and N3's spirit and has no window.
- A fourth program for the connection: one more process and a second copy of the engine.
- Keeping the viewer window hidden instead of not creating it: a WebView would stay loaded (N2).

## Evidence
Verified in code 2026-12-22: the window is declared in `src-tauri/tauri.conf.json`; the recorder
has no tokio in `crates/recorder/Cargo.toml`.

## Consequences
SPEC R2 refined, R55, N9, AC31. Open risks, not accepted by the owner: Franziska's requests need
this process running in the background; Sort activity for a finished day runs only at its next
start; ten minutes is a guess.
