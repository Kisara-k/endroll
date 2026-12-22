// Sample requests for the browser preview (`pnpm dev`): one in every state. Only dev-mock.ts and
// api.ts import this while import.meta.env.DEV is set. `?empty` has none, `?nomodel` no model.
import type { NewRequest, RequestState, RequestView } from "./api";

const params = new URLSearchParams(location.search);
const listeners = new Set<() => void>();

export function mockRequestsListen(handler: () => void): () => void {
  listeners.add(handler);
  return () => listeners.delete(handler);
}

const changed = () => window.setTimeout(() => listeners.forEach((h) => h()), 0);

let nextId = 1;
function sample(state: RequestState, text: string, more: Partial<RequestView> = {}): RequestView {
  const at = new Date().toISOString();
  return {
    id: nextId++,
    text,
    origin: "user",
    options: { check_first: false, preset: null },
    follows: null,
    state,
    progress: [],
    answer: null,
    figures: [],
    reason: null,
    error: null,
    history_id: null,
    question: null,
    review: null,
    created: at,
    updated: at,
    ...more,
  };
}

let requests: RequestView[] = params.has("empty")
  ? []
  : [
      sample("done", "What did I do on Tuesday?", {
        progress: ["Reading 2026-12-15"],
        answer: "On Tuesday you mostly modelled the mill for Hearthvale, with some mail in the morning.",
        figures: [
          {
            from: "2026-12-15",
            to: "2026-12-15",
            yours_ms: 6 * 3600_000 + 25 * 60_000,
            agents_ms: 40 * 60_000,
            active_ms: 7 * 3600_000 + 5 * 60_000,
            projects: [
              { name: "Hearthvale", owner: "user", ms: 4 * 3600_000 + 10 * 60_000 },
              { name: "Admin", owner: "user", ms: 2 * 3600_000 + 15 * 60_000 },
              { name: "Endroll", owner: "claude", ms: 40 * 60_000 },
            ],
          },
        ],
      }),
      sample("done", "Fix last week's timesheet", {
        progress: ["Looking for problems", 'Change "Weekly mail", Mon 14 Dec 09:00: project Admin'],
        answer: "I gave the mail entry its project, ended the timer left running and closed one overlap.",
        history_id: 2,
      }),
      sample("failed", "Start a timer on Hearthvale", {
        error: { kind: "provider", message: "Claude could not be reached. Check your connection and try again." },
      }),
      sample("stopped", "Tag all of December's Blender entries with render", {
        reason: "You stopped it.",
        progress: ["Reading 2026-12-01 to 2026-12-22"],
      }),
      sample("needs_review", "Put everything in Blender under Hearthvale from now on", {
        options: { check_first: true, preset: null },
        answer: "This adds the project and one rule for new activity.",
        review: {
          kind: "plan",
          data: [
            { name: "project_create", summary: "Add the project Hearthvale" },
            { name: "rule_create", summary: 'Sort "blender" into Hearthvale (from now on)' },
          ],
        },
      }),
      sample("needs_approval", "Clean up my old entries", {
        question: {
          id: "q1",
          text: 'Delete these 6 entries? That is more than 5 things you did not name. You can undo it afterwards.\n- "Note 0", Mon 14 Dec 09:00\n- "Note 1", Tue 15 Dec 09:00\n- "Note 2", Wed 16 Dec 09:00\n- "Note 3", Thu 17 Dec 09:00\n- "Note 4", Fri 18 Dec 09:00\n- "Note 5", Sat 19 Dec 09:00',
          kind: "approval",
          options: ["Keep them", "Delete them"],
          answer: null,
        },
      }),
      sample("needs_answer", "Add two hours of modelling yesterday", {
        question: { id: "q1", text: "Which project are they for?", kind: "choice", options: ["Hearthvale", "Endroll"], answer: null },
      }),
      sample("working", "How much did I work on Endroll in December?", { progress: ["Reading 2026-12-01 to 2026-12-22"] }),
      sample("waiting", "Stop the timer"),
    ].reverse();

function set(id: number, more: Partial<RequestView>): RequestView {
  requests = requests.map((r) => (r.id === id ? { ...r, ...more, updated: new Date().toISOString() } : r));
  changed();
  return requests.find((r) => r.id === id)!;
}

/** A sample run: the request works for a moment and is done. */
function run(id: number) {
  window.setTimeout(() => set(id, { state: "working", progress: ["Reading your entries"] }), 300);
  window.setTimeout(() => {
    if (requests.find((r) => r.id === id)?.state !== "working") return;
    set(id, { state: "done", answer: "This is the preview, so nothing was done." });
  }, 4000);
}

export function mockRequests(command: string, args: Record<string, unknown> = {}): unknown {
  const id = args.id as number;
  switch (command) {
    case "requests_ready":
      return params.has("nomodel")
        ? { ready: false, problem: "No model is chosen for Assistant.", kind: "no_model" }
        : { ready: true, problem: null, kind: null };
    case "requests_list":
      return requests.slice(0, args.limit as number);
    case "requests_submit": {
      const new_ = args.request as NewRequest;
      const request = sample("waiting", new_.text, { options: new_.options, follows: new_.follows });
      requests = [request, ...requests];
      changed();
      run(request.id);
      return request;
    }
    case "requests_answer":
    case "requests_approve":
      run(id);
      return set(id, { state: "waiting", question: null });
    case "requests_review":
      return set(id, { state: "done", review: null, answer: args.apply ? "Made 2 of 2 reviewed changes." : "Nothing was changed." });
    case "requests_stop":
      return set(id, { state: "stopped", reason: "You stopped it.", question: null, review: null });
    case "requests_continue":
      run(id);
      return set(id, { state: "waiting", error: null, reason: null });
    default:
      return undefined;
  }
}
