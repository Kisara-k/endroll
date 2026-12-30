import { X } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { type ArchiveInfo, type AgentStatus, type Settings, type Status, api } from "./api";
import { BrowserPanel } from "./browser/BrowserPanel";
import { parseLines, parseSites } from "./browser/logic";
import { keepWindowSettings } from "./capture/logic";
import { formatCount } from "./format";
import { ModelsPanel } from "./models/ModelsPanel";
import { AppearanceSettings } from "./theme-kit/ui/AppearanceSettings";
import { Select } from "./theme-kit/ui/Combobox";
import { NumberField } from "./theme-kit/ui/NumberField";
import { Slider } from "./theme-kit/ui/Slider";
import { ToggleBar } from "./theme-kit/ui/ToggleBar";
import { IconButton, Switch, closesDialog } from "./ui";

type Section = "general" | "focus" | "appearance";
const SECTIONS: { value: Section; label: string }[] = [
  { value: "general", label: "General" },
  { value: "focus", label: "Focus" },
  { value: "appearance", label: "Appearance" },
];

const KEYBOARD_MODES: { value: Settings["keyboard_mode"]; label: string }[] = [
  { value: "typing_pause", label: "After a typing pause" },
  { value: "every_key", label: "After every key" },
  { value: "action_keys", label: "Only action keys and shortcuts" },
];
const CAPTURE_SCOPES: { value: Settings["capture_scope"]; label: string }[] = [
  { value: "active_window", label: "Active window" },
  { value: "active_monitor", label: "Monitor with the active window" },
  { value: "all_monitors", label: "All monitors in one image" },
];
const WINDOW_METHODS: { value: Settings["window_method"]; label: string; hint: string }[] = [
  {
    value: "window",
    label: "Window only, menus included",
    hint: "Recommended. The window with its menus and dialogs, clean even when something covers it.",
  },
  { value: "screen", label: "Cut out of the screen", hint: "What the screen shows where the window is, covering windows included." },
  { value: "both", label: "Both", hint: "Saves both pictures each time, which takes about twice the space." },
];
/** What the fields offer first; no interval is better than another. */
const FIRST_BREAK_MIN = 50;
const FIRST_BREAK_LENGTH_MIN = 10;
const FIRST_CHECKIN_MIN = 60;
const BREAK_SCOPES = [
  { value: "sessions", label: "Only in focus sessions" },
  { value: "always", label: "Always" },
];

const IDLE_UNITS = [
  { value: "min", label: "minutes" },
  { value: "s", label: "seconds" },
];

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
  const [sites, setSites] = useState(settings.excluded_sites.join("\n"));
  const [titles, setTitles] = useState(settings.excluded_titles.join("\n"));
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [agents, setAgents] = useState<AgentStatus | null>(null);
  // Whole minutes read as minutes, anything else as seconds.
  const [idleUnit, setIdleUnit] = useState<"min" | "s">(settings.idle_after_s % 60 === 0 ? "min" : "s");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [section, setSection] = useState<Section>("general");
  const panel = useRef<HTMLDivElement | null>(null);

  // The Windows page's own settings are never part of this draft.
  const candidate: Settings = {
    ...keepWindowSettings(draft, settings),
    excluded_apps: excluded
      .split(/[,;\n]/)
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean),
    excluded_sites: parseSites(sites),
    excluded_titles: parseLines(titles),
  };
  const dirty = JSON.stringify(candidate) !== JSON.stringify(settings);
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) =>
    setDraft((d) => ({ ...d, [key]: value }));

  useEffect(() => {
    // Focus goes into the dialog and back to the control that opened it.
    const opener = document.activeElement as HTMLElement | null;
    panel.current?.focus();
    api.getAutostart().then(setAutostart, () => setAutostart(false));
    api.agentStatus().then(setAgents, (e) => setError(String(e)));
    return () => opener?.focus?.();
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (closesDialog(e)) {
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
      const saved = await api.saveSettings(keepWindowSettings(candidate, await api.getSettings()));
      setDraft(saved);
      setExcluded(saved.excluded_apps.join(", "));
      setSites(saved.excluded_sites.join("\n"));
      setTitles(saved.excluded_titles.join("\n"));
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
    setSites("");
    setTitles("");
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

  const toggleAgents = async (allowed: boolean) => {
    try {
      await api.setAgentAccess(allowed);
      setAgents(await api.agentStatus());
      setError("");
    } catch (e) {
      setError(String(e));
    }
  };

  // The question about window titles is answered at once, without the dialog's other edits.
  const answerTitles = async (allowed: boolean) => {
    try {
      const saved = await api.saveSettings(keepWindowSettings({ ...settings, ai_window_titles: allowed }, await api.getSettings()));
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
    <div className="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        className="dialog framed settings"
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
        ref={panel}
        tabIndex={-1}
      >
        <header className="dialog-head">
          <h2 id="settings-title">Settings</h2>
          <ToggleBar aria-label="Settings sections" value={section} onChange={setSection} options={SECTIONS} />
          <IconButton label="Close" hint="Esc" onClick={onClose}>
            <X size={18} />
          </IconButton>
        </header>

        {/* Every change there applies and is saved at once, so it has no part in Save and Cancel. */}
        {section === "appearance" && (
          <div className="dialog-body appearance-body">
            <AppearanceSettings />
          </div>
        )}
        <div className="dialog-body" hidden={section !== "general"}>
          <h2 className="group-title">Keyboard</h2>
          <div className="panel rows">
            <Row
              label="Capture while typing"
              hint="Only the fact that a key was pressed is used. The keys themselves are never stored."
            >
              <Select
                aria-label="Capture while typing"
                value={draft.keyboard_mode}
                onChange={(mode) => set("keyboard_mode", mode as Settings["keyboard_mode"])}
                options={KEYBOARD_MODES}
              />
            </Row>
            {draft.keyboard_mode === "typing_pause" && (
              <>
                <Row label="Typing pause" hint="Typing counts as finished after this long without a key.">
                  <NumberField aria-label="Typing pause" value={draft.typing_pause_ms} unit="ms" min={200} max={10000} step={100}
                    onChange={(v) => set("typing_pause_ms", v)} />
                </Row>
                <Row label="Longest typing without a capture" hint="During continuous typing a screenshot is taken at least this often.">
                  <NumberField aria-label="Longest typing without a capture" value={draft.typing_max_interval_ms / 1000} unit="s" min={2} max={600} decimals={1}
                    onChange={(v) => set("typing_max_interval_ms", Math.round(v * 1000))} />
                </Row>
              </>
            )}
            <Row label="Delay after action keys" hint="Enter, Tab, arrows, shortcuts and similar keys.">
              <NumberField aria-label="Delay after action keys" value={draft.key_delay_ms} unit="ms" max={5000} step={50} min={0}
                onChange={(v) => set("key_delay_ms", v)} />
            </Row>
          </div>

          <h2 className="group-title">Mouse, touchpad and windows</h2>
          <div className="panel rows">
            <Row label="Delay after a click or drag" hint="Gives the application time to show the result.">
              <NumberField aria-label="Delay after a click or drag" value={draft.click_delay_ms} unit="ms" max={5000} step={50} min={0}
                onChange={(v) => set("click_delay_ms", v)} />
            </Row>
            <Row label="Delay after a window change">
              <NumberField aria-label="Delay after a window change" value={draft.window_delay_ms} unit="ms" max={5000} step={50} min={0}
                onChange={(v) => set("window_delay_ms", v)} />
            </Row>
            <Row label="Scrolling interval" hint="While you keep scrolling, one screenshot is taken per interval, plus one of the final position.">
              <NumberField aria-label="Scrolling interval" value={draft.scroll_interval_ms} unit="ms" min={100} max={10000} step={100}
                onChange={(v) => set("scroll_interval_ms", v)} />
            </Row>
            <Row label="Scrolling ends after" hint="Time without scrolling before the final position is captured.">
              <NumberField aria-label="Scrolling ends after" value={draft.scroll_settle_ms} unit="ms" min={100} max={5000} step={50}
                onChange={(v) => set("scroll_settle_ms", v)} />
            </Row>
            <Row label="Longest wait during rapid input" hint="Rapid clicks or keys share one screenshot, taken at least this often.">
              <NumberField aria-label="Longest wait during rapid input" value={draft.max_coalesce_ms} unit="ms" min={200} max={10000} step={100}
                onChange={(v) => set("max_coalesce_ms", v)} />
            </Row>
          </div>

          <h2 className="group-title">Screen</h2>
          <div className="panel rows">
            <Row label="Capture without input" hint="While you are at the computer but not typing or clicking. It stops after five minutes without input. Set 0 to turn it off.">
              <NumberField aria-label="Capture without input every" value={draft.periodic_interval_s} unit="s" max={3600} step={5} min={0}
                onChange={(v) => set("periodic_interval_s", v)} />
            </Row>
            <Row label="What a screenshot shows">
              <Select
                aria-label="What a screenshot shows"
                value={draft.capture_scope}
                onChange={(scope) => set("capture_scope", scope as Settings["capture_scope"])}
                options={CAPTURE_SCOPES}
              />
            </Row>
            {draft.capture_scope === "active_window" && (
              <Row label="How a window is captured" hint={WINDOW_METHODS.find((m) => m.value === draft.window_method)?.hint}>
                <Select
                  aria-label="How a window is captured"
                  value={draft.window_method}
                  onChange={(method) => set("window_method", method as Settings["window_method"])}
                  options={WINDOW_METHODS}
                />
              </Row>
            )}
            <Row label="Never capture these applications" hint="Program file names separated by commas, for example keepass.exe.">
              <input
                type="text"
                aria-label="Never capture these applications"
                className="input"
                style={{ width: "26ch" }}
                value={excluded}
                placeholder="None"
                spellCheck={false}
                onChange={(e) => setExcluded(e.target.value)}
              />
            </Row>
          </div>

          <h2 className="group-title">Time tracking</h2>
          <div className="panel rows" data-settings="time-tracking">
            <Row
              label="Record activity"
              hint="Which application and window was in front, from when to when. Excluded applications are recorded without name or title."
            >
              <Switch label="Record activity" checked={draft.track_activity} onChange={(v) => set("track_activity", v)} />
            </Row>
            <Row label="Idle after" hint="Without input for this long you count as away. The period then ends at your last input.">
              <div className="inline-controls">
                <NumberField
                  aria-label="Idle after"
                  value={idleUnit === "min" ? Math.round((draft.idle_after_s / 60) * 10) / 10 : draft.idle_after_s}
                  min={idleUnit === "min" ? 0.5 : 30}
                  max={idleUnit === "min" ? 60 : 3600}
                  step={idleUnit === "min" ? 0.5 : 10}
                  decimals={idleUnit === "min" ? 1 : 0}
                  onChange={(v) => set("idle_after_s", Math.round(v * (idleUnit === "min" ? 60 : 1)))}
                />
                <Select aria-label="Unit of the idle time" value={idleUnit} onChange={(unit) => setIdleUnit(unit as "min" | "s")} options={IDLE_UNITS} />
              </div>
            </Row>
            <Row
              label="Count videos and calls as being there"
              hint="While a video or a call keeps the display on or uses the microphone, you are not away. That time is marked as without input."
            >
              <Switch label="Count videos and calls as being there" checked={draft.presence} onChange={(v) => set("presence", v)} />
            </Row>
            {draft.presence && (
              <Row label="Longest time without input" hint="After this long without input you count as away anyway.">
                <NumberField aria-label="Longest time without input" value={draft.presence_limit_min} unit="min" min={5} max={720} step={15}
                  onChange={(v) => set("presence_limit_min", v)} />
              </Row>
            )}
            <Row label="Keep activity for" hint="Older activity periods are deleted. Entries, projects and rules are always kept. Set 0 to keep everything.">
              <NumberField aria-label="Keep activity for" value={draft.activity_retention_days} unit="days" max={36500} min={0}
                onChange={(v) => set("activity_retention_days", v)} />
            </Row>
            <Row label="Agents may read window titles" hint="For agents that use Endroll's command-line program. Off, they see applications and times only. They never get screenshots.">
              <Switch label="Agents may read window titles" checked={draft.agent_window_titles} onChange={(v) => set("agent_window_titles", v)} />
            </Row>
          </div>

          <h2 className="group-title">Websites and window titles</h2>
          <div className="panel rows">
            <Row label="Record websites" hint="The name of the website in front, such as github.com, never the rest of the address. Blocking works either way.">
              <Switch label="Record websites" checked={draft.record_sites} onChange={(v) => set("record_sites", v)} />
            </Row>
            <Row label="Never record these websites" hint="One per line, subdomains included. Their time is recorded as Excluded.">
              <textarea aria-label="Never record these websites" className="input setting-lines" rows={3} placeholder="None" spellCheck={false}
                value={sites} onChange={(e) => setSites(e.target.value)} />
            </Row>
            <Row label="Never record window titles with these texts" hint="One per line. Time in such a window is recorded as Excluded.">
              <textarea aria-label="Never record window titles with these texts" className="input setting-lines" rows={3} placeholder="None" spellCheck={false}
                value={titles} onChange={(e) => setTitles(e.target.value)} />
            </Row>
          </div>

          <h2 className="group-title">Browser extension</h2>
          <BrowserPanel />

          <h2 className="group-title" id="settings-models">Assistant and models</h2>
          <div className="panel rows">
            <Row
              label="Connected agents can use Endroll"
              hint="They can read your time record, window titles and screenshots included, and ask Endroll to make changes. Changes are in History and can be undone."
            >
              <Switch
                label="Connected agents can use Endroll"
                checked={agents?.allowed ?? false}
                disabled={agents === null}
                onChange={toggleAgents}
              />
            </Row>
            {agents?.failure && (
              <p className="field-problem" role="alert">
                Connected agents cannot reach Endroll: {agents.failure}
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
          <div className="panel rows">
            <Row label="Quality" hint="Higher values keep fine detail and use more disk space. 80 keeps text clear.">
              <Slider aria-label="Quality" min={30} max={100} step={5} value={draft.quality} onChange={(v) => set("quality", v)} />
            </Row>
            <Row label="Sharper coloured text" hint="Keeps the edges of coloured text crisp. Saving each screenshot takes about three times as long.">
              <Switch label="Sharper coloured text" checked={draft.sharp_text} onChange={(v) => set("sharp_text", v)} />
            </Row>
          </div>

          <h2 className="group-title">Storage</h2>
          <div className="panel rows">
            <Row label="Archive folder" hint="A new folder starts a new archive. Existing screenshots stay where they are.">
              <div className="folder">
                <span className="path">{draft.archive_dir || info?.default_archive_dir || "Default folder"}</span>
                <div className="folder-actions">
                  <button type="button" className="btn small" onClick={browse}>
                    Choose
                  </button>
                  {draft.archive_dir !== "" && (
                    <button type="button" className="btn ghost small" onClick={() => set("archive_dir", "")}>
                      Use default
                    </button>
                  )}
                </div>
              </div>
            </Row>
            <Row label="Size limit" hint="The oldest screenshots are deleted when the archive grows past this. Kept ones are not deleted and not counted. Set 0 for no limit.">
              <NumberField aria-label="Size limit" value={Math.round((draft.max_storage_mb / 1024) * 10) / 10} unit="GB" step={1} min={0} decimals={1}
                onChange={(v) => set("max_storage_mb", Math.round(v * 1024))} />
            </Row>
            <Row label="Keep screenshots for" hint="Older screenshots are deleted, except kept ones. Set 0 to keep all.">
              <NumberField aria-label="Keep screenshots for" value={draft.retention_days} unit="days" max={36500} min={0}
                onChange={(v) => set("retention_days", v)} />
            </Row>
            <Row label="Start with Windows" hint="Starts recording in the background when you sign in.">
              <Switch label="Start with Windows" checked={autostart ?? false} disabled={autostart === null} onChange={toggleAutostart} />
            </Row>
          </div>

          <h2 className="group-title">Input seen by the recorder</h2>
          <div className="panel rows">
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

        <div className="dialog-body" hidden={section !== "focus"}>
          <h2 className="group-title">Focus sessions</h2>
          <div className="panel rows">
            <Row label="Notice before a planned session" hint="Minutes of warning before it starts. Set 0 to start without one.">
              <NumberField aria-label="Notice before a planned session" value={draft.focus_notice_min} unit="min" min={0} max={60}
                onChange={(v) => set("focus_notice_min", v)} />
            </Row>
            <Row label="Wait before allowing" hint="When something is blocked, the button that allows it works after this many seconds.">
              <NumberField aria-label="Wait before allowing" value={draft.allow_wait_s} unit="s" min={0} max={120}
                onChange={(v) => set("allow_wait_s", v)} />
            </Row>
          </div>

          <h2 className="group-title">Breaks</h2>
          <div className="panel rows">
            <Row label="Suggest breaks" hint="After an amount of work a break is suggested. You can always postpone or skip it.">
              <Switch
                label="Suggest breaks"
                checked={draft.breaks.every_min > 0}
                onChange={(on) =>
                  set("breaks", { ...draft.breaks, every_min: on ? FIRST_BREAK_MIN : 0, length_min: draft.breaks.length_min || FIRST_BREAK_LENGTH_MIN })
                }
              />
            </Row>
            {draft.breaks.every_min > 0 && (
              <>
                <Row label="After this much work">
                  <NumberField aria-label="After this much work" value={draft.breaks.every_min} unit="min" min={5} max={480} step={5}
                    onChange={(v) => set("breaks", { ...draft.breaks, every_min: v })} />
                </Row>
                <Row label="Length of a break" hint="Time away at least this long counts as a break too.">
                  <NumberField aria-label="Length of a break" value={draft.breaks.length_min} unit="min" min={1} max={120}
                    onChange={(v) => set("breaks", { ...draft.breaks, length_min: v })} />
                </Row>
                <Row label="When">
                  <Select
                    aria-label="When to suggest breaks"
                    value={draft.breaks.always ? "always" : "sessions"}
                    onChange={(v) => set("breaks", { ...draft.breaks, always: v === "always" })}
                    options={BREAK_SCOPES}
                  />
                </Row>
              </>
            )}
          </div>

          <h2 className="group-title">Check-ins</h2>
          <div className="panel rows">
            <Row label="Ask how a session is going" hint="A small question with your intention and goals: on track, sidetracked or not now.">
              <Switch label="Ask how a session is going" checked={draft.checkin_every_min > 0} onChange={(on) => set("checkin_every_min", on ? FIRST_CHECKIN_MIN : 0)} />
            </Row>
            {draft.checkin_every_min > 0 && (
              <Row label="Every">
                <NumberField aria-label="Check in every" value={draft.checkin_every_min} unit="min" min={5} max={480} step={5}
                  onChange={(v) => set("checkin_every_min", v)} />
              </Row>
            )}
          </div>
        </div>

        <footer className="dialog-foot" hidden={section === "appearance"}>
          <button type="button" className="btn ghost" onClick={reset}>
            Reset to defaults
          </button>
          {error && (
            <p className="field-problem" role="alert">
              {error}
            </p>
          )}
          <div className="dialog-foot-end">
            <button type="button" className="btn" onClick={onClose}>
              {dirty ? "Cancel" : "Close"}
            </button>
            <button type="button" className="btn primary" disabled={!dirty || saving} onClick={save}>
              Save
            </button>
          </div>
        </footer>
      </div>
    </div>
  );
}
