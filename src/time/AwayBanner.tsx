// The notice about time away while the user's timer ran. The recorder reports it in the status
// until it is answered; the answer goes back with `resolve_away`.
import { Clock } from "lucide-react";
import { useState } from "react";
import type { Status } from "../api";
import { type Away, countdownApi } from "../countdown/api";
import { errorText } from "./parts";
import { awayText } from "./tags";

interface Props {
  away: Away;
  /** The recorder's status after the answer (without the notice), or `null` when it is gone. */
  onResolved: (status: Status | null, discarded: boolean) => void;
}

/** Full banner of the Time view: the text and the two answers. A failed answer is shown in place. */
export function AwayBanner({ away, onResolved }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const answer = async (discard: boolean) => {
    setBusy(true);
    try {
      const status = await countdownApi.resolveAway(away.from_ts, discard);
      setError("");
      onResolved(status, discard);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="notice away" role="status" aria-label="Time away" data-away={away.from_ts}>
      <Clock size={17} className="notice-icon" aria-hidden="true" />
      <div className="notice-body">
        <p className="notice-text">{awayText(away)}</p>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
      </div>
      <div className="notice-actions">
        <button type="button" className="soft-button small" data-action="discard-away" disabled={busy} onClick={() => answer(true)}>
          Discard that time
        </button>
        <button type="button" className="soft-button small" data-action="keep-away" disabled={busy} onClick={() => answer(false)}>
          Keep it
        </button>
      </div>
    </section>
  );
}

/** One line on the other views, with a way to the Time view where it is answered. */
export function AwayNotice({ away, onReview }: { away: Away; onReview: () => void }) {
  return (
    <div className="notice notice-compact" role="status" data-away-compact={away.from_ts}>
      <Clock size={15} className="notice-icon" aria-hidden="true" />
      <p className="notice-text">{awayText(away)}</p>
      <button type="button" className="soft-button small" onClick={onReview}>
        Review in Time
      </button>
    </div>
  );
}
