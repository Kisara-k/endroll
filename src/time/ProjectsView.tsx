import { Archive, ArchiveRestore, Plus, Trash2 } from "lucide-react";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { ColorSwatch } from "../theme-kit/ui/ColorPicker";
import { Select } from "../theme-kit/ui/Combobox";
import { NumberField } from "../theme-kit/ui/NumberField";
import { TimeGoalsPanel } from "../day/TimeGoalsPanel";
import { hostName } from "../browser/logic";
import { IconButton, Switch } from "../ui";
import { type Project, type ProjectTime, type Rule, type RuleField, timeApi } from "./api";
import { PALETTE, formatLength, presetRange } from "./logic";
import { ConfirmDialog, Dot, type ViewProps, errorText, useRefresh } from "./parts";
import { useTagManagement } from "./TagsSection";

import "./time-extra.css";

const REFRESH_MS = 15_000;
const TOTAL_DAYS = 30;
const COLOR_NAMES = ["Blue", "Green", "Amber", "Red", "Violet", "Cyan", "Pink", "Lime", "Orange", "Gray"];

const FIELDS: { value: RuleField; label: string }[] = [
  { value: "app", label: "Application" },
  { value: "title", label: "Window title" },
  { value: "site", label: "Website" },
];
const PATTERN_HINTS: Record<RuleField, string> = {
  app: "Part of the application name",
  title: "Part of the window title",
  site: "Website, for example github.com",
};
/** What a rule stores: a website as its host name. */
const ruleText = (field: RuleField, text: string) => (field === "site" ? hostName(text) : text.trim());
/** A priority is saved once it has stood still for this long. */
const SAVE_MS = 500;

interface Data {
  projects: Project[];
  rules: Rule[];
  totals: ProjectTime[];
}

interface RuleRowProps {
  rule: Rule;
  onChange: (patch: Partial<Rule>) => void;
  onDelete: () => void;
}

function RuleRow({ rule, onChange, onDelete }: RuleRowProps) {
  const [pattern, setPattern] = useState(rule.pattern);
  const [priority, setPriority] = useState(rule.priority);
  const saving = useRef(0);
  useEffect(() => setPattern(rule.pattern), [rule.pattern]);
  useEffect(() => setPriority(rule.priority), [rule.priority]);

  const commit = () => {
    const text = ruleText(rule.field, pattern);
    if (text === "" || text === rule.pattern) setPattern(rule.pattern);
    else if (text !== rule.pattern) onChange({ pattern: text });
  };
  const changePriority = (next: number) => {
    setPriority(next);
    window.clearTimeout(saving.current);
    saving.current = window.setTimeout(() => onChange({ priority: next }), SAVE_MS);
  };

  return (
    <tr className="rule-row" data-rule-id={rule.id} data-enabled={rule.enabled ? "true" : "false"}>
      <td>
        <Select aria-label="What the rule looks at" value={rule.field} onChange={(field) => onChange({ field: field as RuleField })} options={FIELDS} />
      </td>
      <td className="rule-pattern">
        <input
          type="text"
          className="input"
          aria-label="Text to find"
          spellCheck={false}
          value={pattern}
          onChange={(e) => setPattern(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        />
      </td>
      <td>
        <NumberField aria-label="Priority" value={priority} onChange={changePriority} style={{ width: "calc(72px * var(--ui-text-room))" }} />
      </td>
      <td>
        <Switch label="Rule enabled" checked={rule.enabled} onChange={(enabled) => onChange({ enabled })} />
      </td>
      <td className="rule-actions">
        <IconButton className="small" label={`Delete the rule for ${rule.pattern}`} onClick={onDelete}>
          <Trash2 size={15} />
        </IconButton>
      </td>
    </tr>
  );
}

export function ProjectsView(_props: ViewProps) {
  const [data, setData] = useState<Data | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [error, setError] = useState("");
  const [newName, setNewName] = useState("");
  const [name, setName] = useState("");
  const [why, setWhy] = useState("");
  const [deleting, setDeleting] = useState(false);
  const [newRule, setNewRule] = useState<{ field: RuleField; pattern: string; priority: number }>({
    field: "app",
    pattern: "",
    priority: 0,
  });

  const load = useCallback(async () => {
    const to = presetRange("today").to;
    const from = to - TOTAL_DAYS * 24 * 3_600_000;
    try {
      const [projects, rules, totals] = await Promise.all([
        timeApi.projects(true),
        timeApi.rules(),
        timeApi.projectTotals(from, to),
      ]);
      setData({ projects, rules, totals });
      setSelectedId((id) => (id !== null && projects.some((p) => p.id === id) ? id : (projects[0]?.id ?? null)));
    } catch (e) {
      setError(`The projects could not be read. ${errorText(e)}`);
    }
  }, []);
  useRefresh(load, REFRESH_MS);

  const projects = data ? [...data.projects].sort((a, b) => Number(a.archived) - Number(b.archived) || a.name.localeCompare(b.name)) : [];
  const selected = projects.find((p) => p.id === selectedId) ?? null;
  const totalOf = (id: number) => data?.totals.find((t) => t.project_id === id);
  /** The user's own time; agents' time is never added to it. */
  const tracked = (id: number) => totalOf(id)?.user_ms ?? 0;
  const rules = (data?.rules ?? []).filter((r) => r.project_id === selectedId);

  useEffect(() => setName(selected?.name ?? ""), [selected?.id, selected?.name]);
  useEffect(() => setWhy(selected?.why ?? ""), [selected?.id, selected?.why]);

  const saveWhy = () => {
    if (selected && why.trim() !== selected.why) run(() => timeApi.projectUpdate(selected.id, { why: why.trim() }));
  };

  /** Run a change, then read everything again. */
  const run = async (action: () => Promise<unknown>) => {
    try {
      const result = await action();
      setError("");
      await load();
      return result;
    } catch (e) {
      setError(errorText(e));
      return undefined;
    }
  };

  const create = async (e: FormEvent) => {
    e.preventDefault();
    if (!newName.trim()) return;
    const made = (await run(() => timeApi.projectCreate(newName.trim()))) as Project | undefined;
    if (made) {
      setNewName("");
      setSelectedId(made.id);
    }
  };

  const rename = (e: FormEvent) => {
    e.preventDefault();
    if (selected && name.trim() && name.trim() !== selected.name) run(() => timeApi.projectUpdate(selected.id, { name: name.trim() }));
  };

  const addRule = (e: FormEvent) => {
    e.preventDefault();
    const pattern = ruleText(newRule.field, newRule.pattern);
    if (!selected || !pattern) return;
    run(() =>
      timeApi.ruleCreate({ project_id: selected.id, field: newRule.field, pattern, priority: newRule.priority, enabled: true }),
    ).then((made) => made && setNewRule((r) => ({ ...r, pattern: "" })));
  };

  const tagManagement = useTagManagement();
  const colors = selected && !PALETTE.includes(selected.color) ? [...PALETTE, selected.color] : PALETTE;

  return (
    <div className="layout" data-screen="projects">
      <aside className="sidebar card flush">
        <section className="side-section days-section">
          <h2 className="card-title">
            Projects
            {projects.length > 0 && <span className="count">{projects.length}</span>}
          </h2>
          <form className="new-project" onSubmit={create}>
            <input
              type="text"
              className="input"
              aria-label="Name of the new project"
              placeholder="New project"
              maxLength={100}
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
            />
            <button type="submit" className="btn small" data-action="create-project" disabled={!newName.trim()}>
              <Plus size={14} />
              <span>Add</span>
            </button>
          </form>
          <nav className="days" aria-label="Projects">
            {data && projects.length === 0 && <p className="side-hint">No projects yet.</p>}
            <ul className="project-list">
              {projects.map((p) => (
                <li key={p.id}>
                  <button
                    type="button"
                    className="day project-item"
                    data-project-id={p.id}
                    data-archived={p.archived ? "true" : undefined}
                    aria-current={p.id === selectedId ? "true" : undefined}
                    onClick={() => setSelectedId(p.id)}
                  >
                    <Dot color={p.color} />
                    <span className="day-name">{p.name}</span>
                    {p.is_break && <span className="badge">Break</span>}
                    {p.archived && <span className="badge">Archived</span>}
                    <span className="day-count">{tracked(p.id) > 0 ? formatLength(tracked(p.id)) : ""}</span>
                  </button>
                </li>
              ))}
            </ul>
          </nav>
          <p className="side-hint">Times are your own entries of the last {TOTAL_DAYS} days.</p>
        </section>
        {tagManagement.section}
      </aside>

      <main className="main card flush">
        {error && (
          <div className="banner banner-inset" role="alert">
            <span>{error}</span>
            <button type="button" className="btn ghost small" onClick={() => setError("")}>
              Dismiss
            </button>
          </div>
        )}
        {!data ? (
          !error && <div className="empty" aria-busy="true" />
        ) : !selected ? (
          <div className="empty">
            <h2>No projects yet</h2>
            <p>Name a project in the list to track time against it. Rules can then assign activity to it.</p>
          </div>
        ) : (
          <>
            <header className="day-head">
              <div className="day-title project-title">
                <h2>
                  <Dot color={selected.color} />
                  <span>{selected.name}</span>
                </h2>
                <p>
                  <span>
                    {tracked(selected.id) > 0
                      ? `${formatLength(tracked(selected.id))} tracked in the last ${TOTAL_DAYS} days`
                      : `Nothing tracked in the last ${TOTAL_DAYS} days`}
                  </span>
                  {(totalOf(selected.id)?.agent_ms ?? 0) > 0 && (
                    <span>Agents: {formatLength(totalOf(selected.id)!.agent_ms)}</span>
                  )}
                  {selected.archived && <span>Archived: hidden from the project pickers</span>}
                </p>
                {selected.why && <p className="project-why">{selected.why}</p>}
              </div>
              <div className="day-nav">
                <button
                  type="button"
                  className="btn small"
                  data-action="archive-project"
                  onClick={() => run(() => timeApi.projectUpdate(selected.id, { archived: !selected.archived }))}
                >
                  {selected.archived ? <ArchiveRestore size={14} /> : <Archive size={14} />}
                  <span>{selected.archived ? "Unarchive" : "Archive"}</span>
                </button>
                <button type="button" className="btn ghost small" data-action="delete-project" onClick={() => setDeleting(true)}>
                  <Trash2 size={14} />
                  <span>Delete</span>
                </button>
              </div>
            </header>

            <div className="view-scroll">
              <section className="panel" aria-label="About the project">
                <form className="project-form" onSubmit={rename}>
                  <label className="field project-name">
                    <span>Name</span>
                    <input type="text" className="input" maxLength={100} value={name} onChange={(e) => setName(e.target.value)} />
                  </label>
                  <button type="submit" className="btn" disabled={!name.trim() || name.trim() === selected.name}>
                    Rename
                  </button>
                </form>
                <div className="field">
                  <span id="color-label">Color</span>
                  <div className="swatches" role="group" aria-labelledby="color-label">
                    {colors.map((c, i) => (
                      <ColorSwatch
                        key={c}
                        label={COLOR_NAMES[i] ?? "Current color"}
                        color={c}
                        selected={selected.color === c}
                        onSelect={() => run(() => timeApi.projectUpdate(selected.id, { color: c }))}
                      />
                    ))}
                  </div>
                </div>
                <label className="field project-reason">
                  <span>Why it matters</span>
                  <input
                    type="text"
                    className="input"
                    maxLength={200}
                    placeholder="One line, for yourself"
                    value={why}
                    onChange={(e) => setWhy(e.target.value)}
                    onBlur={saveWhy}
                    onKeyDown={(e) => e.key === "Enter" && saveWhy()}
                  />
                </label>
                <label className="switch-line">
                  <Switch
                    label="Counts as a break"
                    checked={selected.is_break}
                    onChange={(is_break) => run(() => timeApi.projectUpdate(selected.id, { is_break }))}
                  />
                  <span>
                    <span>Counts as a break</span>
                    <span className="muted">Its activity is shown apart from work in reports and sessions.</span>
                  </span>
                </label>
              </section>

              <TimeGoalsPanel key={selected.id} projectId={selected.id} />

              <section className="panel" aria-labelledby="rules-title">
                <div className="panel-head">
                  <h3 id="rules-title">
                    Rules
                    {rules.length > 0 && <span className="count">{rules.length}</span>}
                  </h3>
                </div>
                <p className="panel-note">
                  A rule gives activity to this project when its text appears in the application name or in the window title,
                  ignoring case, or when the website in front is the one it names or one of its subdomains. Across all projects the enabled rule with the lowest priority number that matches decides.
                </p>
                <table className="rule-table">
                  <thead>
                    <tr>
                      <th scope="col">Looks at</th>
                      <th scope="col">Text to find</th>
                      <th scope="col">Priority</th>
                      <th scope="col">Enabled</th>
                      <th scope="col">
                        <span className="sr-only">Actions</span>
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {rules.map((r) => (
                      <RuleRow
                        key={r.id}
                        rule={r}
                        onChange={(patch) => run(() => timeApi.ruleUpdate(r.id, patch))}
                        onDelete={() => run(() => timeApi.ruleDelete(r.id))}
                      />
                    ))}
                    {rules.length === 0 && (
                      <tr>
                        <td colSpan={5} className="panel-empty">
                          No rules. Activity reaches this project only through entries.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
                <form className="rule-new" onSubmit={addRule} aria-label="New rule">
                  <Select aria-label="What the new rule looks at" value={newRule.field} onChange={(field) => setNewRule({ ...newRule, field: field as RuleField })} options={FIELDS} />
                  <input
                    type="text"
                    className="input rule-new-pattern"
                    aria-label="Text the new rule finds"
                    placeholder={PATTERN_HINTS[newRule.field]}
                    spellCheck={false}
                    value={newRule.pattern}
                    onChange={(e) => setNewRule({ ...newRule, pattern: e.target.value })}
                  />
                  <label className="inline-controls">
                    <span className="unit">Priority</span>
                    <NumberField value={newRule.priority} onChange={(priority) => setNewRule({ ...newRule, priority })} style={{ width: "calc(72px * var(--ui-text-room))" }} />
                  </label>
                  <button type="submit" className="btn" data-action="add-rule" disabled={!ruleText(newRule.field, newRule.pattern)}>
                    <Plus size={14} />
                    <span>Add rule</span>
                  </button>
                </form>
              </section>
            </div>
          </>
        )}
      </main>

      {tagManagement.dialogs}
      {deleting && selected && (
        <ConfirmDialog
          title={`Delete ${selected.name}?`}
          confirmLabel="Delete project"
          onClose={() => setDeleting(false)}
          onConfirm={async () => {
            setDeleting(false);
            await run(() => timeApi.projectDelete(selected.id));
          }}
        >
          <p>Its entries are kept. They stay in the record without a project.</p>
          <p className="muted">
            {rules.length === 0
              ? "The project has no rules."
              : rules.length === 1
                ? "Its rule is deleted with it."
                : `Its ${rules.length} rules are deleted with it.`}{" "}
            To keep everything and only hide the project, archive it instead.
          </p>
        </ConfirmDialog>
      )}
    </div>
  );
}
