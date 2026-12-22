---
id: 2026-12-22-franziska-full-access
title: Endroll gets an interface made for Franziska
date: 2026-12-22
kind: decision
summary: The viewer program serves Franziska nine functions so she reads what the user can read and hands work to Endroll's AI; replaces "no interface made for her".
tags: [franziska, agents, mcp]
decided-by: owner
owner-words: "anything I can read on the three applications, Francisca should be able to read" (2026-12-22)
supersedes: [2026-12-15-endroll-countdowns-and-tracker-features]
related: [2026-12-22-assistant-does-the-work, 2026-12-22-viewer-hosts-the-assistant, 2026-12-22-ai-tasks-and-what-a-model-sees]
---

# Endroll gets an interface made for Franziska

## Context
The 2026-12-15 record held one agent's choice: "Franziska Studio uses the existing command-line
program; Endroll gets no interface made for her." Only that line is superseded; the rename, the
countdowns and the tracker features of that record stand. The command-line program gives agents no
window titles by default, no screenshots and no history. On changes by her the owner said: "for
any like highly sensitive and destructive edits that can be like passed through an approval if
Francisca does them" (2026-12-22).

## Decision
Franziska reads what the user can read in Endroll and can do what the user does by hand, through
the nine functions of the shared library, served by the viewer program on this computer only.
The agent chose, and the owner has not confirmed: the transport and token of the library; that the
old command-line path keeps working; that she gets the list of screenshots but no image data and
does not see the list of excluded applications (both narrower than the owner's words, open in SPEC
"Open questions"); the three privacy switches she cannot change; and that destructive changes are
approved in Endroll's own window.

## Alternatives considered
- Extending the command-line tools for her: no running process to hold requests, reviews or to
  open a window, and its privacy rules (R31) are meant for agents the user trusts less.
- Giving her image data now: the owner's words allow it; left out of this milestone by the agent
  because no model in this design should receive screenshots yet.

## Evidence
Reported: `agent-kit` `docs/INTERFACES.md`, section 4.

## Consequences
SPEC R52, R53, S12; R31 now names the command-line program only. Franziska reads window titles
with her own model whatever the two title switches say: open risk, not accepted by the owner, not
yet told to the owner in these words.
