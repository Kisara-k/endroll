// Sample data for the interface in a plain browser. `?empty` in the address starts without to-dos.
import type { Todo, TodoPatch } from "../api";

const HOUR = 3_600_000;
let nextId = 1;

function make(title: string, project_id: number | null, tracked_ms = 0, note = "", done_ts: number | null = null): Todo {
  const id = nextId++;
  const now = Date.now();
  return {
    id,
    title,
    note,
    project_id,
    position: id,
    done_ts,
    deleted_ts: null,
    created_ts: now,
    updated_ts: now,
    change_no: id,
    reference: null,
    created_by: "you",
    tracked_ms,
  };
}

let todos: Todo[] = new URLSearchParams(location.search).has("empty")
  ? []
  : [
      make("Write the release notes", 1, 1.4 * HOUR, "Mention the new Focus view and the lists."),
      make("Answer the client about the contact form", 2),
      make("File the October invoices", 3, 0.25 * HOUR),
      make(
        "Compare the three SQLite full text search options and note which of them handles prefixes and umlauts without a custom tokenizer",
        4,
        5.6 * HOUR,
      ),
      make("Water the plants", null),
      make("Renew the certificate", 2, 0.5 * HOUR, "", Date.now() - HOUR),
      make("Update the screenshots", 1, 0, "", Date.now() - 26 * HOUR),
    ];

const copy = <T>(value: T): T => structuredClone(value);

function find(id: unknown): Todo {
  const todo = todos.find((t) => t.id === id);
  if (!todo) throw new Error("The to-do does not exist.");
  return todo;
}

export function mockTodos(command: string, args: Record<string, unknown> = {}): unknown {
  switch (command) {
    case "todos":
      return copy(todos);
    case "todo_add": {
      const { title, note, project_id } = args.todo as Pick<Todo, "title" | "note" | "project_id">;
      const todo = make(title, project_id, 0, note);
      todo.position = Math.max(0, ...todos.map((t) => t.position)) + 1;
      todos.push(todo);
      return copy(todo);
    }
    case "todo_update": {
      const todo = find(args.id);
      const { done, before, ...fields } = args.patch as TodoPatch;
      Object.assign(todo, fields, { updated_ts: Date.now() });
      if (done !== undefined) todo.done_ts = done ? Date.now() : null;
      if (before !== undefined) {
        const order = [...todos].sort((a, b) => a.position - b.position).filter((t) => t !== todo);
        const at = order.findIndex((t) => t.id === before);
        order.splice(at < 0 ? order.length : at, 0, todo);
        order.forEach((t, i) => (t.position = i + 1));
      }
      return copy(todo);
    }
    case "todo_delete":
      find(args.id);
      todos = todos.filter((t) => t.id !== args.id);
      return null;
    case "todo_timer_start":
      find(args.id);
      return null;
    default:
      throw new Error(`${command} has no sample data`);
  }
}
