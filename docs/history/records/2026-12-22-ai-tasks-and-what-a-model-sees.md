---
id: 2026-12-22-ai-tasks-and-what-a-model-sees
title: Two AI tasks; titles only when allowed, never excluded applications or screenshots
date: 2026-12-22
kind: decision
summary: Assistant (agent, Standard) and Sort activity (single request, Quick); window titles go to a model only after one switch; no screenshots to any model.
tags: [ai, privacy, sort-activity, models]
decided-by: agent
related: [2026-12-22-assistant-does-the-work, 2026-12-22-models-are-settings, 2026-12-22-franziska-full-access]
---

# Two AI tasks; titles only when allowed, never excluded applications or screenshots

## Context
The cross-application plan names Endroll's tasks and says Sort activity "is off until you turn it
on, and the switch says where titles will be sent". The coordinator's note for this milestone said
the in-app AI may see titles because the owner sees them. Window titles can show document names
and mail subjects, and R21 and R31 already keep excluded applications unnamed.

## Decision
The agent chose:
- `endroll.assistant`: an agent with tools over the time record, starting at Standard. It never
  adds up time; counting tools return the application's figures and the application shows them.
- `endroll.sort_activity`: one request with a fixed form over unmatched activity, no tools,
  starting at Quick. Sure results are applied and shown with Undo, unsure ones wait in a review.
  The application, not the model, adds a rule after the same sorting on three different days, and
  remembers what the user undid or dismissed.
- One setting, off at first and asked once, allows titles for both tasks; this keeps to the plan
  the owner approved where it and the coordinator's note differ. Excluded applications are never
  named to Endroll's own models, and Endroll sends no screenshot to a model. What Franziska reads
  is in the related record. The existing
  `agent_window_titles` switch for the command-line program stays as it is.

## Alternatives considered
- Titles always on for Endroll's AI: simpler, but sends titles to a cloud provider without a
  moment where the owner chose that.
- Separate switches for the Assistant and Sort activity: two settings for one question.
- Letting the model propose rules: less predictable than a count the application keeps.

## Evidence
Reported: `C:\Dev\Agentic\Reports\agent-backbone.md`, sections "Endroll" and "What leaves this
computer".

## Consequences
SPEC R47, R51, R54, R56, AC27, AC29. Open risks, not accepted by the owner: a title with a hidden
instruction can cause a wrong assignment or edit without a question (told in general terms
2026-12-22: "a malicious email could occasionally cause a wrong edit"); with titles allowed on
Claude or OpenRouter, titles leave the computer; the three-day rule can add a wrong rule.
