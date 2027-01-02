import { Camera, Clapperboard, Clock, Pause, Play, Settings as SettingsIcon } from "lucide-react";
import type { RecorderCommand, Status } from "./api";
import { formatCount } from "./format";
import { IconButton } from "./ui";

export type View = "assistant" | "focus" | "sort" | "time" | "timers" | "screenshots" | "reports" | "projects" | "history";

export const VIEWS: { id: View; label: string }[] = [
  { id: "assistant", label: "Assistant" },
  { id: "focus", label: "Focus" },
  { id: "sort", label: "Sort" },
  { id: "time", label: "Time" },
  { id: "timers", label: "Timers" },
  { id: "screenshots", label: "Screenshots" },
  { id: "reports", label: "Reports" },
  { id: "projects", label: "Projects" },
  { id: "history", label: "History" },
];

interface Props {
  view: View;
  onView: (view: View) => void;
  status: Status | null;
  statusKnown: boolean;
  busy: boolean;
  onToggleRecording: () => void;
  /** Pause or resume screenshots or time tracking on its own. */
  onRecorderCommand: (command: RecorderCommand) => void;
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
    detail: status.screenshots_paused ? "Time only" : `${formatCount(status.counters.stored)} saved since it started`,
    kind: "on",
    action: "Pause",
  };
}

/** The color of a state's dot, by the kit's words. */
const STATE_DOT: Record<string, string> = { on: "danger", paused: "warn", off: "" };

interface Part {
  id: "screenshots" | "tracking";
  name: string;
  /** "on", "paused" or "off". */
  kind: string;
  state: string;
  paused: boolean;
  /** What the button does. */
  action: string;
}

/** What each of the two recordings is doing right now. */
export function recorderParts(status: Status): Part[] {
  const waiting = status.suspended ? "waiting, the screen is locked or off" : "";
  return [
    {
      id: "screenshots",
      name: "Screenshots",
      action: status.screenshots_paused ? "Turn on" : "Turn off",
      paused: status.screenshots_paused,
      kind: status.screenshots_paused ? "off" : status.suspended ? "paused" : "on",
      state: status.screenshots_paused ? "off" : waiting || "running",
    },
    {
      id: "tracking",
      name: "Time tracking",
      action: status.tracking_paused ? "Resume" : "Pause",
      paused: status.tracking_paused,
      kind: status.tracking_paused ? "paused" : status.tracking ? "on" : status.suspended ? "paused" : "off",
      state: status.tracking_paused ? "paused" : status.tracking ? "running" : waiting || "turned off in the settings",
    },
  ];
}

export function TopBar(p: Props) {
  const state = recorderState(p.status, p.statusKnown);
  return (
    <header className="topbar card flush">
      <div className="brand">
        <span className="brand-icon" aria-hidden="true">
          <Clapperboard size={22} />
        </span>
        <h1>Endroll</h1>
      </div>

      <nav className="nav-tabs glide" aria-label="Views">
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
          <span className={`dot ${STATE_DOT[state.kind]}`} aria-hidden="true" />
          <span className="recorder-text">{state.text}</span>
          {state.detail && <span className="recorder-detail truncate">{state.detail}</span>}
        </div>
        {p.status && (
          <div className="recorder-parts" role="group" aria-label="Screenshots and time tracking">
            {recorderParts(p.status).map((part) => {
              const action = `${part.action} ${part.name.toLowerCase()}`;
              return (
                <button
                  key={part.id}
                  type="button"
                  className="btn part-toggle"
                  title={`${part.name}: ${part.state}. ${action}.`}
                  data-part={part.id}
                  data-state={part.kind}
                  aria-label={`${part.name}: ${part.state}. ${action}`}
                  disabled={p.busy}
                  onClick={() => p.onRecorderCommand(`${part.paused ? "resume" : "pause"}_${part.id}`)}
                >
                  <span className={`dot ${STATE_DOT[part.kind]}`} aria-hidden="true" />
                  {part.id === "screenshots" ? <Camera size={14} aria-hidden="true" /> : <Clock size={14} aria-hidden="true" />}
                  <span className="part-name">{part.name}</span>
                </button>
              );
            })}
          </div>
        )}
        <div className="recorder-actions">
          {state.action && (
            <button
              type="button"
              className={state.kind === "on" ? "btn" : "btn primary"}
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
