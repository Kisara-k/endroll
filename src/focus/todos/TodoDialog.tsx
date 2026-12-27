import { useState } from "react";
import type { Project } from "../../time/api";
import { Dialog, ProjectSelect, errorText } from "../../time/parts";
import { type Todo, type TodoPatch, focusApi } from "../api";

interface Props {
  todo: Todo;
  projects: Project[];
  onSaved: () => void;
  onClose: () => void;
}

/** Title, note and project of one to-do. */
export function TodoDialog({ todo, projects, onSaved, onClose }: Props) {
  const [title, setTitle] = useState(todo.title);
  const [note, setNote] = useState(todo.note);
  const [project, setProject] = useState(todo.project_id);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  const save = async () => {
    if (!title.trim()) return;
    const patch: TodoPatch = {};
    if (title.trim() !== todo.title) patch.title = title.trim();
    if (note.trim() !== todo.note) patch.note = note.trim();
    if (project !== todo.project_id) patch.project_id = project;
    setSaving(true);
    try {
      if (Object.keys(patch).length) await focusApi.updateTodo(todo.id, patch);
      onSaved();
      onClose();
    } catch (e) {
      setError(errorText(e));
      setSaving(false);
    }
  };

  return (
    <Dialog
      title="Edit to-do"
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
            <button type="submit" className="btn primary" disabled={saving || !title.trim()}>
              Save
            </button>
          </div>
        </>
      }
    >
      <label className="field" data-autofocus>
        <span>Title</span>
        <input type="text" className="input" maxLength={200} value={title} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <label className="field">
        <span>Note</span>
        <textarea className="input todo-note-field" rows={4} maxLength={4000} value={note} onChange={(e) => setNote(e.target.value)} />
      </label>
      <div className="field">
        <span>Project</span>
        <ProjectSelect projects={projects} value={project} onChange={setProject} label="Project" />
      </div>
    </Dialog>
  );
}
