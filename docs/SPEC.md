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
itself ([record](history/records/2026-12-27-focus-and-productivity-suite.md)). Endroll owns attention:
what happens during work, and the measured record of it, complete without an agent or AI. Life
goals, planning, calendar, habits and coaching belong to a connected agent. The research behind the
focus suite is in [directions/](directions/README.md).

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

### S14 (P1): Work in a focus session
The user starts a session of 50 minutes, or without an end, from the viewer, the tray or an agent, and
if they like says what it is for and lists a few goals. They tick goals off, pause, add time, and at
the end continue or take a break with one click. Afterwards they see how the time was spent. Sessions
can be planned, once or every weekday, and start without the viewer. An agent can do all of it.

### S15 (P1): Be kept away from distractions
During a session, applications and websites on a block list, or everything not on an allow list, are
kept away: a blocked application closes right after it starts, a blocked page does not load. One
click allows something for five minutes. Whatever happens to Endroll, nothing stays blocked.

### S16 (P2): Breaks and staying on course
After the amount of work the user set, Endroll suggests a break at a quiet moment and says what is left
to do. A film can count as a break. If the user wants it, a short check-in asks how the session is
going.

### S17 (P2): Keep a small to-do list
The user notes to-dos in Endroll, ticks them off, and starts a timer or a session from one. An agent
reads and changes the list and matches it with its own.

### S19 (P1): Collect footage of windows
The user makes a video about their work. They give the windows a standard size, watch two or three of them, turn
screenshots on and work. Each window gets its own pictures, clean even when covered. Afterwards they pick
the good ones, keep them and export them for the video editor. Where movement matters they record that window as a
video, while the screenshots go on.

### S18 (P2): Look back at a day
The user opens a day and sees time per project, sessions with their goals, breaks and figures, and how
they stand against goals such as "at least 3 hours on Hearthvale".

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
| R12 | P2 | Screens identical to the previous stored capture (of the same window, R85) are not stored again; screens that differ, even in a small region, are stored. | S1 |
| R13 | P1 | The viewer browses screenshots by day and time, shows one at full resolution, steps between screenshots, filters by application and time of day, and shows application and window information. | S2 |
| R14 | P2 | The viewer starts, pauses and resumes recording and shows the recorder state. | S3 |
| R15 | P2 | Settings cover capture timing, keyboard strategy, quality, what is captured (window or monitors, R85), watched windows and window sizes (R86, R87), excluded applications, archive location, retention age and storage size limit, and for time tracking: on or off, the idle threshold, how long activity periods are kept, whether agents may read window titles, and whether Endroll's AI may read window titles (default off, R54); changes apply without restarting the recorder. Models are chosen on the Models page (R51). | S3 |
| R16 | P2 | The viewer shows screenshot count, recording duration and storage use. | S3 |
| R17 | P2 | Retention removes the oldest entries beyond the age or size limit, images and metadata together, except kept ones (R88). | S3 |
| R18 | P2 | Recording pauses itself while the session is locked or the machine sleeps and continues afterwards; display changes do not break capture. | S1 |
| R19 | P3 | Optional periodic capture while the user is present but not giving input (default 60 s, can be turned off), stopping after 5 minutes without input. | S1 |
| R20 | P1 | While time tracking is on and the user is present, the recorder records activity periods: which application and window title was in front, from when to when. A period ends when the window or its title changes (a title change inside one window is noticed at the next input), when the user goes idle (no input for the idle threshold, default 3 minutes; the period ends at the last input), on lock, sleep, pause and exit. Time away is never counted. | S4 |
| R21 | P1 | While an excluded application is in front, its time is recorded as an unnamed "Excluded" period: neither its name nor its window title is stored. | S4 |
| R22 | P1 | Screenshots are optional: off at every start of the recorder, turned on and off by the user in the tray menu or the viewer, and on only until then or until the recorder ends. Time tracking runs without them. Each can be switched on its own; Pause stops both, and Resume brings screenshots back only when that pause stopped them. R3 to R12, R19 and R86 apply while screenshots are on; one screenshot can be taken by hand at any time (R89). | S3, S4 |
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
| R47 | P1 | Sort activity: for a range of days, the system gives the activity that no assignment and no rule matched, grouped by application and window title with its time, to a model once, with the projects and rules, and gets back a project per group and how sure it is. Groups the answer is sure of are assigned (R46) and marked as sorted by AI; the others wait in a short review where the user picks a project or dismisses each. When the same application and title text has been sorted to the same project on three different days, the system adds a rule for it, starting now. An assignment or rule the user undid or dismissed is never made again; a dismissal can be taken back right after it. It runs when asked and, for finished days not yet sorted, when the viewer program starts. It is off until the user allows window titles (R54). | S10 |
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

### Focus suite (planned: M6 to M10)
Not built yet. The milestone says when. Words: a **session** is a focus session; its **goals** are the
things to get done in it; a **time goal** is an amount of time per day or week.

| Id | Priority | Requirement | Scenario | Milestone |
|---|---|---|---|---|
| R58 | P1 | Focus sessions: the user starts a session with a length (1 minute to 10 hours) or without an end, optionally with a project, an intention, goals, a block or allow list, breaks and check-ins, in one action, from the viewer and the tray. It can be paused, resumed, given more or less time and ended at any moment. One session exists at a time. Starting it starts the user's timer (R25) with the project and the intention; pausing and ending stop that timer, resuming starts a like one, and all entries of a session name it. Starting, resuming and continuing replace a running timer, as R25 says; pausing, ending and completing touch only the session's own entry. Stopping or changing the timer by hand does not end the session. A pause keeps the time left: the end moves by the length of the pause, and a paused session does not complete. | S14 | M6 |
| R59 | P1 | Intention and goals are optional: one line, and up to 20 short goals that can be added, changed, ticked and removed during the session and afterwards. The viewer and the tray show the intention, what is done and what is left while the session runs. A project can carry one optional line saying why it matters, shown with its sessions. | S14 | M6 |
| R60 | P1 | A session with a length completes at its end by itself, once; one without completes when it is ended; ended before its time it counts as ended early. At the end the user is told and can continue or take a break with one click each (10 minutes unless the session says otherwise; its end is told like that of any break). Continuing within 15 minutes starts a session with the same settings and open goals; its record begins where the last one ended, or where a timer used since then ended, and its length counts from the click. After a break it begins at the click. Each finished session shows planned and actual length, time without pauses, goals done and left, and from the activity record the time in the project's activity, elsewhere and away, and the switches between applications. | S14 | M6 |
| R61 | P1 | A session is kept by the recorder: it runs with the viewer closed and survives a restart of the recorder or of Windows. One with a length keeps its end through lock and sleep and, if that passed meanwhile, completed then. One without an end is paused at the last input when the user has been away for 15 minutes, also across a restart and with time tracking turned off, and says so on return; shorter absences and those in a session with a length are asked about as R41 says, also when the session ended meanwhile. A session paused for four hours, or still paused at midnight, ends at the moment it was paused. While a session runs or is paused, the tray icon shows it instead of a countdown (R34); tooltip and menu name both. | S14 | M6 |
| R62 | P1 | Schedules: a session can be planned for a day and time or for weekdays at a time, with everything R58 allows, by the user in the viewer and by agents. A schedule can be changed, turned off, deleted and skipped for one day in advance. The recorder starts it at the local time, also with the viewer closed, after a notice five minutes before (length configurable, can be off). | S14 | M6 |
| R63 | P1 | A planned session never replaces a session that exists and never starts while the user is away, locked or asleep. It is then missed: until its planned end the user is offered to start it on return or when the other session ends, and until the end of the day it is listed as missed with a way to start it. Each planned day starts at most once, also when the clock changes; a time the clock change skips starts at the next minute that exists. A planned session without an end is offered for two hours. A schedule made or turned on after its time today begins with its next day. | S14 | M6 |
| R64 | P1 | Agents control everything about sessions: starting, pausing, resuming, changing the time, ending, intention, goals, lists, breaks, check-ins, exceptions from a block, and schedules, through the connection (R52) and the command-line program (R30) alike. They read the current session (id, status, start, end, pause, time left, time without pauses, intention, goals), past sessions and schedules. A session and a schedule can carry a reference of the agent's own (a source and an id). Every finished session gets a number that only grows, so asking for sessions after a number neither misses nor repeats one. Refines nothing in R53: the switches only the user changes stay so. | S14, S12, S6 | M6 |
| R65 | P1 | The viewer has a Focus view: start a session, the current session with its goals and controls, planned sessions, lists, and past sessions by day. The tray menu starts a session with the last settings or a usual length, pauses, adds time and ends it, and skips today's next planned one. | S14 | M6 |
| R66 | P1 | Lists: the user and agents keep named lists of applications and websites, each either a block list (these are kept away) or an allow list (only these are allowed). A list without applications does not restrict applications, one without websites does not restrict websites. The first list, "Distractions", is there from the start and can be changed. Windows' own windows, sign-in and permission prompts, the browser while websites are listed, and Endroll are always allowed. The mode and the list's name are shown wherever the session is. A change applies to a running session at once. | S15 | M7 |
| R67 | P1 | A listed application that is opened during a session is asked to close right after it appears, as if the user had clicked its close button; per application "minimize" can be chosen instead. If it has not closed after 5 seconds, it is minimized and a prompt asks the user to close it. Endroll never ends a process. | S15 | M7 |
| R68 | P1 | When a session with a list starts and applications that are not allowed have windows open, one centered prompt names them and asks whether they are okay to close. On yes Endroll asks them to close, leaves them alone while they ask about unsaved work, and asks the user to close one only if it stays open. Otherwise they stay open and are kept minimized: minimized now and whenever they come to the front. An application running before, also one without a window that is opened later, is never closed without that yes: it is asked about when its window comes to the front. The same holds for what was opened while the session was paused. | S15 | M7 |
| R69 | P1 | From every block the user can go back to work, allow that application or website for five minutes, or allow it for the rest of the session. The five minutes end by themselves; that button works after a short wait (5 seconds, configurable, can be 0). Pausing or ending a session lifts its block at once. Blocks and exceptions are counted in the session's summary. An application that keeps returning is minimized three times at most, then the user is asked. | S15 | M7 |
| R70 | P1 | Nothing stays blocked without a running session with a list or a reached limit (R82), and nothing without the recorder: after an end, a crash, an exit or the removal of Endroll, applications are free at once and websites within two minutes. | S15 | M7, M8 |
| R71 | P1 | With Endroll's browser extension installed (Chrome, Edge, Brave), an activity period in a browser also names the website in front, as its host name without the rest of the address. Reports show time per website, and rules and assignments can name a website. A browser without the extension is recorded as before. Refines R20, R26 and R27. | S4 | M8 |
| R72 | P1 | During a session with websites on its list, blocked pages do not load in a browser with the extension, pages already open are covered when they come to the front, and both show a page with the intention, what is left and the choices of R69. A list entry is a site with its subdomains or a site with the beginning of a path. | S15 | M8 |
| R73 | P1 | The viewer guides through installing the extension, shows for each browser whether it is connected, and can remove what Endroll registered. When a browser window comes to the front during a session with websites that the extension does not cover (missing, another profile, a private window), Endroll says so once per session. | S15 | M8 |
| R74 | P1 | Privacy of websites: no website is recorded for private windows, and while the extension is connected in a browser, a window it does not cover is recorded without its title. Host names are treated as window titles wherever titles are limited (R31, R53, R54). Besides applications, the user can exclude websites and texts in window titles; matching time is recorded as "Excluded" (R21). Only the user changes these lists. Recording websites can be turned off while blocking stays. | S4 | M8 |
| R75 | P1 | The user counts as present without input while something keeps the display on (a playing video, a call with video) or uses the microphone, up to three hours after the last input (configurable, can be turned off). Such time is marked as without input. When that ends, the user is away from then on. Refines R20 and R41. | S4, S16 | M9 |
| R76 | P2 | Breaks: the user sets after how much work a break is suggested and how long it is, in sessions only or always; off until set, 50 and 10 minutes are offered first. The suggestion names the time worked and the goals left, and offers "Okay" and "10 more minutes" (again as often as wanted) and, less prominent, to skip. "Okay" pauses a session, moves its end by the break and lifts its block; when the break is over the user is told and continues with one click, never by itself. Time away or on a break (R77) at least as long as the break counts as one. | S16 | M9 |
| R77 | P2 | Time can count as a break by what is watched: a project can be marked as "break", and rules and assignments by application, website or title sort activity into it, corrected like any other. Break time is shown apart from work in reports and sessions. A project "Break" exists from the start, with no rules. | S16 | M9 |
| R78 | P2 | Check-ins: per session or as a default the user sets an interval (off until set; 60 minutes is offered first). The prompt shows the intention and goals, which can be ticked in it, and is answered with one click: on track, sidetracked, or not now. Answers are kept with the session. A connected agent can read and give them. | S16 | M9 |
| R79 | P1 | Prompts of the recorder never take the keyboard, never accept a click in their first half second, and never appear two at a time; not answering changes nothing. Prompts about blocks appear at once. Break and check-in prompts wait for a pause in input or a change of window, for five minutes at most, and stay away during calls and full screen; one of the two due within ten minutes of the other is left out. Everything a prompt offers is also in the tray menu or the viewer. | S14, S15, S16 | M6, M7, M9 |
| R80 | P2 | To-dos: the user adds, changes, orders, ticks, reopens and deletes to-dos with a title, an optional note and project. A timer or a session starts from one and its time is shown on it; a to-do can be a goal of a session, and ticking the goal ticks the to-do. No due dates, subtasks or reminders. | S17 | M10 |
| R81 | P2 | Agents read, add, change, tick and delete to-dos through both interfaces. Each has a lasting id, the time of its last change and an optional reference of the agent's own. Deleted ones stay readable to agents as deleted. Asking for changes after a number neither misses nor repeats one. Endroll itself synchronizes with nothing. | S17, S12 | M10 |
| R82 | P2 | Time goals: at least or at most an amount of time per day or week for a project, an application or a website, with progress shown. Reaching a limit is announced once; if the user chose so, the application or website is then blocked until the day or week ends, with the choices of R69. | S18 | M10 |
| R83 | P2 | Figures for a day or range: longest stretch on one project, switches between applications per hour, sessions completed and ended early, planned against actual time, and focus time by hour of the day. They come from the counting functions (R45). No score, no streaks. | S18 | M10 |
| R84 | P2 | Day review: one page for a day with time per project, sessions with goals and check-ins, breaks, the figures, time goals, missed planned sessions, open suggestions (R28) and unsorted activity (R47), each leading to where it is changed. It states facts and judges nothing. Agents read the same. | S18 | M10 |

M11, screenshots of windows and footage. A **watched window** gets screenshots of its own whenever it changes.

| Id | Priority | Requirement | Scenario | Milestone |
|---|---|---|---|---|
| R85 | P1 | A screenshot shows the active window alone by default, also where other windows cover it, with its own open menus and dialogs. The user chooses instead a cut-out of the screen, or both, or the whole monitor, or all monitors. Every screenshot says what it shows. A window of an excluded application is never in a picture of another window. | S19 | M11 |
| R86 | P1 | The user picks windows to watch from the open ones, by application and optionally a text in the title; the choice outlives restarts. While screenshots are on, each watched window is looked at every 5 seconds (configurable from 10 ms to an hour, for all and for each one) and gets a screenshot of its own when it changed, whether or not it is in front or covered; a blinking caret is no change. Minimized windows are left out. | S19 | M11 |
| R87 | P1 | The viewer lists the open windows and gives one a size with one click: Full HD, HD, QHD, vertical or the user's own sizes. The size is that of the picture. The window stays on a monitor where it fits; if it fits on none or refuses the size, the user is told. Size and place from before can be put back. A watched window can get its size by itself when it is first seen. | S19 | M11 |
| R88 | P1 | Screenshots can be marked as kept, one or many: the limits of R17 neither remove nor count them. Chosen or filtered screenshots are exported into a folder as images (WebP as stored, or a PNG copy for programs that cannot open WebP, offered as such) numbered in time order so that a video editor can read them as a sequence, with a table of times, applications, titles and sizes. | S19 | M11 |
| R89 | P2 | One click in the tray menu or the viewer takes a screenshot of the whole screen, or of one listed window, at once, also while screenshots are off. | S19 | M11 |
| R90 | P2 | One listed window is recorded as a video (MP4, H.264) from the user's click until their next one in the viewer or the tray menu, or until the window closes; several at once. Screenshots stay the default and go on unchanged, in any combination with it, unless the user chose fewer screenshots of a recorded window. Also when covered; 30 or 60 frames a second, evenly spaced; the window's size at the start, other sizes fitted in; with the pointer, and with the sound of that application only if the user turned that on. Nothing of an excluded application is recorded. | S19 | M12 |
| R91 | P2 | A recording survives: when Endroll, its video program or the computer stops in the middle, what was recorded up to a few seconds before is a playable video, at the latest after the next start. Videos lie in the folder `videos` of the archive, are listed in the viewer, and are never deleted by the limits of R17. | S19 | M12 |

R48 applies to schedules, lists, to-dos, time goals and later changes to finished sessions; what happens
while a session runs is a dated record of its own, like activity periods. R15 grows with the settings
named above.

## Non-functional requirements
| Id | Requirement | Measure |
|---|---|---|
| N1 | Idle recorder cost is negligible | No timers or polling while no input arrives, periodic capture is off and no countdown is running or blinking; idle CPU about 0%; working set under 30 MB when idle |
| N2 | No WebView while the viewer is closed | No `msedgewebview2.exe` child of the application after the viewer window closes |
| N3 | The dedicated GPU is not used for recording the day | The recorder creates no Direct3D device; a video (R90) uses a program of its own that runs only meanwhile and starts with the chip that draws the desktop |
| N4 | The viewer stays responsive with large archives | A day with 5,000 entries scrolls smoothly: rows are virtualized and thumbnails are used in lists |
| N5 | Input is never delayed by the recorder | Hook callbacks only classify and enqueue; no I/O, capture or locks held across I/O on the hook thread |
| N6 | Time tracking does not poll | Tracking adds no repeating timer: one wake-up at the idle threshold after the last input, none while the user stays idle |
| N7 | Time tracking loses little on a crash | An open period is written to disk at least every 30 s while the user is active |
| N8 | Countdowns are accurate and cheap | A countdown ends within 250 ms of its time, also after sleep and after a change of the wall clock; while one runs the recorder wakes only when the icon would change (at most 4 times per second) and replaces the icon only when its pixels change; none running means no wake-ups |
| N9 | The recorder stays lean | The recorder links no async runtime, HTTP or MCP code; recording a change costs it one small file write only when the tray changes an entry; N1 holds unchanged |
| N10 (M6) | Sessions, breaks and schedules do not poll | The recorder wakes only at the next moment something is due and when the icon would change (N8); a session without an end is looked at once every 15 minutes; with no session, break rule or schedule there is no added wake-up. While presence without input lasts (R75) it asks once a minute; while the user is away it asks nothing |
| N11 (M7) | A block is quick and cheap | The close or minimize request leaves within 300 ms of the window coming to the front; without a running list the added work per window change is one flag check |
| N13 (M11) | Watching is cheap and in nobody's way | No timer while no window is watched or screenshots are off; input is followed as before while windows are watched; a program that hangs holds up its own picture only |
| N12 (M8) | The browser part is small | The extension reads no page content and asks for no access to sites; the helper uses under 10 MB and ends with the browser; nothing it sends leaves the computer |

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
- Alarms at a time of day (planned sessions of R62 are no alarms), more than one tray icon, and custom notification sounds.
- A model or model name built into the application, web search by Endroll's AI, Sort activity while
  the viewer program is not running (it catches up at its next start), and undo of deleted
  screenshots or pruned activity periods.
- Blocks that cannot be ended, blocking on other devices, Firefox (until its signing is worth it),
  websites in private windows, and synchronizing to-dos.
- Support for screen readers.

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

### Focus suite (planned)
- [x] AC35 (R58, R60, R61, N10): Given a fake clock, a session starts, pauses, resumes, is extended and completes once at its end, also after sleep, a clock change and a restart past the end; one without an end pauses at the last input after 15 minutes away; an open session left running over a night and a restart counts nothing after the last input; wake-ups are asked for only at the next due moment; an action answered with "busy" never happens later. Check: `cargo test -p end-recorder focus_`.
- [x] AC36 (R58, R59, R60): A session's entries name it, a pause splits them, a timer the user started meanwhile is untouched, continuing begins where the last ended and overlaps nothing, numbers of finished sessions stay unique after deletion and undo, and its summary equals the reports for the same time. Check: `cargo test -p end-time focus_`.
- [x] AC37 (R62, R63): Across weekdays, one-off days, both clock changes of a year and sleep, each planned day starts once or is missed; missed ones are offered until the planned end; a running session stays. Check: `cargo test -p end-recorder schedule_`.
- [x] AC38 (R64): Through the connection and through the command-line program an agent plans, starts, changes, pauses and ends a session with goals and its own reference, and reading finished sessions by number across a restart gives each once. Check: `cargo test -p endroll-viewer connect_focus`, `cargo test -p end-cli focus_`.
- [ ] AC39 (R61, R65; UI): On the release build with a temporary home: a session started in the Focus view shows in the tray, goes on with the viewer closed, survives killing and starting the recorder, and ends with a prompt whose Continue works. Check: `scripts/focus-check.ps1` and a runtime walk.
- [x] AC40 (R66 to R69, R79): Given window events, the blocker asks to close, minimizes, prompts, tolerates an unsaved question, stops after three tries, and never acts on an allowed or a Windows window. Check: `cargo test -p end-recorder block_`.
- [x] AC41 (R67, R68, R70, N11): On the release build test programs that close, refuse, ask about unsaved work and hide are handled as R67 and R68 say; ending the recorder frees them; the request leaves within 300 ms. Check: `scripts/block-check.ps1`.
- [ ] AC42 (R67, R68): By hand: a common editor with unsaved text, a chat program that hides in the notification area, a Store application and a program running as administrator. Check: manual.
- [x] AC43 (R71, R74): Periods carry the right host name, none for private, uncovered or excluded windows, whose titles are not kept either; agents and models get host names only when titles are allowed. Check: `cargo test -p end-recorder site_`, `cargo test -p end-time site_`.
- [x] AC44 (R70, R72): In a test browser with the extension: a listed page does not load, an open one is covered, a path entry and a move inside a page are caught, an exception ends by itself, and every block is gone after the session ends and within two minutes of killing the recorder or the helper. Check: `pnpm extension:check`.
- [ ] AC45 (R71 to R73): By hand in Chrome, Edge and Brave: install as guided, see the website in the Time view, a block, and the notice for a private window. Check: manual.
- [ ] AC46 (R75, N10): Given presence answers, a period goes on without input, is marked, ends at the last positive answer and at three hours, and nothing is asked while away. Check: `cargo test -p end-recorder tracker`. By hand: a playing and a paused video, music only, a call with and without video.
- [x] AC47 (R76 to R79): Given a fake clock and activity, breaks and check-ins come due, wait for a pause, stay away in calls and full screen, never stack, and time away or on a break counts. Check: `cargo test -p end-recorder break_`.
- [x] AC48 (R80, R81): To-dos through the viewer's engine and both agent interfaces, changes by number, deletion readable, time per to-do. Check: `cargo test -p end-time todo_`, `cargo test -p endroll-viewer connect_todo`.
- [x] AC49 (R82, R83): Time goals and figures on fixed data give the expected numbers over days, weeks and clock changes; a reached limit is announced once and blocks until its period ends. Check: `cargo test -p end-time goals_`, `cargo test -p end-recorder limit_`.
- [x] AC50 (R84; UI): On the built viewer with seeded data the day review agrees with Reports, and every link leads to its place. Check: runtime walk.
- [x] AC51 (R85): A window's picture equals the screen where nothing covers it, stays whole when covered, shows its open menu, and has the size of the visible frame; an excluded application's window over it is in no picture. Check: `cargo run -p end-recorder --example window_trial`, `cargo test -p end-recorder pipeline`.
- [x] AC52 (R86, N13): Given fake windows, each watched one is stored when it changed and not otherwise, a caret does not count, exclusion holds, minimized and hung ones are passed over, and captures after input keep their places in the queue. Check: `cargo test -p end-recorder watcher`.
- [ ] AC53 (R87): On test windows the picture has exactly the size asked for, on a second monitor with another scale too, and restore puts size and place back. Check: `scripts/window-check.mjs`.
- [x] AC54 (R88): Kept entries survive both limits; an export has the images in time order and a table that agrees with the archive. Check: `cargo test -p end-core kept_`, `cargo test -p endroll-viewer export_`.
- [x] AC55 (R86 to R89; UI): In the built viewer: watch a window, give it a size, find its screenshots, keep some and export them. Check: `scripts/window-check.mjs` and a runtime walk.
- [x] AC56 (R90): On a test window: screenshots go on during a video, frames are evenly spaced and move, colours are within 10 of 255, sound is within 100 ms of the picture, another window size does not break it, an excluded application is refused. Check: `scripts/video-check.mjs`, `cargo test -p end-video`.
- [x] AC57 (R91): With the video program, the recorder, or both killed in the middle, a playable video remains and no unfinished file. Check: `scripts/video-check.mjs`.

## Open questions
- R47 runs for finished days at the next start of the viewer program, not at midnight.

## Changing this specification
Requirement changes need the user's agreement. Record the reason as a history record and, if an earlier
requirement is replaced, say which one. Refine a covered requirement in place; never renumber or reuse ids.
