// Sample data and a stand-in for the app's command, for tests and for looking at the page.
// Not exported from index.ts.
import { ModelsPage } from "./ModelsPage";
import type { Call, HistoryEntry, ModelsData, Preset } from "./types";

export function sampleData(): ModelsData {
  const empty = (id: string, name: string): Preset => ({
    id,
    name,
    builtin: true,
    provider: null,
    model: null,
    reasoning: null,
  });
  const task = (app: string, name: string, description: string, starts_at: string) => ({
    app,
    name,
    description,
    starts_at,
    needs: [],
    preset: starts_at,
  });
  return {
    version: 1,
    providers: { claude: { program: null }, openrouter: {}, ollama: { base_url: "http://127.0.0.1:11434" } },
    presets: [empty("quick", "Quick"), empty("standard", "Standard"), empty("deep", "Deep")],
    tasks: {
      "engram.assistant": task("engram", "Assistant", "Carries out what you ask", "standard"),
      "engram.titles": task("engram", "Titles", "Suggests a title for a note", "quick"),
      "envoy.triage": task("envoy", "Sorting", "Sorts new mail", "quick"),
    },
  };
}

/** Keeps the data in memory. `log` lists every command received. */
export function makeFakeCall(data: ModelsData = sampleData()) {
  let state = data;
  let history: HistoryEntry[] = [];
  const snapshots = new Map<HistoryEntry["id"], string>();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const log: { cmd: string; args: any }[] = [];
  let count = 0;

  const record = (what: string, undoes?: HistoryEntry["id"]) => {
    const id = `h${++count}`;
    snapshots.set(id, JSON.stringify(state));
    history = [
      ...history,
      { id, at: new Date(2026, 0, 1, 12, 0, count).toISOString(), app: "engram", what, undoes },
    ];
  };
  const resolved = () => {
    const out: ModelsData = JSON.parse(JSON.stringify(state));
    for (const task of Object.values(out.tasks)) {
      const preset = out.presets.find((p) => p.id === task.preset);
      task.resolved =
        preset?.provider && preset.model
          ? { preset: preset.id, provider: preset.provider, model: preset.model, reasoning: preset.reasoning }
          : { problem: { kind: "no_model", message: `No model is chosen for ${task.name}.` } };
    }
    return out;
  };

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const call: Call = async (cmd, args: any) => {
    log.push({ cmd, args });
    switch (cmd) {
      case "get":
        return resolved();
      case "history":
        return history;
      case "provider_status":
        if (args.provider === "claude") return { connected: true, detail: "Signed in." };
        if (args.provider === "openrouter") return { connected: false, detail: "No key is saved." };
        return {
          connected: true,
          detail: "Set to handle 8192 tokens of text.",
          models: [
            { id: "model-small", supports: { tools: true } },
            { id: "model-large", reasoning_levels: ["low", "high"] },
          ],
        };
      case "set_key":
        return {};
      case "test":
        return { ok: true, text: "Hello." };
      case "set_provider":
        record("Changed the Ollama address");
        state = { ...state, providers: { ...state.providers, ollama: { base_url: args.base_url } } };
        return {};
      case "save_preset": {
        record(`Saved preset ${args.name}`);
        const id: string = args.id ?? args.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
        const old = state.presets.find((p) => p.id === id);
        const next: Preset = { ...args, id, builtin: old?.builtin ?? false };
        const presets = old ? state.presets.map((p) => (p.id === id ? next : p)) : [...state.presets, next];
        state = { ...state, presets };
        return { id };
      }
      case "delete_preset": {
        record(`Deleted preset ${args.id}`);
        const reset_tasks = Object.keys(state.tasks).filter((id) => state.tasks[id].preset === args.id);
        const tasks = { ...state.tasks };
        for (const id of reset_tasks) tasks[id] = { ...tasks[id], preset: tasks[id].starts_at };
        state = { ...state, presets: state.presets.filter((p) => p.id !== args.id), tasks };
        return { reset_tasks };
      }
      case "set_task": {
        record(`Changed the preset of ${state.tasks[args.task].name}`);
        const task = { ...state.tasks[args.task], preset: args.preset };
        state = { ...state, tasks: { ...state.tasks, [args.task]: task } };
        return {};
      }
      case "undo": {
        const snapshot = snapshots.get(args.id);
        if (!snapshot) throw { kind: "conflict", message: "That change cannot be undone." };
        record("Undid a change", args.id);
        state = JSON.parse(snapshot);
        return {};
      }
      default:
        throw { kind: "config", message: `Unknown command ${cmd}.` };
    }
  };
  return { call, log };
}

const demo = makeFakeCall();

export function Demo() {
  return <ModelsPage call={demo.call} app="engram" />;
}
