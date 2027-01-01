// Mirrors the Tauri commands in src-tauri/src/commands/sort.rs and the views of
// src-tauri/src/ai/sort.rs. Change both sides together. Days are "YYYY-MM-DD", both included.
import type { RequestView } from "../assistant/api";
import { call } from "../api";

export interface ReviewGroup {
  id: number;
  app: string;
  app_name: string;
  title: string;
  ms: number;
  /** The project the model thought of without being sure. */
  guess: number | null;
}

export interface PendingReview {
  request: number;
  from: string;
  to: string;
  groups: ReviewGroup[];
}

export interface SortStatus {
  /** Newest first. */
  reviews: PendingReview[];
  /** The newest run. */
  last: RequestView | null;
}

/** `project_id: null` dismisses the group: it is not asked about again. */
export interface Decision {
  group: number;
  project_id: number | null;
}

export const sortApi = {
  run: (from: string, to: string) => call<RequestView>("sort_activity", { from, to }),
  status: () => call<SortStatus>("sort_status", {}),
  decide: (request: number, decisions: Decision[]) =>
    call<{ changes: number[] }>("sort_decide", { request, decisions }),
  /** Take back that a group was dismissed: it waits in its review again. */
  restore: (request: number, group: ReviewGroup) => call<void>("sort_restore", { request, group }),
};
