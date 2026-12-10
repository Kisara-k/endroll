---
updated: 2026-12-10
branch: main
history: [2026-12-10-process-architecture, 2026-12-10-input-mechanisms, 2026-12-10-capture-api, 2026-12-10-image-codec]
plan: docs/PLAN.md
---

# Handoff

Current development state, written so a different person or coding agent can continue without the
previous conversation. Overwrite it at each handoff (git keeps earlier versions). Durable decisions
go to `docs/history/`, not here.

## Goal
Deliver what [SPEC.md](SPEC.md) specifies. M1 (build and test end to end) is done; M2 confirms the
behavior that needs a person at the machine.

## Constraints
- Requirements and criteria are in [SPEC.md](SPEC.md); design in [ARCHITECTURE.md](ARCHITECTURE.md).
- Typed characters are never stored; no video, audio, OCR, AI analysis or cloud features.

## State
- [verified] Recorder and viewer build with `pnpm build:all`; AC1 to AC6 pass.
- [verified] Real viewer on a real archive: thumbnails and 2560 x 1600 images load through the
  `shot` scheme, application filter, statistics, pause and resume work (`scripts/viewer-check.ps1`).
- [verified] Paused recorder with the machine in use: 219 ms CPU in 60 s, 14 MB working set,
  11 threads, no graphics modules. Recording with the machine in use: 1,031 ms CPU in 60 s for
  5 captures, 52 MB working set right after captures.
- [unverified] Idle CPU on an untouched machine (AC8), touchpad scrolling and taps, lock, sleep,
  display off (AC9), autostart entry, time filter and settings change in the real viewer (AC7).

## Done since last handoff
- Whole application implemented from the template.

## In progress
- Nothing.

## Working tree
- Branch `main`, first commit made at this handoff.

## Next steps
1. Work through M2 in [PLAN.md](PLAN.md); these need a person at the machine.

## Blockers and open questions
- None recorded.

## Relevant files and records
- Plan: [PLAN.md](PLAN.md). Specification: [SPEC.md](SPEC.md). Architecture: [ARCHITECTURE.md](ARCHITECTURE.md). Design: [DESIGN.md](DESIGN.md). History: [history/INDEX.md](history/INDEX.md).

## Run and verify
Commands are listed under Commands in [../AGENTS.md](../AGENTS.md); they are not repeated here.
Last verification run (2026-12-10): `pnpm verify` passed; `scripts/lifecycle-check.ps1` 10 of 10;
`scripts/viewer-check.ps1` as above; `input_smoke` all checks passed in its best run (see Gotchas).

## Gotchas
- `input_smoke` injects real input and reads real captures, so other desktop activity during the
  run can add stray entries and fail a check. Its "typing captured before Enter" check depends on
  `AA_SMOKE_ENTER_DELAY_MS` (default 30): the pre-Enter capture is best effort.
- In Windows PowerShell 5.1 a function returning a one-element array unrolls it and a lone
  CimInstance has no `Count`; the scripts return `, @(...)` for that reason.
- `tauri` is run through `pnpm tauri`; there is no global `cargo tauri`.
