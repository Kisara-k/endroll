/**
 * theme-kit in the browser: the appearance of one app, its live stylesheet and its settings. No
 * framework; web/ui has the React controls and the settings panel.
 *
 * A `Backend` runs the operations of service.py / service.rs: `httpBackend` for a web app,
 * `tauriBackend` for a desktop one. `createAppearance(backend)` styles the whole page. With `scope`
 * it styles only elements marked `data-theme-scope="<scope>"`, so one app can show and edit
 * another's appearance (Atlas).
 */

export type HexColor = `#${string}`
export type Mode = 'system' | 'light' | 'dark'
export type SystemSwitch = 'system' | 'on' | 'off'
export type Linkable = number | 'linked'
/** Density by name, and how far it is from comfortable (0) towards compact (1): `--t-compact`. Also in model.py and model.rs. */
export const DENSITY = { spacious: -0.5, comfortable: 0, cozy: 0.5, compact: 1, tight: 1.5, dense: 2, densest: 2.5 } as const
export type Density = keyof typeof DENSITY
/** Every setting; all of them can be part of a preset. Corners are px, borders 0 to 100 percent. */
export interface AppearanceSettings {
  mode: Mode
  contrast: 'standard' | 'more'
  /** system follows Windows' "Animation effects" and "Transparency effects". */
  animations: SystemSwitch
  transparency: SystemSwitch
  density: Density
  /** A font family's name; system is Windows' interface font. */
  font: string
  /** 85 to 130 percent, text only. */
  text_size: number
  /** 70 to 160 percent, everything in the app's windows. Set by the app, see `zoom_available`. */
  zoom: number
  accent: string
  surface: string
  radius: number
  /** linked: fields follow panels, buttons follow fields. */
  field_corners: Linkable
  button_corners: Linkable
  panel_border: number
  field_border: Linkable
  button_border: Linkable
  /** 0 to 100 percent, of the accent; highlight is while the pointer is on the bar. */
  scrollbar_opacity: number
  scrollbar_highlight: number
}
export type ColorSetting = 'accent' | 'surface'
export type NumberSetting = 'radius' | 'field_corners' | 'button_corners' | 'panel_border' | 'field_border' | 'button_border'
/** What `preview` can show before it is saved. */
export type PreviewSetting = NumberSetting | 'scrollbar_opacity' | 'scrollbar_highlight'

/** A preset may leave any setting out, so its colors can be missing. */
export interface PresetSummary {
  id: string; name: string
  /** Comes with the kit: it can be edited and reset, not deleted. */
  built_in: boolean
  /** Built in, and no longer the original. */
  edited: boolean
  accent: string | null; surface: string | null
}

export interface AppearanceState {
  settings: AppearanceSettings
  /** Corners and borders with their links followed. */
  effective: Record<NumberSetting, number>
  /** The preset last applied, or the one kept in sync. */
  preset: string | null
  synced: boolean
  /** Colors the app keeps to itself: no preset changes them, and they change no preset. */
  own_colors: ColorSetting[]
  /** Not synced, and different from the preset, or without one from the app's own defaults. */
  modified: boolean
  presets: PresetSummary[]
  palette: HexColor[]
  /** Windows has its transparency effects on. */
  transparency_available: boolean
  /** The app zooms its own windows (`"zoom": true` in theme-kit.json); a browser does it for a web app. */
  zoom_available: boolean
  warnings: string[]
  version: string
  paths: { settings: string; presets: string }
}

/** A change that was made. `undo` puts everything it changed back, or rejects with an Error whose
 *  message can be shown; null if there is nothing to undo. */
export interface Change { undo: (() => Promise<void>) | null }

/** Several changes as one: undone together, the last one first. */
export function together(changes: Change[]): Change {
  const undos = changes.flatMap((change) => change.undo ?? []).reverse()
  return { undo: undos.length ? async () => { for (const undo of undos) await undo() } : null }
}

export type Unsubscribe = () => void
export interface Backend {
  /** One operation; rejects with an Error whose message can be shown. */
  call(op: string, args?: Record<string, unknown>): Promise<unknown>
  /** The stylesheet now. Without it, the `css` operation is used. */
  css?(): Promise<{ css: string; version: string }>
  /** Calls back with a version after every change, also one made by another app or by hand. */
  onVersion?(listener: (version: string) => void): Unsubscribe
}

export interface AppearanceSnapshot {
  state: AppearanceState | null
  error: string | null
  /** The mode shown now, with "system" resolved. */
  mode: 'light' | 'dark'
  /** Which stylesheet is on the page, under which system settings. A canvas or 3D view reads its colors again when this changes. */
  applied: string | null
}

const LINK_ID = 'theme-kit-css'

/** The zoom setting's range and what one key press adds. 100% is a third of the way, as in TEXT_SIZE, so the two sliders line up. */
export const ZOOM = { min: 70, max: 160, step: 10 }

export const TEXT_SIZE = { min: 85, max: 130 }

/** The zoom a browser's shortcut asks for: Ctrl with plus, minus or 0. Null for any other key. */
export function zoomFor(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'altKey' | 'metaKey'>, zoom: number): number | null {
  if (!event.ctrlKey || event.altKey || event.metaKey) return null
  const { min, max, step } = ZOOM
  if (event.key === '0') return 100
  if (event.key === '+' || event.key === '=') return Math.min(max, (Math.floor(zoom / step) + 1) * step)
  if (event.key === '-' || event.key === '_') return Math.max(min, (Math.ceil(zoom / step) - 1) * step)
  return null
}

/** A border strength as the stylesheet writes it (render.py `edge`). */
export function edgeColor(share: number) {
  return share >= 100 ? 'var(--t-control-border)' : share <= 0 ? 'transparent' : `color-mix(in srgb, var(--t-control-border) ${share}%, transparent)`
}

/** The variables one corner, border or scroll bar setting drives. Linked ones follow by themselves. */
function settingVars(key: PreviewSetting, value: number): Record<string, string> {
  switch (key) {
    case 'radius': return { '--t-radius': `${value}px`, '--t-radius-lg': `${value * 1.5}px`, '--t-radius-sm': `${value * 0.625}px`, '--t-radius-xs': `${value * 0.5}px` }
    case 'field_corners': return { '--t-field-radius': `${value}px` }
    case 'button_corners': return { '--t-button-radius': `${value}px` }
    case 'panel_border': return { '--t-outline': edgeColor(value) }
    case 'field_border': return { '--t-field-border-color': edgeColor(value) }
    case 'button_border': return { '--t-button-border-color': edgeColor(value) }
    case 'scrollbar_opacity': return { '--t-scrollbar-opacity': `${value}%` }
    case 'scrollbar_highlight': return { '--t-scrollbar-highlight': `${value}%` }
  }
}

const message = (err: unknown) => err instanceof Error ? err.message : String(err)

export type Appearance = ReturnType<typeof createAppearance>

export function createAppearance(backend: Backend, options: { scope?: string } = {}) {
  const { scope } = options
  let root: HTMLElement | null = scope ? null : document.documentElement
  let snapshot: AppearanceSnapshot = { state: null, error: null, mode: 'dark', applied: null }
  let shown: string | null = null // version of the stylesheet on the page
  let loading = 0
  let sent = 0
  const listeners = new Set<() => void>()
  const previewed = new Set<string>()

  const queries = ['(prefers-color-scheme: dark)', '(prefers-contrast: more)', '(prefers-reduced-transparency: reduce)', '(forced-colors: active)']
    .map((query) => window.matchMedia(query))

  const publish = (next: Partial<AppearanceSnapshot>) => {
    snapshot = { ...snapshot, ...next }
    listeners.forEach((listener) => listener())
  }

  /** Copy the stylesheet's `--t-mode` into `data-theme`, for app rules and scripts that need the mode. */
  const syncMode = () => {
    if (!root) return
    const mode = getComputedStyle(root).getPropertyValue('--t-mode').trim() === 'light' ? 'light' : 'dark'
    if (root.dataset.theme !== mode) root.dataset.theme = mode
    if (snapshot.mode !== mode) publish({ mode })
  }

  /** The stylesheet answers to the system's settings too, so its version alone does not say what is shown. */
  const publishApplied = () => {
    const applied = shown && [shown, ...queries.map((query) => Number(query.matches))].join(' ')
    if (snapshot.applied !== applied) publish({ applied })
  }

  const styleElement = () => document.getElementById(scope ? `${LINK_ID}-${scope}` : LINK_ID)
  const css = backend.css ?? (async () => await backend.call('css') as { css: string; version: string })

  const clearPreview = () => {
    previewed.forEach((name) => root?.style.removeProperty(name))
    previewed.clear()
  }

  const showStylesheet = async () => {
    const token = ++loading
    try {
      const next = await css()
      if (token !== loading) return
      const old = styleElement()
      // A stylesheet the page came with is already the current one.
      const current = shown ?? (old ? old.dataset.version ?? next.version : null)
      shown = next.version
      if (current !== next.version) {
        const style = document.createElement('style')
        style.id = scope ? `${LINK_ID}-${scope}` : LINK_ID
        style.dataset.version = next.version
        style.textContent = scope ? next.css.replace(/:root/g, `[data-theme-scope="${scope}"]`) : next.css
        if (old) old.replaceWith(style)
        else document.head.prepend(style)
      }
      clearPreview()
      syncMode()
      publishApplied()
    } catch { /* server restarting: the next version event or focus retries */ }
  }

  const refresh = async () => {
    try {
      const state = await backend.call('state') as AppearanceState
      publish(snapshot.state ? { state } : { state, error: null })
    } catch (err) {
      // Later failures are a restarting server, and the page still has its look. The first one has nothing to show.
      if (!snapshot.state) publish({ error: message(err) })
    }
    await showStylesheet()
  }

  const undo = async (change: number) => {
    const token = ++sent
    let state
    try {
      state = await backend.call('undo', { change }) as AppearanceState
    } catch (err) {
      throw new Error(message(err), { cause: err })
    }
    if (token === sent) publish({ state, error: null })
    await showStylesheet()
  }

  /** Run one operation; its answer is the new state. False, with the error published, if it failed. */
  const send = async (op: string, args?: Record<string, unknown>): Promise<Change | false> => {
    const token = ++sent
    try {
      const { undo: change, ...state } = await backend.call(op, args) as AppearanceState & { undo?: number | null }
      if (token === sent) publish({ state, error: null })
      await showStylesheet()
      return { undo: change == null ? null : () => undo(change) }
    } catch (err) {
      clearPreview()
      if (token === sent) publish({ error: message(err) })
      return false
    }
  }

  const onSystem = () => {
    syncMode()
    publishApplied()
  }
  queries.forEach((query) => query.addEventListener('change', onSystem))
  const onFocus = () => void refresh()
  window.addEventListener('focus', onFocus)
  // The whole page's appearance answers the browser's zoom shortcuts, unless the page used the key itself.
  let zoom: number | null = null // asked for and not yet in the state, so that quick presses add up
  const onKey = (event: KeyboardEvent) => {
    const { state } = snapshot
    if (event.defaultPrevented || !state?.zoom_available) return
    const from = zoom ?? state.settings.zoom
    const next = zoomFor(event, from)
    if (next === null) return
    event.preventDefault()
    if (next === from) return
    zoom = next
    void send('patch', { settings: { zoom: next } }).finally(() => { if (zoom === next) zoom = null })
  }
  if (!scope) window.addEventListener('keydown', onKey)
  const stopEvents = backend.onVersion?.((version) => {
    if (version !== shown || version !== snapshot.state?.version) void refresh()
  })
  syncMode()
  void refresh()

  return {
    subscribe(listener: () => void): Unsubscribe {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    snapshot: () => snapshot,
    refresh,
    /** The scoped element, once it is on the page (ui/ThemeScope.tsx). */
    attach(element: HTMLElement | null) {
      if (!scope) return
      root = element
      syncMode()
    },
    patch: (settings: Partial<AppearanceSettings>) => send('patch', { settings }),
    /** Copy a preset's settings, once; null is "No preset" and changes no setting. */
    applyPreset: (preset: string | null, sync = false) => send('apply', { preset, sync }),
    setSync: (on: boolean) => send('sync', { on }),
    /** Keep a color out of the preset, or let it follow the preset again. */
    setOwnColor: (setting: ColorSetting, on: boolean) => send('own_color', { setting, on }),
    /** Back to the preset, or without one to the app's own defaults. */
    reset: () => send('reset'),
    /** Save every setting as a new preset and select it. */
    createPreset: (name: string) => send('create_preset', { name }),
    renamePreset: (preset: string, name: string) => send('rename_preset', { preset, name }),
    /** Write the app's settings to its preset. */
    savePreset: () => send('save_preset'),
    /** A built-in preset as it came with the kit. */
    resetPreset: (preset: string) => send('reset_preset', { preset }),
    deletePreset: (preset: string) => send('delete_preset', { preset }),
    revealPresets: () => send('reveal'),
    rememberColor: (color: HexColor) => send('patch', { palette_add: [color] }),
    forgetColor: (color: HexColor) => send('patch', { palette_remove: [color] }),
    /** Show a value while its slider is dragged; the saved stylesheet replaces it. */
    preview(key: PreviewSetting, value: number) {
      for (const [name, text] of Object.entries(settingVars(key, value))) {
        root?.style.setProperty(name, text)
        previewed.add(name)
      }
    },
    stop() {
      queries.forEach((query) => query.removeEventListener('change', onSystem))
      window.removeEventListener('focus', onFocus)
      window.removeEventListener('keydown', onKey)
      stopEvents?.()
      if (scope) styleElement()?.remove()
    },
  }
}

/** A web app whose server answers /api/theme (routes.py). `headers` go with every change. */
export function httpBackend(options: { base?: string; headers?: Record<string, string> } = {}): Backend {
  const base = options.base ?? '/api/theme'
  return {
    async call(op, args = {}) {
      const res = op === 'state' ? await fetch(base, { cache: 'no-cache' })
        : await fetch(base, { method: 'POST', headers: { 'content-type': 'application/json', ...options.headers }, body: JSON.stringify({ op, args }) })
      const body = await res.json().catch(() => null) as { detail?: unknown } | null
      if (!res.ok) throw new Error(typeof body?.detail === 'string' ? body.detail : `${res.status} ${res.statusText}`)
      return body
    },
    async css() {
      const res = await fetch(`${base}.css`, { cache: 'no-cache' })
      if (!res.ok) throw new Error(`${res.status} ${res.statusText}`)
      return { css: await res.text(), version: (res.headers.get('ETag') ?? '').replace(/^W\/|"/g, '') }
    },
    // Closed while the tab is hidden; reopening sends the current version again.
    onVersion(listener) {
      let source: EventSource | null = null
      const update = () => {
        if (document.visibilityState === 'hidden') {
          source?.close()
          source = null
        } else if (!source) {
          source = new EventSource(`${base}/events`)
          source.addEventListener('version', (event) => listener((event as MessageEvent<string>).data))
        }
      }
      document.addEventListener('visibilitychange', update)
      update()
      return () => {
        document.removeEventListener('visibilitychange', update)
        source?.close()
      }
    },
  }
}

/**
 * A Tauri app with a `theme(op, args)` command and a `theme-version` event (README, "Tauri").
 * `invoke` and `listen` are the ones of @tauri-apps/api; `extra` goes with every call.
 */
export function tauriBackend(
  invoke: (command: string, args: Record<string, unknown>) => Promise<unknown>,
  listen: (event: string, handler: (event: { payload: unknown }) => void) => Promise<Unsubscribe>,
  options: { command?: string; extra?: Record<string, unknown>; accept?: (payload: unknown) => string | null } = {},
): Backend {
  const accept = options.accept ?? ((payload: unknown) => typeof payload === 'string' ? payload : null)
  return {
    async call(op, args = {}) {
      try {
        return await invoke(options.command ?? 'theme', { ...options.extra, op, args })
      } catch (err) {
        throw err instanceof Error ? err : new Error(String(err))
      }
    },
    onVersion(listener) {
      const stop = listen('theme-version', (event) => {
        const version = accept(event.payload)
        if (version !== null) listener(version)
      })
      return () => void stop.then((unlisten) => unlisten())
    },
  }
}

/** A color token as `#rrggbb` or `#rrggbbaa`, for canvas, 3D and terminal views. They cannot read
 * tokens themselves: `getPropertyValue` returns a token's formula, not its color. */
export function readColor(token: string, element: Element = document.documentElement): string {
  const probe = document.createElement('span')
  probe.style.cssText = `display: none; color: var(${token})`
  element.append(probe)
  const color = getComputedStyle(probe).color
  probe.remove()
  const context = new OffscreenCanvas(1, 1).getContext('2d')!
  context.fillStyle = color
  context.fillRect(0, 0, 1, 1)
  const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data
  return `#${[r, g, b, ...(a < 255 ? [a] : [])].map((part) => part.toString(16).padStart(2, '0')).join('')}`
}
