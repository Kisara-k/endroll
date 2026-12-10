---
status: active
updated: 2026-12-10
---

# Specification: activity-archive

Required product behavior: what must be true and why, not how. Design is in
[ARCHITECTURE.md](ARCHITECTURE.md), work in [PLAN.md](PLAN.md). Requirements and acceptance criteria
exist only here (no separate PRD or requirements document); other documents refer to their ids.
Lasting behavior only; per-change visual detail belongs in design, plan or tests.

## Objective
One person wants to review what they did on their Windows computer during a day and reconstruct the
order of their work. The application keeps a chronological archive of screenshots taken when
activity happens (input and window changes), not a video and not an input log. Success: the archive
shows the result of each meaningful interaction, the recorder is barely noticeable in CPU, GPU,
memory and disk use, and the archive is easy to browse.

## Users and scenarios

### S1 (P1): Record activity in the background
The user starts the application once. A tray icon appears and screenshots are stored as they click,
type, scroll and switch windows. Independent check: run the recorder, interact, and find matching
rows and image files in the archive.

### S2 (P1): Review a day
The user opens the viewer from the tray, picks a day, scrolls its screenshots in time order, opens
one at full resolution, steps to the next and previous, and filters by application or time.
Independent check: open the viewer on an archive with data.

### S3 (P2): Control and tune
The user pauses and resumes recording, changes capture timing, keyboard strategy, quality, archive
location and storage limits, and reads basic statistics.

## Functional requirements
| Id | Priority | Requirement | Scenario |
|---|---|---|---|
| R1 | P1 | The recorder runs as one background process with a tray icon offering Open viewer, Pause/Resume and Exit. A second start does not create a second recorder. | S1 |
| R2 | P1 | Closing the viewer leaves recording running and leaves no WebView process; reopening focuses or reopens the single viewer; Exit from the tray stops and ends the recorder. | S1, S2 |
| R3 | P1 | A screenshot is taken after a completed click or touchpad tap and after a drag; plain pointer movement takes none. | S1 |
| R4 | P1 | During continuous scrolling (wheel or touchpad) a screenshot is taken at most once per 500 ms (configurable), plus one of the final position. | S1 |
| R5 | P1 | Keyboard strategy is configurable: capture after a typing pause (default; with a periodic capture during long typing at a configurable maximum interval), capture per keypress with coalescing, or ignore typing keys. In every mode action keys, navigation keys and completed shortcuts trigger a capture and modifier-only input does not. | S1 |
| R6 | P1 | The characters typed are never stored, in memory beyond classification or on disk. | S1 |
| R7 | P1 | A screenshot is taken after the foreground window changes. | S1 |
| R8 | P1 | Capture delays are configurable and chosen so a screenshot normally shows the result of the interaction; overlapping requests are coalesced by one scheduler without losing clearly distinct states (text typed before a click or Enter is captured before it can disappear). | S1 |
| R9 | P1 | Screenshots are stored at native display resolution as compressed files, with metadata: capture time, application and window title of the foreground window at capture, image location, trigger. | S1 |
| R10 | P1 | An archive entry exists only for a completely written image; entries whose file is gone are not shown as valid. | S1, S2 |
| R11 | P1 | Image processing never blocks input monitoring; buffering is bounded; a capture dropped because the pipeline is saturated is counted and visible, never recorded as stored. | S1 |
| R12 | P2 | Screens identical to the previous stored capture are not stored again; screens that differ, even in a small region, are stored. | S1 |
| R13 | P1 | The viewer browses screenshots by day and time, shows one at full resolution, steps between screenshots, filters by application and time of day, and shows application and window information. | S2 |
| R14 | P2 | The viewer starts, pauses and resumes recording and shows the recorder state. | S3 |
| R15 | P2 | Settings cover capture timing, keyboard strategy, quality, monitor scope, excluded applications, archive location, retention age and storage size limit; changes apply without restarting the recorder. | S3 |
| R16 | P2 | The viewer shows screenshot count, recording duration and storage use. | S3 |
| R17 | P2 | Retention removes the oldest entries beyond the age or size limit, images and metadata together. | S3 |
| R18 | P2 | Recording pauses itself while the session is locked or the machine sleeps and continues afterwards; display changes do not break capture. | S1 |
| R19 | P3 | Optional periodic capture while the user is present but not giving input (default 60 s, can be turned off), stopping after 5 minutes without input. | S1 |

## Non-functional requirements
| Id | Requirement | Measure |
|---|---|---|
| N1 | Idle recorder cost is negligible | No timers or polling while no input arrives and periodic capture is off; idle CPU about 0%; working set under 30 MB when idle |
| N2 | No WebView while the viewer is closed | No `msedgewebview2.exe` child of the application after the viewer window closes |
| N3 | The dedicated GPU is not used for recording | The recorder creates no Direct3D device |
| N4 | The viewer stays responsive with large archives | A day with 5,000 entries scrolls smoothly: rows are virtualized and thumbnails are used in lists |
| N5 | Input is never delayed by the recorder | Hook callbacks only classify and enqueue; no I/O, capture or locks held across I/O on the hook thread |

## Constraints
- Windows 10/11 x64, per-user, no administrator rights, no services, no database server, no cloud.
- Rust recorder; Tauri 2 + React + TypeScript + Vite viewer; SQLite metadata; one image codec.
- Target display: 2560 x 1600 on the Intel integrated GPU.

## Out of scope
- Video or audio recording, replay of input, keystroke logging, OCR, AI analysis, cloud sync,
  multiple users, an installer, capture of the secure desktop (lock screen, UAC prompts).

## Acceptance criteria
- [x] AC1 (R1, R2): Starting the recorder twice leaves one recorder process and opens the viewer; closing the viewer leaves the recorder and no viewer or WebView2 process; the `--exit` command ends the recorder. Check: `scripts/lifecycle-check.ps1`.
- [x] AC2 (R3, R4, R5, R7, R8): Given event sequences, the scheduler emits the expected captures (click, drag, scroll throttle plus final, typing pause, typing maximum interval, per-key, action-only, flush before a discrete input, foreground coalescing). Check: `cargo test -p aa-core scheduler`.
- [x] AC3 (R5, R6): Key classification maps virtual keys to typing, action, shortcut or ignored; no key code leaves the classifier. Check: `cargo test -p aa-recorder keys` and code review of `input.rs`.
- [x] AC4 (R3, R4, R5, R7, R9): With the recorder running, injected clicks, a drag, wheel scrolling, typing and an action key in a test window each produce stored entries with the right trigger, a readable image at screen resolution and the test window's title. Check: `cargo run -p aa-recorder --example input_smoke`.
- [x] AC5 (R10, R17): An interrupted write leaves no entry; deleting by retention removes rows and files; a missing file is reported and its entry removed. Check: `cargo test -p aa-core storage`.
- [x] AC6 (R11, R12): A full encode queue counts a dropped capture and stores nothing for it; an unchanged screen is counted as duplicate. Check: `cargo test -p aa-recorder pipeline`.
- [ ] AC7 (R13, R14, R15, R16): In the viewer on a real archive: pick a day, scroll, open a screenshot at 100%, step with arrow keys, filter by application and time, pause and resume, change a setting and see the recorder apply it, read statistics. Check: `scripts/viewer-check.ps1` for images, application filter, statistics and pause/resume in the built viewer; the remaining steps by hand. Still open: time filter and a settings change against the real recorder (seen only with mock data).
- [ ] AC8 (N1, N2, N3): Idle recorder CPU time does not grow over 60 s without input (periodic capture off); working set is reported; no Direct3D module is loaded in the recorder. Check: `scripts/idle-check.ps1` on an untouched machine. Still open: the CPU measure, which has only been taken while the machine was in use.
- [ ] AC9 (R18): Lock and unlock, and sleep and resume, stop and restart captures. Check: manual; touchpad scrolling and taps on the built-in Precision Touchpad likewise need a manual check with the diagnostics counters.

## Open questions
- None.

## Changing this specification
Requirement changes need the user's agreement. Record the reason as a history record and, if an earlier
requirement is replaced, say which one. Refine a covered requirement in place; never renumber or reuse ids.
