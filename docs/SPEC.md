---
status: active
updated: 2026-12-10
---

# Specification: endroll

Required product behavior: what must be true and why, not how. Design is in
[ARCHITECTURE.md](ARCHITECTURE.md), work in [PLAN.md](PLAN.md). Requirements and acceptance criteria
exist only here (no separate PRD or requirements document); other documents refer to their ids.
Lasting behavior only; per-change visual detail belongs in design, plan or tests.

## Objective
One person wants to know what they did on their Windows computer and where their time went.
Endroll keeps two connected records of a day: a chronological archive of screenshots taken when
activity happens (input and window changes; not a video and not an input log), and a record of time
(which application and window was in front for how long, plus time entries against projects, made
by a timer, by hand or by an agent). Success: the screenshots show the result of each meaningful
interaction, the time record answers "how long did I spend on what" without manual bookkeeping,
agents the user trusts can read and manage the time record, the recorder is barely noticeable in
CPU, GPU, memory and disk use, and both records are easy to browse together.

The application was first specified as a screenshot archive only (Activity Archive); time tracking
and agent access were added on 2026-12-10
([record](history/records/2026-12-10-time-tracking-in-one-app.md)).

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

### S4 (P1): See where the time went
Without doing anything, the user can open a day and see which applications and windows were in
front, for how long, and when they were away. Independent check: use two applications for a known
time and read matching periods and totals.

### S5 (P1): Track time against projects
The user starts a timer for a project, stops it later, corrects or adds entries by hand, lets rules
sort activity into projects, accepts suggested entries, and reads totals per project and day.

### S6 (P1): Let an agent help
An assistant the user runs (a coding agent, a desktop companion) starts and stops timers on request,
logs its own work separately, answers "what did I work on today" from the time record, and proposes
entries, through a local tool interface. It never sees screenshots.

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
| R15 | P2 | Settings cover capture timing, keyboard strategy, quality, monitor scope, excluded applications, archive location, retention age and storage size limit, and for time tracking: on or off, the idle threshold, how long activity periods are kept, and whether agents may read window titles; changes apply without restarting the recorder. | S3 |
| R16 | P2 | The viewer shows screenshot count, recording duration and storage use. | S3 |
| R17 | P2 | Retention removes the oldest entries beyond the age or size limit, images and metadata together. | S3 |
| R18 | P2 | Recording pauses itself while the session is locked or the machine sleeps and continues afterwards; display changes do not break capture. | S1 |
| R19 | P3 | Optional periodic capture while the user is present but not giving input (default 60 s, can be turned off), stopping after 5 minutes without input. | S1 |
| R20 | P1 | While time tracking is on and the user is present, the recorder records activity periods: which application and window title was in front, from when to when. A period ends when the window or its title changes (a title change inside one window is noticed at the next input), when the user goes idle (no input for the idle threshold, default 3 minutes; the period ends at the last input), on lock, sleep, pause and exit. Time away is never counted. | S4 |
| R21 | P1 | While an excluded application is in front, its time is recorded as an unnamed "Excluded" period: neither its name nor its window title is stored. | S4 |
| R22 | P2 | Screenshots and time tracking can each be paused and resumed on their own; Pause in the tray pauses both. | S3, S4 |
| R23 | P1 | The time record (periods, entries, projects, rules) is kept apart from the screenshot archive: screenshot retention, deleting screenshots and changing the archive location never remove or hide it. Its format carries a version and is upgraded in place. | S4, S5 |
| R24 | P1 | Projects can be created, renamed, given a color, archived and deleted; deleting a project keeps its entries without a project. | S5 |
| R25 | P1 | Time entries have a start, an end (none while running), an optional project and description, an owner (the user, or a named agent for the agent's own work) and the name of who created them. A timer is a running entry: starting one stops the same owner's running entry; it keeps running with every window closed and across restarts. Entries can be added for a past period, edited and deleted. An entry never ends before it starts. | S5 |
| R26 | P2 | Rules assign activity to a project by application or by text in the window title; the first matching enabled rule in priority order decides. | S5 |
| R27 | P1 | For any period the application reports time per project and per day from entries, and time per application, per window and per rule-assigned project from activity periods. The user's time and agents' own time are always reported separately. | S4, S5 |
| R28 | P2 | For a day the application suggests entries from activity that rules assign to a project, merging nearby periods and leaving out time already covered by an entry of the user; a suggestion becomes an entry only when accepted. | S5 |
| R29 | P1 | The viewer has a Time view (running timer with start and stop, the day's activity and entries on one time axis, the entry list with add, edit and delete, suggestions), a Reports view (R27 for day, week, month and custom ranges), and project and rule management. From a period or an entry the user reaches the screenshots of that time. | S4, S5 |
| R30 | P1 | A command-line program offers the time record to agents, both as a Model Context Protocol server over standard input and output and as one-shot commands that print JSON: status, timer start and stop, entries (list, add, edit, delete), projects, rules, reports, activity summaries and suggestions. It works whether or not the recorder or the viewer is running. | S6 |
| R31 | P1 | Agents never receive screenshots or their locations. Agents receive window titles only when the user has turned that on (default off) and never the identity of an excluded application. Every entry an agent creates carries the agent's name. | S6 |

## Non-functional requirements
| Id | Requirement | Measure |
|---|---|---|
| N1 | Idle recorder cost is negligible | No timers or polling while no input arrives and periodic capture is off; idle CPU about 0%; working set under 30 MB when idle |
| N2 | No WebView while the viewer is closed | No `msedgewebview2.exe` child of the application after the viewer window closes |
| N3 | The dedicated GPU is not used for recording | The recorder creates no Direct3D device |
| N4 | The viewer stays responsive with large archives | A day with 5,000 entries scrolls smoothly: rows are virtualized and thumbnails are used in lists |
| N5 | Input is never delayed by the recorder | Hook callbacks only classify and enqueue; no I/O, capture or locks held across I/O on the hook thread |
| N6 | Time tracking does not poll | Tracking adds no repeating timer: one wake-up at the idle threshold after the last input, none while the user stays idle |
| N7 | Time tracking loses little on a crash | An open period is written to disk at least every 30 s while the user is active |

## Constraints
- Windows 10/11 x64, per-user, no administrator rights, no services, no database server, no cloud.
- Rust recorder and command-line program; Tauri 2 + React + TypeScript + Vite viewer; SQLite; one
  image codec.
- Target display: 2560 x 1600 on the Intel integrated GPU.

## Out of scope
- Video or audio recording, replay of input, keystroke logging, OCR, analysis by a model inside the
  application, multiple users, an installer, capture of the secure desktop (lock screen, UAC prompts).
- Synchronization with or export to an online time tracker, billing and invoicing, and time tracking
  on other devices.

## Acceptance criteria
- [x] AC1 (R1, R2): Starting the recorder twice leaves one recorder process and opens the viewer; closing the viewer leaves the recorder and no viewer or WebView2 process; the `--exit` command ends the recorder. Check: `scripts/lifecycle-check.ps1`.
- [x] AC2 (R3, R4, R5, R7, R8): Given event sequences, the scheduler emits the expected captures (click, drag, scroll throttle plus final, typing pause, typing maximum interval, per-key, action-only, flush before a discrete input, foreground coalescing). Check: `cargo test -p end-core scheduler`.
- [x] AC3 (R5, R6): Key classification maps virtual keys to typing, action, shortcut or ignored; no key code leaves the classifier. Check: `cargo test -p end-recorder keys` and code review of `input.rs`.
- [x] AC4 (R3, R4, R5, R7, R9): With the recorder running, injected clicks, a drag, wheel scrolling, typing and an action key in a test window each produce stored entries with the right trigger, a readable image at screen resolution and the test window's title. Check: `cargo run -p end-recorder --example input_smoke`.
- [x] AC5 (R10, R17): An interrupted write leaves no entry; deleting by retention removes rows and files; a missing file is reported and its entry removed. Check: `cargo test -p end-core storage`.
- [x] AC6 (R11, R12): A full encode queue counts a dropped capture and stores nothing for it; an unchanged screen is counted as duplicate. Check: `cargo test -p end-recorder pipeline`.
- [ ] AC7 (R13, R14, R15, R16): In the viewer on a real archive: pick a day, scroll, open a screenshot at 100%, step with arrow keys, filter by application and time, pause and resume, change a setting and see the recorder apply it, read statistics. Check: `scripts/viewer-check.ps1` for images, application filter, statistics and pause/resume in the built viewer; the remaining steps by hand. Still open: time filter and a settings change against the real recorder (seen only with mock data).
- [ ] AC8 (N1, N2, N3, N6): Idle recorder CPU time does not grow over 60 s without input (periodic capture off, time tracking on); working set is reported; no Direct3D module is loaded in the recorder. Check: `scripts/idle-check.ps1` on an untouched machine. Still open: the CPU measure, which has only been taken while the machine was in use.
- [ ] AC9 (R18): Lock and unlock, and sleep and resume, stop and restart captures and end and restart activity periods. Check: manual; touchpad scrolling and taps on the built-in Precision Touchpad likewise need a manual check with the diagnostics counters.
- [x] AC10 (R20, R21, R22, N6, N7): Given sequences of foreground changes, input, idle time, lock, pause and exit, the tracker writes the expected periods (ends at last input when idle, nothing while away, "Excluded" without name or title, periodic flush) and asks for a wake-up only while a period is open. Check: `cargo test -p end-recorder tracker`.
- [x] AC11 (R23, R24, R25, R26, R27, R28): The time record keeps its rules: one running entry per owner, no entry ending before it starts, project deletion keeps entries, rule priority, reports that clip periods and entries to the asked range and separate owners, suggestions that merge nearby periods and skip covered time, and an older format upgraded in place. Check: `cargo test -p end-time`.
- [x] AC12 (R30, R31): Driven over standard input and output, the command-line program answers the MCP handshake, lists its tools and runs them against a temporary home; one-shot commands print the same results as JSON; window titles are absent unless the setting is on and an excluded application is never named; nothing returns screenshot data. Check: `cargo test -p end-cli` and `scripts/mcp-check.ps1` on the release build.
- [ ] AC13 (R20, R22): With the release recorder running, alternating between two test windows for known times produces periods with their application and title whose durations match within 2 s, and pausing tracking alone stops periods while screenshots continue. Check: `scripts/tracking-check.ps1`. Still open: the script covers periods, titles and their removal for agents; pausing tracking alone was seen once in a debug run and is not in the script.
- [ ] AC14 (R29, R15): In the built viewer on real data: start and stop a timer, add, edit and delete an entry, create a project and a rule, accept a suggestion, read a report for a day and a week, jump from a period to its screenshots, and change the tracking settings. Check: `scripts/viewer-check.ps1` for the Time and Reports views; the remaining steps by hand. Still open: the script starts and stops a timer and reads a report in the built viewer; the other steps were seen with sample data only.

## Open questions
- None.

## Changing this specification
Requirement changes need the user's agreement. Record the reason as a history record and, if an earlier
requirement is replaced, say which one. Refine a covered requirement in place; never renumber or reuse ids.
