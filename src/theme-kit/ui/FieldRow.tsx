import type { ReactNode } from 'react'

/**
 * A label with its control to the right (ui-kit README, "Label and control row"). Every row in a panel
 * uses this, so all controls start on one left edge. `htmlFor` names a single control; a group of
 * controls takes `id` and points at it with aria-labelledby.
 */
export function FieldRow({ label, id, htmlFor, note, noteBelow, children }: {
  label: string; id?: string; htmlFor?: string; note?: ReactNode; noteBelow?: ReactNode; children: ReactNode
}) {
  return (
    <div className="field-row">
      {htmlFor ? <label className="field-label" id={id} htmlFor={htmlFor}>{label}</label> : <span className="field-label" id={id}>{label}</span>}
      {children}
      {note && <span className="muted">{note}</span>}
      {noteBelow && <span className="muted field-note">{noteBelow}</span>}
    </div>
  )
}
