import { Copy, Minus, Square, X } from 'lucide-react'
import { useEffect, useState } from 'react'

/** What the buttons need of a window. Tauri's `getCurrentWindow()` fits. */
export interface AppWindow {
  isMaximized: () => Promise<boolean>
  onResized: (changed: () => void) => Promise<() => void>
  minimize: () => Promise<void>
  toggleMaximize: () => Promise<void>
  close: () => Promise<void>
}

/**
 * Minimize, maximize or restore, and close (ui-kit README), for a window that draws its own title bar.
 * `win` must stay the same object between renders.
 */
export function WindowControls({ win }: { win: AppWindow }) {
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    let live = true
    let stop: (() => void) | undefined
    const sync = () => void win.isMaximized().then((now) => { if (live) setMaximized(now) })
    sync()
    void win.onResized(sync).then((unlisten) => { if (live) stop = unlisten; else unlisten() })
    return () => { live = false; stop?.() }
  }, [win])

  return (
    <div className="window-controls">
      <button type="button" aria-label="Minimize" title="Minimize" onClick={() => void win.minimize()}><Minus aria-hidden="true" /></button>
      <button type="button" aria-label={maximized ? 'Restore' : 'Maximize'} title={maximized ? 'Restore' : 'Maximize'} onClick={() => void win.toggleMaximize()}>
        {maximized ? <Copy className="restore" aria-hidden="true" /> : <Square className="square" aria-hidden="true" />}
      </button>
      <button type="button" aria-label="Close" title="Close" onClick={() => void win.close()}><X aria-hidden="true" /></button>
    </div>
  )
}
