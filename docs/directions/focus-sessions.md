# Focus sessions

Adopted 2026-12-27 as R58 to R65 and R78 (M6, check-ins M9).

## The idea
One action, "focus on this for 50 minutes", starts what are separate things today: a time limit, a
time entry for the project, a [block or allow list](app-and-website-blocking.md) and
[breaks](further-ideas.md#breaks). A session can also be open-ended and count up. The user can say what
it is for, tick off goals, and see afterwards how the time was actually spent.

## Intention and goals
- Stated goals and recorded progress help: prompted progress monitoring improved goal attainment
  (d = .40, 138 randomized studies, verified in the abstract; mostly health goals), and setting goals
  helped (d = .34, reported).
- Users like an intention that stays visible and dislike many questions before a session.
- So: one optional line and a short list of goals to tick. Starting stays one action. The same list
  supplies "what is left" for breaks and the summary.
- A link to the user's vision: one optional "why" line on a project, which an agent may fill. No goal
  hierarchy in Endroll.

## Check-ins
- The evidence does **not** support asking "what are you working on?" at fixed times. No study found
  isolates a benefit; badly timed interruptions are measurably more annoying (small laboratory
  studies, verified); people asked every 10 minutes disliked it strongly. One hourly question was
  tolerated (reported).
- In the closest study (22 people, 3 weeks, preprint, verified) a stated intention with a reminder
  every 25 minutes and a visible display beat logging alone on immersion; the reminder's own share is
  unknown. Prompts on detected drift reduced time off task but disturbed, and users called 31% of the
  rated judgments wrong.
- So: check-ins exist but are off until the user sets an interval; 60 minutes is offered first. One
  click answers, the prompt waits for a pause, and it shows the intention and what is left.

## End of a session
Users dislike being cut off while deep in work and breaks that start by themselves. So "continue" is
as easy as "break", and the time between the end and the click is not lost.

## Schedules
- Wanted by users of blockers. Comparable applications warn before the start; with a session already
  running one ignores the new start and another ends the old session. None read explains sleep.
- So: a notice before the start, "skip today", a running session is never replaced, and a start missed
  through sleep or absence is offered, never made late by itself.

## Control from outside
Several products let a program start a session with a goal and a length, and it is asked for. For
Endroll the owner decided that connected agents control everything about sessions, scheduling included.
Agents need: the current session with its end and pause state, a lasting id, an optional reference of
their own, and a way to ask which sessions finished that neither misses nor repeats one.

**Franziska Studio** has focus sessions of her own today (verified: `src-tauri/src/ext/focus.rs`; her
SPEC R17 keeps them separate). The scope is that only Endroll runs sessions in the end. That is later
work in her repository: [list](../plans/archive/m6-focus-sessions.md#follow-up-for-franziska).

## Sources
- [Harkin 2016](https://eprints.whiterose.ac.uk/id/eprint/87431/), [Epton 2017](https://pubmed.ncbi.nlm.nih.gov/29189034/)
- [Intention assistant study](https://arxiv.org/html/2510.14513v3), [Adamczyk and Bailey 2004](https://hci.rwth-aachen.de/materials/conferences/CHI2004/1p271.pdf), [Iqbal and Bailey 2010](https://www.interruptions.net/literature/Iqbal-TOCHI10.pdf)
- [Windows FocusSessionManager](https://learn.microsoft.com/en-us/uwp/api/windows.ui.shell.focussessionmanager)
