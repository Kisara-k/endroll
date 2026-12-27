---
id: 2026-12-27-closing-stays-the-default
title: Closing blocked applications stays the default after the research
date: 2026-12-27
kind: decision
summary: The owner kept "close" as the default for blocked applications after being told that no study supports it and that strict locks frustrate.
tags: [focus, blocking, risk]
decided-by: owner
owner-words: "Plan is fine as is." (2026-12-27)
related: [2026-12-27-focus-suite-scope, 2026-12-27-focus-suite-design]
---

# Closing blocked applications stays the default after the research

## Context
The owner had decided that a listed application is closed right after it starts
([record](2026-12-27-focus-suite-scope.md)). Research done afterwards found no study of closing applications,
and findings on strict locks that point towards frustration. The plan was handed over with one question:
close by default, or minimize by default, given that risk.

## Decision
It stays "close". The words above answered that question. "Minimize" can be chosen per application.

## Alternatives considered
Minimize by default: less loss when something is closed by mistake, but it leaves the distraction one click
away.

## Evidence
Verified on the release build with test programs (`scripts/block-check.ps1`): the close request left 3 ms
after the window came to the front, one that was open before was closed only after a yes, and one that
asked a question of its own was left alone. Not tried with real applications (PLAN.md, T16).

## Consequences
SPEC's open question about R67 is gone.
