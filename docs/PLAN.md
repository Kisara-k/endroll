---
status: active
updated: 2026-12-10
---

# Plan

The current implementation plan: milestones and the tasks of the current milestone. Requirements are
in [SPEC.md](SPEC.md) and design in [ARCHITECTURE.md](ARCHITECTURE.md). Detailed plans for a milestone
go in [plans/](plans/README.md); finished ones move to `plans/archive/`. Completed work is recorded in
[HANDOFF.md](HANDOFF.md) and `history/`, not kept here.

## Milestones
| Id | Goal | Covers | Status | Detailed plan |
|---|---|---|---|---|
| M1 | Recorder and viewer built and tested end to end | R1-R19, AC1-AC7 | done | none |
| M2 | Behavior that needs a person at the machine is confirmed | AC7 (rest), AC8, AC9 | active | none (tasks below) |

Status: `planned`, `active`, `done`. Each milestone leaves the repository working and demonstrable.

## Current milestone: M2
`needs` lists task ids that must finish first. Mark independent tasks `[P]`; they need `owns` (paths
only that task may edit) and a frozen shared interface. Tick a task only after its check has passed.
- [ ] T1 Idle cost on an untouched machine - needs: -; done when: CPU time over 60 s is near zero with no captures; verify: `scripts/idle-check.ps1` without touching the machine
- [ ] T2 Touchpad - needs: -; done when: two-finger scrolling and taps on the built-in touchpad produce scroll and click entries; verify: use the touchpad, read triggers in the viewer and counters in settings
- [ ] T3 Lock, sleep, display off - needs: -; done when: no entries appear while locked or asleep and one `resume` entry follows; verify: lock and unlock, sleep and wake, then read the timeline and `recorder.log`
- [ ] T4 Rest of AC7 in the real viewer - needs: -; done when: the time filter narrows the day and a changed setting is applied by the running recorder; verify: by hand in the built viewer
- [ ] T5 Autostart - needs: -; done when: the settings switch adds and removes the Run entry and the recorder starts at sign-in without the viewer; verify: toggle, sign out and in

## Checkpoints
- C1 after T1-T5: tick AC7, AC8 and AC9 in SPEC.md, refresh [HANDOFF.md](HANDOFF.md), commit.

## Parallel work and ownership
Sequential.

## Open questions
- None.
