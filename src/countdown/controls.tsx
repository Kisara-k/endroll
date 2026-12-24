// Form controls of the indicator and behavior settings.
import { type ReactNode, useEffect, useId, useState } from "react";
import type { Rgba } from "./api";
import { SavedColorMenu } from "../theme-kit/ui/ColorPicker";
import { Select } from "../theme-kit/ui/Combobox";
import { Slider } from "../theme-kit/ui/Slider";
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
    <Select
      id={p.id}
      aria-label={p.label}
      disabled={p.disabled}
      value={p.value}
      onChange={(id) => p.onChange(id as T)}
      options={p.options.map((o) => ({ value: o.id, label: o.label }))}
    />
  );
}

/** A slider with its value beside it. It shows `value` times `scale`: 100 for a share in percent. */
export function RangeControl(p: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  scale?: number;
  unit: string;
  onChange: (value: number) => void;
  disabled?: boolean;
}) {
  const scale = p.scale ?? 1;
  const change = (shown: number) => p.onChange(shown / scale);
  return (
    <Slider
      aria-label={p.label}
      min={p.min}
      max={p.max}
      step={p.step}
      unit={p.unit}
      // Without the rounding error of a share: 0.14 is 14, not 14.000000000000002.
      value={Math.round(p.value * scale * 10) / 10}
      disabled={p.disabled}
      onPreview={change}
      onChange={change}
    />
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
      <input
        type="text"
        aria-label={`${p.label} as hex`}
        aria-invalid={bad}
        aria-describedby={bad ? errorId : undefined}
        className="input hex-input"
        spellCheck={false}
        maxLength={9}
        value={text}
        onChange={(e) => type(e.target.value)}
        onBlur={() => {
          setText(current);
          setBad(false);
        }}
      />
      <SavedColorMenu
        label={`${p.label} color`}
        selection={pickerValue(p.value)}
        seed={pickerValue(p.value)}
        onSelect={(color) => {
          const next = fromPicker(color, p.value);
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
