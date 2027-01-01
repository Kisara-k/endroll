---
updated: 2027-01-02
branch: main
history: [2027-01-02-undo-in-place-of-questions, 2027-01-01-kit-elements-replace-own, 2026-12-30-window-video-recording, 2026-12-30-window-screenshots, 2026-12-27-closing-stays-the-default, 2026-12-27-focus-suite-scope, 2026-12-27-focus-suite-design, 2026-12-27-focus-and-productivity-suite, 2026-12-27-density-text-size-font-and-zoom, 2026-12-25-undo-notice-as-a-kit-toast, 2026-12-24-library-values-everywhere, 2026-12-24-status-colors-from-the-kit, 2026-12-24-appearance-from-theme-kit, 2026-12-22-one-way-to-sort, 2026-12-22-held-approvals-in-the-requests-queue, 2026-12-22-viewer-hosts-the-assistant, 2026-12-22-journal-below-the-time-record]
plan: docs/PLAN.md
---

# Handoff

Current development state, written so a different person or coding agent can continue without the
previous conversation. Overwrite it at each handoff (git keeps earlier versions). Durable decisions
go to `docs/history/`, not here.

## Goal
Deliver what [SPEC.md](SPEC.md) specifies. M5 (instruction box with Endroll's own AI, history with
undo, models as settings, interface for Franziska) is built and checked on the release build; two
criteria wait for a real day of use and for Franziska herself.

## State (Undo, theme-kit 5.16.0, 2027-01-02)
- Single deletions ask nothing and show Undo; "Dismiss" in Sort and on a suggestion and "Discard that time" have Undo
  too ([record](history/records/2027-01-02-undo-in-place-of-questions.md)). The recorder is unchanged.
- [verified, debug build, temporary home, off the screen] Delete and Undo of a countdown, preset, entry, tag and planned session.
- [verified, sample data] Every main screen in light mode; Sort and suggestion Undo.
- [verified, release build of 2027-01-01, before this change] `viewer-check.ps1`, `window-check.mjs`.
- [not run] The release build of this change; "Discard that time" with a real absence (engine test only); `pnpm demo`, whose Undo scene changed.

## State (theme-kit 5.14.0, 2027-01-01)
- The viewer uses the kit's own notices, navigation, search field and Undo notifications
  ([record](history/records/2027-01-01-kit-elements-replace-own.md)).
- [verified, sample data in a headless browser] Layout at nine appearance settings, 1500 and 1000 px wide; Undo, conflict, search.

## State (video of windows, 2026-12-30)
M12 is built ([record](history/records/2026-12-30-window-video-recording.md)); `scripts/video-check.mjs` covers it on the release build.
- [not tested] HDR screens, Store applications, sleep in the middle, recordings of hours, other computers, the tray menu by hand.

## State (window screenshots, 2026-12-30)
M11 is built ([plan and outcome](plans/archive/m11-window-capture.md)). `scripts/window-check.mjs` covers it on the release
build, through the viewer too. Run the checks in `scripts/` that count recorder processes (countdown, lifecycle) one at a time.
- [open] AC53 with two scales (T20). The program name of Store applications in the time record changed with M11 and was not
  watched on a real one. `scripts/tracking-check.ps1` passed; the owner allows it when needed (it takes the keyboard).

## State (focus suite, 2026-12-27)
M6 to M10 are built. [PLAN.md](PLAN.md) lists what waits for a person (T15 to T19).
- [verified] `pnpm verify`; `pnpm extension:check` (headless test browser); `pnpm build:all`; on the release
  build `scripts/{focus,block,lifecycle,countdown,mcp,viewer,idle}-check.ps1`, all passed. Recorder idle:
  17.5 MB, 0 ms of processor time in 60 s; with a session running 18.6 MB.
- [verified, built viewer off the screen, made-up data] A session from start to end in the Focus view, with
  the window closed in between; the Day page against Reports and the agent tool; each of its links; every
  view opened without an error.
- [not run] `scripts/tracking-check.ps1` and `input_smoke`: they open windows on the primary monitor and send
  keys. Nothing was seen of the tray icon, its menu and the prompt window on a real screen.
- [unknown] Everything in a real Chrome, Edge or Brave. Which registry key Brave reads is not documented.
- A program started by an agent's app may write the registry into a private copy: set the browser up from
  Endroll started by the shortcut.

## State (M5, 2026-12-22)
- [verified] `pnpm verify`, `pnpm build:all`, `scripts/lifecycle-check.ps1` (all pass, recorder
  working set 19 MB in that run).
- [verified, built viewer, temporary home, seeded activity, Claude Haiku] Models page and moving a
  task; the Assistant (start a timer, "what did I track today", a deletion that asks, Stop and
  Continue, Undo all, a rule from now on); Sort activity (titles off then on, review, undo, restart
  with a review pending, the Assistant's tool); History (one change, one request); Reports and
  Projects agreeing; the connection called by a script (registration with the switch on and off,
  describe, read, timer start as Franziska, the sort workflow, a request followed to done, a
  screenshot deletion approved in the window, a retention change refused there).
- [verified] Recorder memory: the milestone did not change it. Built before M5 (5bd4675) and now,
  paused: working set 16 MB, private 5 MB in both. Capturing side by side on the same input: both
  rise to about 44 MB private and 54 to 76 MB working set while captures follow each other, and
  fall back to 17 MB and 5 MB. A recorded countdown change added nothing measurable. The 49.6 MB
  reported earlier is that capture peak. N1's 30 MB is about an idle recorder.
- [not observed] AC32 on a real day; AC33 with Franziska; OpenRouter and Ollama (no key, not
  installed); a countdown undo and the Timers view in this walk (tests only); the recorder running
  beside the walked viewer.
- AC23 to AC31 are ticked; AC32 and AC33 are open. The M4 and M2 items in PLAN.md still wait.

## State (export by tag, Undo notice, 2026-12-25)
- [verified, release viewer, temporary home] Export CSV writes the entries of the tag the report shows;
  the last row of a page can be scrolled clear of the Undo notice, which now is a toast bottom right.

## State (screenshots optional, 2026-12-23)
- Screenshots are off at every start of the recorder and turned on in the tray menu or the top bar
  (R22, [record](history/records/2026-12-23-screenshots-off-by-default.md)). Results are in the record.

## State (appearance, 2026-12-24)
- The viewer uses `theme-kit` 5.14.0 for its look and every control, with an Appearance part in
  Settings (R57, AC34, [record](history/records/2026-12-24-appearance-from-theme-kit.md)).
- Error, warning and recording colors follow the kit's `--ui-danger-color` and `--ui-warning-color`;
  the tray icon and the program icon do not
  ([record](history/records/2026-12-24-status-colors-from-the-kit.md)).
- The viewer keeps the kit's values everywhere, and `agent-kit` 0.2.0 draws the Models page with the
  kit's controls ([record](history/records/2026-12-24-library-values-everywhere.md)).
- Density, font, text size and zoom are settings, and the app's spacing, titles and row heights follow
  them ([record](history/records/2026-12-27-density-text-size-font-and-zoom.md)).
- `src/dev-theme.css` is written by a test: after a change of `theme-kit.json` or an update of the
  kit, run `cargo test -p endroll-viewer theme` with `ENDROLL_WRITE_SAMPLE=1`.

## Next steps
- The focus suite: T15 to T19 in PLAN.md, by hand. Then Franziska's side
  ([follow-up](plans/archive/m6-focus-sessions.md#follow-up-for-franziska)).
1. PLAN.md, "Waiting: M5" (T12, T13). Franziska's side needs her Endroll module to use this
   connection.
2. When both pass, move [plans/m5-assistant.md](plans/m5-assistant.md) to `plans/archive/`.
3. PLAN.md, "Waiting: M4" and "Waiting: M2", by hand.

## Open risks
None is accepted by the owner, except closing applications by default
([record](history/records/2026-12-27-closing-stays-the-default.md)).
Focus suite:
- Covering a page that was open before the block loses what was typed on it.
- The extension needs the browser's developer mode; it is not in a store.
- A page a website serves from its own offline store can run for a moment before it is covered.
- After the extension disconnects, or with "websites" switched off, a page of an excluded website can leave its
  window title in the record.
- An application that asks about unsaved work inside its own window counts as refusing and is minimized.
- A crashed program can leave the microphone marked as in use; time then counts as present for three hours.
- A `history.db` held by another program is recognized by the words of the error (`time.db` by its code): `agent-kit`
  passes only text. SQLite is built in, so the words change only with an update of `rusqlite`.
- All four programs must be rebuilt together for schema 9.
- With titles allowed, a window title holding an instruction could cause a wrong assignment or edit
  without a question; it shows in the history and can be undone. Told to the owner in general terms
  on 2026-12-22.
- With titles allowed and a preset on Claude or OpenRouter, titles leave the computer. The switch
  says so; nothing blocks it.
- What Franziska reads (window titles whatever the two title switches say, screenshot files by
  path, the excluded applications list) goes to her own model.
- Any program running as this Windows user can read the connection token from the registration
  file.
- A damaged or locked `history.db` blocks edits, the tray timer included (5 s busy wait).
- A crash between recording and committing leaves a listed change that never happened.
- All three programs must be rebuilt together for schema 3; an old recorder left running refuses
  the upgraded file and stops tracking until restarted.
- `history.db` grows with every edit; nothing prunes it except erasing single changes.
- Franziska's requests need the viewer running in the background: one more process, which ends
  itself after ten idle minutes.
- Sort activity "after each day" happens only at the next start of the viewer program.
- The rule added after the same sorting on three days can be wrong; it applies until undone.
- Undo of a countdown definition needs the recorder running. A deleted one comes back at the end of
  the list, stopped, and is no longer the one shown in the tray.

## Known small gaps
- A preset named for one request does not apply to a sort it starts.
- Reports calls a section "Activity per project, by rules"; assignments count in it too.
- The model's words round a timer under a minute to "0 min" beside a figure of some seconds.
- What agents get is not filtered yet as `AGENTS.md` requires: [PLAN.md](PLAN.md), T14.

## Older open questions
- Activity periods and their titles are kept until a retention is set. Keep forever by default?
- Command-line agents may edit and delete the user's entries, and the viewer may edit agents'.
- `DayTotal.agent_ms` adds the agents up, so several agents can exceed 24 h in a day.
- `suggest_entries` still counts time of an application excluded later inside a mixed suggestion.
- The CSV layout has not been tried against a real Toggl Track account.

## Gotchas
- A test must never call `TimeDb::open_default` or `timer::open`: pass a temporary path.
- A script that walks the viewer with `ENDROLL_HOME` still shares WebView2's local storage (the
  last view shown) with the real viewer.
- The settings dialog holds several buttons named Save; the dialog's own is the primary one.
- Only one `endroll-viewer` runs per Windows user; the release checks refuse to start beside one.
- `ENDROLL_OFFSCREEN` keeps the viewer window and the prompts off the screen; the check scripts set it.
- Vitest also collects tests from `.claude/worktrees/` while worktrees exist.
- `tracking-check.ps1` and `input_smoke` need the keyboard focus and an otherwise quiet desktop.
- `tauri` is run through `pnpm tauri`; there is no global `cargo tauri`.
- Windows PowerShell 5.1 puts a byte order mark in front of text piped to a program;
  `endroll-cli call <tool> -` strips it.

## Relevant files and records
Plan: [PLAN.md](PLAN.md), [plans/m5-assistant.md](plans/m5-assistant.md). Specification:
[SPEC.md](SPEC.md). Architecture: [ARCHITECTURE.md](ARCHITECTURE.md). History:
[history/INDEX.md](history/INDEX.md). Commands: [../AGENTS.md](../AGENTS.md).
