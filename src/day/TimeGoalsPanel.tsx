// Time goals and limits: the list with today's or this week's progress, and the editor.
import { Pencil, Plus, Trash2 } from "lucide-react";
import { useCallback, useState } from "react";
import { createPortal } from "react-dom";
import { hostName } from "../browser/logic";
import { type AppCandidate, type GoalProgress, type TimeGoal, focusApi } from "../focus/api";
import { NumberField } from "../theme-kit/ui/NumberField";
import { ToggleBar } from "../theme-kit/ui/ToggleBar";
import { type Project, timeApi } from "../time/api";
import { formatLength } from "../time/logic";
import { Dialog, ProjectSelect, errorText, projectInfo, useRefresh } from "../time/parts";
import { Choice, IconButton, Switch } from "../ui";
import { goalRule, goalShare, goalState, goalTimeProblem } from "./logic";
import "./day.css";

const REFRESH_MS = 15_000;
const HOUR = 3_600_000;
const MIN = 60_000;

/** One goal's bar and what it says. */
export function GoalMeter({ progress: p, when }: { progress: GoalProgress; when: string }) {
  return (
    <>
      <span className="bar-track goal-track" aria-hidden="true">
        <span className="bar-fill goal-fill" style={{ width: `${goalShare(p.used_ms, p.goal.ms)}%` }} />
      </span>
      <span className="goal-numbers">
        <span>
          {formatLength(p.used_ms)} {when}
        </span>
        <span>{goalState(p)}</span>
      </span>
    </>
  );
}

interface Data {
  goals: TimeGoal[];
  progress: GoalProgress[];
  projects: Project[];
  apps: AppCandidate[];
}

export function TimeGoalsPanel({ projectId }: { projectId?: number }) {
  const [data, setData] = useState<Data | null>(null);
  const [error, setError] = useState("");
  const [editing, setEditing] = useState<TimeGoal | "new" | null>(null);

  const load = useCallback(async () => {
    try {
      const [goals, progress, projects, apps] = await Promise.all([
        focusApi.timeGoals(),
        focusApi.goalProgress(),
        timeApi.projects(true),
        // Only names depend on it.
        focusApi.appCandidates().catch((): AppCandidate[] => []),
      ]);
      setData({ goals, progress, projects, apps });
      setError("");
    } catch (e) {
      setError(`The time goals could not be read. ${errorText(e)}`);
    }
  }, []);
  useRefresh(load, REFRESH_MS);

  const run = async (action: () => Promise<unknown>) => {
    try {
      await action();
      await load();
    } catch (e) {
      setError(errorText(e));
    }
  };

  const goals = (data?.goals ?? []).filter((g) => projectId === undefined || (g.field === "project" && g.value === String(projectId)));
  const nameOf = (g: TimeGoal) =>
    data?.progress.find((p) => p.goal.id === g.id)?.name ??
    (g.field === "project" ? projectInfo(data?.projects ?? [], Number(g.value)).name : (data?.apps.find((a) => a.exe === g.value)?.name ?? g.value));

  return (
    <section className="panel goals" aria-label="Time goals">
      <div className="panel-head">
        <h3>
          Time goals
          {goals.length > 0 && <span className="count">{goals.length}</span>}
        </h3>
        <button type="button" className="btn small" data-action="add-goal" disabled={!data} onClick={() => setEditing("new")}>
          <Plus size={14} />
          <span>Add goal</span>
        </button>
      </div>
      {error && (
        <p className="field-problem" role="alert">
          {error}{" "}
          <button type="button" className="btn ghost small" onClick={load}>
            Try again
          </button>
        </p>
      )}
      {!data ? (
        !error && <p className="panel-empty">Reading the time goals.</p>
      ) : goals.length === 0 ? (
        <p className="panel-empty">
          No time goals{projectId === undefined ? "" : " for this project"}. Set at least or at most an amount of time per day or week.
        </p>
      ) : (
        <ul className="goal-list">
          {goals.map((g) => {
            const name = nameOf(g);
            const progress = data.progress.find((p) => p.goal.id === g.id);
            const what = `${name}, ${goalRule(g)}`;
            return (
              <li key={g.id} className="goal-row" data-goal-id={g.id} data-enabled={g.enabled}>
                <div className="goal-head">
                  <div className="goal-title">
                    {projectId === undefined && (
                      <span className="goal-name" title={name}>
                        {name}
                      </span>
                    )}
                    <span className="goal-rule">{goalRule(g)}</span>
                    {g.block && <span className="badge">Kept away at the limit</span>}
                  </div>
                  <div className="goal-actions">
                    <Switch label={`Goal on: ${what}`} checked={g.enabled} onChange={(enabled) => run(() => focusApi.updateTimeGoal(g.id, { enabled }))} />
                    <IconButton className="small" label={`Edit ${what}`} onClick={() => setEditing(g)}>
                      <Pencil size={15} />
                    </IconButton>
                    {/* No question first: History and the Undo notice bring it back. */}
                    <IconButton className="small" label={`Delete ${what}`} onClick={() => run(() => focusApi.deleteTimeGoal(g.id))}>
                      <Trash2 size={15} />
                    </IconButton>
                  </div>
                </div>
                {progress ? (
                  <GoalMeter progress={progress} when={g.per === "day" ? "today" : "this week"} />
                ) : (
                  <span className="goal-numbers">{g.enabled ? "No progress yet" : "Turned off"}</span>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {editing &&
        data &&
        createPortal(
          <GoalEditor
            goal={editing === "new" ? null : editing}
            name={editing === "new" ? "" : nameOf(editing)}
            projectId={projectId}
            projects={data.projects}
            apps={data.apps}
            onSaved={load}
            onClose={() => setEditing(null)}
          />,
          document.body,
        )}
    </section>
  );
}

interface EditorProps {
  goal: TimeGoal | null;
  name: string;
  projectId?: number;
  projects: Project[];
  apps: AppCandidate[];
  onSaved: () => void;
  onClose: () => void;
}

const FIELDS = [
  { value: "project" as const, label: "Project" },
  { value: "app" as const, label: "Application" },
  { value: "site" as const, label: "Website" },
];
const DIRECTIONS = [
  { value: "at_least" as const, label: "At least" },
  { value: "at_most" as const, label: "At most" },
];
const PERIODS = [
  { value: "day" as const, label: "Per day" },
  { value: "week" as const, label: "Per week" },
];

/** What a goal is about stays as it was made; the backend changes only the rest. */
function GoalEditor({ goal, name, projectId, projects, apps, onSaved, onClose }: EditorProps) {
  const [field, setField] = useState<TimeGoal["field"]>(goal?.field ?? "project");
  const [project, setProject] = useState<number | null>(projectId ?? null);
  const [app, setApp] = useState("");
  const [site, setSite] = useState("");
  const [direction, setDirection] = useState<TimeGoal["direction"]>(goal?.direction ?? "at_least");
  const [hours, setHours] = useState(goal ? Math.floor(goal.ms / HOUR) : 1);
  const [minutes, setMinutes] = useState(goal ? Math.round((goal.ms % HOUR) / MIN) : 0);
  const [per, setPer] = useState<TimeGoal["per"]>(goal?.per ?? "day");
  const [block, setBlock] = useState(goal?.block ?? false);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const canBlock = direction === "at_most" && field !== "project";

  const save = async () => {
    const value = field === "project" ? (project === null ? "" : String(project)) : field === "app" ? app.trim().toLowerCase() : hostName(site);
    if (!goal && value === "") {
      setError(field === "project" ? "Pick a project." : field === "app" ? "Pick an application." : "Enter a website, for example youtube.com.");
      return;
    }
    const problem = goalTimeProblem(hours, minutes, per);
    if (problem) {
      setError(problem);
      return;
    }
    const rest = { direction, ms: hours * HOUR + minutes * MIN, per, block: canBlock && block };
    setSaving(true);
    try {
      if (goal) await focusApi.updateTimeGoal(goal.id, rest);
      else await focusApi.createTimeGoal({ ...rest, field, value });
      onSaved();
      onClose();
    } catch (e) {
      setError(errorText(e));
      setSaving(false);
    }
  };

  return (
    <Dialog
      title={goal ? "Edit time goal" : "Add time goal"}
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
            <button type="submit" className="btn primary" data-save disabled={saving}>
              {goal ? "Save" : "Add goal"}
            </button>
          </div>
        </>
      }
    >
      {goal ? (
        <p className="form-note">For {name}.</p>
      ) : (
        <>
          {projectId === undefined && (
            <div className="goal-choice">
              <ToggleBar
                aria-label="Time on a"
                value={field}
                options={FIELDS}
                onChange={(next) => {
                  setField(next);
                  setError("");
                }}
              />
            </div>
          )}
          {projectId !== undefined ? (
            <p className="form-note">For {projectInfo(projects, projectId).name}.</p>
          ) : field === "project" ? (
            <div className="field">
              <span>Project</span>
              <ProjectSelect projects={projects} value={project} onChange={setProject} label="Project" none="Pick a project" />
            </div>
          ) : field === "app" && apps.length > 0 ? (
            <div className="field">
              <span>Application</span>
              <Choice
                aria-label="Application"
                value={app}
                onChange={setApp}
                options={[{ value: "", label: "Pick an application" }, ...apps.map((a) => ({ value: a.exe, label: a.name }))]}
              />
            </div>
          ) : field === "app" ? (
            <label className="field">
              <span>Application</span>
              <input type="text" className="input" placeholder="Program file name, for example slack.exe" spellCheck={false} value={app} onChange={(e) => setApp(e.target.value)} />
            </label>
          ) : (
            <label className="field">
              <span>Website</span>
              <input type="text" className="input" placeholder="For example youtube.com" spellCheck={false} value={site} onChange={(e) => setSite(e.target.value)} />
            </label>
          )}
        </>
      )}
      <div className="goal-choice">
        <ToggleBar aria-label="Direction" value={direction} options={DIRECTIONS} onChange={setDirection} />
      </div>
      <div className="form-row">
        <div className="field" data-autofocus>
          <span>Time</span>
          <span className="inline-controls">
            <NumberField aria-label="Hours" value={hours} unit="h" min={0} max={168} onChange={setHours} style={{ width: "calc(92px * var(--ui-text-room))" }} />
            <NumberField aria-label="Minutes" value={minutes} unit="min" min={0} max={59} step={5} onChange={setMinutes} style={{ width: "calc(104px * var(--ui-text-room))" }} />
          </span>
        </div>
        <ToggleBar aria-label="Period" value={per} options={PERIODS} onChange={setPer} />
      </div>
      {canBlock && (
        <label className="switch-line">
          <Switch label="Keep it away when it is used up" checked={block} onChange={setBlock} />
          <span>
            <span>Keep it away when it is used up</span>
            <span className="muted">Until the {per} ends, you can allow it for a while as with a focus session.</span>
          </span>
        </label>
      )}
    </Dialog>
  );
}
