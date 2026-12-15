// The "Tray icon" tab of the Timers view: the indicator's look with a live preview, and how
// the tray icon, notification, sound and shortcuts behave. It saves through the ordinary
// settings command, as the settings dialog does.
import { RotateCcw } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { type Settings, api } from "../api";
import { Switch } from "../ui";
import {
  type ClickAction,
  type CountdownSettings,
  type Hotkey,
  type IndicatorStyle,
  type PreviewVisual,
  type Theme,
  countdownApi,
} from "./api";
import { ColorControl, type Option, RangeControl, SelectControl, SettingRow } from "./controls";
import { PreviewSwatches, useIndicatorPreview } from "./IndicatorPreview";
import { HOTKEYS, hotkeysCollide } from "./logic";

/** What this tab edits. Presets are not part of it: the Timers tab saves those. */
interface Draft {
  indicator: IndicatorStyle;
  left_click: ClickAction;
  notifications: boolean;
  sound: boolean;
  hotkey: Hotkey;
  away_prompt: boolean;
  timer_hotkey: Hotkey;
}

const draftOf = (s: Settings): Draft => ({
  indicator: s.countdown.indicator,
  left_click: s.countdown.left_click,
  notifications: s.countdown.notifications,
  sound: s.countdown.sound,
  hotkey: s.countdown.hotkey,
  away_prompt: s.away_prompt,
  timer_hotkey: s.timer_hotkey,
});

const applyDraft = (s: Settings, d: Draft): Settings => {
  const { away_prompt, timer_hotkey, ...countdown } = d;
  const merged: CountdownSettings = { ...s.countdown, ...countdown };
  return { ...s, countdown: merged, away_prompt, timer_hotkey };
};

const VISUALS: { id: PreviewVisual; label: string }[] = [
  { id: "running", label: "Running" },
  { id: "paused", label: "Paused" },
  { id: "finished", label: "Finished" },
  { id: "idle", label: "Idle" },
];

const STYLES: Option<IndicatorStyle["style"]>[] = [
  { id: "ring", label: "Ring" },
  { id: "pie", label: "Pie" },
  { id: "bar_horizontal", label: "Horizontal bar" },
  { id: "bar_vertical", label: "Vertical bar" },
  { id: "fill", label: "Fill" },
];
const MODES: Option<IndicatorStyle["progress_mode"]>[] = [
  { id: "remaining", label: "Time left" },
  { id: "elapsed", label: "Time passed" },
];
const DIRECTIONS: Option<IndicatorStyle["direction"]>[] = [
  { id: "clockwise", label: "Clockwise" },
  { id: "counter_clockwise", label: "Counterclockwise" },
];
const SHAPES: Option<IndicatorStyle["background_shape"]>[] = [
  { id: "circle", label: "Circle" },
  { id: "rounded_square", label: "Rounded square" },
  { id: "none", label: "None" },
];
const CAPS: Option<IndicatorStyle["line_cap"]>[] = [
  { id: "flat", label: "Flat" },
  { id: "round", label: "Round" },
];
const CONTENTS: Option<IndicatorStyle["content"]>[] = [
  { id: "time", label: "Time" },
  { id: "percent", label: "Percentage" },
  { id: "symbol", label: "State symbol" },
  { id: "custom", label: "Custom text" },
  { id: "none", label: "Nothing" },
];
const FORMATS: Option<IndicatorStyle["time_format"]>[] = [
  { id: "compact", label: "Compact, minutes only" },
  { id: "clock", label: "Clock, m:ss or h:mm" },
];
const WARNINGS: Option<IndicatorStyle["warning_kind"]>[] = [
  { id: "percent", label: "Percent left" },
  { id: "minutes", label: "Minutes left" },
];
const CLICKS: Option<ClickAction>[] = [
  { id: "open_window", label: "Open the viewer" },
  { id: "toggle_start_pause", label: "Start or pause the countdown" },
  { id: "show_menu", label: "Show the menu" },
  { id: "none", label: "Nothing" },
];

const COLORS: { key: keyof IndicatorStyle; label: string }[] = [
  { key: "progress_color", label: "Progress" },
  { key: "track_color", label: "Track" },
  { key: "background_color", label: "Background" },
  { key: "text_color", label: "Text" },
  { key: "paused_color", label: "Paused" },
  { key: "finished_color", label: "Finished" },
  { key: "warning_color", label: "Low time" },
];

const percent = (v: number) => `${Math.round(v * 100)}%`;

interface Props {
  settings: Settings;
  /** The tab is on screen; nothing is drawn or loaded while it is not. */
  active: boolean;
  onSaved: (settings: Settings) => void;
}

export function TrayTab({ settings, active, onSaved }: Props) {
  const [draft, setDraft] = useState<Draft>(() => draftOf(settings));
  const [themes, setThemes] = useState<Theme[]>([]);
  const [visual, setVisual] = useState<PreviewVisual>("running");
  const [fraction, setFraction] = useState(0.65);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const { indicator } = draft;

  useEffect(() => {
    countdownApi.indicatorThemes().then(setThemes, (e) => setError(String(e)));
  }, []);

  const saved = useMemo(() => draftOf(settings), [settings]);
  const dirty = JSON.stringify(draft) !== JSON.stringify(saved);
  const { images, error: previewError } = useIndicatorPreview(indicator, visual, fraction, active);

  const set = <K extends keyof Draft>(key: K, value: Draft[K]) => setDraft((d) => ({ ...d, [key]: value }));
  const setInd = <K extends keyof IndicatorStyle>(key: K, value: IndicatorStyle[K]) =>
    setDraft((d) => ({ ...d, indicator: { ...d.indicator, [key]: value } }));

  const themeName = themes.find((t) => JSON.stringify(t.style) === JSON.stringify(indicator))?.name ?? "";
  const collide = hotkeysCollide(draft.hotkey, draft.timer_hotkey);

  const save = async () => {
    setSaving(true);
    try {
      const stored = await api.saveSettings(applyDraft(settings, draft));
      setDraft(draftOf(stored));
      setError("");
      onSaved(stored);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  const resetIndicator = async () => {
    try {
      const defaults = await api.defaultSettings();
      setDraft((d) => ({ ...d, indicator: defaults.countdown.indicator }));
    } catch (e) {
      setError(String(e));
    }
  };

  const hotkeyOptions = (other: Hotkey): Option<Hotkey>[] =>
    HOTKEYS.map((h) => ({ id: h.id, label: h.label, disabled: h.id !== "off" && h.id === other }));

  return (
    <div className="tray-tab" hidden={!active}>
      <div className="tray-bar">
        <p className="tray-bar-text" role="status">
          {dirty ? "You have unsaved changes." : "The tray icon follows the saved settings."}
        </p>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="tray-bar-actions">
          <button type="button" className="soft-button small" disabled={!dirty || saving} onClick={() => setDraft(saved)}>
            Revert
          </button>
          <button type="button" className="primary-button small" disabled={!dirty || saving || collide} onClick={save}>
            Save
          </button>
        </div>
      </div>

      <div className="view-scroll">
        <div className="tray-layout">
          <section className="panel tray-preview" aria-label="Preview">
            <div className="panel-head">
              <h3>Preview</h3>
            </div>
            <div className="segmented" role="group" aria-label="State to preview">
              {VISUALS.map((v) => (
                <button key={v.id} type="button" aria-pressed={visual === v.id} onClick={() => setVisual(v.id)}>
                  {v.label}
                </button>
              ))}
            </div>
            <div className="preview-fraction">
              <span>Time left</span>
              <RangeControl
                label="Time left in the preview"
                value={Math.round(fraction * 100)}
                min={0}
                max={100}
                step={1}
                disabled={visual === "idle" || visual === "finished"}
                display={(v) => `${v}%`}
                onChange={(v) => setFraction(v / 100)}
              />
            </div>
            <PreviewSwatches images={images} />
            {previewError && (
              <p className="error" role="alert">
                {previewError}
              </p>
            )}
            <p className="panel-note">Drawn like the tray icon, for a countdown of 25 min.</p>
            <div className="field">
              <label htmlFor="indicator-theme">Theme</label>
              <SelectControl
                id="indicator-theme"
                value={themeName || "custom"}
                options={[
                  ...themes.map((t) => ({ id: t.name, label: t.name })),
                  { id: "custom", label: "Custom", disabled: themeName !== "" },
                ]}
                onChange={(name) => {
                  const theme = themes.find((t) => t.name === name);
                  if (theme) setDraft((d) => ({ ...d, indicator: theme.style }));
                }}
              />
            </div>
            <button type="button" className="quiet-button small tray-reset" onClick={resetIndicator}>
              <RotateCcw size={14} aria-hidden="true" />
              <span>Reset the indicator to defaults</span>
            </button>
          </section>

          <div className="tray-options">
            <section className="panel" aria-label="Progress">
              <div className="panel-head">
                <h3>Progress</h3>
              </div>
              <SettingRow label="Style">
                <SelectControl label="Progress style" value={indicator.style} options={STYLES} onChange={(v) => setInd("style", v)} />
              </SettingRow>
              <SettingRow label="Shows" hint="Draining as time runs out, or filling as it passes.">
                <SelectControl label="Progress shows" value={indicator.progress_mode} options={MODES} onChange={(v) => setInd("progress_mode", v)} />
              </SettingRow>
              <SettingRow label="Direction">
                <SelectControl label="Direction" value={indicator.direction} options={DIRECTIONS} onChange={(v) => setInd("direction", v)} />
              </SettingRow>
              <SettingRow label="Line ends">
                <SelectControl label="Line ends" value={indicator.line_cap} options={CAPS} onChange={(v) => setInd("line_cap", v)} />
              </SettingRow>
              <SettingRow label="Thickness">
                <RangeControl label="Thickness" value={indicator.thickness} min={0.04} max={0.5} step={0.01} display={percent} onChange={(v) => setInd("thickness", v)} />
              </SettingRow>
              <SettingRow label="Start angle" hint="Where a ring or pie starts, clockwise from the top.">
                <RangeControl
                  label="Start angle"
                  value={indicator.start_angle}
                  min={0}
                  max={359}
                  step={1}
                  disabled={indicator.style !== "ring" && indicator.style !== "pie"}
                  display={(v) => `${Math.round(v)}°`}
                  onChange={(v) => setInd("start_angle", v)}
                />
              </SettingRow>
            </section>

            <section className="panel" aria-label="Shape">
              <div className="panel-head">
                <h3>Shape</h3>
              </div>
              <SettingRow label="Background">
                <SelectControl label="Background shape" value={indicator.background_shape} options={SHAPES} onChange={(v) => setInd("background_shape", v)} />
              </SettingRow>
              <SettingRow label="Corner radius">
                <RangeControl
                  label="Corner radius"
                  value={indicator.corner_radius}
                  min={0}
                  max={0.5}
                  step={0.01}
                  disabled={indicator.background_shape !== "rounded_square"}
                  display={percent}
                  onChange={(v) => setInd("corner_radius", v)}
                />
              </SettingRow>
              <SettingRow label="Padding" hint="Space around the indicator, in pixels at 32 px.">
                <RangeControl label="Padding" value={indicator.padding} min={0} max={8} step={0.5} display={(v) => `${v} px`} onChange={(v) => setInd("padding", v)} />
              </SettingRow>
            </section>

            <section className="panel" aria-label="Content">
              <div className="panel-head">
                <h3>Content</h3>
              </div>
              <SettingRow label="Shows">
                <SelectControl label="Content" value={indicator.content} options={CONTENTS} onChange={(v) => setInd("content", v)} />
              </SettingRow>
              {indicator.content === "custom" && (
                <SettingRow label="Custom text" hint="Up to 3 characters.">
                  <input
                    type="text"
                    aria-label="Custom text"
                    className="custom-text"
                    maxLength={3}
                    spellCheck={false}
                    value={indicator.custom_text}
                    onChange={(e) => setInd("custom_text", [...e.target.value].slice(0, 3).join(""))}
                  />
                </SettingRow>
              )}
              <SettingRow label="Time format">
                <SelectControl label="Time format" value={indicator.time_format} options={FORMATS} onChange={(v) => setInd("time_format", v)} />
              </SettingRow>
              <SettingRow label="Text size automatic" hint="Fits the text to the icon.">
                <Switch label="Text size automatic" checked={indicator.text_auto_size} onChange={(v) => setInd("text_auto_size", v)} />
              </SettingRow>
              <SettingRow label="Text size">
                <RangeControl
                  label="Text size"
                  value={indicator.text_scale}
                  min={0.2}
                  max={1}
                  step={0.05}
                  disabled={indicator.text_auto_size}
                  display={percent}
                  onChange={(v) => setInd("text_scale", v)}
                />
              </SettingRow>
              <SettingRow label="Bold text">
                <Switch label="Bold text" checked={indicator.text_bold} onChange={(v) => setInd("text_bold", v)} />
              </SettingRow>
            </section>

            <section className="panel" aria-label="Colors">
              <div className="panel-head">
                <h3>Colors</h3>
              </div>
              <p className="panel-note">Type #RRGGBB, or #RRGGBBAA to set transparency.</p>
              {COLORS.map((c) => (
                <SettingRow key={c.key} label={c.label}>
                  <ColorControl label={c.label} value={indicator[c.key] as IndicatorStyle["progress_color"]} onChange={(v) => setInd(c.key, v as never)} />
                </SettingRow>
              ))}
            </section>

            <section className="panel" aria-label="Warnings">
              <div className="panel-head">
                <h3>Warnings</h3>
              </div>
              <SettingRow label="Low-time warning" hint="Uses the low time color while running.">
                <Switch label="Low-time warning" checked={indicator.warning_enabled} onChange={(v) => setInd("warning_enabled", v)} />
              </SettingRow>
              <SettingRow label="Warn when">
                <div className="number-field">
                  <input
                    type="number"
                    aria-label="Low-time warning value"
                    disabled={!indicator.warning_enabled}
                    min={1}
                    max={indicator.warning_kind === "percent" ? 99 : 999}
                    step={1}
                    style={{ width: "6ch" }}
                    value={Number.isFinite(indicator.warning_value) ? indicator.warning_value : ""}
                    onChange={(e) => setInd("warning_value", Number(e.target.value))}
                  />
                  <SelectControl
                    label="Low-time warning unit"
                    disabled={!indicator.warning_enabled}
                    value={indicator.warning_kind}
                    options={WARNINGS}
                    onChange={(kind) =>
                      setDraft((d) => ({
                        ...d,
                        indicator: {
                          ...d.indicator,
                          warning_kind: kind,
                          warning_value: Math.min(d.indicator.warning_value, kind === "percent" ? 99 : 999),
                        },
                      }))
                    }
                  />
                </div>
              </SettingRow>
              <SettingRow label="Blink when finished" hint="The icon blinks until the countdown is dismissed.">
                <Switch label="Blink when finished" checked={indicator.blink_finished} onChange={(v) => setInd("blink_finished", v)} />
              </SettingRow>
            </section>

            <section className="panel" aria-label="Behavior">
              <div className="panel-head">
                <h3>Behavior</h3>
              </div>
              <SettingRow label="Left click on the tray icon">
                <SelectControl label="Left click on the tray icon" value={draft.left_click} options={CLICKS} onChange={(v) => set("left_click", v)} />
              </SettingRow>
              <SettingRow label="Notification when a countdown ends">
                <Switch label="Notification when a countdown ends" checked={draft.notifications} onChange={(v) => set("notifications", v)} />
              </SettingRow>
              <SettingRow label="Sound" hint="Plays with the notification.">
                <Switch label="Sound" checked={draft.sound} disabled={!draft.notifications} onChange={(v) => set("sound", v)} />
              </SettingRow>
              <SettingRow label="Countdown shortcut" hint="Starts or pauses the countdown shown in the tray.">
                <SelectControl label="Countdown shortcut" value={draft.hotkey} options={hotkeyOptions(draft.timer_hotkey)} onChange={(v) => set("hotkey", v)} />
              </SettingRow>
              <SettingRow label="Timer shortcut" hint="Starts or stops your time tracking timer.">
                <SelectControl label="Timer shortcut" value={draft.timer_hotkey} options={hotkeyOptions(draft.hotkey)} onChange={(v) => set("timer_hotkey", v)} />
              </SettingRow>
              {collide && <p className="error">The two shortcuts cannot be the same key.</p>}
              <SettingRow label="Ask about time away" hint="When you return while your timer ran, offer to discard the time away.">
                <Switch label="Ask about time away" checked={draft.away_prompt} onChange={(v) => set("away_prompt", v)} />
              </SettingRow>
            </section>
          </div>
        </div>
      </div>
    </div>
  );
}
