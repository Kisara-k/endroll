import { CalendarDays } from 'lucide-react'
import { useId, useRef, useState } from 'react'
import { Calendar } from './Calendar'

type Boundary = 'start' | 'end'

function parseDay(input: string, boundary?: Boundary) {
  const text = input.trim().replace(/ +/g, '-')
  if (!text) return ''
  let day = text
  const partial = /^(\d{4})(?:-(\d{2}))?-?$/.exec(text)
  if (boundary && partial) {
    const [, year, month = boundary === 'start' ? '01' : '12'] = partial
    const first = new Date(`${year}-${month}-01T00:00:00Z`)
    if (!Number.isFinite(first.getTime())) return undefined
    first.setUTCMonth(first.getUTCMonth() + 1, 0)
    day = `${year}-${month}-${boundary === 'start' ? '01' : first.getUTCDate()}`
  }
  if (!/^\d{4}-\d{2}-\d{2}$/.test(day) || day.startsWith('0000')) return undefined
  const date = new Date(`${day}T00:00:00Z`)
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === day ? day : undefined
}

/** A day as "YYYY-MM-DD" with a calendar (ui-kit README, "Date field"). `boundary` lets a year or month stand for its first or last day. */
export function DateField({ label, value, onChange, boundary, id, disabled }: {
  id?: string; disabled?: boolean; label: string; value: string; onChange: (day: string) => void; boundary?: Boundary
}) {
  const [draft, setDraft] = useState(value)
  const [previousValue, setPreviousValue] = useState(value)
  const [invalid, setInvalid] = useState(false)
  const popover = useRef<HTMLDivElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const [open, setOpen] = useState(false)
  const errorId = useId()
  const anchor = `--date-${errorId.replace(/[^\w-]/g, '')}`
  if (value !== previousValue) {
    setPreviousValue(value)
    setDraft(value)
    setInvalid(false)
  }
  const commit = () => {
    const day = parseDay(draft, boundary)
    setInvalid(day === undefined)
    if (day !== undefined) {
      setDraft(day)
      if (day !== value) onChange(day)
    }
  }
  return <span className="date-field">
    <input id={id} disabled={disabled} className="input date" aria-label={label} placeholder="YYYY-MM-DD" value={draft}
      autoComplete="off" spellCheck={false} aria-invalid={invalid} aria-describedby={invalid ? errorId : undefined}
      onChange={(event) => { setDraft(event.target.value); setInvalid(false) }} onBlur={commit}
      onKeyDown={(event) => {
        if (event.key === 'Enter') { event.preventDefault(); commit() }
        if (event.key === 'Escape') { setDraft(value); setInvalid(false) }
      }} />
    <button ref={trigger} className="btn ghost icon date-trigger" type="button" disabled={disabled} aria-label={`Choose ${label.toLowerCase()} date`}
      aria-haspopup="dialog" aria-expanded={open} style={{ anchorName: anchor }}
      popoverTarget={`${errorId}-calendar`}><CalendarDays aria-hidden="true" /></button>
    <div ref={popover} id={`${errorId}-calendar`} popover="auto" className="popover" role="dialog" aria-label={`Choose ${label.toLowerCase()} date`}
      style={{ positionAnchor: anchor }} onToggle={(event) => setOpen(event.newState === 'open')}>
      {open && <Calendar value={value} autoFocus onPick={(day) => {
        popover.current?.hidePopover()
        trigger.current?.focus({ preventScroll: true })
        setDraft(day)
        setInvalid(false)
        if (day !== value) onChange(day)
      }} />}
    </div>
    {invalid && <span id={errorId} className="field-error" role="status">
      {boundary ? 'Enter a valid year, month (YYYY-MM), or date (YYYY-MM-DD).' : 'Enter a valid date as YYYY-MM-DD.'}
    </span>}
  </span>
}
