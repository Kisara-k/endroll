// An undo that met a later edit of the same value: both values, and which one to keep.
import { Dialog } from "../time/parts";
import type { ConflictView, Keep } from "./api";
import { fieldName, fieldValue } from "./text";
import "./history.css";

interface Props {
  view: ConflictView;
  onKeep: (keep: Keep) => void;
  onClose: () => void;
}

export function ConflictDialog({ view, onKeep, onClose }: Props) {
  return (
    <Dialog
      title="This was changed again later"
      onClose={onClose}
      footer={
        <div className="dialog-foot-end history-choices">
          <button type="button" className="btn ghost small" onClick={onClose}>
            Decide later
          </button>
          <button type="button" className="btn small" onClick={() => onKeep("wanted")}>
            Use the earlier value
          </button>
          <button type="button" className="btn primary small" data-autofocus onClick={() => onKeep("current")}>
            Keep the current value
          </button>
        </div>
      }
    >
      <p>Undoing "{view.text}" would overwrite a later edit. Nothing has been changed there yet.</p>
      {view.fields.length > 0 ? (
        <table className="history-sides">
          <thead>
            <tr>
              <th scope="col">
                <span className="sr-only">Value</span>
              </th>
              <th scope="col">Current</th>
              <th scope="col">Earlier</th>
            </tr>
          </thead>
          <tbody>
            {view.fields.map((f) => (
              <tr key={f.name}>
                <th scope="row">{fieldName(f.name)}</th>
                <td>{fieldValue(f, f.current)}</td>
                <td>{fieldValue(f, f.wanted)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p className="muted">The item no longer exists, or was made again.</p>
      )}
    </Dialog>
  );
}
