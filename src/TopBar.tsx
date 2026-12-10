import { History, Pause, Play, Settings as SettingsIcon } from "lucide-react";
import type { Status } from "./api";
import { formatCount } from "./format";
import { IconButton } from "./ui";

export type View = "time" | "screenshots" | "reports" | "projects";

export const VIEWS: { id: View; label: string }[] = [
  { id: "time", label: "Time" },
  { id: "screenshots", label: "Screenshots" },
  { id: "reports", label: "Reports" },
  { id: "projects", label: "Projects" },
];

interface Props {
  view: View;
  onView: (view: View) => void;
  status: Status | null;
  statusKnown: boolean;
  busy: boolean;
  onToggleRecording: () => void;
  onOpenSettings: () => void;
}

function recorderState(status: Status | null, known: boolean) {
  if (!known) return { text: "Checking", detail: "", kind: "off", action: "" };
  if (!status)
    return { text: "Not running", detail: "Nothing is being recorded", kind: "off", action: "Start recording" };
  if (status.paused)
    return { text: "Paused", detail: "Input is ignored until you resume", kind: "paused", action: "Resume" };
  if (status.suspended)
    return { text: "Waiting", detail: "The screen is locked or off", kind: "paused", action: "Pause" };
  return {
    text: "Recording",
    detail: `${formatCount(status.counters.stored)} saved since it started`,
    kind: "on",
    action: "Pause",
  };
}

export function TopBar(p: Props) {
  const state = recorderState(p.status, p.statusKnown);
  return (
    <header className="topbar glass">
      <div className="brand">
        <span className="brand-icon" aria-hidden="true">
          <History size={22} />
        </span>
        <h1>Chronicle</h1>
      </div>

      <nav className="segmented" aria-label="Views">
        {VIEWS.map((v) => (
          <button
            key={v.id}
            type="button"
            data-view={v.id}
            aria-current={v.id === p.view ? "page" : undefined}
            onClick={() => p.onView(v.id)}
          >
            {v.label}
          </button>
        ))}
      </nav>

      <section className="recorder" aria-label="Recorder">
        <div className="recorder-state" role="status">
          <span className={`state-dot state-${state.kind}`} aria-hidden="true" />
          <span className="recorder-text">{state.text}</span>
          {state.detail && <span className="recorder-detail">{state.detail}</span>}
        </div>
        <div className="recorder-actions">
          {state.action && (
            <button
              type="button"
              className={state.kind === "on" ? "soft-button" : "primary-button"}
              onClick={p.onToggleRecording}
              disabled={p.busy}
            >
              {state.action === "Pause" ? <Pause size={15} /> : <Play size={15} />}
              <span>{state.action}</span>
            </button>
          )}
          <IconButton label="Settings" onClick={p.onOpenSettings}>
            <SettingsIcon size={17} />
          </IconButton>
        </div>
      </section>
    </header>
  );
}
