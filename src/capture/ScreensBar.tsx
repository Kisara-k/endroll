// The switch between the two parts of the Screenshots view and, in the archive, what can be done
// with the chosen screenshots or with all that are shown.
import { Bookmark, BookmarkMinus, Download, X } from "lucide-react";
import type { ReactNode } from "react";
import { formatCount } from "../format";
import { ToggleBar } from "../theme-kit/ui/ToggleBar";
import "./capture.css";

export type Part = "archive" | "windows";
export type Format = "png" | "webp";

const PARTS: { value: Part; label: string }[] = [
  { value: "archive", label: "Archive" },
  { value: "windows", label: "Windows" },
];
const FORMATS: { value: Format; label: string; title: string }[] = [
  { value: "webp", label: "WebP original", title: "WebP original: the files as they are stored" },
  { value: "png", label: "PNG copy", title: "PNG copy: for programs that cannot open WebP. Larger files, not a better picture" },
];

export function ScreensBar({ part, onPart, children }: { part: Part; onPart: (part: Part) => void; children?: ReactNode }) {
  return (
    <div className="screens-bar">
      <ToggleBar aria-label="Screenshots sections" value={part} onChange={onPart} options={PARTS} />
      {children}
    </div>
  );
}

interface ActionsProps {
  selected: number;
  /** Chosen ones that the filters hide. */
  hidden: number;
  shown: number;
  /** Keep when true, otherwise no longer keep. */
  keep: boolean;
  format: Format;
  exporting: boolean;
  onFormat: (format: Format) => void;
  onKeep: () => void;
  onExport: () => void;
  onClear: () => void;
}

export function ArchiveActions(p: ActionsProps) {
  return (
    <div className="screens-actions" role="group" aria-label={p.selected > 0 ? "Chosen screenshots" : "Export"}>
      {p.selected > 0 && (
        <>
          <span className="screens-count" role="status">
            {formatCount(p.selected)} selected
            {p.hidden > 0 && <small>{formatCount(p.hidden)} not shown</small>}
          </span>
          <button type="button" className="btn" onClick={p.onKeep}>
            {p.keep ? <Bookmark size={14} /> : <BookmarkMinus size={14} />}
            <span>{p.keep ? "Keep" : "No longer keep"}</span>
          </button>
        </>
      )}
      <ToggleBar aria-label="Export format" value={p.format} onChange={p.onFormat} options={FORMATS} />
      <button
        type="button"
        className={p.selected > 0 ? "btn primary" : "btn"}
        disabled={p.exporting || (p.selected === 0 && p.shown === 0)}
        onClick={p.onExport}
      >
        <Download size={14} />
        <span>{p.exporting ? "Exporting" : p.selected > 0 ? "Export" : "Export shown"}</span>
      </button>
      {p.selected > 0 && (
        <button type="button" className="btn ghost" onClick={p.onClear} title="Clear the selection (Esc)">
          <X size={14} />
          <span>Clear</span>
        </button>
      )}
    </div>
  );
}
