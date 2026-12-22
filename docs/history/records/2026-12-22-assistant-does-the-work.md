---
id: 2026-12-22-assistant-does-the-work
title: Endroll's own AI carries out instructions
date: 2026-12-22
kind: decision
summary: Endroll gets an instruction box and an AI that changes the time record itself; it asks only where a stop is needed.
tags: [ai, assistant, franziska]
decided-by: owner
owner-words: "The actual work process should be done by each application." (2026-12-22)
related: [2026-12-22-track-and-undo, 2026-12-22-models-are-settings, 2026-12-22-franziska-full-access, 2026-12-22-ai-tasks-and-what-a-model-sees]
---

# Endroll's own AI carries out instructions

## Context
SPEC put "analysis by a model inside the application" out of scope and said "no cloud". The owner
approved a plan for all their applications in which each has an instruction box and its own AI
(`C:\Dev\Agentic\Reports\agent-backbone.md`), and after Engram was built said: "also proceed with
implementation in the other two applications, endroll and envoy" (2026-12-22). On stops the owner
said: "don't just make everything as an approval unless it is actually necessary" and "adding
approvals or unnecessary stopping points is not a cheap, low cost risk mitigation." (2026-12-22).

## Decision
Endroll has an Assistant that works out the steps and changes entries, projects, rules and
assignments directly. A clear request is done and shown with Undo. The user is asked only for
unsure items, a missing fact, or a destructive change. Franziska rewords and hands over; the work
is Endroll's.
The agent chose: the SPEC wording (S9, S10, R44, R45, R47, R49, R50, R56), "more than five unnamed
deletions" as the line for destructive, the list of what counts as destructive in Endroll, and
that figures are rendered by the application beside the model's words.

## Alternatives considered
- Franziska's model doing the work in Endroll's data through the command-line tools: rejected by
  the owner's words above.
- Suggestions only, each accepted by hand (what R28 does for entries): kept for R28, not used for
  instructions, by the owner's words on approvals.

## Evidence
Reported: the cross-application plan; Engram's M4 plan and records as the pattern. Nothing was
built in Endroll when this was written.

## Consequences
SPEC "Out of scope" and "Constraints" were refined in place: a model inside the application is in
scope for the time record, and text goes only to the provider of the chosen preset. A wrong edit
by the AI is recoverable through the history, not prevented by a review.
