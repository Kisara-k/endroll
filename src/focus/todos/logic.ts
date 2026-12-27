// Order of the to-dos.
import type { Todo } from "../api";

export const openTodos = (todos: Todo[]) =>
  todos.filter((t) => t.done_ts === null && t.deleted_ts === null).sort((a, b) => a.position - b.position || a.id - b.id);

/** Finished last first. */
export const doneTodos = (todos: Todo[]) =>
  todos.filter((t) => t.done_ts !== null && t.deleted_ts === null).sort((a, b) => b.done_ts! - a.done_ts!);

/**
 * Put `id` into the gap `slot` (0 is above the first, `ids.length` below the last). Returns the new
 * order and the to-do it now stands before (null: last), or null when it stays where it was.
 */
export function move(ids: number[], id: number, slot: number): { ids: number[]; before: number | null } | null {
  const from = ids.indexOf(id);
  if (from < 0 || slot < 0 || slot > ids.length || slot === from || slot === from + 1) return null;
  const next = ids.filter((other) => other !== id);
  const to = slot > from ? slot - 1 : slot;
  const before = next[to] ?? null;
  next.splice(to, 0, id);
  return { ids: next, before };
}
