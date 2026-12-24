import { ChevronLeft, ChevronRight, ChevronsLeft, ChevronsRight } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'

/**
 * Month grid for picking one day (ui-kit README, "Calendar"). Replaces the browser's date popup.
 * Days are ISO strings (YYYY-MM-DD) handled in UTC, so no time zone can shift them.
 * Keys: arrows move by day and week, PageUp/PageDown by month (with Shift: year), Home/End to the
 * ends of the week, Enter or Space picks.
 */
const iso = (date: Date) => date.toISOString().slice(0, 10)
const parse = (day: string) => new Date(`${day}T00:00:00Z`)
const valid = (day: string) => /^\d{4}-\d{2}-\d{2}$/.test(day) && Number.isFinite(parse(day).getTime())

function shift(day: string, days: number, months = 0) {
  const date = parse(day)
  if (months) {
    const dom = date.getUTCDate()
    date.setUTCDate(1)
    date.setUTCMonth(date.getUTCMonth() + months)
    date.setUTCDate(Math.min(dom, new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 0)).getUTCDate()))
  }
  date.setUTCDate(date.getUTCDate() + days)
  return iso(date)
}

function firstWeekday() {
  try {
    const locale = new Intl.Locale(navigator.language) as Intl.Locale & { getWeekInfo?: () => { firstDay: number }; weekInfo?: { firstDay: number } }
    return ((locale.getWeekInfo?.() ?? locale.weekInfo)?.firstDay ?? 1) % 7 // 0 is Sunday
  } catch {
    return 1
  }
}

export function Calendar({ value, onPick, autoFocus = false }: { value: string; onPick: (day: string) => void; autoFocus?: boolean }) {
  const [today] = useState(() => iso(new Date(Date.now() - new Date().getTimezoneOffset() * 60_000)))
  const [cursor, setCursor] = useState(valid(value) ? value : today)
  const grid = useRef<HTMLDivElement>(null)
  const moveFocus = useRef(autoFocus)
  useEffect(() => {
    if (!moveFocus.current) return
    moveFocus.current = false
    grid.current?.querySelector<HTMLButtonElement>(`[data-day="${cursor}"]`)?.focus({ preventScroll: true })
  }, [cursor])

  const first = `${cursor.slice(0, 8)}01`
  const start = firstWeekday()
  const lead = (parse(first).getUTCDay() - start + 7) % 7
  const days = Array.from({ length: 42 }, (_, i) => shift(first, i - lead))
  const title = new Intl.DateTimeFormat(undefined, { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(parse(first))
  const weekday = new Intl.DateTimeFormat(undefined, { weekday: 'short', timeZone: 'UTC' })
  const full = new Intl.DateTimeFormat(undefined, { dateStyle: 'full', timeZone: 'UTC' })
  const go = (day: string, focus = true) => { moveFocus.current = focus; setCursor(day) }
  const nav = (label: string, months: number, icon: React.ReactNode) => (
    <button type="button" className="btn ghost icon small" aria-label={label} onClick={() => go(shift(cursor, 0, months), false)}>{icon}</button>
  )

  return (
    <div className="calendar">
      <div className="calendar-head">
        {nav('Previous year', -12, <ChevronsLeft aria-hidden="true" />)}
        {nav('Previous month', -1, <ChevronLeft aria-hidden="true" />)}
        <span className="calendar-title" aria-live="polite">{title}</span>
        {nav('Next month', 1, <ChevronRight aria-hidden="true" />)}
        {nav('Next year', 12, <ChevronsRight aria-hidden="true" />)}
      </div>
      <div ref={grid} className="calendar-grid" role="grid" aria-label={title} onKeyDown={(event) => {
        const months = event.shiftKey ? 12 : 1
        const next = {
          ArrowLeft: shift(cursor, -1), ArrowRight: shift(cursor, 1), ArrowUp: shift(cursor, -7), ArrowDown: shift(cursor, 7),
          PageUp: shift(cursor, 0, -months), PageDown: shift(cursor, 0, months),
          Home: shift(cursor, -((parse(cursor).getUTCDay() - start + 7) % 7)),
          End: shift(cursor, 6 - ((parse(cursor).getUTCDay() - start + 7) % 7)),
        }[event.key]
        if (next) { event.preventDefault(); go(next) }
      }}>
        {days.slice(0, 7).map((day) => <span key={day} className="calendar-weekday" role="columnheader">{weekday.format(parse(day))}</span>)}
        {days.map((day) => (
          <button key={day} type="button" role="gridcell" data-day={day} tabIndex={day === cursor ? 0 : -1}
            className="calendar-day" data-outside={day.slice(0, 7) !== cursor.slice(0, 7) || undefined}
            data-today={day === today || undefined} aria-selected={day === value} aria-label={full.format(parse(day))}
            onClick={() => onPick(day)}>{Number(day.slice(8))}</button>
        ))}
      </div>
      <div className="calendar-foot">
        <button type="button" className="btn ghost small" onClick={() => onPick(today)}>Today</button>
        {value && <button type="button" className="btn ghost small" onClick={() => onPick('')}>Clear</button>}
      </div>
    </div>
  )
}
