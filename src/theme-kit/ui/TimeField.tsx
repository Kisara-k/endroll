import { useState } from 'react'

function parseTime(text: string): number | undefined {
  const match = /^(\d{1,2}):?(\d{2})?$/.exec(text.trim())
  const [hours, minutes] = [Number(match?.[1]), Number(match?.[2] ?? 0)]
  return match && hours < 24 && minutes < 60 ? hours * 60 + minutes : undefined
}
const format = (minutes: number) => `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`

/**
 * A time of day as "HH:MM" (ui-kit README, "Time field"). Replaces <input type="time">. Takes 9, 930
 * and 9:30; Up/Down move by `step` minutes, PageUp/PageDown by an hour. An empty field is ''.
 */
export function TimeField({ value, onChange, step = 5, id, disabled, ...aria }: {
  value: string; onChange: (value: string) => void; step?: number; id?: string; disabled?: boolean
  'aria-label'?: string; 'aria-labelledby'?: string; 'aria-describedby'?: string
}) {
  const [draft, setDraft] = useState<string | null>(null)
  const text = draft ?? value
  const time = parseTime(text)
  const save = (next: string) => { setDraft(null); if (next !== value) onChange(next) }
  const commit = () => { if (draft === null) return; if (!draft.trim()) save(''); else if (time !== undefined) save(format(time)) }
  return (
    <input {...aria} id={id} className="input time" autoComplete="off" spellCheck={false} placeholder="HH:MM" disabled={disabled}
      value={text} aria-invalid={!!text.trim() && time === undefined}
      onChange={(event) => {
        // A complete time counts at once, so a Save button beside it wakes up while typing.
        const next = event.target.value
        const complete = /^\s*(\d{1,2}:\d{2}|\d{4})\s*$/.test(next) ? parseTime(next) : undefined
        setDraft(next)
        if (complete !== undefined && format(complete) !== value) onChange(format(complete))
      }} onBlur={commit}
      onKeyDown={(event) => {
        const by = { ArrowUp: step, ArrowDown: -step, PageUp: 60, PageDown: -60 }[event.key]
        if (by) { event.preventDefault(); save(format(((time ?? 0) + by + 1440) % 1440)) }
        else if (event.key === 'Enter') { if (draft !== null && draft !== value) event.preventDefault(); commit() } // first Enter takes the text, the next one submits
        else if (event.key === 'Escape' && draft !== null) { event.stopPropagation(); setDraft(null) }
      }} />
  )
}
