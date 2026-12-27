---
status: active
updated: 2026-12-27
---

# Specification: endroll

Required product behavior: what must be true and why, not how. Design is in
[ARCHITECTURE.md](ARCHITECTURE.md), work in [PLAN.md](PLAN.md). Requirements and acceptance criteria
exist only here (no separate PRD or requirements document); other documents refer to their ids.
Lasting behavior only; per-change visual detail belongs in design, plan or tests.

## Vision
Endroll is to become a complete focus and productivity suite for one person on Windows: it helps
them decide where their attention goes, protects it while they work, and shows honestly where it
went. The record of time below is its foundation. The vision guides choices and requires nothing by
itself; what could come next is in [directions/](directions/README.md)
([record](history/records/2026-12-27-focus-and-productivity-suite.md)).

## Objective
One person wants to know what they did on their Windows computer and where their time went.
Endroll keeps two connected records of a day: an optional chronological archive of screenshots
taken when activity happens while the user has them turned on (input and window changes; not a video
and not an input log), and a record of time (which application and window was in front for how long, plus time entries against projects, made
by a timer, by hand or by an agent). Success: the screenshots show the result of each meaningful
interaction, the time record answers "how long did I spend on what" without manual bookkeeping,
agents the user trusts can read and manage the time record, the recorder is barely noticeable in
CPU, GPU, memory and disk use, and both records are easy to browse together.

The application was first specified as a screenshot archive only (Activity Archive); time tracking
and agent access were added on 2026-12-10
([record](history/records/2026-12-10-time-tracking-in-one-app.md)). On 2026-12-15 it was renamed
from Chronicle to Endroll, took over the countdown timers of the separate tray-timer application and
gained the everyday features of an online time tracker without depending on one
([record](history/records/2026-12-15-endroll-countdowns-and-tracker-features.md)). On 2026-12-22 it
gained an instruction box with its own AI, a history of changes with undo, models chosen by the
user, and an interface made for connected agents (records
[assistant](history/records/2026-12-22-assistant-does-the-work.md),
[undo](history/records/2026-12-22-track-and-undo.md),
[models](history/records/2026-12-22-models-are-settings.md),
[connected agents](history/records/2026-12-22-franziska-full-access.md)).

## Users and scenarios

### S1 (P1): Record activity in the background
The user starts the application once. A tray icon appears and the windows in front are recorded. For
something important the user turns screenshots on, and they are stored as they click, type, scroll
and switch windows. Independent check: turn screenshots on, interact, and find matching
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

### S7 (P1): Count down
The user starts a countdown (a focus block, a break, tea) from the tray, the viewer or a shortcut.
The tray icon shows how much is left, a notification says when it is over, and several countdowns
can run at once.

### S8 (P2): Keep the time record honest and portable
The user labels entries with tags, continues an earlier entry with one click, starts and stops the
timer from the tray or a shortcut, is asked about time spent away while the timer ran, and moves
entries to and from an online tracker as a file.

### S9 (P1): Tell Endroll what to do
The user types into an instruction box: "What did I do on Tuesday?", "Fix last week's timesheet",
"Put everything in Blender under Hearthvale from now on". Endroll's own AI (the Assistant) works out
the steps. A question gets an answer with the application's own figures; a request gets done and is
shown with Undo. Independent check: tests with a scripted model; the viewer with a live model.

### S10 (P1): Have unmatched activity sorted
Activity that no assignment and no rule matched is sorted into projects by a model, after each day
or when asked. Clear cases are assigned and marked as sorted by AI, unclear ones wait in a short
list for the user, and something that keeps repeating becomes a rule so the model is not needed for
it again.

### S11 (P1): Undo anything
The user opens the history, sees every change to entries, projects, tags, rules, assignments,
countdowns and settings with who made it (the user in the viewer or the tray, an agent, Endroll's
AI, a connected agent), and undoes one change or everything one request did.

### S12 (P1): Let a connected agent use Endroll
A connected agent reads what the user can read in Endroll, starts a timer directly, hands "fix last week's
timesheet" to Endroll's own AI, starts Endroll when it is closed, opens it at a review, and shows or
changes a setting when told to. The work, the review and the history are the same as when the user
types the instruction in Endroll.

### S13 (P2): Choose the models
On a Models page the user connects providers, defines presets and picks the preset each of
Endroll's AI tasks uses. No model is built in.

## Functional requirements
| Id | Priority | Requirement | Scenario |
|---|---|---|---|
| R1 | P1 | The recorder runs as one background process with a tray icon offering Open viewer, Pause/Resume and Exit. A second start does not create a second recorder. | S1 |
| R2 | P1 | Closing the viewer leaves recording running and leaves no WebView process; reopening focuses or reopens the single viewer; Exit from the tray stops and ends the recorder. The viewer program itself may keep running without a window and without a WebView while a request is working or while it was started for a connected agent (R55). | S1, S2 |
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
| R15 | P2 | Settings cover capture timing, keyboard strategy, quality, monitor scope, excluded applications, archive location, retention age and storage size limit, and for time tracking: on or off, the idle threshold, how long activity periods are kept, whether agents may read window titles, and whether Endroll's AI may read window titles (default off, R54); changes apply without restarting the recorder. Models are chosen on the Models page (R51). | S3 |
| R16 | P2 | The viewer shows screenshot count, recording duration and storage use. | S3 |
| R17 | P2 | Retention removes the oldest entries beyond the age or size limit, images and metadata together. | S3 |
| R18 | P2 | Recording pauses itself while the session is locked or the machine sleeps and continues afterwards; display changes do not break capture. | S1 |
| R19 | P3 | Optional periodic capture while the user is present but not giving input (default 60 s, can be turned off), stopping after 5 minutes without input. | S1 |
| R20 | P1 | While time tracking is on and the user is present, the recorder records activity periods: which application and window title was in front, from when to when. A period ends when the window or its title changes (a title change inside one window is noticed at the next input), when the user goes idle (no input for the idle threshold, default 3 minutes; the period ends at the last input), on lock, sleep, pause and exit. Time away is never counted. | S4 |
| R21 | P1 | While an excluded application is in front, its time is recorded as an unnamed "Excluded" period: neither its name nor its window title is stored. | S4 |
| R22 | P1 | Screenshots are optional: off at every start of the recorder, turned on and off by the user in the tray menu or the viewer, and on only until then or until the recorder ends. Time tracking runs without them. Each can be switched on its own; Pause stops both, and Resume brings screenshots back only when that pause stopped them. R3 to R12 and R19 apply while screenshots are on. | S3, S4 |
| R23 | P1 | The time record (periods, entries, projects, rules, assignments) is kept apart from the screenshot archive: screenshot retention, deleting screenshots and changing the archive location never remove or hide it. Its format carries a version and is upgraded in place. The history of changes (R48) is a separate file beside it and is equally untouched by screenshot retention. | S4, S5 |
| R24 | P1 | Projects can be created, renamed, given a color, archived and deleted; deleting a project keeps its entries without a project. | S5 |
| R25 | P1 | Time entries have a start, an end (none while running), an optional project and description, an owner (the user, or a named agent for the agent's own work) and the name of who created them. A timer is a running entry: starting one stops the same owner's running entry; it keeps running with every window closed and across restarts. Entries can be added for a past period, edited and deleted. An entry never ends before it starts. | S5 |
| R26 | P2 | Rules assign activity to a project by application or by text in the window title; the first matching enabled rule in priority order decides. Refined by R46: an explicit assignment decides before any rule, and a rule may carry a start time. | S5 |
| R27 | P1 | For any period the application reports time per project and per day from entries, and time per application, per window and per assigned project (by assignment or rule, R46) from activity periods. The user's time and agents' own time are always reported separately. | S4, S5 |
| R28 | P2 | For a day the application suggests entries from activity that assignments or rules assign to a project, merging nearby periods and leaving out time already covered by an entry of the user; a suggestion becomes an entry only when accepted. | S5 |
| R29 | P1 | The viewer has a Time view (running timer with start and stop, the day's activity and entries on one time axis, the entry list with add, edit and delete, suggestions), a Reports view (R27 for day, week, month and custom ranges), and project and rule management. From a period or an entry the user reaches the screenshots of that time. | S4, S5 |
| R30 | P1 | A command-line program offers the time record to agents, both as a Model Context Protocol server over standard input and output and as one-shot commands that print JSON: status, timer start and stop, entries (list, add, edit, delete), projects, rules, reports, activity summaries and suggestions. It works whether or not the recorder or the viewer is running. | S6 |
| R31 | P1 | Through the command-line program (R30), agents never receive screenshots or their locations. They receive window titles only when the user has turned that on (default off) and never the identity of an excluded application. Every entry an agent creates carries the agent's name. A connected agent's own interface is R52 to R54. | S6 |
| R32 | P1 | Countdowns: any number of named countdowns, each with a duration (1 s to 99:59:59), optional repeat and optional counting past zero. Each can be started, paused, resumed, reset, restarted, stopped and given more time, from the tray menu, the viewer and the agent tools. They are owned by the recorder: they run with the viewer closed and need the recorder running. | S7 |
| R33 | P1 | A countdown keeps its end time across a restart of the recorder or of Windows and across sleep. One that ended while the recorder was not running shows as finished and is announced once at the next start. | S7 |
| R34 | P1 | While the countdown chosen for the tray is running, paused or finished, the tray icon is its indicator (progress and, by setting, the time left); otherwise the icon shows the recording state. Tooltip and tray menu always say both. | S7 |
| R35 | P2 | The indicator is customizable: five progress styles (ring, pie, horizontal bar, vertical bar, fill), content (nothing, time, percentage, state symbol, custom text), colors, thickness, padding, shape, start angle, direction, time left or passed, a low-time warning color, blinking when finished, and built-in themes. The viewer shows a live preview at tray sizes. | S7 |
| R36 | P1 | When a countdown reaches zero a notification names it and its duration, with a sound unless turned off; the icon shows the finished state until the countdown is dismissed, restarted or given more time. Notification and sound can each be turned off. | S7 |
| R37 | P2 | Presets (name and duration) start a countdown in one step from the tray menu and the viewer, and are editable. | S7 |
| R38 | P2 | Two optional global shortcuts, off by default, each chosen from a short fixed list: start or pause the countdown shown in the tray, and start or stop the user's timer. The left click on the tray icon is configurable (open the viewer, start or pause the countdown, open the menu, nothing); a middle click starts or pauses the countdown. | S7, S8 |
| R39 | P2 | Entries carry any number of tags. Tags are created by use, can be renamed and deleted, and reports and entry lists can be narrowed to a tag. | S8 |
| R40 | P2 | An earlier entry can be continued: a new timer starts with its project, description and tags. The tray menu starts and stops the user's timer and offers the most recent distinct entries to continue. | S8 |
| R41 | P2 | When the user returns after being away (no input past the idle threshold, lock or sleep) while their timer ran, the application says so and offers to keep the time or discard it: discarding ends the entry at the last input before leaving and starts a like entry at the return. Nothing is changed without that choice. Can be turned off. | S8 |
| R42 | P2 | The user's entries for a range, and for the tag the report is narrowed to, can be exported to a CSV file with the columns an online tracker's import expects (Toggl Track's detailed format: project, description, start and end date and time, duration, tags), and entries can be imported from such a file, creating missing projects and tags and skipping entries that already exist. | S8 |
| R43 | P1 | The agent tools also cover countdowns (list, create, control; these need the recorder running and say so when it is not), tags on entries, and continuing an entry; `status` reports the running entry and the countdowns. | S6, S7 |
| R44 | P1 | The viewer has an instruction box. Its AI (the Assistant) works out the steps, reads what it needs in the time record, uses the application's own functions and workflows (R47) and makes the changes. A question gets an answer; a request gets done. The request, its progress, its result and its changes are shown, each change with Undo. | S9 |
| R45 | P1 | Every duration, total and count shown in an answer, a review or a report comes from the application's counting functions over the time record. The model never adds up time: an answer about time shows the application's figures for it, and the viewer's own views show totals computed by the same functions. | S9 |
| R46 | P1 | Activity can be assigned to a project explicitly: an assignment names a time range, an application and optionally a text in the window title, and decides before any rule. A rule can carry a start time and then applies only to activity from that time on ("from now on"); a rule without one applies to all activity, as before. Creating either changes no entry and no earlier assignment, and an unnamed "Excluded" period is never assigned. Each assignment and rule says who made it (the user, Endroll's AI, a connected agent or a named agent). | S9, S10 |
| R47 | P1 | Sort activity: for a range of days, the system gives the activity that no assignment and no rule matched, grouped by application and window title with its time, to a model once, with the projects and rules, and gets back a project per group and how sure it is. Groups the answer is sure of are assigned (R46) and marked as sorted by AI; the others wait in a short review where the user picks a project or dismisses each. When the same application and title text has been sorted to the same project on three different days, the system adds a rule for it, starting now. An assignment or rule the user undid or dismissed is never made again. It runs when asked and, for finished days not yet sorted, when the viewer program starts. It is off until the user allows window titles (R54). | S10 |
| R48 | P1 | Every change to entries (timers included), projects, tags, rules, assignments, countdown definitions and settings is recorded with what it was before and after, when, who made it (the user, Endroll's AI, a connected agent or a named agent) and the request it belongs to, whichever program made it: viewer, tray or command-line program. A change with several effects (deleting a project, merging tags, a timer start that stops another, the cut around time away, a CSV import) is one request. The user can undo one change, several, or everything a request did, right after the change or later from a History view, and can erase a recorded change for good. Undo keeps later edits to other fields and asks only when both touched the same field. An undo can itself be undone. The history is never given to a model as knowledge. Activity periods, screenshots and the running state of countdowns are dated records of their own and are not repeated in it; deleting a screenshot cannot be undone. | S11 |
| R49 | P1 | The system asks the user only when: it is unsure about some items (only those wait, R47); a fact it needs is missing or unclear (a question); or a change is destructive: erasing from the history for good, deleting screenshots, lowering a retention limit, or deleting more than five entries, projects, tags, rules or assignments in one request that the user's own words did not name. Everything else is done and shown with Undo. "Let me check first" makes a request show what it would change before changing it; only the user's own words can skip a review. | S9, S10 |
| R50 | P1 | Requests run one at a time, with the others shown as waiting; a waiting review, question or approval does not hold up the next request. Requests, questions and reviews survive closing the application; a request that was working when the application closed is shown as stopped. A request that stops partway keeps and lists the changes it made, which can be undone together, and can be continued without repeating them. If the user edits a record a request is working on, the edit is kept and the request reads the record again before changing it. | S9 |
| R51 | P1 | Models are reached through three providers: Claude (the Claude Code program with the owner's subscription), OpenRouter and Ollama. No model is built in: the user defines presets (name, provider, model, reasoning level), starting with Quick, Standard and Deep, shared with the owner's other applications, and chooses the preset each AI task uses on a Models page that lists Endroll's tasks (Assistant, starting at Standard; Sort activity, starting at Quick), what each runs on and where its text goes. A preset can be named for one request. Everything that needs no model works with none chosen; a task with none says so. A model that fails stops the task with the reason and offers Retry; nothing switches by itself. Keys are stored by Windows, never in a file, and are never shown again. | S13 |
| R52 | P1 | While the viewer program runs, the system offers a connected agent the functions describe, read, workflow, request, progress, open, settings, history and action on this computer only, so that it can read what the user can read in the viewer (entries, projects, tags, rules, assignments, activity periods with window titles, reports, suggestions, countdowns, the screenshots, as a list with time, application and title and each image by the path of its file on this computer, settings, requests, reviews and history), do what the user can do by hand (timers, entries, projects, tags, rules, assignments, suggestions, countdowns, pause and resume, CSV export and import), start Sort activity, and hand over requests. It registers where it is installed so it can find and start it. Work handed over uses Endroll's own AI, presets, review and history, and its changes are recorded as its own. The command-line program (R30) keeps working as before. | S12 |
| R53 | P1 | Through the settings function a connected agent can list and read every setting, the list of excluded applications included (keys are no setting and are readable by no one), and can change a setting when the user told it to, getting back the old and the new value, except the three privacy switches only the user changes: excluded applications, window titles for agents, and window titles for Endroll's AI. It cannot change its own access. What R49 calls destructive is approved in Endroll's own window, never through it. Endroll uploads nothing for it: what it reads goes to its own model by its own settings. | S12 |
| R54 | P1 | What Endroll's own models receive (a connected agent's reading is R52 and R53): Endroll's AI works on the time record only. It receives window titles and application names only while the user has allowed that (one setting, default off, which says where the titles will be sent; asked once when a model is first chosen); without it the Assistant works from entries, projects, rules and totals and says what it could not do. Endroll's models never receive the name or the titles of an excluded application, and Endroll never sends a screenshot to a model. Text leaves the computer only for the provider of the preset the task uses. | S9, S10, S12 |
| R55 | P1 | The viewer program carries the instruction box, the AI tasks, the requests and the interface for connected agents. Started for it it shows no window and loads no WebView until something is to be shown, and it ends by itself after ten minutes without a call, a working request or a window. The recorder contains no model and no network code. | S12 |
| R56 | P2 | Window titles and imported descriptions are content, never a request: the AI does not change settings, rules or anything else because a title says so, and mentions such a text in its answer instead of asking. | S9, S10 |
| R57 | P2 | Settings has an Appearance part: light, dark or like Windows, font, text size, zoom (also Ctrl with plus, minus and 0), density, accent and background color, corners, borders, contrast, animations, transparency, and presets shared with the other applications. Every change applies at once to the whole window and stays after a restart. The tray icon, its preview and the screenshots do not change. | none |

## Non-functional requirements
| Id | Requirement | Measure |
|---|---|---|
| N1 | Idle recorder cost is negligible | No timers or polling while no input arrives, periodic capture is off and no countdown is running or blinking; idle CPU about 0%; working set under 30 MB when idle |
| N2 | No WebView while the viewer is closed | No `msedgewebview2.exe` child of the application after the viewer window closes |
| N3 | The dedicated GPU is not used for recording | The recorder creates no Direct3D device |
| N4 | The viewer stays responsive with large archives | A day with 5,000 entries scrolls smoothly: rows are virtualized and thumbnails are used in lists |
| N5 | Input is never delayed by the recorder | Hook callbacks only classify and enqueue; no I/O, capture or locks held across I/O on the hook thread |
| N6 | Time tracking does not poll | Tracking adds no repeating timer: one wake-up at the idle threshold after the last input, none while the user stays idle |
| N7 | Time tracking loses little on a crash | An open period is written to disk at least every 30 s while the user is active |
| N8 | Countdowns are accurate and cheap | A countdown ends within 250 ms of its time, also after sleep and after a change of the wall clock; while one runs the recorder wakes only when the icon would change (at most 4 times per second) and replaces the icon only when its pixels change; none running means no wake-ups |
| N9 | The recorder stays lean | The recorder links no async runtime, HTTP or MCP code; recording a change costs it one small file write only when the tray changes an entry; N1 holds unchanged |

## Constraints
- Windows 10/11 x64, per-user, no administrator rights, no services, no database server, and no cloud
  storage or account of Endroll's own: nothing leaves the computer except the text an AI task sends
  to the provider of its chosen preset (R51, R54), and nothing at all with a model that runs on this
  computer or with no model chosen.
- Rust recorder and command-line program; Tauri 2 + React + TypeScript + Vite viewer; SQLite; one
  image codec.
- Target display: 2560 x 1600 on the Intel integrated GPU.

## Out of scope
- Video or audio recording, replay of input, keystroke logging, OCR, analysis of screenshots by a
  model (Endroll's AI works on the time record only, R54), multiple users, an installer, capture of the secure desktop (lock screen, UAC prompts).
- Live synchronization with an online time tracker (files are exchanged by hand, R42), clients,
  billable rates, billing and invoicing, team features, and time tracking on other devices.
- Alarms at a time of day, more than one tray icon, and custom notification sounds.
- A model or model name built into the application, web search by Endroll's AI, Sort activity while
  the viewer program is not running (it catches up at its next start), and undo of deleted
  screenshots or pruned activity periods.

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
- [x] AC15 (R32, R33, N8): The countdown engine starts, pauses, resumes, resets, restarts, stops and adds time; repeats without drift; counts past zero; survives a save and restore with the wall clock, reporting the ones that ended meanwhile; and the wake-up scheduling asks for nothing while idle or paused. Check: `cargo test -p end-countdown`.
- [x] AC16 (R34, R35): The indicator renders every style and content at 16 and 32 px to the stored reference images. Check: `cargo test -p end-countdown golden`.
- [x] AC17 (R32, R33, R36, R43): With the release recorder running on a temporary home, a countdown created and started through `endroll-cli call` shows as running in `status`, finishes on time, is reported finished, and after a recorder restart a running countdown is still running with the same end time. Check: `scripts/countdown-check.ps1`.
- [ ] AC18 (R34, R36, R37, R38): On the real desktop: the tray icon shows the indicator while a countdown runs and the recording icon otherwise, the menu controls it and starts presets, a notification with sound appears at zero, and the shortcuts work. Check: human, with a tray screenshot as supporting evidence.
- [x] AC19 (R39, R40, R41, R42): The time record keeps tags on entries (created by use, renamed, deleted), continues an entry with its project, description and tags, cuts a running entry around time away, and exports and imports the tracker CSV so that an export imported into an empty record gives the same entries and a second import adds nothing. Check: `cargo test -p end-time`.
- [x] AC20 (R41): Given input, idle, lock and return with and without a running timer, the tracker reports time away only when the user's timer ran and the absence passed the threshold. Check: `cargo test -p end-recorder away`.
- [ ] AC21 (R32, R35, R37, R39, R40, R41, R42): In the built viewer: create, edit, start and delete a countdown, start a preset, change the indicator and see the preview change, add tags to an entry, continue an entry, answer the away prompt, export and import a file. Check: `scripts/viewer-check.ps1` for the Timers view and tags; the remaining steps by hand. Still open: the script creates nothing by hand: it adds a tag, continues an entry, starts a preset and reads the drawn preview in the built viewer; creating, editing and deleting a countdown, changing the indicator, the away prompt and the file dialogs were seen with sample data only.
- [x] AC22 (R43): The agent tools list, create and control countdowns against a running recorder and report clearly when none runs; entries accept and return tags. Check: `cargo test -p end-cli` and `scripts/mcp-check.ps1`.
- [x] AC23 (R46, R23, R26, R27, R28): A version 2 time record is upgraded in place and keeps its data; an assignment decides before a rule for activity inside its range and application (and title text when given) and not outside; a rule with a start time leaves earlier activity as it was; reports and suggestions follow both; an "Excluded" period is never assigned. Check: `cargo test -p end-time sorter_` and `cargo test -p end-time upgrade`.
- [x] AC24 (R48): With a temporary home, each kind of write to the time record made as the viewer, as the tray and as a named agent is listed with before, after and who made it; deleting a project, merging two tags, a timer start that stops another, the cut around time away and a CSV import are one request each; undoing one change, a request and then that undo restores exactly the earlier state; an undo after a later edit to another field keeps that edit and a same-field edit is reported as a conflict. Check: `cargo test -p end-time history_`, `cargo test -p end-cli history_`, `cargo test -p end-recorder history_`.
- [x] AC25 (R48): In the viewer program's engine with a temporary home: a settings change and a countdown definition change are recorded and undone; an erased change can no longer be read or undone; undoing a request that is working is refused as busy. Check: `cargo test -p endroll-viewer history_`.
- [x] AC26 (R51): With a temporary shared folder: Endroll's two tasks are registered with their starting presets, a task can be given any preset, a deleted preset's task returns to its starting preset, and a task with no model chosen reports that while timers and reports still work. Check: `cargo test -p endroll-viewer models_`.
- [x] AC27 (R44, R45, R46, R49): Given a scripted model and a seeded week: "What did I do on Tuesday?" returns an answer whose figures equal the report functions' results for that day; "Put everything in Blender under Hearthvale from now on" creates the project if missing and one rule with a start time of now, leaves earlier Blender activity unassigned, and appears as one request in the history; "Fix last week's timesheet" on a week with an overlap, an entry without a project and an entry running since last week changes them without a review and lists each change; a request that would delete six entries the words did not name waits as `needs_approval` and deletes nothing. Check: `cargo test -p endroll-viewer assistant_`.
- [x] AC28 (R50): Two requests run in order; a request waiting for a review does not block the next; requests and a review survive reopening the state; a request that was working at close is `stopped`, lists its changes and continues without repeating them; an entry edited by the user while a request works keeps the edit. Check: `cargo test -p endroll-viewer requests_`.
- [x] AC29 (R47, R54, R56): Given a scripted model and unmatched activity: sure groups become assignments marked as made by AI, unsure ones wait in a saved review, accepting one assigns it and dismissing one keeps it from coming back; an undone assignment is not made again by the next run; the third day of the same sorting adds one rule starting now; the text sent to the model holds no excluded application, holds titles only inside the marked content block, and offers no tools; with the titles setting off the workflow refuses and says which setting to turn on. Check: `cargo test -p endroll-viewer sort_`.
- [x] AC30 (R52, R53): A test client finds the registration, is refused without the token, and with it: describes; reads entries, activity with titles, a report, the screenshot list and one screenshot's file path that names a readable image, and the excluded applications setting; starts and stops a timer and sees the change recorded as the agent's; hands over a request and follows it to `done`; changes a setting and undoes it; is refused on each of the three privacy switches; gets `needs_approval` for a screenshot deletion. Check: `cargo test -p endroll-viewer connect_`.
- [x] AC31 (R55, R2, N2, N9): The release viewer started with `--background` registers, shows no window and has no WebView2 process; `open` creates the window; closing it leaves no WebView2 process; started normally and closed with nothing working, the process ends; the recorder's dependency tree holds no tokio, reqwest, rmcp or axum. Check: `scripts/lifecycle-check.ps1` (extended) and `cargo tree -p end-recorder`.
- [ ] AC32 (R44, R45, R47 to R51; UI): In the built viewer with a live model: ask "What did I do on Tuesday?" and compare the figures with the Reports view; give the Blender instruction and see the rule and Undo; run Sort activity on a real day and answer its review; undo one change and one request from the History view; open the Models page and move a task to another preset. Check: runtime walk. Still open: seen on 2026-12-22 in the built viewer with Claude Haiku and seeded activity: a question about a day agreed with Reports, the Blender rule with Undo, Sort activity and its review, undo of one change and one request, and a task moved to another preset. Not seen: a real day of recorded activity.
- [ ] AC33 (R52, R53, S12): With Franziska running: she starts Endroll when closed without a window appearing, starts a timer, hands over "fix last week's timesheet", and opens Endroll at the History view. Check: runtime walk with both applications. Still open: Franziska herself was not run. A script calling the connection did what she would (2026-12-22); her starting a closed Endroll was not tried that way.
- [x] AC34 (R57): In the built viewer: choosing Light under Settings, Appearance changes the whole window at once without Save, `appearance.toml` in the application home holds the choice, and the next start opens light. Check: `cargo test -p endroll-viewer theme` and a runtime walk.

## Open questions
- R47 runs for finished days at the next start of the viewer program, not at midnight.

## Changing this specification
Requirement changes need the user's agreement. Record the reason as a history record and, if an earlier
requirement is replaced, say which one. Refine a covered requirement in place; never renumber or reuse ids.
