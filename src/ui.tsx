// Small controls on top of theme-kit's, for the whole app.
import type { ButtonHTMLAttributes, ReactNode } from "react";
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

/** Escape for this dialog, and not for a list or a picker that is open over it. */
export const closesDialog = (e: KeyboardEvent) =>
  e.key === "Escape" && !e.defaultPrevented && !document.querySelector(":popover-open");
