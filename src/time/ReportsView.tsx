import { ChartNoAxesColumn } from "lucide-react";

export interface ViewProps {
  /** Show the Screenshots view at the day and time of `ts` (Unix milliseconds). */
  onShowScreenshots: (ts: number) => void;
}

export function ReportsView(_props: ViewProps) {
  return (
    <main className="main glass">
      <div className="empty">
        <span className="empty-icon" aria-hidden="true">
          <ChartNoAxesColumn size={22} />
        </span>
        <h2>Reports</h2>
        <p>Totals per project and per day for a day, a week, a month or any range you pick.</p>
      </div>
    </main>
  );
}
