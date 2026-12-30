// The window sizes the viewer offers.
import { Plus, Trash2 } from "lucide-react";
import type { Settings } from "../api";
import { IconButton } from "../ui";
import { CommitNumber, CommitText } from "./fields";
import { addSize, changeSize, removeSize } from "./logic";

interface Props {
  settings: Settings;
  onChange: (change: (now: Settings) => Partial<Settings>) => void;
}

export function SizesPanel({ settings, onChange }: Props) {
  const sizes = settings.window_sizes;
  return (
    <section className="panel" aria-labelledby="sizes-title">
      <div className="panel-head">
        <h3 id="sizes-title">My sizes</h3>
        <button type="button" className="btn ghost small" onClick={() => onChange((now) => ({ window_sizes: addSize(now.window_sizes) }))}>
          <Plus size={14} />
          <span>Add size</span>
        </button>
      </div>
      {sizes.length === 0 ? (
        <p className="panel-empty">No sizes. Add one, or choose Custom size at a window.</p>
      ) : (
        <ul className="size-list">
          {sizes.map((size, i) => {
            const name = size.name || "unnamed size";
            const set = (patch: Partial<typeof size>) => onChange((now) => ({ window_sizes: changeSize(now.window_sizes, i, patch) }));
            return (
              // Sizes have no id; the number of sizes in the key resets the fields after one is removed.
              <li key={`${sizes.length}-${i}`} className="size-row">
                <CommitText className="size-name" label={`Name of ${name}`} placeholder="Name" value={size.name} onCommit={(n) => set({ name: n })} />
                <span className="size-pixels">
                  <CommitNumber label={`Width of ${name}`} value={size.width} min={200} max={16000} onCommit={(width) => set({ width })} />
                  <span aria-hidden="true">x</span>
                  <CommitNumber label={`Height of ${name}`} value={size.height} min={200} max={16000} onCommit={(height) => set({ height })} />
                  <IconButton className="small" label={`Remove ${name}`} onClick={() => onChange((now) => ({ window_sizes: removeSize(now.window_sizes, i) }))}>
                    <Trash2 size={14} />
                  </IconButton>
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
