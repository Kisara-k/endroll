import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { useRelease } from './useRelease'
import { useWheel } from './useWheel'

export interface Level<T extends string> { value: T; label: string; /** Named under the track, where a click chooses it. */ marked?: boolean }

/**
 * Slider over a few named levels, with the chosen one's name beside it (ui-kit README, "Level slider").
 * `onChange` runs once, on release, with the keys or after scrolling over it.
 */
export function LevelSlider<T extends string>({ value, onChange, levels, 'aria-label': label }: {
  value: T; onChange: (value: T) => void; levels: readonly Level<T>[]; 'aria-label': string
}) {
  const [draft, setDraft] = useState<number | null>(null)
  const [seen, setSeen] = useState(value)
  if (value !== seen) { setSeen(value); setDraft(null) } // the saved value arrived
  const range = useRef<HTMLInputElement>(null)
  const commit = useRelease(range, (index) => onChange(levels[index].value))
  const last = levels.length - 1
  const shown = draft ?? levels.findIndex((level) => level.value === value)
  const now = useRef(shown) // ahead of `shown` while several wheel steps wait for one render
  useEffect(() => { now.current = shown })
  const saving = useRef(0)
  useWheel(range, (direction) => {
    const next = Math.min(last, Math.max(0, now.current + direction))
    if (next === now.current) return
    now.current = next
    setDraft(next)
    window.clearTimeout(saving.current)
    saving.current = window.setTimeout(() => commit.current(next), 400)
  })
  const at = (index: number) => ({ '--at': index / last }) as CSSProperties
  return (
    <span className="level-slider">
      <span className="level-track">
        {levels.map((level, i) => <span key={level.value} className={level.marked ? 'level-dot marked' : 'level-dot'} style={at(i)} />)}
        <input ref={range} className="slider" type="range" min={0} max={last} step={1} value={shown} style={at(shown)}
          aria-label={label} aria-valuetext={levels[shown]?.label} onChange={(event) => { window.clearTimeout(saving.current); setDraft(Number(event.target.value)) }} />
        {/* For the pointer only: with keys or a screen reader, the slider reaches and names every level. */}
        <span className="level-names" aria-hidden="true">
          {levels.map((level, i) => level.marked && <button key={level.value} type="button" tabIndex={-1} style={at(i)} onClick={() => onChange(level.value)}>{level.label}</button>)}
        </span>
      </span>
      <span className="level-value" aria-hidden="true">{levels[shown]?.label}</span>
    </span>
  )
}
