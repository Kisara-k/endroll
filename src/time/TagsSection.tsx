// Tag management, in the sidebar of the Projects view: every tag with its entry count, and
// rename and delete. Tags are created by using them on entries.
import { Pencil, Trash2 } from "lucide-react";
import { type ReactNode, useCallback, useState } from "react";
import { IconButton } from "../ui";
import { type Tag, timeApi } from "./api";
import { ConfirmDialog, Dialog, errorText, useRefresh } from "./parts";
import { MAX_TAG_CHARS, checkTag } from "./tags";

const REFRESH_MS = 15_000;

function RenameDialog({ tag, onDone, onClose }: { tag: Tag; onDone: () => void; onClose: () => void }) {
  const [name, setName] = useState(tag.name);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  const save = async () => {
    const checked = checkTag(name);
    if (!checked.ok) {
      setError(checked.error);
      return;
    }
    if (checked.name === tag.name) {
      onClose();
      return;
    }
    setSaving(true);
    try {
      await timeApi.tagRename(tag.id, checked.name);
      onDone();
      onClose();
    } catch (e) {
      setError(errorText(e));
      setSaving(false);
    }
  };

  return (
    <Dialog
      title="Rename tag"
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
              Rename
            </button>
          </div>
        </>
      }
    >
      <label className="field">
        <span>Name</span>
        <input
          type="text"
          className="input"
          data-autofocus
          maxLength={MAX_TAG_CHARS + 10}
          value={name}
          onChange={(e) => {
            setName(e.target.value);
            setError("");
          }}
        />
      </label>
      <p className="form-note">Entries keep the tag under its new name. If another tag already has that name, the two are merged.</p>
    </Dialog>
  );
}

/**
 * The tag list for a sidebar and the dialogs it opens. The dialogs are returned apart because a
 * glass panel (backdrop filter) would hold them inside itself instead of over the window.
 */
export function useTagManagement(): { section: ReactNode; dialogs: ReactNode } {
  const [tags, setTags] = useState<Tag[] | null>(null);
  const [error, setError] = useState("");
  const [renaming, setRenaming] = useState<Tag | null>(null);
  const [deleting, setDeleting] = useState<Tag | null>(null);
  const [deleteError, setDeleteError] = useState("");

  const load = useCallback(async () => {
    try {
      setTags(await timeApi.tags());
      setError("");
    } catch (e) {
      setError(`The tags could not be read. ${errorText(e)}`);
    }
  }, []);
  useRefresh(load, REFRESH_MS);

  const remove = async (tag: Tag) => {
    try {
      await timeApi.tagDelete(tag.id);
      setDeleting(null);
      setDeleteError("");
      load();
    } catch (e) {
      // The question shows it, also for a tag deleted without one.
      setDeleting(tag);
      setDeleteError(errorText(e));
    }
  };

  const section = (
    <section className="side-section tags-section" aria-labelledby="tags-title">
      <h2 className="card-title" id="tags-title">
        Tags
        {tags && tags.length > 0 && <span className="count">{tags.length}</span>}
      </h2>
      {error ? (
        <p className="field-problem" role="alert">
          {error}{" "}
          <button type="button" className="btn ghost small" onClick={load}>
            Try again
          </button>
        </p>
      ) : tags && tags.length === 0 ? (
        <p className="side-hint">No tags yet. Add them to an entry in the Time view.</p>
      ) : (
        <ul className="tag-manage" aria-label="Tags">
          {(tags ?? []).map((t) => (
            <li key={t.id} className="tag-manage-row" data-tag-id={t.id}>
              <span className="tag-manage-name truncate" title={t.name}>
                {t.name}
              </span>
              <span className="tag-manage-count">{t.entries}</span>
              <IconButton className="small" label={`Rename tag ${t.name}`} data-action="rename-tag" onClick={() => setRenaming(t)}>
                <Pencil size={14} />
              </IconButton>
              <IconButton className="small" label={`Delete tag ${t.name}`} data-action="delete-tag" onClick={() => (t.entries > 1 ? setDeleting(t) : remove(t))}>
                <Trash2 size={14} />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
    </section>
  );

  const dialogs = (
    <>
      {renaming && <RenameDialog tag={renaming} onDone={load} onClose={() => setRenaming(null)} />}
      {deleting && (
        <ConfirmDialog
          title={`Delete the tag ${deleting.name}?`}
          confirmLabel="Delete tag"
          error={deleteError}
          onConfirm={() => remove(deleting)}
          onClose={() => {
            setDeleting(null);
            setDeleteError("");
          }}
        >
          <p>
            {deleting.entries === 0
              ? "No entry carries it."
              : deleting.entries === 1
                ? "It is removed from 1 entry."
                : `It is removed from ${deleting.entries} entries.`}
          </p>
          <p className="muted">The entries themselves stay.</p>
        </ConfirmDialog>
      )}
    </>
  );

  return { section, dialogs };
}
