// Pieces the Time, Reports and Projects views share: periodic refresh, dialogs, the project
// picker and horizontal bars.
import { X } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef } from "react";
import { Choice, IconButton, closesDialog } from "../ui";
import type { Project } from "./api";
import { NO_PROJECT_COLOR, barShare, formatLength } from "./logic";

export interface ViewProps {
  /** Show the Screenshots view at the day and time of `ts` (Unix milliseconds). */
  onShowScreenshots: (ts: number) => void;
}

/**
 * Run `load` now, every `intervalMs` while the window is visible, and when it becomes visible
 * again. Nothing runs while the window is hidden.
 */
export function useRefresh(load: () => void, intervalMs: number) {
  useEffect(() => {
    const tick = () => {
      if (document.visibilityState === "visible") load();
    };
    tick();
    const timer = window.setInterval(tick, intervalMs);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [load, intervalMs]);
}

/** What went wrong, as the backend worded it. */
export const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Name and color to show for a project id; time without a project has its own. */
export function projectInfo(projects: Project[], id: number | null): { name: string; color: string } {
  const project = id === null ? undefined : projects.find((p) => p.id === id);
  return project ? { name: project.name, color: project.color } : { name: "No project", color: NO_PROJECT_COLOR };
}

export function Dot({ color }: { color: string }) {
  return <span className="dot" style={{ background: color }} aria-hidden="true" />;
}

interface ProjectSelectProps {
  projects: Project[];
  value: number | null;
  onChange: (id: number | null) => void;
  label: string;
  disabled?: boolean;
  /** What stands for no project. */
  none?: string;
}

/** Project picker. Archived projects are offered only while they are the current value. */
export function ProjectSelect({ projects, value, onChange, label, disabled, none = "No project" }: ProjectSelectProps) {
  const info = projectInfo(projects, value);
  return (
    <span className="project-select">
      <Dot color={info.color} />
      <Choice
        aria-label={label}
        value={value === null ? "" : String(value)}
        disabled={disabled}
        onChange={(id) => onChange(id === "" ? null : Number(id))}
        options={[
          { value: "", label: none },
          ...projects.filter((p) => !p.archived || p.id === value).map((p) => ({ value: String(p.id), label: p.name })),
        ]}
      />
    </span>
  );
}

interface DialogProps {
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer: ReactNode;
  /** Submitting the form inside (Enter in a field) calls this. */
  onSubmit?: () => void;
}

/** A small modal dialog: focus moves in, Escape closes it, focus returns to the opener. */
export function Dialog({ title, onClose, children, footer, onSubmit }: DialogProps) {
  const panel = useRef<HTMLFormElement | null>(null);
  const titleId = useId();
  const close = useRef(onClose);
  close.current = onClose;

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    // On the control itself, or on the label around it.
    const first = panel.current?.querySelector<HTMLElement>(":is(input, button)[data-autofocus], [data-autofocus] input");
    (first ?? panel.current)?.focus();
    return () => opener?.focus?.();
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (closesDialog(e)) {
        e.stopPropagation();
        close.current();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <form
        className="dialog framed"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        ref={panel}
        tabIndex={-1}
        onSubmit={(e) => {
          e.preventDefault();
          onSubmit?.();
        }}
      >
        <header className="dialog-head">
          <h2 id={titleId}>{title}</h2>
          <IconButton label="Close" hint="Esc" onClick={onClose}>
            <X size={18} />
          </IconButton>
        </header>
        <div className="dialog-body dialog-form">{children}</div>
        <footer className="dialog-foot">{footer}</footer>
      </form>
    </div>
  );
}

interface ConfirmProps {
  title: string;
  children: ReactNode;
  confirmLabel: string;
  error?: string;
  busy?: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

/** Asks before something is deleted. Cancel has the focus when it opens. */
export function ConfirmDialog(p: ConfirmProps) {
  return (
    <Dialog
      title={p.title}
      onClose={p.onClose}
      footer={
        <>
          {p.error && (
            <p className="field-problem" role="alert">
              {p.error}
            </p>
          )}
          <div className="dialog-foot-end">
            <button type="button" className="btn" data-autofocus onClick={p.onClose}>
              Cancel
            </button>
            <button type="button" className="btn danger" data-confirm disabled={p.busy} onClick={p.onConfirm}>
              {p.confirmLabel}
            </button>
          </div>
        </>
      }
    >
      <div className="confirm-text">{p.children}</div>
    </Dialog>
  );
}

export interface Bar {
  key: string;
  label: string;
  /** Quieter text after the label, for example the application of a window. */
  detail?: string;
  ms: number;
  color: string;
}

interface BarsProps {
  bars: Bar[];
  /** Label and value above the bar instead of beside it, for narrow columns. */
  stacked?: boolean;
  /** What the bars are, for assistive technology. */
  label: string;
}

/** Horizontal bars, longest first as given, each with its duration at the end. */
export function Bars({ bars, stacked, label }: BarsProps) {
  const max = Math.max(0, ...bars.map((b) => b.ms));
  return (
    <ul className={stacked ? "bars bars-stacked" : "bars"} aria-label={label}>
      {bars.map((b) => (
        <li key={b.key} className="bar-row" data-key={b.key} data-ms={b.ms}>
          <span className="bar-label">
            <span className="bar-name truncate">{b.label}</span>
            {b.detail && <span className="bar-detail truncate">{b.detail}</span>}
          </span>
          <span className="bar-track" aria-hidden="true">
            <span className="bar-fill" style={{ width: `${barShare(b.ms, max)}%`, background: b.color }} />
          </span>
          <span className="bar-value">{formatLength(b.ms)}</span>
        </li>
      ))}
    </ul>
  );
}
