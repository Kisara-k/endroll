---
id: 2026-12-27-focus-suite-design
title: "Focus suite: scope split, order and design choices"
date: 2026-12-27
kind: decision
summary: Endroll owns attention, agents own the person; recorder runs sessions; browser extension; own to-do list; check-ins and breaks off until set.
tags: [focus, blocking, breaks, todos, browser, schedules, design]
decided-by: agent
related: [2026-12-27-focus-suite-scope, 2026-12-10-process-architecture, 2026-12-22-franziska-full-access]
---

# Focus suite: scope split, order and design choices

## Context
Five milestones were planned from the owner's decisions and two rounds of research. The owner suggested or
agreed to several of these; they are still the agent's choices and can be changed without asking.

## Decision
- **Split**: Endroll owns attention during work and its record, works without an agent and never calls
  one. Franziska keeps goals in life, planning, calendar, reminders, habits, coaching.
- **Sessions** run in the recorder, are kept in `time.db`, are changed over the pipe. Only Endroll runs them
  in the end; Franziska gets no fallback timer.
- **Websites** through a browser extension with rules that end with the browser, not by reading the
  address bar.
- **Lists** are block or allow lists; closing is a normal close request, never the end of a process.
- **To-dos**: Endroll's own small list without synchronizing.
- **Breaks and check-ins** are off until the user sets them. A project marked "break" decides what
  watching counts as.
- **Schedules**: a missed start is offered, a running session never replaced.
- **Vision link**: one optional "why" line per project.
- **Order**: sessions, applications, browser, breaks and presence, to-dos and review.

## What changed from earlier proposals

| What | Before | Now | Why |
|---|---|---|---|
| Agents and blocks | start only; the user ends and loosens | everything | owner |
| Blocked application | cover or minimize | close, minimize as a choice | owner |
| To-dos | Franziska's list, dated copy in Endroll | own list, no synchronizing | useful without an agent |
| Franziska's sessions | used when Endroll is missing | none in the end | one timer, one history |
| Order | presence and websites first | sessions first | everything else attaches to a session; presence can still be moved forward |
| Check-ins | (new) at a set interval | the same, but off until set | research does not support timed questions |
| Break suggestions | after continuous activity | the same, but off until set | no interval is supported by research |

## Alternatives considered
In each plan under "Settled decisions".

## Evidence
[Directions](../../directions/README.md); code facts in
[M6, Context](../../plans/archive/m6-focus-sessions.md#context).

## Consequences
- Open points to try on the real machine come first in M7, M8 and M9.
- SPEC's R20, R26, R27, R34 and R41 are refined by the new requirements once built.
