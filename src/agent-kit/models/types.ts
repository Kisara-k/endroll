// Shapes of docs/INTERFACES.md sections 2.1 and 2.4.

export type ProviderId = "claude" | "openrouter" | "ollama";

// The signature the apps pass in; the shapes per command are those of section 2.4.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Call = (cmd: string, args: object) => Promise<any>;

export interface CallError {
  kind: string;
  message: string;
}

export interface Preset {
  id: string;
  name: string;
  builtin: boolean;
  provider: ProviderId | null;
  model: string | null;
  reasoning: string | null;
}

export interface Resolved {
  preset?: string;
  provider?: ProviderId | null;
  model?: string | null;
  reasoning?: string | null;
  problem?: CallError | null;
}

export interface Task {
  app: string;
  name: string;
  description: string;
  starts_at: string;
  needs: string[];
  preset: string;
  resolved?: Resolved;
}

export interface ModelsData {
  version: number;
  providers: {
    claude?: { program?: string | null };
    openrouter?: object;
    ollama?: { base_url?: string | null };
  };
  presets: Preset[];
  tasks: Record<string, Task>;
}

export interface ModelInfo {
  id: string;
  reasoning_levels?: string[] | null;
  supports?: { tools?: boolean; schema?: boolean; web_search?: boolean } | null;
}

export interface ProviderStatus {
  connected: boolean;
  detail: string;
  /** OpenRouter only: a key is stored, whether or not it works. */
  key_saved?: boolean;
  models?: ModelInfo[] | null;
}

export interface HistoryEntry {
  id: string | number;
  at: string | number;
  app: string;
  what: string;
  undoes?: string | number | null;
}

export interface TestResult {
  ok: boolean;
  text?: string | null;
  error?: string | CallError | null;
}
