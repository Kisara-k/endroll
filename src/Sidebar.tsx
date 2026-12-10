import { FolderOpen, Pause, Play, Settings as SettingsIcon } from "lucide-react";
import type { ArchiveInfo, DaySummary, Settings, Status } from "./api";
import { formatBytes, formatCount, formatDayShort, formatDuration, formatMonth } from "./format";
import { IconButton } from "./ui";

interface Props {
  status: Status | null;
  statusKnown: boolean;
  days: DaySummary[];
  selectedDay: number | null;
  info: ArchiveInfo | null;
  settings: Settings | null;
  busy: boolean;
  onSelectDay: (day: number) => void;
  onToggleRecording: () => void;
  onOpenSettings: () => void;
  onOpenFolder: () => void;
}

function recorderState(status: Status | null, known: boolean) {
  if (!known) return { text: "Checking", detail: "", kind: "off", action: "" };
  if (!status)
    return { text: "Not running", detail: "Nothing is being recorded.", kind: "off", action: "Start recording" };
  if (status.paused)
    return { text: "Paused", detail: "Input is ignored until you resume.", kind: "paused", action: "Resume" };
  if (status.suspended)
    return { text: "Waiting", detail: "The screen is locked or off.", kind: "paused", action: "Pause" };
  return {
    text: "Recording",
    detail: `${formatCount(status.counters.stored)} saved since it started`,
    kind: "on",
    action: "Pause",
  };
}

export function Sidebar(p: Props) {
  const state = recorderState(p.status, p.statusKnown);
  const limit = (p.settings?.max_storage_mb ?? 0) * 1024 * 1024;
  const used = p.info?.stats.bytes ?? 0;
  const months: { label: string; days: DaySummary[] }[] = [];
  for (const d of p.days) {
    const label = formatMonth(d.day);
    const last = months[months.length - 1];
    if (last && last.label === label) last.days.push(d);
    else months.push({ label, days: [d] });
  }

  return (
    <aside className="sidebar">
      <section className="recorder" aria-label="Recorder">
        <div className="recorder-state" role="status">
          <span className={`state-dot state-${state.kind}`} aria-hidden="true" />
          <span className="recorder-text">{state.text}</span>
        </div>
        {state.detail && <p className="recorder-detail">{state.detail}</p>}
        {state.action && (
          <button
            type="button"
            className={`button ${state.kind === "on" ? "" : "button-primary"}`}
            onClick={p.onToggleRecording}
            disabled={p.busy}
          >
            {state.action === "Pause" ? <Pause size={14} /> : <Play size={14} />}
            <span>{state.action}</span>
          </button>
        )}
      </section>

      <nav className="days" aria-label="Days">
        {months.length === 0 && <p className="days-empty">No days recorded yet.</p>}
        {months.map((m) => (
          <div key={m.label} className="month">
            <h2 className="overline">{m.label}</h2>
            <ul>
              {m.days.map((d) => (
                <li key={d.day}>
                  <button
                    type="button"
                    className="day"
                    aria-current={d.day === p.selectedDay ? "date" : undefined}
                    onClick={() => p.onSelectDay(d.day)}
                  >
                    <span className="day-name">{formatDayShort(d.day)}</span>
                    <span className="day-count">{formatCount(d.count)}</span>
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </nav>

      <section className="storage" aria-label="Archive">
        <div className="storage-head">
          <h2 className="overline">Archive</h2>
          <div className="storage-actions">
            <IconButton label="Open archive folder" onClick={p.onOpenFolder}>
              <FolderOpen size={15} />
            </IconButton>
            <IconButton label="Settings" onClick={p.onOpenSettings}>
              <SettingsIcon size={15} />
            </IconButton>
          </div>
        </div>
        {p.info ? (
          <>
            <p className="storage-used">
              {formatBytes(used)}
              {limit > 0 && <span className="muted"> of {formatBytes(limit)}</span>}
            </p>
            {limit > 0 && (
              <div
                className="meter"
                role="progressbar"
                aria-label="Storage used"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(Math.min(1, used / limit) * 100)}
              >
                <span style={{ width: `${Math.min(100, (used / limit) * 100)}%` }} />
              </div>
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
          <p className="muted">Loading</p>
        )}
      </section>
    </aside>
  );
}
