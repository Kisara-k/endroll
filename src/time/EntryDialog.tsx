import { useState } from "react";
import { TimeField } from "../theme-kit/ui/TimeField";
import { type Entry, type EntryPatch, type Project, type Tag, USER, timeApi } from "./api";
import { timeInputValue, withTime } from "./logic";
import { Dialog, ProjectSelect, errorText } from "./parts";
import { TagInput } from "./TagInput";

export type EntryDraft =
  /** A new entry of the user on the day of `start`. */
  | { kind: "add"; start: number; end: number; projectId: number | null }
  | { kind: "edit"; entry: Entry };

interface Props {
  draft: EntryDraft;
  projects: Project[];
  allTags: Tag[];
  onSaved: () => void;
  onClose: () => void;
}

/** Add an entry for a past period, or change the times, project and description of one. */
export function EntryDialog({ draft, projects, allTags, onSaved, onClose }: Props) {
  const entry = draft.kind === "edit" ? draft.entry : null;
  const startTs = entry ? entry.start_ts : draft.kind === "add" ? draft.start : 0;
  const endTs = entry ? entry.end_ts : draft.kind === "add" ? draft.end : null;
  const [start, setStart] = useState(timeInputValue(startTs));
  const [end, setEnd] = useState(endTs === null ? "" : timeInputValue(endTs));
  const [project, setProject] = useState<number | null>(entry ? entry.project_id : draft.kind === "add" ? draft.projectId : null);
  const [description, setDescription] = useState(entry?.description ?? "");
  const [tags, setTags] = useState<string[]>(entry?.tags ?? []);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const running = entry !== null && entry.end_ts === null;

  const save = async () => {
    // Times keep the date they had; an untouched time keeps its seconds.
    const newStart = start === timeInputValue(startTs) ? startTs : withTime(startTs, start);
    const newEnd = running ? null : endTs !== null && end === timeInputValue(endTs) ? endTs : withTime(endTs ?? startTs, end);
    // A time that cannot be read stays in its field and never reaches `start` or `end`.
    const unread = document.querySelector('.dialog .time[aria-invalid="true"]') !== null;
    if (unread || newStart === null || (!running && newEnd === null)) {
      setError("Enter the start and the end as times.");
      return;
    }
    if (newEnd !== null && newEnd < newStart) {
      setError("The end is before the start.");
      return;
    }
    setSaving(true);
    setError("");
    try {
      if (entry) {
        const patch: EntryPatch = {};
        if (newStart !== entry.start_ts) patch.start_ts = newStart;
        if (newEnd !== null && newEnd !== entry.end_ts) patch.end_ts = newEnd;
        if (description.trim() !== entry.description) patch.description = description.trim();
        if (project !== entry.project_id) patch.project_id = project;
        if (tags.join("\n") !== entry.tags.join("\n")) patch.tags = tags;
        if (Object.keys(patch).length > 0) await timeApi.entryUpdate(entry.id, patch);
      } else {
        await timeApi.entryAdd(newStart, newEnd as number, project, description.trim(), tags);
      }
      onSaved();
      onClose();
    } catch (e) {
      setError(errorText(e));
      setSaving(false);
    }
  };

  return (
    <Dialog
      title={entry ? "Edit entry" : "Add entry"}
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
              {entry ? "Save" : "Add entry"}
            </button>
          </div>
        </>
      }
    >
      {entry && entry.owner !== USER && <p className="form-note">This is time {entry.owner} logged for its own work.</p>}
      <div className="form-row">
        <label className="field" data-autofocus>
          <span>Start</span>
          <TimeField value={start} onChange={setStart} />
        </label>
        {running ? (
          <p className="form-note">Still running. Stop the timer to give it an end.</p>
        ) : (
          <label className="field">
            <span>End</span>
            <TimeField value={end} onChange={setEnd} />
          </label>
        )}
      </div>
      <div className="field">
        <span>Project</span>
        <ProjectSelect projects={projects} value={project} onChange={setProject} label="Project" />
      </div>
      <label className="field">
        <span>Description</span>
        <input type="text" className="input" maxLength={500} value={description} onChange={(e) => setDescription(e.target.value)} />
      </label>
      <div className="field">
        <span>Tags</span>
        <TagInput tags={tags} all={allTags} onChange={setTags} label="Tags" />
      </div>
    </Dialog>
  );
}
