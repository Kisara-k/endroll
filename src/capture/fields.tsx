// Fields of the Windows page that save once typing is over.
import { useEffect, useRef, useState } from "react";
import { NumberField } from "../theme-kit/ui/NumberField";

const PAUSE = 700;

/** Saved on Enter or when the field is left; Escape takes the change back. */
export function CommitText(p: { value: string; onCommit: (text: string) => void; label: string; placeholder?: string; className?: string }) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft === null) return;
    setDraft(null);
    if (draft.trim() !== p.value) p.onCommit(draft.trim());
  };
  return (
    <input
      type="text"
      className={`input ${p.className ?? ""}`.trimEnd()}
      aria-label={p.label}
      placeholder={p.placeholder}
      spellCheck={false}
      value={draft ?? p.value}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit();
        else if (e.key === "Escape" && draft !== null) {
          e.preventDefault();
          e.stopPropagation();
          setDraft(null);
        }
      }}
    />
  );
}

/** A number field that hands its value on after a pause, not at every key or step. */
export function CommitNumber(p: {
  value: number;
  onCommit: (value: number) => void;
  label: string;
  unit?: string;
  min: number;
  max: number;
  step?: number;
}) {
  const [draft, setDraft] = useState<number | null>(null);
  const latest = useRef(p);
  latest.current = p;
  const pending = useRef<number | null>(null);
  const timer = useRef(0);
  const flush = () => {
    window.clearTimeout(timer.current);
    const value = pending.current;
    pending.current = null;
    if (value === null) return;
    if (value !== latest.current.value) latest.current.onCommit(value);
  };
  // What is still waiting is saved when the page is left.
  useEffect(() => flush, []);
  // The saved value has arrived, or another one has: show it.
  useEffect(() => {
    if (pending.current === null) setDraft(null);
  }, [p.value]);
  return (
    <span className="commit-number" onBlur={flush}>
      <NumberField
        aria-label={p.label}
        value={draft ?? p.value}
        unit={p.unit}
        min={p.min}
        max={p.max}
        step={p.step}
        onChange={(v) => {
          setDraft(v);
          pending.current = v;
          window.clearTimeout(timer.current);
          timer.current = window.setTimeout(flush, PAUSE);
        }}
      />
    </span>
  );
}
