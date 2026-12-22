---
id: 2026-12-22-models-are-settings
title: Models are user presets over three providers
date: 2026-12-22
kind: decision
summary: No model is built into Endroll; the user's shared presets (provider, model, reasoning) are assigned per task on a Models page.
tags: [ai, models, settings]
decided-by: owner
owner-words: "Models must not be hard-coded parts of the application, but user settings." (2026-12-22)
related: [2026-12-22-assistant-does-the-work, 2026-12-22-ai-tasks-and-what-a-model-sees]
---

# Models are user presets over three providers

## Context
Endroll had no model access. The owner's other applications share presets (Quick, Standard, Deep
and the user's own) over Claude through the subscription, OpenRouter and Ollama, kept by the
shared `agent-kit` library.

## Decision
Endroll contains no model name. Its tasks use presets from the shared folder, chosen on a Models
page in its settings.
The agent chose: the copied `agent-kit` library as the only model boundary, the task names and
their starting presets (see the related record), and that the page lives in the viewer's settings.

## Alternatives considered
- A model setting of Endroll's own: the owner would set every application separately.
- Leaving model access to Franziska: Endroll could not work alone.

## Evidence
Reported: `agent-kit` `docs/INTERFACES.md`, section 2; verified there on Claude Code 2.1.330, not
in Endroll.

## Consequences
SPEC R51 and S13. "No cloud" in SPEC became: text goes only to the provider of the chosen preset.
The viewer program gains HTTP and MCP code through the library; the recorder does not (N9).
