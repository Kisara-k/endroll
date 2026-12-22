import { X } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { type ArchiveInfo, type FranziskaStatus, type Settings, type Status, api } from "./api";
import { formatCount } from "./format";
import { ModelsPanel } from "./models/ModelsPanel";
import { IconButton, Switch } from "./ui";

interface Props {
  settings: Settings;
  info: ArchiveInfo | null;
  status: Status | null;
  onSaved: (settings: Settings) => void;
  onClose: () => void;
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="setting">
      <div className="setting-text">
        <span className="setting-label">{label}</span>
        {hint && <span className="setting-hint">{hint}</span>}
      </div>
      <div className="setting-control">{children}</div>
    </div>
  );
}

function NumberField(props: {
  value: number;
  onChange: (value: number) => void;
  unit: string;
  label: string;
  min?: number;
  max?: number;
  step?: number;
  width?: number;
}) {
  return (
    <label className="number-field">
      <input
        type="number"
        aria-label={props.label}
        value={Number.isFinite(props.value) ? props.value : ""}
        min={props.min ?? 0}
        max={props.max}
        step={props.step ?? 1}
        style={{ width: `${props.width ?? 7}ch` }}
        onChange={(e) => props.onChange(e.target.value === "" ? 0 : Number(e.target.value))}
      />
      <span className="unit">{props.unit}</span>
    </label>
  );
}

const COUNTERS: [keyof Status["counters"], string][] = [
  ["clicks", "Clicks and taps"],
  ["drags", "Drags"],
  ["wheel", "Wheel events"],
  ["touchpad_scrolls", "Touchpad gestures"],
  ["touchpad_reports", "Touchpad reports"],
  ["typing_keys", "Typing keys"],
  ["action_keys", "Action keys"],
  ["shortcuts", "Shortcuts"],
  ["window_changes", "Window changes"],
  ["stored", "Screenshots saved"],
  ["duplicates", "Unchanged screens skipped"],
  ["dropped", "Dropped while busy"],
  ["excluded", "Skipped for excluded apps"],
  ["errors", "Errors"],
];

export function SettingsDialog({ settings, info, status, onSaved, onClose }: Props) {
  const [draft, setDraft] = useState<Settings>(settings);
  const [excluded, setExcluded] = useState(settings.excluded_apps.join(", "));
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [franziska, setFranziska] = useState<FranziskaStatus | null>(null);
  // Whole minutes read as minutes, anything else as seconds.
  const [idleUnit, setIdleUnit] = useState<"min" | "s">(settings.idle_after_s % 60 === 0 ? "min" : "s");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const panel = useRef<HTMLDivElement | null>(null);

  const candidate: Settings = {
    ...draft,
    excluded_apps: excluded
      .split(/[,;\n]/)
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean),
  };
  const dirty = JSON.stringify(candidate) !== JSON.stringify(settings);
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) =>
    setDraft((d) => ({ ...d, [key]: value }));

  useEffect(() => {
    // Focus goes into the dialog and back to the control that opened it.
    const opener = document.activeElement as HTMLElement | null;
    panel.current?.focus();
    api.getAutostart().then(setAutostart, () => setAutostart(false));
    api.franziskaStatus().then(setFranziska, (e) => setError(String(e)));
    return () => opener?.focus?.();
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const save = async () => {
    setSaving(true);
    setError("");
    try {
      const saved = await api.saveSettings(candidate);
      setDraft(saved);
      setExcluded(saved.excluded_apps.join(", "));
      onSaved(saved);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  const reset = async () => {
    const defaults = await api.defaultSettings();
    setDraft({ ...defaults, archive_dir: draft.archive_dir });
    setExcluded("");
  };

  const toggleAutostart = async (enabled: boolean) => {
    try {
      await api.setAutostart(enabled);
      setAutostart(enabled);
      setError("");
    } catch (e) {
      setError(String(e));
    }
  };

  const toggleFranziska = async (allowed: boolean) => {
    try {
      await api.setFranziskaAccess(allowed);
      setFranziska(await api.franziskaStatus());
      setError("");
    } catch (e) {
      setError(String(e));
    }
  };

  // The question about window titles is answered at once, without the dialog's other edits.
  const answerTitles = async (allowed: boolean) => {
    try {
      const saved = await api.saveSettings({ ...settings, ai_window_titles: allowed });
      set("ai_window_titles", saved.ai_window_titles);
      onSaved(saved);
      setError("");
    } catch (e) {
      setError(String(e));
    }
  };

  const browse = async () => {
    const picked = await api.pickFolder();
    if (picked) set("archive_dir", picked);
  };

  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        className="dialog glass"
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
        ref={panel}
        tabIndex={-1}
      >
        <header className="dialog-head">
          <h2 id="settings-title">Settings</h2>
          <IconButton label="Close" hint="Esc" onClick={onClose}>
            <X size={18} />
          </IconButton>
        </header>

        <div className="dialog-body">
          <h2 className="group-title">Keyboard</h2>
          <div className="card">
            <Row
              label="Capture while typing"
              hint="Only the fact that a key was pressed is used. The keys themselves are never stored."
            >
              <select
                aria-label="Capture while typing"
                value={draft.keyboard_mode}
                onChange={(e) => set("keyboard_mode", e.target.value as Settings["keyboard_mode"])}
              >
                <option value="typing_pause">After a typing pause</option>
                <option value="every_key">After every key</option>
                <option value="action_keys">Only action keys and shortcuts</option>
              </select>
            </Row>
            {draft.keyboard_mode === "typing_pause" && (
              <>
                <Row label="Typing pause" hint="Typing counts as finished after this long without a key.">
                  <NumberField label="Typing pause" value={draft.typing_pause_ms} unit="ms" min={200} max={10000} step={100}
                    onChange={(v) => set("typing_pause_ms", v)} />
                </Row>
                <Row label="Longest typing without a capture" hint="During continuous typing a screenshot is taken at least this often.">
                  <NumberField label="Longest typing without a capture" value={draft.typing_max_interval_ms / 1000} unit="s" min={2} max={600}
                    onChange={(v) => set("typing_max_interval_ms", Math.round(v * 1000))} />
                </Row>
              </>
            )}
            <Row label="Delay after action keys" hint="Enter, Tab, arrows, shortcuts and similar keys.">
              <NumberField label="Delay after action keys" value={draft.key_delay_ms} unit="ms" max={5000} step={50}
                onChange={(v) => set("key_delay_ms", v)} />
            </Row>
          </div>

          <h2 className="group-title">Mouse, touchpad and windows</h2>
          <div className="card">
            <Row label="Delay after a click or drag" hint="Gives the application time to show the result.">
              <NumberField label="Delay after a click or drag" value={draft.click_delay_ms} unit="ms" max={5000} step={50}
                onChange={(v) => set("click_delay_ms", v)} />
            </Row>
            <Row label="Delay after a window change">
              <NumberField label="Delay after a window change" value={draft.window_delay_ms} unit="ms" max={5000} step={50}
                onChange={(v) => set("window_delay_ms", v)} />
            </Row>
            <Row label="Scrolling interval" hint="While you keep scrolling, one screenshot is taken per interval, plus one of the final position.">
              <NumberField label="Scrolling interval" value={draft.scroll_interval_ms} unit="ms" min={100} max={10000} step={100}
                onChange={(v) => set("scroll_interval_ms", v)} />
            </Row>
            <Row label="Scrolling ends after" hint="Time without scrolling before the final position is captured.">
              <NumberField label="Scrolling ends after" value={draft.scroll_settle_ms} unit="ms" min={100} max={5000} step={50}
                onChange={(v) => set("scroll_settle_ms", v)} />
            </Row>
            <Row label="Longest wait during rapid input" hint="Rapid clicks or keys share one screenshot, taken at least this often.">
              <NumberField label="Longest wait during rapid input" value={draft.max_coalesce_ms} unit="ms" min={200} max={10000} step={100}
                onChange={(v) => set("max_coalesce_ms", v)} />
            </Row>
          </div>

          <h2 className="group-title">Screen</h2>
          <div className="card">
            <Row label="Capture without input" hint="While you are at the computer but not typing or clicking. It stops after five minutes without input. Set 0 to turn it off.">
              <NumberField label="Capture without input every" value={draft.periodic_interval_s} unit="s" max={3600} step={5}
                onChange={(v) => set("periodic_interval_s", v)} />
            </Row>
            <Row label="Monitors">
              <select
                aria-label="Monitors"
                value={draft.capture_scope}
                onChange={(e) => set("capture_scope", e.target.value as Settings["capture_scope"])}
              >
                <option value="active_monitor">Monitor with the active window</option>
                <option value="all_monitors">All monitors in one image</option>
              </select>
            </Row>
            <Row label="Never capture these applications" hint="Program file names separated by commas, for example keepass.exe.">
              <input
                type="text"
                aria-label="Never capture these applications"
                className="text-field"
                style={{ width: "26ch" }}
                value={excluded}
                placeholder="None"
                spellCheck={false}
                onChange={(e) => setExcluded(e.target.value)}
              />
            </Row>
          </div>

          <h2 className="group-title">Time tracking</h2>
          <div className="card" data-settings="time-tracking">
            <Row
              label="Record activity"
              hint="Which application and window was in front, from when to when. Excluded applications are recorded without name or title."
            >
              <Switch label="Record activity" checked={draft.track_activity} onChange={(v) => set("track_activity", v)} />
            </Row>
            <Row label="Idle after" hint="Without input for this long you count as away. The period then ends at your last input.">
              <div className="number-field">
                <input
                  type="number"
                  aria-label="Idle after"
                  value={idleUnit === "min" ? Math.round((draft.idle_after_s / 60) * 10) / 10 : draft.idle_after_s}
                  min={idleUnit === "min" ? 0.5 : 30}
                  max={idleUnit === "min" ? 60 : 3600}
                  step={idleUnit === "min" ? 0.5 : 10}
                  style={{ width: "7ch" }}
                  onChange={(e) => set("idle_after_s", Math.round(Number(e.target.value) * (idleUnit === "min" ? 60 : 1)))}
                />
                <select aria-label="Unit of the idle time" value={idleUnit} onChange={(e) => setIdleUnit(e.target.value as "min" | "s")}>
                  <option value="min">minutes</option>
                  <option value="s">seconds</option>
                </select>
              </div>
            </Row>
            <Row label="Keep activity for" hint="Older activity periods are deleted. Entries, projects and rules are always kept. Set 0 to keep everything.">
              <NumberField label="Keep activity for" value={draft.activity_retention_days} unit="days" max={36500}
                onChange={(v) => set("activity_retention_days", v)} />
            </Row>
            <Row label="Agents may read window titles" hint="Off, agents see applications and times only. Agents never get screenshots.">
              <Switch label="Agents may read window titles" checked={draft.agent_window_titles} onChange={(v) => set("agent_window_titles", v)} />
            </Row>
          </div>

          <h2 className="group-title" id="settings-models">Assistant and models</h2>
          <div className="card">
            <Row
              label="Franziska can use Endroll"
              hint="She can read your time record and ask Endroll to make changes. Changes are in History and can be undone."
            >
              <Switch
                label="Franziska can use Endroll"
                checked={franziska?.allowed ?? false}
                disabled={franziska === null}
                onChange={toggleFranziska}
              />
            </Row>
            {franziska?.failure && (
              <p className="error" role="alert">
                Franziska cannot reach Endroll: {franziska.failure}
              </p>
            )}
          </div>
          <ModelsPanel
            titles={draft.ai_window_titles}
            storedTitles={settings.ai_window_titles}
            onTitles={(v) => set("ai_window_titles", v)}
            onAnswer={answerTitles}
          />

          <h2 className="group-title">Images</h2>
          <div className="card">
            <Row label="Quality" hint="Higher values keep fine detail and use more disk space. 80 keeps text clear.">
              <div className="slider">
                <input
                  type="range"
                  aria-label="Quality"
                  min={30}
                  max={100}
                  step={5}
                  value={draft.quality}
                  onChange={(e) => set("quality", Number(e.target.value))}
                />
                <output>{draft.quality}</output>
              </div>
            </Row>
            <Row label="Sharper coloured text" hint="Keeps the edges of coloured text crisp. Saving each screenshot takes about three times as long.">
              <Switch label="Sharper coloured text" checked={draft.sharp_text} onChange={(v) => set("sharp_text", v)} />
            </Row>
          </div>

          <h2 className="group-title">Storage</h2>
          <div className="card">
            <Row label="Archive folder" hint="A new folder starts a new archive. Existing screenshots stay where they are.">
              <div className="folder">
                <span className="path">{draft.archive_dir || info?.default_archive_dir || "Default folder"}</span>
                <div className="folder-actions">
                  <button type="button" className="soft-button small" onClick={browse}>
                    Choose
                  </button>
                  {draft.archive_dir !== "" && (
                    <button type="button" className="quiet-button small" onClick={() => set("archive_dir", "")}>
                      Use default
                    </button>
                  )}
                </div>
              </div>
            </Row>
            <Row label="Size limit" hint="The oldest screenshots are deleted when the archive grows past this. Set 0 for no limit.">
              <NumberField label="Size limit" value={Math.round((draft.max_storage_mb / 1024) * 10) / 10} unit="GB" step={1}
                onChange={(v) => set("max_storage_mb", Math.round(v * 1024))} />
            </Row>
            <Row label="Keep screenshots for" hint="Older screenshots are deleted. Set 0 to keep them.">
              <NumberField label="Keep screenshots for" value={draft.retention_days} unit="days" max={36500}
                onChange={(v) => set("retention_days", v)} />
            </Row>
            <Row label="Start with Windows" hint="Starts recording in the background when you sign in.">
              <Switch label="Start with Windows" checked={autostart ?? false} disabled={autostart === null} onChange={toggleAutostart} />
            </Row>
          </div>

          <h2 className="group-title">Input seen by the recorder</h2>
          <div className="card">
            {status ? (
              <>
                <p className="card-note">
                  Counts since the recorder started. Use them to check that your mouse, touchpad and
                  keyboard are noticed.
                </p>
                <dl className="counters">
                  {COUNTERS.map(([key, label]) => (
                    <div key={key}>
                      <dt>{label}</dt>
                      <dd>{formatCount(status.counters[key])}</dd>
                    </div>
                  ))}
                </dl>
              </>
            ) : (
              <p className="card-note">The recorder is not running.</p>
            )}
          </div>
          {info && (
            <p className="about">
              Endroll {info.version}. Problems are written to {info.log_path}.
            </p>
          )}
        </div>

        <footer className="dialog-foot">
          <button type="button" className="quiet-button" onClick={reset}>
            Reset to defaults
          </button>
          {error && (
            <p className="error" role="alert">
              {error}
            </p>
          )}
          <div className="dialog-foot-end">
            <button type="button" className="soft-button" onClick={onClose}>
              {dirty ? "Cancel" : "Close"}
            </button>
            <button type="button" className="primary-button" disabled={!dirty || saving} onClick={save}>
              Save
            </button>
          </div>
        </footer>
      </div>
    </div>
  );
}
