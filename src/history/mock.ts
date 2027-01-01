// Sample history for the browser preview (`pnpm dev`). Only dev-mock.ts and api.ts import this
// while import.meta.env.DEV is set. It keeps the list and the undone marks, not the record itself.
import type { BackendEvent, ChangeView, HistoryItem, UndoResult, Who } from "./api";

const listeners = new Map<string, Set<(payload: unknown) => void>>();

export function mockListen(name: BackendEvent, handler: (payload: unknown) => void): () => void {
  const set = listeners.get(name) ?? new Set();
  listeners.set(name, set.add(handler));
  return () => set.delete(handler);
}

function emit(name: BackendEvent, payload: unknown) {
  // After the command has answered, as the backend's events arrive.
  window.setTimeout(() => listeners.get(name)?.forEach((h) => h(payload)), 0);
}

const params = new URLSearchParams(location.search);
const YOU: Who = { kind: "you", name: "" };
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();

let nextId = 100;
let changes: ChangeView[] = [];
interface Request {
  id: number;
  at: string;
  who: Who;
  text: string;
  state: "open" | "done" | "stopped";
  reason: string | null;
}
let requests: Request[] = [];

function add(minutes: number, who: Who, text: string, request: number | null = null, more?: Partial<ChangeView>) {
  const change = { id: nextId++, request, at: ago(minutes), who, text, undone: false, erased: false, ...more };
  changes.push(change);
  return change;
}

if (!params.has("empty")) {
  const day = 24 * 60;
  add(2 * day + 40, YOU, "Changed image quality to 80");
  add(day + 300, { kind: "agent", name: "Helper" }, "Added the project Hearthvale");
  requests.push({ id: 1, at: ago(day + 90), who: YOU, text: "Deleted the tag blender", state: "done", reason: null });
  add(day + 90, YOU, "Changed an entry on Endroll: Modelling the mill", 1);
  add(day + 90, YOU, "Changed an entry on Endroll: UV unwrap", 1);
  add(day + 90, YOU, "Deleted the tag blender", 1);
  requests.push({ id: 2, at: ago(200), who: { kind: "app_ai", name: "" }, text: "Fix last week's timesheet", state: "stopped", reason: "The project it belongs to no longer exists." });
  add(200, { kind: "app_ai", name: "" }, "Changed an entry on Client website", 2);
  add(199, { kind: "app_ai", name: "" }, "Added an entry on Admin: Weekly mail", 2);
  add(150, { kind: "agent", name: "claude" }, "Added an entry on Endroll: Review the sorter", null, { undone: true });
  add(95, { kind: "tray", name: "" }, "Started the timer on Hearthvale");
  add(40, { kind: "tray", name: "" }, "Stopped the timer on Hearthvale");
  add(12, YOU, "An erased change", null, { erased: true });
}

function items(limit: number): { items: HistoryItem[]; more: boolean } {
  const all: HistoryItem[] = [
    ...changes.filter((c) => c.request === null).map((c): HistoryItem => ({ type: "change", ...c })),
    ...requests.map((r): HistoryItem => {
      const own = changes.filter((c) => c.request === r.id);
      return { type: "request", ...r, changes: own.length, undone: own.filter((c) => c.undone).length };
    }),
  ].sort((a, b) => b.at.localeCompare(a.at));
  return { items: all.slice(0, limit), more: all.length > limit };
}

/** `?conflict` in the address makes the next undo report one. */
let conflictNext = params.has("conflict");

function mark(ids: number[], undone: boolean): UndoResult {
  if (undone && conflictNext) {
    conflictNext = false;
    const change = changes.find((c) => c.id === ids[0]);
    return {
      undone: [],
      conflicts: [
        {
          conflict: { change: ids[0], target: { kind: "entry", id: "1" }, current: "{}", wanted: "{}" },
          text: change?.text ?? "",
          fields: [
            { name: "description", current: "Weekly mail and invoices", wanted: "Weekly mail" },
            { name: "end_ts", current: Date.now() - 600_000, wanted: Date.now() - 1_200_000 },
          ],
        },
      ],
    };
  }
  changes = changes.map((c) => (ids.includes(c.id) ? { ...c, undone } : c));
  emit("history-changed", { changes: ids, notice: null });
  return { undone: ids, conflicts: [] };
}

/** The writes the sample backend announces with a notice, and what it says. */
const WRITES: Record<string, string> = {
  time_timer_start: "Started the timer",
  time_timer_stop: "Stopped the timer",
  time_entry_add: "Added an entry",
  time_entry_update: "Changed an entry",
  time_entry_delete: "Deleted an entry",
  time_entry_continue: "Started the timer",
  time_project_create: "Added a project",
  time_project_update: "Changed a project",
  time_project_delete: "Deleted a project",
  time_tag_rename: "Renamed a tag",
  time_tag_delete: "Deleted a tag",
  time_rule_create: "Added a rule",
  time_rule_update: "Changed a rule",
  time_rule_delete: "Deleted a rule",
  focus_session_edit: "Changed a focus session",
  focus_session_goal: "Changed a focus session",
  focus_session_delete: "Deleted a focus session",
  focus_schedule_create: "Planned a session",
  focus_schedule_update: "Changed a planned session",
  focus_schedule_delete: "Deleted a planned session",
  block_list_create: "Added a list",
  block_list_update: "Changed a list",
  block_list_delete: "Deleted a list",
  todo_add: "Added a to-do",
  todo_update: "Changed a to-do",
  todo_delete: "Deleted a to-do",
  todo_timer_start: "Started the timer",
  time_goal_create: "Added a time goal",
  time_goal_update: "Changed a time goal",
  time_goal_delete: "Deleted a time goal",
  save_settings: "Changed settings",
};

const COUNTDOWN_WRITES: Record<string, string> = {
  add: "Added the countdown",
  update: "Changed the countdown",
  remove: "Deleted the countdown",
};

/** Record a sample change for a write command of the preview. */
export function mockNote(command: string, args: Record<string, unknown> = {}) {
  const text =
    command === "countdown_action"
      ? COUNTDOWN_WRITES[(args.action as { action: string }).action]
      : command === "resolve_away" && args.discard
        ? "Discarded the time away"
        : WRITES[command];
  if (!text) return;
  const change = add(0, YOU, text);
  emit("history-changed", { changes: [change.id], notice: text });
}

export function mockHistory(command: string, args: Record<string, unknown> = {}): unknown {
  const ids = args.ids as number[];
  switch (command) {
    case "history_list":
      return items(args.limit as number);
    case "history_request":
      return changes.filter((c) => c.request === args.id).reverse();
    case "history_undo":
      return mark(ids, true);
    case "history_redo":
      return mark(ids, false);
    case "history_undo_request":
      return mark(
        changes.filter((c) => c.request === args.id && !c.erased).map((c) => c.id),
        true,
      );
    case "history_resolve":
      emit("history-changed", { changes: [], notice: null });
      return null;
    case "history_erase":
      changes = changes.map((c) => (c.id === args.id ? { ...c, erased: true, text: "An erased change" } : c));
      emit("history-changed", { changes: [], notice: null });
      return null;
    default:
      return undefined;
  }
}
