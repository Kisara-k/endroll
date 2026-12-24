import { Link2, Link2Off } from 'lucide-react'
import { useState } from 'react'
import { FieldRow } from './FieldRow'
import { Slider } from './Slider'

export interface LinkedSliderRow {
  label: string
  value: number
  /** Follows the row above. Leave out on a row that cannot be linked, such as the first. */
  linked?: boolean
  /** Runs once on release; null links the row again. */
  onChange: (value: number | null) => void
  onPreview?: (value: number) => void
  /** Something else sets this row: the value it has, and why. */
  fixed?: { value: number; note: string }
}

/**
 * Slider rows where each can follow the one above (ui-kit README, "Linked sliders"). A linked row
 * only shows the value it follows and moves along while that one is dragged; unlinking keeps the
 * value it has and frees the slider. `what` names the shared property, such as "corner rounding".
 */
export function LinkedSliders({ what, rows, min, max, unit }: { what: string; rows: LinkedSliderRow[]; min: number; max: number; unit?: string }) {
  // Values being dragged, by row; the saved ones replace them.
  const [dragged, setDragged] = useState<Record<number, number>>({})
  const saved = JSON.stringify(rows.map((row) => [row.value, row.linked]))
  const [seen, setSeen] = useState(saved)
  if (saved !== seen) { setSeen(saved); setDragged({}) }

  const shown: number[] = []
  rows.forEach((row, i) => shown.push(row.fixed?.value ?? dragged[i] ?? (row.linked && i > 0 ? shown[i - 1] : row.value)))

  return rows.map((row, i) => {
    const name = row.label.toLowerCase()
    const above = rows[i - 1]?.label.toLowerCase()
    return (
      <FieldRow key={row.label} label={row.label} noteBelow={row.fixed?.note}>
        <Slider aria-label={`${row.label} ${what}`} min={min} max={max} unit={unit} value={shown[i]} disabled={row.linked || !!row.fixed}
          onPreview={(value) => { row.onPreview?.(value); setDragged((d) => ({ ...d, [i]: value })) }} onChange={row.onChange} />
        {row.linked !== undefined && (
          <button type="button" className="link-toggle" aria-pressed={row.linked} aria-label={`Link ${name} ${what} to ${above}`}
            data-tooltip={row.linked ? `Linked: ${name} use the same ${what} as ${above}. Click to set it separately.`
              : `Not linked. Click to make ${name} use the same ${what} as ${above}.`}
            onClick={() => row.onChange(row.linked ? shown[i] : null)}>
            {row.linked ? <Link2 aria-hidden="true" /> : <Link2Off aria-hidden="true" />}
          </button>
        )}
      </FieldRow>
    )
  })
}
