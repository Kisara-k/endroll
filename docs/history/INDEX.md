# History index

One line per record in `records/`, oldest first. Format and rules: [README.md](README.md).
Read this first, then open only the records you need.

<!-- history-index:start -->
- 2026-12-10 | decision | [Capture with GDI BitBlt, no Direct3D device](records/2026-12-10-capture-api.md) - Screens are copied with GDI BitBlt into a DIB section; Windows.Graphics.Capture and DXGI duplication were rejected for cost and GPU use. [tags: capture, gdi, gpu]
- 2026-12-10 | decision | [Lossy WebP quality 80 as the only codec](records/2026-12-10-image-codec.md) - Screenshots are stored as lossy WebP (quality 80, method 2); JPEG was about three times faster but 50 to 100 percent larger; sharp chroma is optional. [tags: codec, webp, storage]
- 2026-12-10 | decision | [Low-level hooks plus Raw Input for the touchpad](records/2026-12-10-input-mechanisms.md) - Mouse and keyboard come from low-level hooks, window changes from a WinEvent hook, touchpad scrolling additionally from Raw Input HID reports. [tags: input, hooks, touchpad]
- 2026-12-10 | decision | [Two processes, a Win32 recorder and a separate Tauri viewer](records/2026-12-10-process-architecture.md) - The recorder is a plain Win32 process; the Tauri viewer is a second executable it spawns, controlled over a named pipe. [tags: architecture, recorder, viewer, ipc]
- 2026-12-10 | decision | [Time tracking inside the application, renamed Chronicle](records/2026-12-10-time-tracking-in-one-app.md) - Time tracking and agent access are built into the former Activity Archive, in a separate database written by the existing recorder; an online tracker and a separate application were rejected; the application is renamed Chronicle. [tags: architecture, time-tracking, agents, mcp, naming]
- 2026-12-15 | decision | [Renamed Endroll; countdowns from tray-timer and tracker features built in, no online tracker](records/2026-12-15-endroll-countdowns-and-tracker-features.md) - Chronicle becomes Endroll, takes tray-timer's countdowns into the recorder, and gains tags, continue, away handling and CSV exchange instead of a Toggl API link. [tags: naming, countdown, tray, time-tracking, toggl, franziska]
<!-- history-index:end -->
