---
id: 2026-12-22-one-way-to-sort
title: Every caller sorts a range of days through Sort activity
date: 2026-12-22
kind: decision
summary: The Assistant and Franziska hand sorting to Sort activity (a tool and a workflow) so its review and its memory of undone sortings apply.
tags: [sort-activity, assistant, franziska]
decided-by: agent
related: [2026-12-22-ai-tasks-and-what-a-model-sees, 2026-12-22-franziska-full-access]
---

# Every caller sorts a range of days through Sort activity

## Context
The Assistant could assign activity itself with `assign_activity`, and the connection offered no
workflow, so "sort last week's activity" would have gone past Sort activity: no review for unsure
groups, and no memory of what the user had undone or dismissed (R47).

## Decision
The agent chose: the Assistant has a `sort_activity` tool and the connection a `sort_activity`
workflow. Both only put a sort job in the requests queue, under the requester of whoever asked.
The Assistant keeps `assign_activity` for a single, named assignment.

## Alternatives considered
- Leave it to the Assistant's own tools: loses the review and the memory.
- Run the sort inside the Assistant's request: one model call nested in another, and two sets of
  changes in one request.

## Evidence
`cargo test -p endroll-viewer assistant_hands_sorting` and
`connect_the_sort_workflow` with a scripted model.

## Consequences
The sort runs after the request that asked for it, and its changes are a request of their own in
the history. It is refused while window titles are not allowed. A preset named for the request
does not apply to the sort job, which uses the Sort activity task's preset.
