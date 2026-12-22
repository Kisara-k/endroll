import type { Figures, RequestState } from "./api";

export const STATE_LABELS: Record<RequestState, string> = {
  waiting: "Waiting",
  working: "Working",
  needs_answer: "Needs your answer",
  needs_approval: "Needs your approval",
  needs_review: "Ready to review",
  done: "Done",
  stopped: "Stopped",
  failed: "Failed",
};

/** True while the request can still be stopped. */
export const canStop = (state: RequestState) => !["done", "stopped", "failed"].includes(state);

const day = (iso: string) => {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString("en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
  });
};

/** `Tue 15 Dec`, or both ends of a range. */
export const rangeLabel = (f: Pick<Figures, "from" | "to">) =>
  f.from === f.to ? day(f.from) : `${day(f.from)} to ${day(f.to)}`;

export const ownerLabel = (owner: string) => (owner === "user" ? "You" : owner);
