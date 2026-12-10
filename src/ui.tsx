// Small shared controls: tooltip, icon button, switch.
import {
  type ButtonHTMLAttributes,
  type ReactElement,
  type ReactNode,
  cloneElement,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

interface TooltipProps {
  label: ReactNode;
  children: ReactElement<Record<string, unknown>>;
}

/** One tooltip for every control: opens on hover or keyboard focus, anchored to the control. */
export function Tooltip({ label, children }: TooltipProps) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const anchor = useRef<HTMLElement | null>(null);
  const tip = useRef<HTMLDivElement | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const id = useId();

  const show = useCallback((delay: number) => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setOpen(true), delay);
  }, []);
  const hide = useCallback(() => {
    window.clearTimeout(timer.current);
    setOpen(false);
    setPos(null);
  }, []);

  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && hide();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, hide]);

  useLayoutEffect(() => {
    if (!open || !anchor.current || !tip.current) return;
    const a = anchor.current.getBoundingClientRect();
    const t = tip.current.getBoundingClientRect();
    const gap = 6;
    let top = a.bottom + gap;
    if (top + t.height > window.innerHeight - 4) top = a.top - t.height - gap;
    const left = Math.min(
      Math.max(4, a.left + a.width / 2 - t.width / 2),
      window.innerWidth - t.width - 4,
    );
    setPos({ left, top });
  }, [open]);

  const child = cloneElement(children, {
    ref: (el: HTMLElement | null) => {
      anchor.current = el;
    },
    "aria-describedby": open ? id : undefined,
    onPointerEnter: () => show(350),
    onPointerLeave: hide,
    onFocus: (e: FocusEvent) => {
      if ((e.target as HTMLElement).matches(":focus-visible")) show(0);
    },
    onBlur: hide,
    onPointerDown: hide,
  });

  return (
    <>
      {child}
      {open &&
        createPortal(
          <div
            ref={tip}
            id={id}
            role="tooltip"
            className="tooltip"
            style={{
              left: pos?.left ?? 0,
              top: pos?.top ?? 0,
              visibility: pos ? "visible" : "hidden",
            }}
          >
            {label}
          </div>,
          // Inside the root element, where the design tokens are defined.
          document.querySelector(".workspace") ?? document.body,
        )}
    </>
  );
}

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  /** Extra tooltip text, for example a shortcut. */
  hint?: string;
  children: ReactNode;
}

/** Icon-only button; its name is the accessible label and the tooltip. */
export function IconButton({ label, hint, children, className, ...rest }: IconButtonProps) {
  return (
    <Tooltip
      label={
        hint ? (
          <>
            {label} <kbd>{hint}</kbd>
          </>
        ) : (
          label
        )
      }
    >
      <button type="button" aria-label={label} className={`icon-button ${className ?? ""}`} {...rest}>
        {children}
      </button>
    </Tooltip>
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
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      className="switch"
      onClick={() => onChange(!checked)}
    >
      <span className="switch-thumb" />
    </button>
  );
}
