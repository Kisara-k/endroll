// Mirrors the Tauri commands in src-tauri/src/commands/history.rs, the views of
// src-tauri/src/engine/history.rs and the engine's events. Change both sides together.
import { call, inTauri } from "../api";

export type WhoKind = "you" | "tray" | "app_ai" | "franziska" | "agent";

export interface Who {
  kind: WhoKind;
  /** The agent's name; empty otherwise. */
  name: string;
}

export interface ChangeView {
  id: number;
  request: number | null;
  /** RFC 3339, UTC. */
  at: string;
  who: Who;
  text: string;
  undone: boolean;
  erased: boolean;
}

export interface RequestItem {
  type: "request";
  id: number;
  at: string;
  who: Who;
  text: string;
  state: "open" | "done" | "stopped";
  reason: string | null;
  changes: number;
  undone: number;
}

export type HistoryItem = RequestItem | ({ type: "change" } & ChangeView);

export interface HistoryPage {
  items: HistoryItem[];
  more: boolean;
}

/** As the journal wrote it; handed back unread to settle it. */
export interface Conflict {
  change: number;
  target: { kind: string; id: string };
  current: string | null;
  wanted: string | null;
}

export interface FieldView {
  name: string;
  current: unknown;
  wanted: unknown;
}

export interface ConflictView {
  conflict: Conflict;
  text: string;
  fields: FieldView[];
}

export interface UndoResult {
  undone: number[];
  conflicts: ConflictView[];
}

export type Keep = "current" | "wanted";

/** Payload of `history-changed`. */
export interface HistoryChanged {
  changes: number[];
  /** Set for a change made in the viewer by the person: the sentence of the Undo notice. */
  notice: string | null;
}

export const historyApi = {
  list: (limit: number) => call<HistoryPage>("history_list", { limit }),
  request: (id: number) => call<ChangeView[]>("history_request", { id }),
  undo: (ids: number[]) => call<UndoResult>("history_undo", { ids }),
  undoRequest: (id: number) => call<UndoResult>("history_undo_request", { id }),
  redo: (ids: number[]) => call<UndoResult>("history_redo", { ids }),
  resolve: (conflict: Conflict, keep: Keep) => call<void>("history_resolve", { conflict, keep }),
  erase: (id: number) => call<void>("history_erase", { id, confirmed: true }),
};

export type BackendEvent = "history-changed" | "data-changed" | "settings-changed";

/** Listen to an event of the backend (or of the preview's sample backend); returns the stop. */
export function onBackend<T>(name: BackendEvent, handler: (payload: T) => void): () => void {
  let stopped = false;
  let stop: (() => void) | undefined;
  const listening = async () => {
    if (inTauri) {
      const { listen } = await import("@tauri-apps/api/event");
      return listen<T>(name, (e) => handler(e.payload));
    }
    if (!import.meta.env.DEV) return undefined;
    const { mockListen } = await import("./mock");
    return mockListen(name, handler as (payload: unknown) => void);
  };
  listening().then((unlisten) => {
    if (stopped) unlisten?.();
    else stop = unlisten;
  }, console.error);
  return () => {
    stopped = true;
    stop?.();
  };
}
