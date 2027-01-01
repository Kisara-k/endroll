import { Undo2 } from 'lucide-react'
import type { ButtonHTMLAttributes } from 'react'

/** The one look of "Undo": in a notification, and beside a change in a list of changes (ui-kit README). */
export function UndoButton({ className = '', ...rest }: Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'children' | 'type'>) {
  return <button type="button" className={`btn small ${className}`} {...rest}><Undo2 aria-hidden="true" />Undo</button>
}
