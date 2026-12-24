export interface ToggleOption<T extends string> { value: T; label: string }

/** Toggle bar (ui-kit README): one of a few choices, all visible. `value` may match none of them. */
export function ToggleBar<T extends string>({ value, onChange, options, ...label }: {
  value: T | undefined; onChange: (value: T) => void; options: readonly ToggleOption<T>[]
  'aria-label'?: string; 'aria-labelledby'?: string
}) {
  return (
    <div className="seg" role="group" {...label}>
      {options.map((option) => (
        <button key={option.value} type="button" aria-pressed={option.value === value} onClick={() => onChange(option.value)}>{option.label}</button>
      ))}
    </div>
  )
}
