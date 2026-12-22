---
id: 2026-12-22-held-approvals-in-the-requests-queue
title: What Franziska may not do alone waits as a saved request and is made without a model
date: 2026-12-22
kind: decision
summary: A destructive direct call from the connection is saved as a needs_approval request holding that one call; only the window's yes makes it.
tags: [franziska, approvals, requests]
decided-by: agent
related: [2026-12-22-franziska-full-access, 2026-12-22-viewer-hosts-the-assistant]
---

# What Franziska may not do alone waits as a saved request and is made without a model

## Context
Deleting a screenshot, deleting more than five records at once and lowering a retention limit need
the owner's yes (R49, R53). These are direct actions of the connection, not instructions to the
Assistant, and the yes has to survive a closed window and a restart.

## Decision
The agent chose: the connection saves a request in `needs_approval` that holds the exact call. The
window shows it like any other approval. A yes makes exactly that call in the viewer, with no
model; a no ends it. Such a request cannot be continued or answered through the connection.

## Alternatives considered
- Refuse the action and let her ask again after the owner does it by hand: the owner does her work.
- Hand it to the Assistant as an instruction: a model could make a different call from the one
  approved, and it needs a model at all.
- A second queue for held calls: two places to look, two sets of saved state.

## Evidence
`cargo test -p endroll-viewer connect_` (screenshot deletion, more than five deletions, lowering a
retention limit).

## Consequences
The requests list also holds calls that no AI ever saw.
