// The Timers view: the countdown list with quick-start presets, an editor for the selected
// countdown, and the Tray icon tab (indicator and behavior settings). The recorder owns the
// countdowns; this view reads its status and sends actions over the control pipe.
import { Bell, Pause, Play, Plus, RotateCcw, Square, Timer, Trash2, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { type Settings, type Status, api } from "../api";
import { IconButton, Switch } from "../ui";
import { ConfirmDialog, errorText, useRefresh } from "../time/parts";
import { type CountdownAction, type CountdownView, MAX_NAME, MAX_PRESETS, type Preset, countdownApi } from "./api";
import {
  type Draft,
  NEW_DRAFT,
  draftChanged,
  draftDuration,
  draftError,
  draftOf,
  elapsedShare,
  formatCountdown,
  formatSpan,
  phaseLabel,
  pollInterval,
  primaryCommand,
  remainingAt,
  resetsOnSave,
  reusableFor,
} from "./logic";
import { TrayTab } from "./TrayTab";

type Tab = "timers" | "tray";

interface Props {
  settings: Settings | null;
  onSettingsSaved: (settings: Settings) => void;
  /** The recorder is not running: start it (the same action as the top bar's). */
  onStartRecorder: () => void;
  busy: boolean;
}

/** The current time, refreshed while something counts and the window is visible. */
function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const tick = () => {
      if (document.visibilityState === "visible") setNow(Date.now());
    };
    tick();
    if (!active) return;
    const timer = window.setInterval(tick, 250);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [active]);
  return now;
}

const counting = (c: CountdownView) => c.phase === "running" || (c.phase === "finished" && c.overtime);

function Row(p: {
  countdown: CountdownView;
  now: number;
  selected: boolean;
  onSelect: () => void;
  onPrimary: () => void;
  onDelete: () => void;
}) {
  const c = p.countdown;
  const primary = primaryCommand(c.phase);
  const share = elapsedShare(c, p.now);
  return (
    <li className="countdown-row" data-countdown-id={c.id} data-phase={c.phase} data-selected={p.selected ? "true" : undefined}>
      <button type="button" className="row-main" aria-current={p.selected ? "true" : undefined} onClick={p.onSelect}>
        <span className="row-title">
          <span className="row-name">{c.name}</span>
          {c.shown && (
            <span className="chip chip-quiet row-tray">
              <Bell size={11} aria-hidden="true" />
              In tray
            </span>
          )}
        </span>
        <span className="row-sub">
          <span className="row-state" data-phase={c.phase}>
            {phaseLabel(c.phase)}
          </span>
          <span>of {formatSpan(c.duration_ms)}</span>
        </span>
      </button>
      <span className="row-time num" data-phase={c.phase}>
        {formatCountdown(remainingAt(c, p.now))}
      </span>
      <IconButton label={`${primary.label} ${c.name}`} data-action="row-primary" onClick={p.onPrimary}>
        {c.phase === "running" ? <Pause size={16} /> : <Play size={16} />}
      </IconButton>
      <IconButton label={`Delete ${c.name}`} data-action="row-delete" onClick={p.onDelete}>
        <Trash2 size={16} />
      </IconButton>
      <span className="row-progress" aria-hidden="true">
        <span style={{ width: `${Math.round(share * 1000) / 10}%` }} />
      </span>
    </li>
  );
}

function Toggle({ label, hint, checked, disabled, onChange }: { label: string; hint?: string; checked: boolean; disabled?: boolean; onChange: (v: boolean) => void }) {
  return (
    <div className="setting setting-compact">
      <div className="setting-text">
        <span className="setting-label">{label}</span>
        {hint && <span className="setting-hint">{hint}</span>}
      </div>
      <Switch label={label} checked={checked} disabled={disabled} onChange={onChange} />
    </div>
  );
}

interface EditorProps {
  /** `null`: a timer that does not exist yet. */
  countdown: CountdownView | null;
  now: number;
  presets: Preset[] | null;
  onAct: (action: CountdownAction) => Promise<Status | undefined>;
  onCreated: (status: Status) => void;
  onDelete: (c: CountdownView) => void;
  onSavePreset: (preset: Preset) => void;
}

function Editor({ countdown: c, now, presets, onAct, onCreated, onDelete, onSavePreset }: EditorProps) {
  const [draft, setDraft] = useState<Draft>(() => (c ? draftOf(c) : NEW_DRAFT));
  const [pending, setPending] = useState(false);
  const synced = useRef(c ? draftOf(c) : NEW_DRAFT);

  // Changes made elsewhere (the tray, the command line) reach the fields unless they hold an
  // edit of their own.
  const savedKey = c ? JSON.stringify(draftOf(c)) : "";
  useEffect(() => {
    if (!c) return;
    const next = draftOf(c);
    setDraft((current) => (JSON.stringify(current) === JSON.stringify(synced.current) ? next : current));
    synced.current = next;
  }, [savedKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const set = <K extends keyof Draft>(key: K, value: Draft[K]) => setDraft((d) => ({ ...d, [key]: value }));
  const problem = draftError(draft);
  const duration = draftDuration(draft);
  const changed = c ? draftChanged(draft, c) : true;
  const stops = c ? resetsOnSave(draft, c) : false;

  const run = async (action: CountdownAction, then?: (s: Status) => void) => {
    setPending(true);
    try {
      const s = await onAct(action);
      if (s) then?.(s);
    } finally {
      setPending(false);
    }
  };
  const command = (command: Extract<CountdownAction, { action: "command" }>["command"]) =>
    c && run({ action: "command", id: c.id, command });
  const add = (start: boolean) =>
    duration !== null &&
    run({ action: "add", name: draft.name.trim().slice(0, MAX_NAME), duration_ms: duration, start }, onCreated);
  const save = () => {
    if (!c) return add(false);
    if (duration === null) return;
    return run({
      action: "update",
      id: c.id,
      name: draft.name.trim().slice(0, MAX_NAME),
      duration_ms: duration,
      repeat: draft.repeat,
      overtime: draft.overtime,
    });
  };

  const primary = c ? primaryCommand(c.phase) : { command: "start" as const, label: "Start" };
  const phase = c?.phase ?? "idle";
  const left = c ? remainingAt(c, now) : (duration ?? 0);
  const name = draft.name.trim().slice(0, MAX_NAME);
  const presetExists = presets?.some((pr) => pr.name === name && pr.duration_ms === duration) ?? false;
  const presetFull = (presets?.length ?? 0) >= MAX_PRESETS;
  const canPreset = presets !== null && problem === "" && !presetExists && !presetFull;

  return (
    <form
      className="editor"
      aria-label={c ? `Edit ${c.name}` : "New timer"}
      onSubmit={(e) => {
        e.preventDefault();
        if (problem === "" && changed) save();
      }}
    >
      <div className="editor-time" data-phase={phase}>
        <output className="editor-clock num" aria-label="Time left">
          {formatCountdown(left)}
        </output>
        <span className="editor-state">
          {c ? (
            <>
              <span className="row-state" data-phase={phase}>
                {phaseLabel(phase)}
              </span>
              <span>of {formatSpan(c.duration_ms)}</span>
            </>
          ) : (
            <span>New timer, not created yet</span>
          )}
        </span>
      </div>

      <div className="editor-fields">
        <div className="field editor-name">
          <label htmlFor="timer-name">Name</label>
          <input id="timer-name" type="text" maxLength={MAX_NAME} value={draft.name} onChange={(e) => set("name", e.target.value)} />
        </div>
        <fieldset className="editor-duration">
          <legend>Duration</legend>
          <label className="number-field">
            <input type="number" aria-label="Hours" min={0} max={99} value={draft.h} onChange={(e) => set("h", e.target.value)} style={{ width: "5ch" }} />
            <span className="unit">h</span>
          </label>
          <label className="number-field">
            <input type="number" aria-label="Minutes" min={0} value={draft.m} onChange={(e) => set("m", e.target.value)} style={{ width: "5ch" }} />
            <span className="unit">min</span>
          </label>
          <label className="number-field">
            <input type="number" aria-label="Seconds" min={0} value={draft.s} onChange={(e) => set("s", e.target.value)} style={{ width: "5ch" }} />
            <span className="unit">s</span>
          </label>
        </fieldset>
      </div>
      {problem !== "" && (
        <p className="error" role="alert">
          {problem}
        </p>
      )}
      {stops && !problem && <p className="form-note">Saving a new duration stops this timer and sets it back to the start.</p>}

      <div className="editor-controls" role="group" aria-label="Controls">
        <button
          type="button"
          className="primary-button"
          data-action="primary"
          disabled={pending || (!c && problem !== "")}
          onClick={() => (c ? command(primary.command) : add(true))}
        >
          {phase === "running" ? <Pause size={15} /> : <Play size={15} />}
          <span>{primary.label}</span>
        </button>
        <button type="button" className="soft-button" disabled={!c || pending} onClick={() => command("restart")}>
          <RotateCcw size={15} />
          <span>Restart</span>
        </button>
        <button type="button" className="soft-button" disabled={!c || pending || phase === "idle"} onClick={() => command("reset")}>
          Reset
        </button>
        <button type="button" className="soft-button" disabled={!c || pending || phase === "idle"} onClick={() => command("stop")}>
          <Square size={14} />
          <span>Stop</span>
        </button>
        <button type="button" className="soft-button" disabled={!c || pending || phase === "idle"} onClick={() => command({ add_time: 60_000 })}>
          +1 min
        </button>
        <button type="button" className="soft-button" disabled={!c || pending || phase === "idle"} onClick={() => command({ add_time: 300_000 })}>
          +5 min
        </button>
      </div>

      <div className="editor-options">
        <Toggle label="Repeat when finished" checked={draft.repeat} onChange={(v) => set("repeat", v)} />
        <Toggle label="Keep counting after zero" hint="Shows the time past zero until you dismiss it." checked={draft.overtime} onChange={(v) => set("overtime", v)} />
        <Toggle
          label="Show in the tray icon"
          hint={c?.shown ? "Choose another timer to show that one instead." : c ? undefined : "Starting a new timer shows it in the tray."}
          checked={c?.shown ?? false}
          disabled={!c || c.shown || pending}
          onChange={() => c && run({ action: "show", id: c.id })}
        />
      </div>

      <div className="editor-foot">
        {c && (
          <button type="button" className="quiet-button" data-action="delete" onClick={() => onDelete(c)}>
            <Trash2 size={15} />
            <span>Delete</span>
          </button>
        )}
        <button
          type="button"
          className="quiet-button"
          data-action="save-preset"
          disabled={!canPreset}
          title={presetFull ? `At most ${MAX_PRESETS} presets.` : presetExists ? "This preset exists." : undefined}
          onClick={() => duration !== null && onSavePreset({ name, duration_ms: duration })}
        >
          Save as preset
        </button>
        <button type="submit" className="soft-button editor-save" data-action="save" disabled={pending || !changed || problem !== ""}>
          {c ? "Save" : "Create"}
        </button>
      </div>
    </form>
  );
}

export function TimersView({ settings, onSettingsSaved, onStartRecorder, busy }: Props) {
  const [tab, setTab] = useState<Tab>("timers");
  const [status, setStatus] = useState<Status | null>(null);
  const [known, setKnown] = useState(false);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState("");
  const [deleting, setDeleting] = useState<CountdownView | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);

  const countdowns = status?.countdowns ?? [];
  const now = useNow(tab === "timers" && countdowns.some(counting));

  const load = useCallback(async () => {
    const next = await api.recorderStatus().catch(() => null);
    setStatus(next);
    setKnown(true);
  }, []);
  // About every second while something runs, otherwise every few seconds.
  useRefresh(load, pollInterval(countdowns));

  // The name field takes the focus when a new timer is started.
  useEffect(() => {
    if (creating) document.getElementById("timer-name")?.focus();
  }, [creating]);

  // Keep a valid selection: the first countdown, unless a new one is being made.
  useEffect(() => {
    if (!status || creating) return;
    setSelectedId((id) => (id !== null && countdowns.some((c) => c.id === id) ? id : (countdowns[0]?.id ?? null)));
  }, [status, creating]); // eslint-disable-line react-hooks/exhaustive-deps

  const act = useCallback(async (action: CountdownAction): Promise<Status | undefined> => {
    try {
      const next = await countdownApi.action(action);
      setStatus(next);
      setKnown(true);
      setError("");
      return next;
    } catch (e) {
      setError(errorText(e));
      load();
      return undefined;
    }
  }, [load]);

  const savePresets = async (presets: Preset[]) => {
    if (!settings) return;
    try {
      const stored = await api.saveSettings({ ...settings, countdown: { ...settings.countdown, presets } });
      onSettingsSaved(stored);
      setError("");
    } catch (e) {
      setError(errorText(e));
    }
  };

  const selected = !creating ? (countdowns.find((c) => c.id === selectedId) ?? null) : null;
  const presets = settings?.countdown.presets ?? [];

  // Repeating a preset starts the idle or finished countdown it made before, not another copy.
  const startPreset = async (p: Preset) => {
    const id = reusableFor(countdowns, p.name, p.duration_ms);
    if (id === null) {
      const s = await act({ action: "add", name: p.name, duration_ms: p.duration_ms, start: true });
      if (s) selectNewest(s);
      return;
    }
    if (!(await act({ action: "command", id, command: "restart" }))) return;
    await act({ action: "show", id });
    setCreating(false);
    setSelectedId(id);
  };
  const selectNewest = (s: Status) => {
    const list = s.countdowns ?? [];
    if (list.length === 0) return;
    setCreating(false);
    setSelectedId(Math.max(...list.map((c) => c.id)));
  };

  const confirmDelete = async () => {
    if (!deleting) return;
    setDeleteBusy(true);
    const s = await act({ action: "remove", id: deleting.id });
    setDeleteBusy(false);
    if (s) {
      setDeleting(null);
      if (deleting.id === selectedId) setSelectedId(null);
    }
  };

  let body: ReactNode;
  if (!known) {
    body = <div className="empty" aria-busy="true" />;
  } else if (!status) {
    body = (
      <div className="empty" data-state="recorder-stopped">
        <span className="empty-icon" aria-hidden="true">
          <Timer size={22} />
        </span>
        <h2>The recorder is not running</h2>
        <p>Countdowns run inside the recorder, so they keep going with this window closed. Start it to create and run timers.</p>
        <button type="button" className="primary-button" onClick={onStartRecorder} disabled={busy}>
          Start recording
        </button>
      </div>
    );
  } else {
    body = (
      <div className="view-scroll">
        <div className="timers-grid">
          <section className="panel timers-list" aria-label="Timers">
            <div className="panel-head">
              <h3>
                Timers
                {countdowns.length > 0 && <span className="count">{countdowns.length}</span>}
              </h3>
              <button
                type="button"
                className="soft-button small"
                data-action="new-timer"
                onClick={() => setCreating(true)}
              >
                <Plus size={14} />
                <span>New timer</span>
              </button>
            </div>

            {settings && (
              <div className="presets" role="group" aria-label="Quick start">
                <span className="presets-label">Quick start</span>
                {presets.length === 0 && <span className="panel-note">No presets. Save one from the editor.</span>}
                {presets.map((p) => (
                  <span key={`${p.name}|${p.duration_ms}`} className="preset" data-preset={p.name}>
                    <button type="button" className="preset-start" onClick={() => startPreset(p)} title={`Start ${p.name}, ${formatSpan(p.duration_ms)}`}>
                      <span className="preset-name">{p.name}</span>
                      <span className="chip-count">{formatSpan(p.duration_ms)}</span>
                    </button>
                    <button
                      type="button"
                      className="preset-delete"
                      aria-label={`Delete the preset ${p.name}`}
                      onClick={() => savePresets(presets.filter((x) => x !== p))}
                    >
                      <X size={12} aria-hidden="true" />
                    </button>
                  </span>
                ))}
              </div>
            )}

            {countdowns.length === 0 ? (
              <div className="panel-empty list-empty" data-state="no-countdowns">
                <strong>No timers yet</strong>
                <span>Start a preset above, or fill in the editor and press Create.</span>
              </div>
            ) : (
              <ul className="countdown-list" aria-label="Countdowns">
                {countdowns.map((c) => (
                  <Row
                    key={c.id}
                    countdown={c}
                    now={now}
                    selected={!creating && c.id === selectedId}
                    onSelect={() => {
                      setCreating(false);
                      setSelectedId(c.id);
                    }}
                    onPrimary={() => act({ action: "command", id: c.id, command: primaryCommand(c.phase).command })}
                    onDelete={() => setDeleting(c)}
                  />
                ))}
              </ul>
            )}
          </section>

          <section className="panel timers-editor" aria-label="Editor">
            <div className="panel-head">
              <h3>{selected ? "Edit timer" : "New timer"}</h3>
            </div>
            <Editor
              key={selected?.id ?? "new"}
              countdown={selected}
              now={now}
              presets={settings ? presets : null}
              onAct={act}
              onCreated={selectNewest}
              onDelete={setDeleting}
              onSavePreset={(p) => savePresets([...presets, p])}
            />
          </section>
        </div>
      </div>
    );
  }

  return (
    <div className="layout timers-layout" data-screen="timers">
      <main className="main glass">
        <header className="day-head">
          <div className="day-title">
            <h2>{tab === "timers" ? "Timers" : "Tray icon"}</h2>
            <p>
              <span>
                {tab === "timers"
                  ? "Countdowns run in the recorder, with this window closed."
                  : "How the tray icon looks while a countdown runs, and how it behaves."}
              </span>
            </p>
          </div>
          <nav className="segmented" aria-label="Timers sections">
            <button type="button" aria-pressed={tab === "timers"} data-tab="timers" onClick={() => setTab("timers")}>
              Timers
            </button>
            <button type="button" aria-pressed={tab === "tray"} data-tab="tray" onClick={() => setTab("tray")}>
              Tray icon
            </button>
          </nav>
        </header>

        {error && tab === "timers" && (
          <div className="banner banner-inset" role="alert">
            <span>{error}</span>
            <button type="button" className="quiet-button small" onClick={() => setError("")}>
              Dismiss
            </button>
          </div>
        )}

        {tab === "timers" && body}
        {settings ? (
          <TrayTab settings={settings} active={tab === "tray"} onSaved={onSettingsSaved} />
        ) : (
          tab === "tray" && <div className="empty" aria-busy="true" />
        )}
      </main>

      {deleting && (
        <ConfirmDialog
          title="Delete this timer?"
          confirmLabel="Delete"
          busy={deleteBusy}
          onConfirm={confirmDelete}
          onClose={() => setDeleting(null)}
        >
          <p>
            <strong>{deleting.name}</strong> is removed from the recorder and the tray. This cannot be undone.
          </p>
        </ConfirmDialog>
      )}
    </div>
  );
}
