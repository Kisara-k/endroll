import { FolderOpen } from "lucide-react";
import type { ArchiveInfo, DaySummary, Settings } from "./api";
import { formatBytes, formatCount, formatDayShort, formatDuration, formatMonth } from "./format";
import { IconButton } from "./ui";

interface Props {
  days: DaySummary[];
  selectedDay: number | null;
  info: ArchiveInfo | null;
  settings: Settings | null;
  onSelectDay: (day: number) => void;
  onOpenFolder: () => void;
}

/** Sidebar of the Screenshots view: the recorded days and the archive's storage. */
export function Sidebar(p: Props) {
  const limit = (p.settings?.max_storage_mb ?? 0) * 1024 * 1024;
  // The limits do not count kept screenshots, so neither does the meter.
  const kept = p.info?.stats.kept_bytes ?? 0;
  const used = (p.info?.stats.bytes ?? 0) - kept;
  const months: { label: string; days: DaySummary[] }[] = [];
  for (const d of p.days) {
    const label = formatMonth(d.day);
    const last = months[months.length - 1];
    if (last && last.label === label) last.days.push(d);
    else months.push({ label, days: [d] });
  }

  return (
    <aside className="sidebar card flush">
      <section className="side-section days-section">
        <h2 className="card-title">
          Days
          {p.days.length > 0 && <span className="count">{formatCount(p.days.length)}</span>}
        </h2>
        <nav className="days" aria-label="Days">
          {months.length === 0 && <p className="side-hint">No days recorded yet.</p>}
          {months.map((m) => (
            <div key={m.label} className="month">
              <h3 className="month-label">{m.label}</h3>
              <ul>
                {m.days.map((d) => (
                  <li key={d.day}>
                    <button
                      type="button"
                      className="day"
                      aria-current={d.day === p.selectedDay ? "date" : undefined}
                      onClick={() => p.onSelectDay(d.day)}
                    >
                      <span className="day-name truncate">{formatDayShort(d.day)}</span>
                      <span className="day-count">{formatCount(d.count)}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </nav>
      </section>

      <section className="side-section storage" aria-label="Archive">
        <div className="section-label">
          <h2 className="card-title">Archive</h2>
          <IconButton className="small" label="Open archive folder" onClick={p.onOpenFolder}>
            <FolderOpen size={15} />
          </IconButton>
        </div>
        {p.info ? (
          <>
            <p className="storage-used">
              {formatBytes(used)}
              {limit > 0 && <span className="muted"> of {formatBytes(limit)}</span>}
            </p>
            {limit > 0 && (
              <div
                className="progress-bar"
                role="progressbar"
                aria-label="Storage used"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(Math.min(1, used / limit) * 100)}
              >
                <span style={{ width: `${Math.min(100, (used / limit) * 100)}%` }} />
              </div>
            )}
            {kept > 0 && (
              <p className="kept-note">Plus {formatBytes(kept)} of kept screenshots, which the limits leave alone.</p>
            )}
            <dl className="facts">
              <div>
                <dt>Screenshots</dt>
                <dd>{formatCount(p.info.stats.count)}</dd>
              </div>
              <div>
                <dt>Days</dt>
                <dd>{formatCount(p.info.stats.days)}</dd>
              </div>
              <div>
                <dt>Recorded</dt>
                <dd>{p.info.stats.recording_ms > 0 ? formatDuration(p.info.stats.recording_ms) : "Nothing yet"}</dd>
              </div>
            </dl>
          </>
        ) : (
          <p className="side-hint">Loading</p>
        )}
      </section>
    </aside>
  );
}
