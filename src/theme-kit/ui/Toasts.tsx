import { AlertTriangle, Check, Info, X } from 'lucide-react'
import { useSyncExternalStore } from 'react'
import { currentToasts, dismissToast, subscribeToasts } from './toast'

/** The notification stack (ui-kit README, "Toast"); mount once near the root. */
const ICONS = { success: Check, info: Info, error: AlertTriangle }

export function Toasts() {
  const shown = useSyncExternalStore(subscribeToasts, currentToasts)
  return (
    <div className="toasts" role="region" aria-label="Notifications">
      {shown.map((item) => {
        const Icon = ICONS[item.kind]
        return (
          <div key={item.id} className="toast" data-kind={item.kind} data-leaving={item.leaving || undefined} role={item.kind === 'error' ? 'alert' : 'status'}>
            <Icon className="toast-icon" aria-hidden="true" />
            <span className="toast-text">{item.text}</span>
            <button type="button" className="btn ghost icon small" aria-label="Dismiss" onClick={() => dismissToast(item.id)}><X aria-hidden="true" /></button>
          </div>
        )
      })}
    </div>
  )
}
