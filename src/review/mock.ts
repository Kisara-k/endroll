// Sample Sort activity for the browser preview (`pnpm dev`). Only dev-mock.ts imports this.
// `?notitles` shows the refusal.
import type { RequestView } from "../assistant/api";
import type { Project } from "../time/api";
import { dateInputValue, presetRange } from "../time/logic";
import { mockTime } from "../time/mock";
import type { Decision, PendingReview, ReviewGroup, SortStatus } from "./api";

const params = new URLSearchParams(location.search);
const MIN = 60_000;
const yesterday = dateInputValue(presetRange("yesterday").from);

const projectIds = () => (mockTime("time_projects", { include_archived: false }) as Project[]).map((p) => p.id);

function run(state: RequestView["state"], answer: string | null): RequestView {
  const at = new Date().toISOString();
  return {
    id: 100,
    text: "Sort activity, yesterday",
    origin: "user",
    options: { check_first: false, preset: null },
    follows: null,
    state,
    progress: [],
    answer,
    figures: [],
    reason: null,
    error: null,
    history_id: null,
    question: null,
    review: null,
    created: at,
    updated: at,
  };
}

let reviews: PendingReview[] | null = null;
let last: RequestView | null = null;

function waiting(): PendingReview[] {
  if (params.has("empty")) return [];
  const [first] = projectIds();
  const group = (id: number, app_name: string, title: string, minutes: number, guess: number | null = null) => ({
    id,
    app: app_name.toLowerCase(),
    app_name,
    title,
    ms: minutes * MIN,
    guess,
  });
  return [
    {
      request: 100,
      from: yesterday,
      to: yesterday,
      groups: [
        group(2, "Google Chrome", "Calling Rust from the Frontend | Tauri - Google Chrome", 94, first),
        group(4, "Google Chrome", "Inbox (3) - Mail - Google Chrome", 26),
        group(5, "Windows Terminal", "PowerShell", 11, first),
      ],
    },
  ];
}

export function mockSort(command: string, args: Record<string, unknown> = {}): unknown {
  if (reviews === null) {
    reviews = waiting();
    if (reviews.length) last = run("needs_review", null);
  }
  switch (command) {
    case "sort_status":
      return { reviews, last } satisfies SortStatus;
    case "sort_activity":
      if (params.has("notitles")) {
        throw new Error(
          'Sort activity needs window titles. Turn on "Endroll\'s AI may read window titles" in the settings, under Assistant and models.',
        );
      }
      last = run("done", "There was nothing to sort.");
      return last;
    case "sort_decide": {
      const decided = (args.decisions as Decision[]).map((d) => d.group);
      reviews = reviews
        .map((r) => ({ ...r, groups: r.groups.filter((g) => !decided.includes(g.id)) }))
        .filter((r) => r.groups.length > 0);
      if (!reviews.length) last = run("done", "Everything that waited is decided.");
      return { changes: (args.decisions as Decision[]).some((d) => d.project_id !== null) ? [1] : [] };
    }
    case "sort_restore": {
      const group = args.group as ReviewGroup;
      const old = reviews.find((r) => r.request === args.request) ?? { request: args.request as number, from: yesterday, to: yesterday, groups: [] };
      const groups = [...old.groups.filter((g) => g.id !== group.id), group].sort((a, b) => a.id - b.id);
      reviews = [{ ...old, groups }, ...reviews.filter((r) => r !== old)];
      last = run("needs_review", null);
      return null;
    }
    default:
      return undefined;
  }
}
