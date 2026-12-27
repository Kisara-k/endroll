---
id: 2026-12-27-focus-suite-scope
title: "Focus suite: what the owner decided about sessions, agents and closing applications"
date: 2026-12-27
kind: decision
summary: Agents control all of focus sessions; blocked applications close by default, open ones after a yes; Franziska's own timer goes with its data.
tags: [focus, blocking, agents, franziska, scope]
decided-by: owner
owner-words: "Make close it right after it starts the default option, and if it doesn't close, like have a pop-up or notification asking the user to close that application." (2026-12-27)
related: [2026-12-27-focus-and-productivity-suite, 2026-12-27-focus-suite-design]
---

# Focus suite: what the owner decided about sessions, agents and closing applications

## Context
The directions of the same day were adopted ("proceed with implementing and testing all of this
end-to-end"), then refined in a second session. Implementation was paused until the plan is written.
The owner asked that only explicit instructions count as the owner's: suggestions and approved
proposals are the agent's and are in [the design record](2026-12-27-focus-suite-design.md).

## Decision
1. Connected agents control everything about focus sessions: "Francisca should be able to control focus
   sessions through this app, and also schedule focus sessions and intentions and control everything
   via as well."
2. A blocked application is closed right after it starts, by default; otherwise the user is asked to close
   it (words above).
3. Applications already open at the start: "use the same kind of center notification to ask the user if
   these are okay to close, and close through the application. And if the application cannot close, then
   ask the user to close it themselves."
4. When Franziska's own focus timer is removed, nothing of it is kept: "those should be completely removed
   and discarded from the app."

## Alternatives considered
- Decision 1 replaces the agent's proposal that only the user ends or loosens a block.
- Decision 2: minimizing was the agent's proposal and stays as a choice per application.

## Evidence
Research on decision 2 came afterwards: no study of closing applications was found; findings on strict
locks and user reviews point towards frustration
([sources](../../directions/app-and-website-blocking.md)). The owner has not yet answered to that; the
risk is open.

## Consequences
- SPEC R58 to R84, plans M6 to M10.
- Removing Franziska's timer is later work in her repository.
