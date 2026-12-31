// One line over the other views while Sort activity waits for the user.
import { Shuffle } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { onRequestsChanged } from "../assistant/api";
import { sortApi } from "./api";

export function SortNotice({ onReview }: { onReview: () => void }) {
  const [count, setCount] = useState(0);
  const load = useCallback(() => {
    sortApi.status().then(
      (s) => setCount(s.reviews.reduce((n, r) => n + r.groups.length, 0)),
      // The Sort view says what is wrong.
      () => setCount(0),
    );
  }, []);
  useEffect(load, [load]);
  useEffect(() => onRequestsChanged(load), [load]);

  if (count === 0) return null;
  return (
    <div className="notice warn" role="status">
      <Shuffle aria-hidden="true" />
      <p>
        {count === 1 ? "1 group of activity needs a project." : `${count} groups of activity need a project.`}
      </p>
      <button type="button" className="btn small" onClick={onReview}>
        Review in Sort
      </button>
    </div>
  );
}
