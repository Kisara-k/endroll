import { useEffect, useRef, useState, type CSSProperties } from 'react'

/**
 * Whole-number field with themed step buttons (ui-kit README, "Number field"). Replaces
 * <input type="number">, whose spin buttons the browser draws and CSS cannot restyle.
 * A unit can sit inside the field. Keys: Up/Down one step, PageUp/PageDown ten steps, Home/End to the limits when set.
 */
export function NumberField({ value, onChange, min, max, step = 1, unit, buttons = true, className = '', style, id, disabled, ...aria }: {
  value: number; onChange: (value: number) => void; min?: number; max?: number; step?: number
  /** Shown inside the field after the number, such as "px" or "days". */
  unit?: string
  /** Step buttons; leave them out where another control (a slider) already steps the value. */
  buttons?: boolean
  className?: string; style?: CSSProperties; id?: string; disabled?: boolean
  'aria-label'?: string; 'aria-labelledby'?: string; 'aria-describedby'?: string
}) {
  const [draft, setDraft] = useState<string | null>(null)
  const [seen, setSeen] = useState(value)
  const latest = useRef(value)
  const timer = useRef(0)
  useEffect(() => { latest.current = value }, [value])
  useEffect(() => () => window.clearTimeout(timer.current), [])

  const clamp = (n: number) => Math.min(max ?? Infinity, Math.max(min ?? -Infinity, Math.round(n)))
  // A value that arrives from outside (a reset, another control) replaces what is being typed.
  if (value !== seen) {
    setSeen(value)
    if (draft !== null && !(/^-?\d+$/.test(draft) && clamp(Number(draft)) === value)) setDraft(null)
  }
  const set = (n: number) => {
    const next = clamp(n)
    if (next !== latest.current) { latest.current = next; onChange(next) }
  }
  const nudge = (steps: number) => { setDraft(null); set(latest.current + steps * step) }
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
    <span className={`stepper${buttons ? '' : ' no-buttons'}${unit ? ' has-unit' : ''} ${className}`.trimEnd()}
      style={{ '--stepper-unit': unit ? `${unit.length}ch` : undefined, ...style } as CSSProperties}>
      <input {...aria} id={id} className="input" type="text" inputMode="numeric" autoComplete="off" role="spinbutton"
        disabled={disabled} value={draft ?? String(value)} aria-valuenow={value} aria-valuemin={min} aria-valuemax={max}
        onChange={(event) => {
          const text = event.target.value.replace(/[^\d-]/g, '')
          setDraft(text)
          if (/^-?\d+$/.test(text)) set(Number(text))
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
        {button(1, 'Increase', max !== undefined && value >= max)}
        {button(-1, 'Decrease', min !== undefined && value <= min)}
      </span>}
    </span>
  )
}
