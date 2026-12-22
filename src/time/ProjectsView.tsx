import { Archive, ArchiveRestore, Plus, Trash2 } from "lucide-react";
import { type FormEvent, type KeyboardEvent, useCallback, useEffect, useState } from "react";
import { IconButton, Switch } from "../ui";
import { type Project, type ProjectTime, type Rule, type RuleField, timeApi } from "./api";
import { PALETTE, formatLength, presetRange } from "./logic";
import { ConfirmDialog, Dot, type ViewProps, errorText, useRefresh } from "./parts";
import { useTagManagement } from "./TagsSection";

const REFRESH_MS = 15_000;
const TOTAL_DAYS = 30;
const COLOR_NAMES = ["Blue", "Green", "Amber", "Red", "Violet", "Cyan", "Pink", "Lime", "Orange", "Gray"];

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
  const [priority, setPriority] = useState(String(rule.priority));
  useEffect(() => setPattern(rule.pattern), [rule.pattern]);
  useEffect(() => setPriority(String(rule.priority)), [rule.priority]);

  const commit = () => {
    const text = pattern.trim();
    if (text === "") setPattern(rule.pattern);
    else if (text !== rule.pattern) onChange({ pattern: text });
    const n = Number(priority);
    if (priority.trim() === "" || !Number.isInteger(n)) setPriority(String(rule.priority));
    else if (n !== rule.priority) onChange({ priority: n });
  };
  const onEnter = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") e.currentTarget.blur();
  };

  return (
    <tr className="rule-row" data-rule-id={rule.id} data-enabled={rule.enabled ? "true" : "false"}>
      <td>
        <select aria-label="What the rule looks at" value={rule.field} onChange={(e) => onChange({ field: e.target.value as RuleField })}>
          <option value="app">Application</option>
          <option value="title">Window title</option>
        </select>
      </td>
      <td className="rule-pattern">
        <input
          type="text"
          aria-label="Text to find"
          spellCheck={false}
          value={pattern}
          onChange={(e) => setPattern(e.target.value)}
          onBlur={commit}
          onKeyDown={onEnter}
        />
      </td>
      <td>
        <input
          type="number"
          aria-label="Priority"
          className="rule-priority"
          step={1}
          value={priority}
          onChange={(e) => setPriority(e.target.value)}
          onBlur={commit}
          onKeyDown={onEnter}
        />
      </td>
      <td>
        <Switch label="Rule enabled" checked={rule.enabled} onChange={(enabled) => onChange({ enabled })} />
      </td>
      <td className="rule-actions">
        <IconButton label={`Delete the rule for ${rule.pattern}`} onClick={onDelete}>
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
  const [deleting, setDeleting] = useState(false);
  const [newRule, setNewRule] = useState<{ field: RuleField; pattern: string; priority: string }>({
    field: "app",
    pattern: "",
    priority: "0",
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
    if (!selected || !newRule.pattern.trim()) return;
    const priority = Number.isInteger(Number(newRule.priority)) ? Number(newRule.priority) : 0;
    run(() =>
      timeApi.ruleCreate({ project_id: selected.id, field: newRule.field, pattern: newRule.pattern.trim(), priority, enabled: true }),
    ).then((made) => made && setNewRule((r) => ({ ...r, pattern: "" })));
  };

  const tagManagement = useTagManagement();
  const colors = selected && !PALETTE.includes(selected.color) ? [...PALETTE, selected.color] : PALETTE;

  return (
    <div className="layout" data-screen="projects">
      <aside className="sidebar glass">
        <section className="side-section days-section">
          <h2 className="section-title">
            Projects
            {projects.length > 0 && <span className="count">{projects.length}</span>}
          </h2>
          <form className="new-project" onSubmit={create}>
            <input
              type="text"
              aria-label="Name of the new project"
              placeholder="New project"
              maxLength={100}
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
            />
            <button type="submit" className="soft-button small" data-action="create-project" disabled={!newName.trim()}>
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
                    {p.archived && <span className="chip chip-quiet">Archived</span>}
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

      <main className="main glass">
        {error && (
          <div className="banner banner-inset" role="alert">
            <span>{error}</span>
            <button type="button" className="quiet-button small" onClick={() => setError("")}>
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
              </div>
              <div className="day-nav">
                <button
                  type="button"
                  className="soft-button small"
                  data-action="archive-project"
                  onClick={() => run(() => timeApi.projectUpdate(selected.id, { archived: !selected.archived }))}
                >
                  {selected.archived ? <ArchiveRestore size={14} /> : <Archive size={14} />}
                  <span>{selected.archived ? "Unarchive" : "Archive"}</span>
                </button>
                <button type="button" className="quiet-button small" data-action="delete-project" onClick={() => setDeleting(true)}>
                  <Trash2 size={14} />
                  <span>Delete</span>
                </button>
              </div>
            </header>

            <div className="view-scroll">
              <section className="panel" aria-label="Name and color">
                <form className="project-form" onSubmit={rename}>
                  <label className="field project-name">
                    <span>Name</span>
                    <input type="text" maxLength={100} value={name} onChange={(e) => setName(e.target.value)} />
                  </label>
                  <button type="submit" className="soft-button" disabled={!name.trim() || name.trim() === selected.name}>
                    Rename
                  </button>
                </form>
                <div className="field">
                  <span id="color-label">Color</span>
                  <div className="swatches" role="radiogroup" aria-labelledby="color-label">
                    {colors.map((c, i) => (
                      <label key={c} className="swatch">
                        <input
                          type="radio"
                          name="project-color"
                          className="sr-only"
                          aria-label={COLOR_NAMES[i] ?? "Current color"}
                          value={c}
                          checked={selected.color === c}
                          onChange={() => run(() => timeApi.projectUpdate(selected.id, { color: c }))}
                        />
                        <span style={{ background: c }} />
                      </label>
                    ))}
                  </div>
                </div>
              </section>

              <section className="panel" aria-labelledby="rules-title">
                <div className="panel-head">
                  <h3 id="rules-title">
                    Rules
                    {rules.length > 0 && <span className="count">{rules.length}</span>}
                  </h3>
                </div>
                <p className="panel-note">
                  A rule gives activity to this project when its text appears in the application name or in the window title,
                  ignoring case. Across all projects the enabled rule with the lowest priority number that matches decides.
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
                  <select aria-label="What the new rule looks at" value={newRule.field} onChange={(e) => setNewRule({ ...newRule, field: e.target.value as RuleField })}>
                    <option value="app">Application</option>
                    <option value="title">Window title</option>
                  </select>
                  <input
                    type="text"
                    className="rule-new-pattern"
                    aria-label="Text the new rule finds"
                    placeholder={newRule.field === "app" ? "Part of the application name" : "Part of the window title"}
                    spellCheck={false}
                    value={newRule.pattern}
                    onChange={(e) => setNewRule({ ...newRule, pattern: e.target.value })}
                  />
                  <label className="number-field">
                    <span className="unit">Priority</span>
                    <input
                      type="number"
                      className="rule-priority"
                      step={1}
                      value={newRule.priority}
                      onChange={(e) => setNewRule({ ...newRule, priority: e.target.value })}
                    />
                  </label>
                  <button type="submit" className="soft-button" data-action="add-rule" disabled={!newRule.pattern.trim()}>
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
