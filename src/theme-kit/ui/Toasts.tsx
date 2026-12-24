import { AlertTriangle, Check, Info, X } from 'lucide-react'
import { useLayoutEffect, useRef, useSyncExternalStore } from 'react'
import { currentToasts, dismissToast, subscribeToasts } from './toast'

/** The notification stack (ui-kit README, "Toast"); mount once near the root. */
const ICONS = { success: Check, info: Info, error: AlertTriangle }

export function Toasts() {
  const shown = useSyncExternalStore(subscribeToasts, currentToasts)
  const stack = useRef<HTMLDivElement>(null)
  const newest = shown[shown.length - 1]?.id
  // The top layer, above an open modal dialog. What opened last is on top, so under a dialog that opened
  // after the stack, the stack opens again; otherwise it stays, as opening replays every toast's entrance.
  useLayoutEffect(() => {
    const element = stack.current
    if (!element) return
    const open = element.matches(':popover-open')
    if (open && (newest === undefined || document.querySelector('dialog:modal'))) element.hidePopover()
    if (newest !== undefined && !element.matches(':popover-open')) element.showPopover()
  }, [newest])
  return (
    <div ref={stack} popover="manual" className="toasts" role="region" aria-label="Notifications">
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
