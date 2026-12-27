import { FREE, type SitePolicy } from "./messages.js";

export interface LiftState {
  policy: SitePolicy | null;
  /** Since when there is no recorder or no helper. */
  lostAt: number | null;
}

export const START: LiftState = { policy: null, lostAt: null };

export const received = (policy: SitePolicy): LiftState => ({ policy, lostAt: null });

/** The first loss counts: a helper that comes back without a recorder does not start over. */
export const lost = (state: LiftState, now: number): LiftState => ({ ...state, lostAt: state.lostAt ?? now });

/** What is kept away now. */
export function effective(state: LiftState, now: number, liftAfter: number): SitePolicy {
  const { policy, lostAt } = state;
  if (!policy || (lostAt !== null && now >= lostAt + liftAfter)) return FREE;
  if (policy.ends_ts !== null && now >= policy.ends_ts) {
    return { ...policy, mode: null, sites: [], ends_ts: null };
  }
  return policy;
}

/** When [`effective`] or an exception changes by itself next. */
export function nextChange(state: LiftState, now: number, liftAfter: number): number | null {
  const policy = effective(state, now, liftAfter);
  const times = [
    state.lostAt === null ? null : state.lostAt + liftAfter,
    policy.ends_ts,
    ...policy.allowed.map((a) => a.until_ts),
  ].filter((t): t is number => t !== null && t > now);
  return times.length && policy !== FREE ? Math.min(...times) : null;
}
