import { CircleAlert, CircleCheck, Info, TriangleAlert } from 'lucide-react'
import type { ReactNode } from 'react'

const ICONS = { info: Info, good: CircleCheck, warn: TriangleAlert, danger: CircleAlert } as const

/** A message that stays in the page until it is dealt with (ui-kit README). News of an action is a toast. */
export function Notice({ kind = 'info', role = kind === 'danger' ? 'alert' : 'status', icon, action, className = '', children }: {
  kind?: keyof typeof ICONS; role?: 'status' | 'alert' | 'note'
  /** Instead of the kind's own icon. */
  icon?: ReactNode
  /** What can be done about it: a button, or several in `.notice-actions`. */
  action?: ReactNode
  className?: string; children: ReactNode
}) {
  const Icon = ICONS[kind]
  return <div className={`notice ${kind} ${className}`} role={role}>{icon ?? <Icon aria-hidden="true" />}<div>{children}</div>{action}</div>
}
