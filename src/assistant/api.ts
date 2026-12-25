// Mirrors the Tauri commands in src-tauri/src/commands/requests.rs, the views of
// src-tauri/src/requests and the `requests-changed` event. Change both sides together.
import { call, inTauri } from "../api";

export type RequestState =
  | "waiting"
  | "working"
  | "needs_answer"
  | "needs_approval"
  | "needs_review"
  | "done"
  | "stopped"
  | "failed";

export interface Options {
  /** Show what would change before changing it. */
  check_first: boolean;
  /** A preset named for this one request. */
  preset: string | null;
}

export interface NewRequest {
  text: string;
  options: Options;
  follows: number | null;
}

export interface Question {
  id: string;
  text: string;
  kind: "fact" | "choice" | "approval";
  options: string[];
  answer: string | null;
}

export interface Figures {
  /** `YYYY-MM-DD`, both included. */
  from: string;
  to: string;
  yours_ms: number;
  agents_ms: number;
  active_ms: number;
  projects: { name: string; owner: string; ms: number }[];
}

export interface Planned {
  name: string;
  summary: string;
}

export interface RequestView {
  id: number;
  text: string;
  /** The user, or a connected agent by the name it gave; `agent` when it gave none. */
  origin: "user" | "agent" | `agent:${string}`;
  options: Options;
  follows: number | null;
  state: RequestState;
  progress: string[];
  answer: string | null;
  figures: Figures[];
  reason: string | null;
  error: { kind: string; message: string } | null;
  /** The request in the history that holds its changes. */
  history_id: number | null;
  question: Question | null;
  review: { kind: string; data: Planned[] } | null;
  created: string;
  updated: string;
}

export interface Ready {
  ready: boolean;
  problem: string | null;
  kind: string | null;
}

export const requestsApi = {
  ready: () => call<Ready>("requests_ready", {}),
  list: (limit: number) => call<RequestView[]>("requests_list", { limit }),
  submit: (request: NewRequest) => call<RequestView>("requests_submit", { request }),
  answer: (id: number, question: string, answer: string) =>
    call<RequestView>("requests_answer", { id, question, answer }),
  approve: (id: number, question: string, yes: boolean) =>
    call<RequestView>("requests_approve", { id, question, yes }),
  review: (id: number, apply: boolean) => call<RequestView>("requests_review", { id, apply }),
  stop: (id: number) => call<RequestView>("requests_stop", { id }),
  resume: (id: number) => call<RequestView>("requests_continue", { id }),
};

/** Listen for requests changing; returns the stop. */
export function onRequestsChanged(handler: () => void): () => void {
  let stopped = false;
  let stop: (() => void) | undefined;
  const listening = async () => {
    if (inTauri) {
      const { listen } = await import("@tauri-apps/api/event");
      return listen("requests-changed", handler);
    }
    if (!import.meta.env.DEV) return undefined;
    const { mockRequestsListen } = await import("./mock");
    return mockRequestsListen(handler);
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
