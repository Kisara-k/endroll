import { Timer } from "lucide-react";

export interface ViewProps {
  /** Show the Screenshots view at the day and time of `ts` (Unix milliseconds). */
  onShowScreenshots: (ts: number) => void;
}

export function TimeView(_props: ViewProps) {
  return (
    <main className="main glass">
      <div className="empty">
        <span className="empty-icon" aria-hidden="true">
          <Timer size={22} />
        </span>
        <h2>Time</h2>
        <p>The running timer, the day's activity and your time entries on one time axis.</p>
      </div>
    </main>
  );
}
