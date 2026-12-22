import type {
  HistoryEntry,
  ModelInfo,
  ModelsData,
  Preset,
  ProviderId,
  ProviderStatus,
  Resolved,
  Task,
} from "./types";

export const PROVIDERS: { id: ProviderId; name: string }[] = [
  { id: "claude", name: "Claude" },
  { id: "openrouter", name: "OpenRouter" },
  { id: "ollama", name: "Ollama" },
];

export function providerName(id: ProviderId): string {
  return PROVIDERS.find((p) => p.id === id)?.name ?? id;
}

/** The message of a rejected `call`, as given. */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  const message = (error as { message?: unknown } | null | undefined)?.message;
  return typeof message === "string" ? message : String(error);
}

/** True while none of the starting presets has anything chosen. */
export function needsFirstSetup(presets: Preset[]): boolean {
  const builtin = presets.filter((p) => p.builtin);
  return builtin.length > 0 && builtin.every((p) => !p.provider && !p.model);
}

export type TaskView = "this" | "all";
export type TaskRow = Task & { id: string };
export interface TaskGroup {
  app: string;
  title: string;
  tasks: TaskRow[];
}

/** Tasks grouped by app, the current app first; with view "this", only its group. */
export function groupTasks(tasks: ModelsData["tasks"], app: string, view: TaskView): TaskGroup[] {
  const rows = Object.keys(tasks)
    .map((id) => ({ ...tasks[id], id }))
    .filter((t) => view === "all" || t.app === app)
    .sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
  const apps = Array.from(new Set(rows.map((t) => t.app))).sort(
    (a, b) => Number(b === app) - Number(a === app) || a.localeCompare(b),
  );
  return apps.map((name) => ({
    app: name,
    title: name.charAt(0).toUpperCase() + name.slice(1),
    tasks: rows.filter((t) => t.app === name),
  }));
}

export function formatRunsOn(resolved: Resolved | undefined): { text: string; problem: string | null } {
  const problem = resolved?.problem?.message ?? null;
  if (!resolved?.provider || !resolved.model) return { text: problem ? "Cannot run" : "Not known", problem };
  const reasoning = resolved.reasoning || "default";
  return { text: `${providerName(resolved.provider)}, ${resolved.model}, reasoning ${reasoning}`, problem };
}

/** Model ids to pick from; empty when the provider returns no list. */
export function modelChoices(status: ProviderStatus | undefined): string[] {
  return status?.models?.map((m) => m.id) ?? [];
}

function modelInfo(status: ProviderStatus | undefined, model: string): ModelInfo | undefined {
  return status?.models?.find((m) => m.id === model);
}

/** Reasoning levels the model reports; empty when they are not known. */
export function reasoningChoices(status: ProviderStatus | undefined, model: string): string[] {
  return modelInfo(status, model)?.reasoning_levels ?? [];
}

export function capabilityText(status: ProviderStatus | undefined, model: string): string {
  const supports = modelInfo(status, model)?.supports;
  const word = (value: boolean | undefined) => (value === undefined ? "not known" : value ? "yes" : "no");
  return `Tools: ${word(supports?.tools)}. Fixed form: ${word(supports?.schema)}. Web search: ${word(supports?.web_search)}.`;
}

export interface PresetForm {
  name: string;
  provider: ProviderId | "";
  model: string;
  reasoning: string;
}

export const EMPTY_FORM: PresetForm = { name: "", provider: "", model: "", reasoning: "" };

export function formOf(preset: Preset): PresetForm {
  return {
    name: preset.name,
    provider: preset.provider ?? "",
    model: preset.model ?? "",
    reasoning: preset.reasoning ?? "",
  };
}

/** A level chosen for one provider or model is dropped when it cannot apply to the next. */
export function withProvider(form: PresetForm, provider: ProviderId | ""): PresetForm {
  return { ...form, provider, model: "", reasoning: "" };
}

export function withModel(form: PresetForm, model: string, status: ProviderStatus | undefined): PresetForm {
  const levels = reasoningChoices(status, model);
  const keep = levels.length === 0 || levels.includes(form.reasoning);
  return { ...form, model, reasoning: keep ? form.reasoning : "" };
}

export type FormErrors = Partial<Record<"name" | "provider" | "model", string>>;

export function validatePreset(form: PresetForm): FormErrors {
  const errors: FormErrors = {};
  if (!form.name.trim()) errors.name = "Enter a name.";
  if (!form.provider) errors.provider = "Choose a provider.";
  if (!form.model.trim()) errors.model = "Enter a model.";
  return errors;
}

/** Arguments of `save_preset`; without an id a new preset is made. */
export function saveArgs(form: PresetForm, id?: string) {
  return {
    ...(id === undefined ? {} : { id }),
    name: form.name.trim(),
    provider: form.provider,
    model: form.model.trim(),
    reasoning: form.reasoning.trim() || null,
  };
}

/** `tasks` and `presets` as they were before the deletion. */
export function resetTasksMessage(
  deleted: string,
  resetIds: string[],
  tasks: ModelsData["tasks"],
  presets: Preset[],
): string {
  const lines = resetIds.map((id) => {
    const task = tasks[id];
    if (!task) return `${id} went back to its starting preset.`;
    const start = presets.find((p) => p.id === task.starts_at)?.name ?? task.starts_at;
    return `${task.name} went back to its starting preset (${start}).`;
  });
  return [`Deleted ${deleted}.`, ...lines].join(" ");
}

/** Newest first. Entries with the same time are taken to be listed oldest first. */
export function sortHistory(entries: HistoryEntry[]): HistoryEntry[] {
  return [...entries].reverse().sort((a, b) => (a.at < b.at ? 1 : a.at > b.at ? -1 : 0));
}

/** Entries in `after` that are not in `before`, newest first: the order to undo them in. */
export function newEntries(before: HistoryEntry[], after: HistoryEntry[]): HistoryEntry[] {
  const seen = new Set(before.map((e) => e.id));
  return sortHistory(after).filter((e) => !seen.has(e.id));
}

export function undoneIds(entries: HistoryEntry[]): Set<string | number> {
  const ids = new Set<string | number>();
  for (const e of entries) if (e.undoes !== undefined && e.undoes !== null) ids.add(e.undoes);
  return ids;
}

export function formatTime(at: string | number): string {
  const date = new Date(at);
  return Number.isNaN(date.getTime()) ? String(at) : date.toLocaleString();
}
