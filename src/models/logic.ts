import type { ModelsData, ProviderId } from "../agent-kit/models/types";

export const ASSISTANT = "endroll.assistant";

/** True once the Assistant has a model it can run on. */
export function assistantReady(data: ModelsData): boolean {
  const resolved = data.tasks[ASSISTANT]?.resolved;
  return !!resolved && !resolved.problem;
}

function destination(provider: ProviderId, data: ModelsData): string {
  if (provider === "claude") return "Claude, over the internet";
  if (provider === "openrouter") return "OpenRouter, over the internet";
  const address = data.providers.ollama?.base_url;
  return address ? `Ollama at ${address}` : "Ollama";
}

/** Where window titles go once allowed: to whatever Endroll's tasks run on now. */
export function titlesDestination(data: ModelsData | null): string {
  const places = new Set<string>();
  for (const task of Object.values(data?.tasks ?? {})) {
    const provider = task.app === "endroll" && !task.resolved?.problem && task.resolved?.provider;
    if (provider) places.add(destination(provider, data!));
  }
  const to = places.size ? [...places].join(" and to ") : "the provider of the preset a task uses";
  return `Allowed, window titles and application names are sent to ${to}. Titles can hold document names and mail subjects. Excluded applications are never sent.`;
}
