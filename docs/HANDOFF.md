---
updated: 2026-12-15
branch: main
history: [2026-12-15-endroll-countdowns-and-tracker-features, 2026-12-10-time-tracking-in-one-app, 2026-12-10-process-architecture]
plan: docs/PLAN.md
---

# Handoff

Current development state, written so a different person or coding agent can continue without the
previous conversation. Overwrite it at each handoff (git keeps earlier versions). Durable decisions
go to `docs/history/`, not here.

## Goal
Deliver what [SPEC.md](SPEC.md) specifies. M4 (rename to Endroll, countdowns from tray-timer,
tags, continue, time away, CSV exchange, agent tools, Franziska Studio) is built and merged; its
release build of the viewer and the checks that need a person are open.

## State (M4, 2026-12-15)
- [verified] `pnpm verify` passes on main after all merges: 55 frontend tests, 355 Rust tests.
- [verified] Release recorder and command-line program: `scripts/countdown-check.ps1` 14 of 14
  (AC17), `scripts/mcp-check.ps1` (23 tools).
- [verified, mock data only] Timers view, Tray icon tab, tags, continue, away banner and CSV were
  looked at by the workers in the browser preview at 1280 px and about 700 px.
- [not run] `pnpm build:all` since the viewer changes (the viewer executable in `target/release`
  is missing or stale), `scripts/viewer-check.ps1`, `scripts/lifecycle-check.ps1`,
  `scripts/tracking-check.ps1`, the root `Endroll.lnk` shortcut.
- [unverified, needs a person] AC18: the countdown icon in the real tray, the finish
  notification and its sound, both global shortcuts, the tray timer menu, and a real absence
  leading to the away prompt and a discard. AC21 in the built viewer, including the file dialogs.
- [unverified] The CSV layout against a real Toggl Track account.
- Acceptance criteria AC15 to AC22 are not yet ticked in SPEC.md; AC15, AC16, AC17, AC19, AC20
  and AC22 have passing checks and can be ticked after a re-run.

## Next steps
1. `pnpm build:all`, recreate `Endroll.lnk` in the project root, run the four release scripts.
2. Walk AC18 and AC21 by hand; tick the criteria in SPEC.md; set M4 done in PLAN.md and move
   `plans/m4-endroll.md` to `plans/archive/`.
3. Franziska Studio (`Apps/franziska-studio`) has three local commits for her Endroll module
   (a4a6cd3, 174405c, a1f6689), verified there, not pushed.
4. This repository has no remote. `Apps/tray-timer` is untouched; retiring it is the owner's call.

## Gotchas
- A test must never call `TimeDb::open_default` or `timer::open`: pass a temporary path
  (`ipc_server::handle_with`). One did during development and created an empty
  `%APPDATA%\Endroll\time.db`, which was removed.
- Vitest also collects tests from `.claude/worktrees/` while worktrees exist.

## Earlier state (M1 to M3)
## Constraints
- Requirements and criteria are in [SPEC.md](SPEC.md); design in [ARCHITECTURE.md](ARCHITECTURE.md).
- Typed characters are never stored; no video, audio, OCR, AI analysis or cloud features.
- Agents get no screenshots, and window titles only when the user switches that on.

## State
- [verified] `pnpm build:all` builds `endroll.exe`, `endroll-viewer.exe` and
  `endroll-cli.exe`. `pnpm verify` passes: 28 frontend tests; Rust tests end-core 41,
  end-recorder 68, end-time 64, end-cli 35 + 8, viewer 4.
- [verified] Release build: `scripts/lifecycle-check.ps1` 10 of 10; `scripts/tracking-check.ps1`
  (periods with application and title for two test windows; titles absent for agents when switched
  off); `scripts/mcp-check.ps1` (17 tools, MCP session, one-shot commands, refusals);
  `scripts/viewer-check.ps1` (Time: timer start and stop makes an entry; Reports: a bar;
  Screenshots: thumbnails, full image, pause and resume).
- [verified] Time, Reports and Projects looked at in the browser preview with sample data at
  1400 px (workers also at 760 px).
- [unverified] Everything under M2 in [PLAN.md](PLAN.md); pausing tracking alone in the release
  build (seen once in a debug run); in the built viewer: editing entries, projects, rules,
  suggestions, jump to screenshots and tracking settings against real data (sample data only);
  a real MCP client (only raw JSON-RPC was driven); `input_smoke` since the rename.

## Done since last handoff
- Renamed from Activity Archive; time record (`end-time`), activity tracker in the recorder,
  agent access (`end-cli`), glass interface with four views. Built by parallel workers in
  worktrees; all branches are merged and removed.

## In progress
- Nothing.

## Working tree
- Branch `main`, clean, nothing pushed. No worktrees left.

## Next steps
1. Use it for a day, then decide the open questions below.
2. Work through M2 and the open parts of AC13 and AC14.
3. Optional: register `endroll-cli mcp` with the agents that should use it (see README).

## Blockers and open questions
- Activity periods and their titles are kept until a retention is set. Keep forever by default?
- Agents may edit and delete the user's entries, and the viewer may edit agents' entries.
- `DayTotal.agent_ms` adds the agents up, so several agents can exceed 24 h in a day.
- `suggest_entries` still counts time of an application excluded later inside a mixed suggestion
  (it is not named); a clean fix needs a `end-time` function that suggests from redacted periods.
- Presence needs input: after start or unlock the first period opens at the first input.
- The tray toggle offers Resume (both) when only one side is paused.

## Relevant files and records
- Plan: [PLAN.md](PLAN.md), [plans/m3-time-tracking.md](plans/m3-time-tracking.md).
  Specification: [SPEC.md](SPEC.md). Architecture: [ARCHITECTURE.md](ARCHITECTURE.md). Design:
  [DESIGN.md](DESIGN.md). History: [history/INDEX.md](history/INDEX.md).

## Run and verify
Commands are listed under Commands in [../AGENTS.md](../AGENTS.md); they are not repeated here.
Last verification run (2026-12-10): as under State.

## Gotchas
- The tracker counts presence only from input, so a check that only switches windows leaves no
  periods; `scripts/tracking-check.ps1` sends F15 for that reason and takes the keyboard focus.
- Windows PowerShell 5.1 puts a byte order mark in front of text piped to a program;
  `endroll-cli call <tool> -` strips it.
- `input_smoke` injects real input and reads real captures, so other desktop activity during the
  run can add stray entries and fail a check. Its "typing captured before Enter" check depends on
  `ENDROLL_SMOKE_ENTER_DELAY_MS` (default 30): the pre-Enter capture is best effort.
- In Windows PowerShell 5.1 a function returning a one-element array unrolls it and a lone
  CimInstance has no `Count`; the scripts return `, @(...)` for that reason.
- `tauri` is run through `pnpm tauri`; there is no global `cargo tauri`.
- Vitest also collects tests from `.claude/worktrees/` while worktrees exist.
