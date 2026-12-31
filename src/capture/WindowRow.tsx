// One open window: watch it, give it a size, take a screenshot of it.
import { Camera, Square, Undo2, Video } from "lucide-react";
import { useEffect, useState } from "react";
import type { Size, WatchRule, WindowInfo, WindowSize } from "../api";
import { NumberField } from "../theme-kit/ui/NumberField";
import { Select } from "../theme-kit/ui/Combobox";
import { Switch } from "../ui";
import { CommitText } from "./fields";
import { clockText, presetLabel, presetValue, sizeText } from "./logic";

export interface RowMessage {
  text: string;
  bad: boolean;
}

interface Props {
  info: WindowInfo;
  sizes: WindowSize[];
  /** The rule that watches it, if one does. */
  rule: WatchRule | undefined;
  /** Open windows of the same application. */
  siblings: number;
  busy: boolean;
  message: RowMessage | undefined;
  onWatch: (on: boolean) => void;
  onRuleTitle: (title: string) => void;
  onSize: (size: Size) => void;
  onRestore: () => void;
  onCapture: () => void;
  /** Start a video of it, or finish the one that runs. */
  onRecord: () => void;
}

/** The time a video has been running, by the second. */
function Elapsed({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  return <>{clockText(now - since)}</>;
}

const CUSTOM = "custom";

export function WindowRow(p: Props) {
  const w = p.info;
  const [custom, setCustom] = useState<Size | null>(null);
  const current = presetValue(p.sizes, w);
  const options = [
    ...(current === "" ? [{ value: "", label: "Choose a size" }] : []),
    ...p.sizes.map((s, i) => ({ value: String(i), label: presetLabel(s) })),
    { value: CUSTOM, label: "Custom size" },
  ];
  const name = w.app_name || w.app;
  const what = `${name}: ${w.title || "no window title"}`;

  return (
    <li className="window-row" data-hwnd={w.hwnd}>
      <div className="window-head">
        <div className="window-name">
          <strong>{name}</strong>
          <span className="window-pixels">{sizeText(w)}</span>
          {w.minimized && <span className="badge mini">Minimized</span>}
          {w.video && (
            <span className="badge mini danger window-recording">
              {w.video.stopping ? "Saving video" : <>Recording <Elapsed since={w.video.started_ts} /></>}
            </span>
          )}
          {w.excluded && <span className="badge mini warn">Never captured</span>}
        </div>
        <div className="window-title truncate" title={w.title || undefined}>
          {w.title || "No window title"}
        </div>
      </div>

      <div className="window-tools">
        {!w.excluded && (
          <label className="check window-watch">
            <Switch label={`Watch ${what}`} checked={p.rule !== undefined} onChange={p.onWatch} />
            <span aria-hidden="true">Watch</span>
          </label>
        )}
        <Select
          aria-label={`Size of ${what}`}
          className="window-size"
          disabled={w.elevated || p.busy}
          value={custom ? CUSTOM : current}
          options={options}
          onChange={(value) => {
            if (value === CUSTOM) return setCustom({ width: w.width, height: w.height });
            setCustom(null);
            if (value !== "") p.onSize(p.sizes[Number(value)]);
          }}
        />
        <span className="window-actions">
          {w.restorable && !w.elevated && (
            <button type="button" className="btn ghost small" disabled={p.busy} onClick={p.onRestore} aria-label={`Put back ${what}`} title="The size and place from before">
              <Undo2 size={14} />
              <span>Put back</span>
            </button>
          )}
          {!w.excluded && (
            <button
              type="button"
              className={w.video ? "btn small" : "btn ghost small"}
              disabled={p.busy || w.video?.stopping || (w.minimized && !w.video)}
              onClick={p.onRecord}
              aria-label={w.video ? `Stop recording ${what}` : `Record video of ${what}`}
            >
              {w.video ? <Square size={14} /> : <Video size={14} />}
              <span>{w.video ? "Stop video" : "Record video"}</span>
            </button>
          )}
          {!w.excluded && (
            <button type="button" className="btn small" disabled={w.minimized || p.busy} onClick={p.onCapture} aria-label={`Capture ${what} now`}>
              <Camera size={14} />
              <span>Capture now</span>
            </button>
          )}
        </span>
      </div>

      {custom && (
        <form
          className="window-line"
          onSubmit={(e) => {
            e.preventDefault();
            setCustom(null);
            p.onSize(custom);
          }}
        >
          <NumberField aria-label="Width" value={custom.width} unit="px" min={200} max={16000} onChange={(width) => setCustom({ ...custom, width })} />
          <span aria-hidden="true">x</span>
          <NumberField aria-label="Height" value={custom.height} unit="px" min={200} max={16000} onChange={(height) => setCustom({ ...custom, height })} />
          <button type="submit" className="btn small">
            Set size
          </button>
          <button type="button" className="btn ghost small" onClick={() => setCustom(null)}>
            Cancel
          </button>
        </form>
      )}

      {p.rule && !w.excluded && (p.siblings > 1 || p.rule.title !== "") && (
        <div className="window-line">
          <span className="window-note">{p.rule.title ? "Watches titles containing" : `Watches ${p.siblings === 2 ? "both" : `all ${p.siblings}`} ${name} windows. Only titles containing`}</span>
          <CommitText className="window-filter" label={`Only watch ${name} titles containing`} placeholder="Any title" value={p.rule.title} onCommit={p.onRuleTitle} />
        </div>
      )}
      {w.elevated && <p className="window-note">Runs as administrator, so its size cannot be changed.</p>}
      {w.excluded && <p className="window-note">On your list of applications that are never captured.</p>}
      {w.minimized && !w.excluded && <p className="window-note">Minimized, so there is nothing to capture.</p>}
      {p.message && (
        <p className={p.message.bad ? "window-note is-bad" : "window-note"} role={p.message.bad ? "alert" : "status"}>
          {p.message.text}
        </p>
      )}
    </li>
  );
}
