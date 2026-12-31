// Small controls on top of theme-kit's, for the whole app.
import { AlertTriangle } from "lucide-react";
import { type ButtonHTMLAttributes, type ReactNode, useSyncExternalStore } from "react";
import { Combobox, type ComboboxOption, Select } from "./theme-kit/ui/Combobox";

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  /** A shortcut, added to the tooltip. */
  hint?: string;
  children: ReactNode;
}

/** Icon-only button; its name is the accessible label and the tooltip. */
export function IconButton({ label, hint, children, className, ...rest }: IconButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={hint ? `${label} (${hint})` : label}
      className={`btn ghost icon ${className ?? ""}`.trimEnd()}
      {...rest}
    >
      {children}
    </button>
  );
}

interface ErrorNoticeProps {
  children: ReactNode;
  /** What the button does. */
  action?: string;
  onAction: () => void;
  /** With the page's own margin, where nothing around it has one. */
  inset?: boolean;
}

/** What went wrong, in the page until it is dismissed or tried again. */
export function ErrorNotice({ children, action = "Dismiss", onAction, inset }: ErrorNoticeProps) {
  return (
    <div className={inset ? "notice danger notice-inset" : "notice danger"} role="alert">
      <AlertTriangle aria-hidden="true" />
      <p>{children}</p>
      <button type="button" className="btn ghost small" onClick={onAction}>
        {action}
      </button>
    </div>
  );
}

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
}

export function Switch({ checked, onChange, label, disabled }: SwitchProps) {
  return (
    <input
      type="checkbox"
      role="switch"
      className="switch"
      aria-label={label}
      checked={checked}
      disabled={disabled}
      onChange={(e) => onChange(e.target.checked)}
    />
  );
}

const SCROLLS = 14;

/** A dropdown, with a search field once the list is long. */
export function Choice(p: {
  value: string;
  onChange: (value: string) => void;
  options: ComboboxOption[];
  id?: string;
  disabled?: boolean;
  "aria-label"?: string;
}) {
  return p.options.length > SCROLLS ? <Combobox {...p} /> : <Select {...p} />;
}

const onResize = (listener: () => void) => {
  window.addEventListener("resize", listener);
  return () => window.removeEventListener("resize", listener);
};

/** Screen pixels in one CSS pixel. It changes with the zoom, which also resizes the page. */
export const useDevicePixelRatio = () => useSyncExternalStore(onResize, () => window.devicePixelRatio);

/** Escape for this dialog, and not for a list or a picker that is open over it. Notifications are popovers too, but do not take Escape. */
export const closesDialog = (e: KeyboardEvent) =>
  e.key === "Escape" && !e.defaultPrevented && !document.querySelector(":popover-open:not(.toasts)");
