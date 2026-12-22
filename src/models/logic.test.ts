import { describe, expect, it } from "vitest";
import type { ModelsData, Resolved } from "../agent-kit/models/types";
import { ASSISTANT, assistantReady, titlesDestination } from "./logic";

function data(assistant: Resolved, sort: Resolved): ModelsData {
  const task = (resolved: Resolved) => ({ app: "endroll", name: "", description: "", starts_at: "quick", needs: [], preset: "quick", resolved });
  return {
    version: 1,
    providers: { ollama: { base_url: "http://127.0.0.1:11434" } },
    presets: [],
    tasks: { [ASSISTANT]: task(assistant), "endroll.sort_activity": task(sort) },
  };
}

const none: Resolved = { provider: null, problem: { kind: "no_model", message: "No model is chosen." } };

describe("models panel", () => {
  it("is ready only when the Assistant has a model", () => {
    expect(assistantReady(data(none, { provider: "claude" }))).toBe(false);
    expect(assistantReady(data({ provider: "claude" }, none))).toBe(true);
  });

  it("names each place titles would be sent once", () => {
    expect(titlesDestination(data({ provider: "claude" }, { provider: "claude" }))).toContain("sent to Claude, over the internet.");
    expect(titlesDestination(data({ provider: "openrouter" }, { provider: "ollama" }))).toContain(
      "sent to OpenRouter, over the internet and to Ollama at http://127.0.0.1:11434.",
    );
    expect(titlesDestination(data(none, none))).toContain("the provider of the preset a task uses");
  });
});
