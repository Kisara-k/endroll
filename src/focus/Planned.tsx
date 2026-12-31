// Planned sessions: the list and the dialog that adds or changes one.
import { Pencil, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import { dateToDay } from "../format";
import { DateField } from "../theme-kit/ui/DateField";
import { TimeField } from "../theme-kit/ui/TimeField";
import { ToggleBar } from "../theme-kit/ui/ToggleBar";
import { ConfirmDialog, Dialog, errorText } from "../time/parts";
import { customRange } from "../time/logic";
import { IconButton, Switch } from "../ui";
import { type FocusAction, type PlannedSession, focusApi } from "./api";
import {
  type Draft,
  MAX_LINE,
  WEEKDAYS,
  dayInput,
  dayText,
  draftFrom,
  lengthText,
  minuteOf,
  minuteText,
  scheduleDays,
  scheduleName,
  sessionFrom,
  whenText,
} from "./logic";
import { type Choices, MainFields, MoreFields } from "./parts";

interface Props {
  planned: PlannedSession[];
  choices: Choices;
  /** Skipping needs the recorder; the rest is written by the viewer. */
  disabled: boolean;
  act: (change: FocusAction) => Promise<boolean>;
  run: (change: () => Promise<unknown>) => Promise<boolean>;
}

export function PlannedPanel({ planned, choices, disabled, act, run }: Props) {
  const [editing, setEditing] = useState<PlannedSession | "new" | null>(null);
  const [deleting, setDeleting] = useState<PlannedSession | null>(null);
  const today = dateToDay(new Date());

  return (
    <section className="panel" aria-labelledby="planned-title">
      <div className="panel-head">
        <h3 id="planned-title">Planned sessions</h3>
        <button type="button" className="btn small" onClick={() => setEditing("new")}>
          <Plus size={14} />
          <span>Plan a session</span>
        </button>
      </div>
      {planned.length === 0 ? (
        <p className="panel-empty">Nothing is planned. A planned session starts by itself at its time.</p>
      ) : (
        <ul className="focus-list-rows">
          {planned.map((p) => {
            const { schedule, next_ts, skipped_day } = p;
            const name = scheduleName(schedule);
            const skipDay = skipped_day ?? (next_ts !== null && dateToDay(new Date(next_ts)) === today ? today : null);
            return (
              <li key={schedule.id} className="focus-planned" data-off={schedule.enabled ? undefined : "true"}>
                <div className="focus-planned-text">
                  <span className="focus-name truncate" title={name}>
                    {name}
                  </span>
                  <span className="focus-facts">
                    <span>
                      {scheduleDays(schedule)} {minuteText(schedule.start_minute)}
                    </span>
                    <span>{lengthText(schedule.session.planned_ms)}</span>
                  </span>
                  <span className="focus-facts">
                    <span>{!schedule.enabled ? "Off" : next_ts === null ? "No next start" : `Next: ${whenText(next_ts)}`}</span>
                    {skipped_day !== null && <span className="focus-skipped">Skipped {dayText(skipped_day).replace(/^(Today|Tomorrow)$/, (w) => w.toLowerCase())}</span>}
                  </span>
                </div>
                <Switch
                  label={`${name} is on`}
                  checked={schedule.enabled}
                  onChange={(enabled) => run(() => focusApi.updateSchedule(schedule.id, { enabled }))}
                />
                <div className="focus-planned-actions">
                  {schedule.enabled && skipDay !== null && (
                    <button
                      type="button"
                      className="btn ghost small"
                      disabled={disabled}
                      onClick={() => act({ action: "skip", schedule_id: schedule.id, day: skipDay, undo: skipped_day !== null })}
                    >
                      {skipped_day !== null ? "Undo skip" : "Skip today"}
                    </button>
                  )}
                  <IconButton className="small" label={`Edit ${name}`} onClick={() => setEditing(p)}>
                    <Pencil size={15} />
                  </IconButton>
                  <IconButton className="small" label={`Delete ${name}`} onClick={() => setDeleting(p)}>
                    <Trash2 size={15} />
                  </IconButton>
                </div>
              </li>
            );
          })}
        </ul>
      )}
      {editing !== null && (
        <ScheduleDialog
          planned={editing === "new" ? null : editing}
          choices={choices}
          run={run}
          onClose={() => setEditing(null)}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title="Delete planned session"
          confirmLabel="Delete"
          onClose={() => setDeleting(null)}
          onConfirm={async () => {
            await run(() => focusApi.deleteSchedule(deleting.schedule.id));
            setDeleting(null);
          }}
        >
          <p>Delete {scheduleName(deleting.schedule)}? Past sessions stay.</p>
        </ConfirmDialog>
      )}
    </section>
  );
}

interface DialogProps {
  planned: PlannedSession | null;
  choices: Choices;
  run: Props["run"];
  onClose: () => void;
}

type When = "day" | "weekdays";
const WHEN: { value: When; label: string }[] = [
  { value: "weekdays", label: "Weekdays" },
  { value: "day", label: "One day" },
];

function ScheduleDialog({ planned, choices, run, onClose }: DialogProps) {
  const schedule = planned?.schedule ?? null;
  const [name, setName] = useState(schedule?.name ?? "");
  const [when, setWhen] = useState<When>(schedule && schedule.day !== null ? "day" : "weekdays");
  const [day, setDay] = useState(dayInput(schedule?.day ?? dateToDay(new Date(Date.now() + 86_400_000))));
  const [weekdays, setWeekdays] = useState(schedule?.weekdays ?? 31);
  const [time, setTime] = useState(minuteText(schedule?.start_minute ?? 9 * 60));
  const [draft, setDraft] = useState<Draft>(() => draftFrom(schedule?.session ?? null));
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const set = (patch: Partial<Draft>) => setDraft((d) => ({ ...d, ...patch }));

  const save = async () => {
    const start_minute = minuteOf(time);
    const session = sessionFrom(draft);
    const range = customRange(day, day);
    if (start_minute === null) return setError("Enter the start as a time.");
    if (!session) return setError("Enter a length of 1 minute to 10 hours.");
    if (when === "weekdays" && weekdays === 0) return setError("Choose at least one weekday.");
    if (when === "day" && !range) return setError("Choose a day.");
    // A schedule keeps its reference; the form does not show it.
    session.reference = schedule?.session.reference ?? null;
    const fields = {
      name: name.trim(),
      day: when === "day" && range ? dateToDay(new Date(range.from)) : null,
      weekdays: when === "weekdays" ? weekdays : null,
      start_minute,
      session,
    };
    setSaving(true);
    setError("");
    // A patch names the kind of day it sets; the other one is cleared by it.
    const patch = { name: fields.name, start_minute, session, ...(when === "day" ? { day: fields.day! } : { weekdays }) };
    let failed = "";
    const ok = await run(async () => {
      try {
        await (schedule ? focusApi.updateSchedule(schedule.id, patch) : focusApi.createSchedule(fields));
      } catch (e) {
        failed = errorText(e);
        throw e;
      }
    });
    if (ok) onClose();
    else {
      setError(failed);
      setSaving(false);
    }
  };

  return (
    <Dialog
      title={schedule ? "Edit planned session" : "Plan a session"}
      onClose={onClose}
      onSubmit={save}
      footer={
        <>
          {error && (
            <p className="field-problem" role="alert">
              {error}
            </p>
          )}
          <div className="dialog-foot-end">
            <button type="button" className="btn" onClick={onClose}>
              Cancel
            </button>
            <button type="submit" className="btn primary" disabled={saving}>
              {schedule ? "Save" : "Plan session"}
            </button>
          </div>
        </>
      }
    >
      <label className="field" data-autofocus>
        <span>Name (optional)</span>
        <input type="text" className="input" maxLength={MAX_LINE} value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <div className="field">
        <span>Repeats</span>
        <div className="focus-row">
          <ToggleBar aria-label="Repeats" value={when} options={WHEN} onChange={setWhen} />
        </div>
      </div>
      {when === "weekdays" ? (
        <div className="focus-days" role="group" aria-label="Weekdays">
          {WEEKDAYS.map((label, i) => (
            <button key={label} type="button" className="chip" aria-pressed={(weekdays & (1 << i)) !== 0} onClick={() => setWeekdays(weekdays ^ (1 << i))}>
              {label}
            </button>
          ))}
        </div>
      ) : (
        <div className="field">
          <span>Day</span>
          <DateField label="Day" value={day} onChange={setDay} />
        </div>
      )}
      <label className="field">
        <span>Start time</span>
        <TimeField value={time} onChange={setTime} aria-label="Start time" />
      </label>
      <MainFields draft={draft} set={set} projects={choices.projects} />
      <MoreFields draft={draft} set={set} choices={choices} />
    </Dialog>
  );
}
