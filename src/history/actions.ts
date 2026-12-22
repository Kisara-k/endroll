// What the History view and the Undo notice share: after an undo, the open screens reload.
import type { UndoResult } from "./api";

/** The views reload when the window becomes visible; say so, so that they reload now. */
export const reloadViews = () => document.dispatchEvent(new Event("visibilitychange"));

export async function takeBack(work: () => Promise<UndoResult>): Promise<UndoResult> {
  try {
    return await work();
  } finally {
    reloadViews();
  }
}
