import { ChevronRight, GripVertical, Pencil, Play, Target, Trash2 } from "lucide-react";
import { type FormEvent, type KeyboardEvent, type PointerEvent, useCallback, useEffect, useRef, useState } from "react";
import { onBackend } from "../../history/api";
import { type Project, timeApi } from "../../time/api";
import { formatLength } from "../../time/logic";
import { Dot, errorText, projectInfo, useRefresh } from "../../time/parts";
import { IconButton } from "../../ui";
import { type Todo, focusApi } from "../api";
import { doneTodos, move, openTodos } from "./logic";
import { TodoDialog } from "./TodoDialog";
import "./todos.css";

const REFRESH_MS = 15_000;

/** The to-do list: a section of the Focus view. `onStart` opens the start form filled from one. */
export function TodosPanel({ onStart }: { onStart: (todo: Todo) => void }) {
  const [todos, setTodos] = useState<Todo[] | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [title, setTitle] = useState("");
  const [showDone, setShowDone] = useState(false);
  const [editing, setEditing] = useState<Todo | null>(null);
  /** The dragged to-do and the gap it is over. */
  const [drag, setDrag] = useState<{ id: number; slot: number } | null>(null);
  const [said, setSaid] = useState("");
  const [error, setError] = useState("");
  const add = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  /** A control to focus once the list is drawn again. */
  const focusNext = useRef("");

  const load = useCallback(async () => {
    try {
      const [all, known] = await Promise.all([focusApi.todos(), timeApi.projects(true).catch(() => [])]);
      setTodos(all);
      setProjects(known);
    } catch (e) {
      setError(`The to-dos could not be read. ${errorText(e)}`);
    }
  }, []);
  useRefresh(load, REFRESH_MS);
  useEffect(() => onBackend("data-changed", load), [load]);
  useEffect(() => onBackend("history-changed", load), [load]);

  useEffect(() => {
    if (!focusNext.current) return;
    const target = document.querySelector<HTMLElement>(focusNext.current);
    if (target) {
      focusNext.current = "";
      target.focus();
    }
  }, [todos]);

  const open = openTodos(todos ?? []);
  const done = doneTodos(todos ?? []);
  const ids = open.map((t) => t.id);

  /** Run a change, then read everything again. */
  const run = async (action: () => Promise<unknown>) => {
    try {
      await action();
      setError("");
    } catch (e) {
      setError(errorText(e));
    }
    await load();
  };

  const create = async (e: FormEvent) => {
    e.preventDefault();
    const text = title.trim();
    if (!text) return;
    setTitle("");
    await run(async () => {
      try {
        await focusApi.addTodo({ title: text, note: "", project_id: null });
      } catch (problem) {
        setTitle(text);
        throw problem;
      }
    });
  };

  /** The row that takes over the focus when this one leaves its place. */
  const leave = (todo: Todo) => {
    const rows = todo.done_ts === null ? open : done;
    const at = rows.findIndex((t) => t.id === todo.id);
    const next = rows[at + 1] ?? rows[at - 1];
    if (next) focusNext.current = `[data-todo="${next.id}"] input[type="checkbox"]`;
    else add.current?.focus();
  };

  const tick = (todo: Todo) => {
    leave(todo);
    run(() => focusApi.updateTodo(todo.id, { done: todo.done_ts === null }));
  };

  const remove = (todo: Todo) => {
    leave(todo);
    run(() => focusApi.deleteTodo(todo.id));
  };

  const reorder = (id: number, slot: number) => {
    const result = move(ids, id, slot);
    if (!result) return;
    // Moving a row can take the focus from its handle.
    if (document.activeElement?.classList.contains("todo-handle")) focusNext.current = `[data-todo="${id}"] .todo-handle`;
    // Shown at once; the next read confirms it.
    setTodos((all) => all && all.map((t) => (result.ids.includes(t.id) ? { ...t, position: result.ids.indexOf(t.id) } : t)));
    setSaid(`Moved to position ${result.ids.indexOf(id) + 1} of ${result.ids.length}`);
    run(() => focusApi.updateTodo(id, { before: result.before }));
  };

  const onHandleKey = (e: KeyboardEvent, id: number) => {
    if (e.key === "Escape" && drag) {
      e.preventDefault();
      setDrag(null);
      return;
    }
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    const at = ids.indexOf(id);
    reorder(id, e.key === "ArrowUp" ? at - 1 : at + 2);
  };

  // Pointer events, because the window's own file drop swallows the browser's drag and drop.
  const onHandleMove = (e: PointerEvent) => {
    if (!drag) return;
    const rows = [...list.current!.children];
    const slot = rows.filter((row) => {
      const box = row.getBoundingClientRect();
      return box.top + box.height / 2 < e.clientY;
    }).length;
    rows[Math.min(slot, rows.length - 1)].scrollIntoView({ block: "nearest" });
    if (slot !== drag.slot) setDrag({ ...drag, slot });
  };

  const row = (todo: Todo, index: number) => {
    const isDone = todo.done_ts !== null;
    const project = todo.project_id === null ? null : projectInfo(projects, todo.project_id);
    const moving = drag && move(ids, drag.id, drag.slot);
    const drop = !moving || isDone ? undefined : index === drag.slot ? "before" : drag.slot === ids.length && index === ids.length - 1 ? "after" : undefined;
    return (
      <li key={todo.id} className="todo-row" data-todo={todo.id} data-done={isDone || undefined} data-drop={drop} data-dragged={drag?.id === todo.id || undefined}>
        {!isDone && (
          <button
            type="button"
            className="todo-handle"
            aria-label={`Move ${todo.title}`}
            title={drag ? undefined : "Drag to reorder, or press Up and Down"}
            onKeyDown={(e) => onHandleKey(e, todo.id)}
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              e.currentTarget.focus();
              e.currentTarget.setPointerCapture(e.pointerId);
              setDrag({ id: todo.id, slot: index });
            }}
            onPointerMove={onHandleMove}
            onPointerUp={() => {
              if (drag) reorder(drag.id, drag.slot);
              setDrag(null);
            }}
            onPointerCancel={() => setDrag(null)}
          >
            <GripVertical size={15} aria-hidden="true" />
          </button>
        )}
        <input type="checkbox" checked={isDone} aria-label={isDone ? `Reopen ${todo.title}` : `Mark ${todo.title} as done`} onChange={() => tick(todo)} />
        <div className="todo-text">
          <span className="todo-title">{todo.title}</span>
          {todo.note && <span className="todo-note truncate">{todo.note}</span>}
          {(project || todo.tracked_ms > 0) && (
            <span className="todo-meta">
              {project && (
                <span className="todo-project">
                  <Dot color={project.color} />
                  <span>{project.name}</span>
                </span>
              )}
              {todo.tracked_ms > 0 && <span>{formatLength(todo.tracked_ms)} tracked</span>}
            </span>
          )}
        </div>
        <div className="todo-actions">
          {!isDone && (
            <>
              <IconButton className="small" label={`Start a timer for ${todo.title}`} title="Start a timer" onClick={() => run(() => focusApi.startTodoTimer(todo.id))}>
                <Play size={15} />
              </IconButton>
              <IconButton className="small" label={`Start a session for ${todo.title}`} title="Start a focus session" onClick={() => onStart(todo)}>
                <Target size={15} />
              </IconButton>
            </>
          )}
          <IconButton className="small" label={`Edit ${todo.title}`} title="Edit" onClick={() => setEditing(todo)}>
            <Pencil size={15} />
          </IconButton>
          <IconButton className="small" label={`Delete ${todo.title}`} title="Delete" onClick={() => remove(todo)}>
            <Trash2 size={15} />
          </IconButton>
        </div>
      </li>
    );
  };

  return (
    <section className="panel focus-todos" aria-labelledby="todos-title">
      <div className="panel-head">
        <h3 id="todos-title">
          To-dos
          {open.length > 0 && <span className="count">{open.length}</span>}
        </h3>
      </div>
      <form className="todo-add" onSubmit={create}>
        <input
          ref={add}
          type="text"
          className="input"
          aria-label="Title of the new to-do"
          placeholder="Add a to-do, then press Enter"
          maxLength={200}
          value={title}
          onChange={(e) => setTitle(e.target.value)}
        />
        <button type="submit" className="btn" disabled={!title.trim()}>
          Add
        </button>
      </form>
      {error && (
        <p className="field-problem" role="alert">
          {error}
        </p>
      )}
      {!todos ? (
        !error && <div aria-busy="true" />
      ) : open.length === 0 ? (
        <p className="panel-empty">{done.length ? "Nothing open." : "No to-dos yet."}</p>
      ) : (
        <ul className="todo-list" ref={list} aria-label="Open to-dos">
          {open.map(row)}
        </ul>
      )}
      {done.length > 0 && (
        <>
          <button type="button" className="btn ghost small todo-fold" aria-expanded={showDone} onClick={() => setShowDone(!showDone)}>
            <ChevronRight size={15} />
            <span>Done</span>
            <span className="count">{done.length}</span>
          </button>
          {showDone && (
            <ul className="todo-list" aria-label="Done to-dos">
              {done.map(row)}
            </ul>
          )}
        </>
      )}
      <p className="sr-only" role="status">
        {said}
      </p>
      {editing && <TodoDialog todo={editing} projects={projects} onSaved={load} onClose={() => setEditing(null)} />}
    </section>
  );
}
