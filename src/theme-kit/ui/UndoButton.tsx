import { Redo2, Undo2 } from 'lucide-react'
import type { ButtonHTMLAttributes } from 'react'

/** The one look of "Undo": in a notification, and beside a change in a list of changes (ui-kit README). */
export function UndoButton({ redo = false, label = redo ? 'Redo' : 'Undo', className = '', ...rest }: Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'children' | 'type'> & {
  /** For a change that was undone. */
  redo?: boolean
  /** For more than one, such as "Undo all". */
  label?: string
}) {
  const Icon = redo ? Redo2 : Undo2
  return <button type="button" className={`btn small ${className}`} {...rest}><Icon aria-hidden="true" />{label}</button>
}
