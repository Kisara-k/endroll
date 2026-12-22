import { describe, expect, it } from "vitest";
import {
  formatRunsOn,
  groupTasks,
  modelChoices,
  needsFirstSetup,
  newEntries,
  reasoningChoices,
  resetTasksMessage,
  saveArgs,
  validatePreset,
  withModel,
} from "./logic";
import type { ModelsData, Preset, ProviderStatus } from "./types";

const preset = (id: string, over: Partial<Preset> = {}): Preset => ({
  id,
  name: id[0].toUpperCase() + id.slice(1),
  builtin: true,
  provider: null,
  model: null,
  reasoning: null,
  ...over,
});
const starting = [preset("quick"), preset("standard"), preset("deep")];
const task = (app: string, name: string) => ({
  app,
  name,
  description: "",
  starts_at: "standard",
  needs: [],
  preset: "standard",
});
const tasks: ModelsData["tasks"] = {
  "envoy.triage": task("envoy", "Sorting"),
  "engram.titles": task("engram", "Titles"),
  "engram.assistant": task("engram", "Assistant"),
  "atlas.answer": task("atlas", "Answer"),
};

describe("first setup", () => {
  it("is needed only while all starting presets are empty", () => {
    expect(needsFirstSetup(starting)).toBe(true);
    expect(
      needsFirstSetup([...starting, preset("mine", { builtin: false, provider: "claude", model: "m" })]),
    ).toBe(true);
    expect(needsFirstSetup([preset("quick", { provider: "claude", model: "m" }), preset("deep")])).toBe(
      false,
    );
  });
});

describe("task grouping", () => {
  it("shows only this app", () => {
    const groups = groupTasks(tasks, "engram", "this");
    expect(groups.map((g) => g.app)).toEqual(["engram"]);
    expect(groups[0].tasks.map((t) => t.id)).toEqual(["engram.assistant", "engram.titles"]);
  });
  it("shows all apps, this one first", () => {
    expect(groupTasks(tasks, "engram", "all").map((g) => g.title)).toEqual(["Engram", "Atlas", "Envoy"]);
  });
});

describe("runs on", () => {
  it("names provider, model and reasoning", () => {
    expect(formatRunsOn({ provider: "openrouter", model: "m", reasoning: null })).toEqual({
      text: "OpenRouter, m, reasoning default",
      problem: null,
    });
    expect(formatRunsOn({ provider: "claude", model: "m", reasoning: "high" }).text).toBe(
      "Claude, m, reasoning high",
    );
  });
  it("carries the problem of a task that cannot run", () => {
    expect(formatRunsOn({ problem: { kind: "no_model", message: "No model is chosen." } })).toEqual({
      text: "Cannot run",
      problem: "No model is chosen.",
    });
  });
});

describe("pick lists", () => {
  const status: ProviderStatus = {
    connected: true,
    detail: "",
    models: [{ id: "a" }, { id: "b", reasoning_levels: ["low", "high"] }],
  };
  it("come from the provider's models", () => {
    expect(modelChoices(status)).toEqual(["a", "b"]);
    expect(reasoningChoices(status, "b")).toEqual(["low", "high"]);
  });
  it("are empty when the provider returns none", () => {
    expect(modelChoices({ connected: true, detail: "" })).toEqual([]);
    expect(modelChoices(undefined)).toEqual([]);
    expect(reasoningChoices(status, "a")).toEqual([]);
  });
  it("drop a level the new model does not report", () => {
    const form = { name: "n", provider: "ollama" as const, model: "a", reasoning: "max" };
    expect(withModel(form, "b", status).reasoning).toBe("");
    expect(withModel(form, "typed", status).reasoning).toBe("max");
  });
});

describe("preset form", () => {
  it("requires name, provider and model", () => {
    expect(Object.keys(validatePreset({ name: " ", provider: "", model: "", reasoning: "" }))).toEqual([
      "name",
      "provider",
      "model",
    ]);
    expect(validatePreset({ name: "n", provider: "claude", model: "m", reasoning: "" })).toEqual({});
  });
  it("sends an empty reasoning as null and an id only for an existing preset", () => {
    const form = { name: " n ", provider: "claude" as const, model: " m ", reasoning: "" };
    expect(saveArgs(form)).toEqual({ name: "n", provider: "claude", model: "m", reasoning: null });
    expect(saveArgs(form, "quick")).toHaveProperty("id", "quick");
  });
});

describe("after a deletion", () => {
  it("names the tasks that went back to their starting preset", () => {
    expect(resetTasksMessage("Mine", ["engram.assistant"], tasks, starting)).toBe(
      "Deleted Mine. Assistant went back to its starting preset (Standard).",
    );
    expect(resetTasksMessage("Mine", [], tasks, starting)).toBe("Deleted Mine.");
  });
});

describe("new history entries", () => {
  it("are returned newest first", () => {
    const entry = (id: string, at: string) => ({ id, at, app: "engram", what: id });
    const before = [entry("a", "2026-01-01")];
    const after = [...before, entry("b", "2026-01-02"), entry("c", "2026-01-02")];
    expect(newEntries(before, after).map((e) => e.id)).toEqual(["c", "b"]);
  });
});
