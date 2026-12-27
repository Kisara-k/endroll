// Pieces the parts of the Focus view share: the live clock, text edited in place, the goal list and
// the fields a session and a planned session have.
import { Plus, X } from "lucide-react";
import { type KeyboardEvent, useEffect, useState } from "react";
import { ProjectSelect } from "../time/parts";
import type { Project } from "../time/api";
import { NumberField } from "../theme-kit/ui/NumberField";
import { ToggleBar } from "../theme-kit/ui/ToggleBar";
import { Choice, IconButton } from "../ui";
import type { BlockList, Todo } from "./api";
import { type Draft, LENGTHS, type LengthChoice, MAX_GOALS, MAX_LINE, listText, parseLength } from "./logic";

/** What the view's forms can choose from. `lists` and `todos` are null when they cannot be read. */
export interface Choices {
  projects: Project[];
  lists: BlockList[] | null;
  todos: Todo[] | null;
}

/** The current time, ticking while `active` and the window is visible. */
export function useNow(active: boolean): number {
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

/** Text changed where it stands: Enter or leaving the field saves, Escape takes the change back. */
export function InlineText(p: {
  value: string;
  onSave: (text: string) => void;
  label: string;
  placeholder?: string;
  className?: string;
  /** An empty text is not saved. */
  required?: boolean;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft === null) return;
    const text = draft.trim();
    setDraft(null);
    if (text !== p.value && (text || !p.required)) p.onSave(text);
  };
  return (
    <input
      type="text"
      className={`input focus-inline ${p.className ?? ""}`.trimEnd()}
      aria-label={p.label}
      placeholder={p.placeholder}
      maxLength={MAX_LINE}
      value={draft ?? p.value}
      title={draft === null && p.value.length > 40 ? p.value : undefined}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          commit();
        } else if (e.key === "Escape" && draft !== null) {
          e.preventDefault();
          e.stopPropagation();
          setDraft(null);
        }
      }}
    />
  );
}

export interface GoalRow {
  key: number;
  text: string;
  done: boolean;
}

interface GoalListProps {
  goals: GoalRow[];
  /** Missing where nothing can be ticked yet. */
  onDone?: (key: number, done: boolean) => void;
  onEdit: (key: number, text: string) => void;
  onRemove: (key: number) => void;
  onAdd: (text: string, todoId: number | null) => void;
  /** Open to-dos that can become goals. */
  todos: Todo[] | null;
  /** To-dos that are goals already. */
  taken: (number | null)[];
}

export function GoalList({ goals, onDone, onEdit, onRemove, onAdd, todos, taken }: GoalListProps) {
  const [text, setText] = useState("");
  const add = () => {
    if (!text.trim()) return;
    onAdd(text.trim(), null);
    setText("");
  };
  // Enter adds what is typed; in an empty field it goes to the form around, which starts.
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter" && text.trim()) {
      e.preventDefault();
      add();
    }
  };
  const open = (todos ?? []).filter((t) => t.done_ts === null && t.deleted_ts === null && !taken.includes(t.id));
  return (
    <div className="focus-goals">
      {goals.length > 0 && (
        <ul>
          {goals.map((g) => (
            <li key={g.key} className="focus-goal" data-done={g.done ? "true" : undefined}>
              {onDone && <input type="checkbox" checked={g.done} aria-label={`Done: ${g.text}`} onChange={(e) => onDone(g.key, e.target.checked)} />}
              <InlineText label="Goal" required value={g.text} onSave={(t) => onEdit(g.key, t)} />
              <IconButton className="small" label={`Remove goal ${g.text}`} onClick={() => onRemove(g.key)}>
                <X size={15} />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
      {goals.length < MAX_GOALS ? (
        <div className="focus-row">
          <input
            type="text"
            className="input focus-grow"
            aria-label="New goal"
            placeholder="Add a goal"
            maxLength={MAX_LINE}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={onKeyDown}
          />
          <IconButton label="Add goal" disabled={!text.trim()} onClick={add}>
            <Plus size={16} />
          </IconButton>
          {open.length > 0 && (
            <Choice
              aria-label="Add a to-do as a goal"
              value=""
              options={[{ value: "", label: "From to-dos" }, ...open.map((t) => ({ value: String(t.id), label: t.title }))]}
              onChange={(id) => {
                const todo = open.find((t) => String(t.id) === id);
                if (todo) onAdd(todo.title, todo.id);
              }}
            />
          )}
        </div>
      ) : (
        <p className="form-note">A session has at most {MAX_GOALS} goals.</p>
      )}
    </div>
  );
}

interface FieldsProps {
  draft: Draft;
  set: (patch: Partial<Draft>) => void;
}

const LENGTH_OPTIONS: { value: LengthChoice; label: string }[] = [
  ...LENGTHS.map((m) => ({ value: String(m) as LengthChoice, label: `${m} min` })),
  { value: "own", label: "Own" },
  { value: "open", label: "No end" },
];

/** Length, intention and project. */
export function MainFields({ draft, set, projects, autoFocus }: FieldsProps & { projects: Project[]; autoFocus?: boolean }) {
  return (
    <>
      <div className="field">
        <span>Length</span>
        <div className="focus-row">
          <ToggleBar
            aria-label="Length"
            value={draft.length}
            options={LENGTH_OPTIONS}
            onChange={(length) => set({ length })}
          />
          {draft.length === "own" && (
            <input
              type="text"
              className="input focus-own"
              aria-label="Own length"
              aria-invalid={draft.own !== "" && parseLength(draft.own) === null}
              placeholder="45 or 1:30"
              value={draft.own}
              autoFocus
              onChange={(e) => set({ own: e.target.value })}
            />
          )}
        </div>
        {draft.length === "own" && draft.own !== "" && parseLength(draft.own) === null && (
          <span className="field-problem" role="alert">
            Enter 1 minute to 10 hours, as minutes or h:mm.
          </span>
        )}
      </div>
      <label className="field">
        <span>Intention (optional)</span>
        <input
          type="text"
          className="input"
          data-autofocus={autoFocus ? true : undefined}
          autoFocus={autoFocus}
          maxLength={MAX_LINE}
          placeholder="What will you work on?"
          value={draft.intention}
          onChange={(e) => set({ intention: e.target.value })}
        />
      </label>
      <div className="field">
        <span>Project</span>
        <ProjectSelect projects={projects} value={draft.projectId} onChange={(projectId) => set({ projectId })} label="Project" />
      </div>
    </>
  );
}

/** Goals, list, breaks and check-ins. */
export function MoreFields({ draft, set, choices }: FieldsProps & { choices: Choices }) {
  const lists = choices.lists ?? [];
  const unknown = draft.listId !== null && !lists.some((l) => l.id === draft.listId);
  return (
    <>
      <div className="field">
        <span>Goals</span>
        <GoalList
          goals={draft.goals.map((g, i) => ({ key: i, text: g.text, done: false }))}
          todos={choices.todos}
          taken={draft.goals.map((g) => g.todo_id)}
          onAdd={(text, todo_id) => set({ goals: [...draft.goals, { text, todo_id }] })}
          onEdit={(i, text) => set({ goals: draft.goals.map((g, n) => (n === i ? { ...g, text } : g)) })}
          onRemove={(i) => set({ goals: draft.goals.filter((_, n) => n !== i) })}
        />
      </div>
      <div className="field">
        <span>List</span>
        <Choice
          aria-label="List"
          value={draft.listId === null ? "" : String(draft.listId)}
          options={[
            { value: "", label: "No list" },
            ...lists.map((l) => ({ value: String(l.id), label: listText(l) })),
            ...(unknown ? [{ value: String(draft.listId), label: "Saved list" }] : []),
          ]}
          onChange={(id) => set({ listId: id === "" ? null : Number(id) })}
        />
        {choices.lists === null && <span className="form-note">The lists could not be read.</span>}
      </div>
      <div className="focus-row">
        <label className="check">
          <input type="checkbox" checked={draft.breaks} onChange={(e) => set({ breaks: e.target.checked })} />
          Suggest breaks
        </label>
        {draft.breaks && (
          <span className="focus-row focus-sub">
            every
            <NumberField aria-label="Work before a break" unit="min" min={5} max={600} step={5} className="focus-number" value={draft.breakEvery} onChange={(breakEvery) => set({ breakEvery })} />
            for
            <NumberField aria-label="Length of a break" unit="min" min={1} max={120} className="focus-number" value={draft.breakFor} onChange={(breakFor) => set({ breakFor })} />
          </span>
        )}
      </div>
      <div className="focus-row">
        <label className="check">
          <input type="checkbox" checked={draft.checkins} onChange={(e) => set({ checkins: e.target.checked })} />
          Check in
        </label>
        {draft.checkins && (
          <span className="focus-row focus-sub">
            every
            <NumberField aria-label="Time between check-ins" unit="min" min={5} max={600} step={5} className="focus-number" value={draft.checkinEvery} onChange={(checkinEvery) => set({ checkinEvery })} />
          </span>
        )}
      </div>
    </>
  );
}
