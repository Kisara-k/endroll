// Form controls of the indicator and behavior settings.
import { type ReactNode, useEffect, useId, useState } from "react";
import type { Rgba } from "./api";
import { fromPicker, parseHex, pickerValue, toHex } from "./logic";

export function SettingRow({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="setting">
      <div className="setting-text">
        <span className="setting-label">{label}</span>
        {hint && <span className="setting-hint">{hint}</span>}
      </div>
      <div className="setting-control">{children}</div>
    </div>
  );
}

export interface Option<T extends string> {
  id: T;
  label: string;
  disabled?: boolean;
}

export function SelectControl<T extends string>(p: {
  /** Accessible name; leave out when a `<label htmlFor>` names the select. */
  label?: string;
  id?: string;
  disabled?: boolean;
  value: T;
  options: Option<T>[];
  onChange: (value: T) => void;
}) {
  return (
    <select id={p.id} aria-label={p.label} disabled={p.disabled} value={p.value} onChange={(e) => p.onChange(e.target.value as T)}>
      {p.options.map((o) => (
        <option key={o.id} value={o.id} disabled={o.disabled}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

/** A slider with its value beside it. `display` words the value; the stored value is `value`. */
export function RangeControl(p: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  display: (value: number) => string;
  onChange: (value: number) => void;
  disabled?: boolean;
}) {
  return (
    <div className="slider">
      <input
        type="range"
        aria-label={p.label}
        min={p.min}
        max={p.max}
        step={p.step}
        value={p.value}
        disabled={p.disabled}
        onChange={(e) => p.onChange(Number(e.target.value))}
      />
      <output className="slider-value">{p.display(p.value)}</output>
    </div>
  );
}

/** A color as hex text (#RRGGBB or #RRGGBBAA) with a picker and a swatch. */
export function ColorControl(p: { label: string; value: Rgba; onChange: (value: Rgba) => void }) {
  const [text, setText] = useState(toHex(p.value));
  const [bad, setBad] = useState(false);
  const errorId = useId();
  const current = toHex(p.value);

  // The field follows the stored color (a theme, a reset, the picker) unless it is being typed.
  useEffect(() => {
    setText(current);
    setBad(false);
  }, [current]);

  const type = (value: string) => {
    setText(value);
    const parsed = parseHex(value);
    setBad(parsed === null);
    if (parsed) p.onChange(parsed);
  };

  return (
    <div className="color-control">
      <span className="swatch-chip" aria-hidden="true">
        <span style={{ background: toHex(p.value) }} />
      </span>
      <input
        type="text"
        aria-label={`${p.label} as hex`}
        aria-invalid={bad}
        aria-describedby={bad ? errorId : undefined}
        className="hex-input"
        spellCheck={false}
        maxLength={9}
        value={text}
        onChange={(e) => type(e.target.value)}
        onBlur={() => {
          setText(current);
          setBad(false);
        }}
      />
      <input
        type="color"
        className="color-picker"
        aria-label={`${p.label} picker`}
        value={pickerValue(p.value)}
        onChange={(e) => {
          const next = fromPicker(e.target.value, p.value);
          if (next) p.onChange(next);
        }}
      />
      {bad && (
        <span id={errorId} className="field-error" role="alert">
          Use #RRGGBB or #RRGGBBAA.
        </span>
      )}
    </div>
  );
}
