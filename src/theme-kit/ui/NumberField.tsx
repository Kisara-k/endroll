import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { useWheel } from './useWheel'

/**
 * Number field with themed step buttons (ui-kit README, "Number field"). Replaces
 * <input type="number">, whose spin buttons the browser draws and CSS cannot restyle.
 * Whole numbers, or with `decimals` that many places. With `optional` it can be empty, which is null.
 * A unit can sit inside the field. Keys: Up/Down one step, PageUp/PageDown ten steps, Home/End to the limits when set.
 * Scrolling over it changes it one step a notch.
 */
export function NumberField({ value, onChange, optional, placeholder, min, max, step = 1, decimals = 0, unit, buttons = true, className = '', style, id, disabled, ...aria }: {
  min?: number; max?: number; step?: number; decimals?: number
  /** Shown while the field is empty. */
  placeholder?: string
  /** Shown inside the field after the number, such as "px" or "days". */
  unit?: string
  /** Step buttons; leave them out where another control (a slider) already steps the value. */
  buttons?: boolean
  className?: string; style?: CSSProperties; id?: string; disabled?: boolean
  'aria-label'?: string; 'aria-labelledby'?: string; 'aria-describedby'?: string
} & ({ optional?: false; value: number; onChange: (value: number) => void }
  | { optional: true; value: number | null; onChange: (value: number | null) => void })) {
  const [draft, setDraft] = useState<string | null>(null)
  const [seen, setSeen] = useState(value)
  const latest = useRef(value)
  const timer = useRef(0)
  useEffect(() => { latest.current = value }, [value])
  useEffect(() => () => window.clearTimeout(timer.current), [])

  const clamp = (n: number) => Math.min(max ?? Infinity, Math.max(min ?? -Infinity, Number(n.toFixed(decimals))))
  const parse = (text: string) => /^-?\d+([.,]\d*)?$/.test(text) ? Number(text.replace(',', '.')) : undefined
  // A value that arrives from outside (a reset, another control) replaces what is being typed.
  if (value !== seen) {
    setSeen(value)
    const typed = draft === null ? undefined : parse(draft)
    if (draft !== null && (typed === undefined ? !(value === null && !draft) : clamp(typed) !== value)) setDraft(null)
  }
  const set = (n: number) => {
    const next = clamp(n)
    if (next !== latest.current) { latest.current = next; onChange(next) }
  }
  const nudge = (steps: number) => { setDraft(null); set((latest.current ?? min ?? 0) + (latest.current === null ? 0 : steps * step)) }
  const field = useRef<HTMLSpanElement>(null)
  useWheel(field, nudge, disabled)
  const stop = () => window.clearTimeout(timer.current)
  // Press and hold repeats, as native spin buttons do.
  const hold = (steps: number) => {
    stop()
    nudge(steps)
    const repeat = (wait: number) => { timer.current = window.setTimeout(() => { nudge(steps); repeat(60) }, wait) }
    repeat(400)
  }
  const button = (steps: number, label: string, atLimit: boolean) => (
    <button type="button" tabIndex={-1} aria-label={label} disabled={disabled || atLimit}
      onPointerDown={(event) => { if (event.button === 0) { event.preventDefault(); hold(steps) } }}
      onPointerUp={stop} onPointerLeave={stop} onPointerCancel={stop}>
      <svg viewBox="0 0 20 16" aria-hidden="true"><path d={steps > 0 ? 'M7.25 9.4 10 6.6l2.75 2.8' : 'M7.25 6.6 10 9.4l2.75-2.8'} /></svg>
    </button>
  )

  return (
    <span ref={field} className={`stepper${buttons ? '' : ' no-buttons'}${unit ? ' has-unit' : ''} ${className}`.trimEnd()}
      style={{ '--stepper-unit': unit ? `${unit === '%' ? 1.6 : unit.length}ch` : undefined, ...style } as CSSProperties}>
      <input {...aria} id={id} className="input" type="text" inputMode={decimals ? 'decimal' : 'numeric'} autoComplete="off" role="spinbutton"
        disabled={disabled} value={draft ?? (value === null ? '' : String(value))} placeholder={placeholder} aria-valuenow={value ?? undefined} aria-valuemin={min} aria-valuemax={max}
        onChange={(event) => {
          const text = event.target.value.replace(decimals ? /[^\d.,-]/g : /[^\d-]/g, '')
          setDraft(text)
          const typed = parse(text)
          if (typed !== undefined) set(typed)
          else if (optional && !text && latest.current !== null) { latest.current = null; onChange(null) }
        }}
        onBlur={() => setDraft(null)}
        onKeyDown={(event) => {
          const steps = { ArrowUp: 1, ArrowDown: -1, PageUp: 10, PageDown: -10 }[event.key]
          if (steps) { event.preventDefault(); nudge(steps) }
          else if (event.key === 'Home' && min !== undefined) { event.preventDefault(); setDraft(null); set(min) }
          else if (event.key === 'End' && max !== undefined) { event.preventDefault(); setDraft(null); set(max) }
          else if (event.key === 'Enter') setDraft(null)
        }} />
      {unit && <span className="stepper-unit" aria-hidden="true">{unit}</span>}
      {buttons && <span className="stepper-buttons" aria-hidden="true">
        {button(1, 'Increase', max !== undefined && value !== null && value >= max)}
        {button(-1, 'Decrease', min !== undefined && value !== null && value <= min)}
      </span>}
    </span>
  )
}
