import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { NumberField } from './NumberField'
import { useRelease } from './useRelease'
import { useWheel } from './useWheel'

/**
 * Slider with an editable value beside it (ui-kit README, "Slider"). Dragging calls `onPreview`
 * continuously, for a live look that saves nothing; letting go, typing a value, using the keys or
 * scrolling over it calls `onChange` once, which is where the caller saves.
 */
export function Slider({ value, onChange, onPreview, min, max, step = 1, unit, disabled, 'aria-label': label }: {
  value: number; onChange: (value: number) => void; onPreview?: (value: number) => void
  min: number; max: number; step?: number; unit?: string; disabled?: boolean; 'aria-label': string
}) {
  const [draft, setDraft] = useState<number | null>(null)
  const [seen, setSeen] = useState(value)
  if (value !== seen) { setSeen(value); setDraft(null) } // the saved value arrived
  const range = useRef<HTMLInputElement>(null)
  const commit = useRelease(range, onChange)
  const saving = useRef(0)

  const shown = draft ?? value
  const now = useRef(shown) // ahead of `shown` while several wheel steps wait for one render
  useEffect(() => { now.current = shown })
  // A typed or scrolled value saves after a short pause, so "12" does not save as 1 and then 12.
  const saveSoon = (next: number) => {
    now.current = next
    setDraft(next)
    onPreview?.(next)
    window.clearTimeout(saving.current)
    saving.current = window.setTimeout(() => commit.current(next), 400)
  }
  useWheel(range, (direction) => {
    const next = Math.min(max, Math.max(min, now.current + direction * step))
    if (next !== now.current) saveSoon(next)
  }, disabled)
  const fill = `${((shown - min) / (max - min)) * 100}%`
  const extra = Math.max(0, String(max).length + (unit?.length ?? 0) - 4)
  return (
    <span className="slider-field">
      <input ref={range} className="slider" type="range" min={min} max={max} step={step} value={shown} disabled={disabled}
        aria-label={label} aria-valuetext={unit ? `${shown} ${unit}` : undefined} style={{ '--slider-fill': fill } as CSSProperties}
        onChange={(event) => { const next = Number(event.target.value); window.clearTimeout(saving.current); setDraft(next); onPreview?.(next) }} />
      <NumberField className="slider-value" style={{ '--slider-extra': extra } as CSSProperties} value={shown} min={min} max={max} step={step} unit={unit} buttons={false} disabled={disabled}
        aria-label={`${label} value`} onChange={saveSoon} />
    </span>
  )
}
