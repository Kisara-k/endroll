import { Plus, Trash2 } from 'lucide-react'
import { HexColorPicker } from 'react-colorful'
import { useEffect, useId, useRef, useState, type ReactNode, type RefObject } from 'react'
import type { HexColor } from '../appearance'
import { isHexColor, normalizeHex } from './colors'
import { toast } from './toast'
import { useAppearance } from './useAppearance'
import { useWheel } from './useWheel'

function ColorEditor({ initial, onApply, onCancel }: { initial: HexColor; onApply: (color: HexColor) => void; onCancel: () => void }) {
  const { state, rememberColor } = useAppearance()
  const palette = state?.palette ?? []
  const [color, setColor] = useState(initial)
  const [text, setText] = useState<string>(initial)
  const [added, setAdded] = useState<HexColor>()
  const input = useRef<HTMLInputElement>(null)
  const errorId = useId()
  const hex = normalizeHex(text)
  const form = useRef<HTMLFormElement>(null)
  const hue = useRef<HTMLElement>(null)
  useEffect(() => {
    input.current?.focus({ preventScroll: true })
    hue.current = form.current?.querySelector<HTMLElement>('.react-colorful__hue .react-colorful__interactive') ?? null
  }, [])
  // The picker keeps its hue to itself, so a wheel step presses its arrow key.
  useWheel(hue, (direction) => hue.current?.dispatchEvent(new KeyboardEvent('keydown', { keyCode: direction > 0 ? 39 : 37, bubbles: true })))

  return (
    <form ref={form} className="color-editor" onSubmit={(event) => { event.preventDefault(); if (hex) onApply(hex) }}>
      <HexColorPicker color={color} onChange={(value) => {
        const next = normalizeHex(value)
        if (next) { setColor(next); setText(next) }
      }} />
      <div className="color-editor-field">
        <label><span>Hex color {!hex && <span id={errorId} className="color-error">Example: #336699</span>}</span>
          <input ref={input} className="input" value={text} aria-label="Hex color" autoComplete="off" spellCheck={false}
            aria-invalid={!hex} aria-describedby={!hex ? errorId : undefined}
            onChange={(event) => {
              const value = event.target.value
              setText(value)
              const next = normalizeHex(value)
              if (next) setColor(next)
            }} />
        </label>
        <span className="color-preview" style={{ background: color }} aria-hidden="true" />
      </div>
      <div className="color-editor-actions">
        <button type="button" className="btn color-add" disabled={!hex || palette.includes(hex)}
          onClick={() => { if (hex) { void rememberColor(hex); setAdded(hex) } }}>Save color</button>
        <button type="button" className="btn ghost" onClick={onCancel}>Cancel</button>
        <button type="submit" className="btn primary" disabled={!hex}>Apply</button>
      </div>
      <span className="sr-only" role="status">{added && `${added.toUpperCase()} added to your saved colors`}</span>
    </form>
  )
}

function ColorPopover({ label, color, seed, children, controlRef }: {
  label: string; color?: HexColor; seed: string; children: (initial: HexColor, close: () => void) => ReactNode
  controlRef?: RefObject<HTMLButtonElement | null>
}) {
  const id = useId()
  const anchor = `--color-${id.replace(/[^\w-]/g, '')}`
  const ownTrigger = useRef<HTMLButtonElement>(null)
  const trigger = controlRef ?? ownTrigger
  const restoreFocus = useRef(false)
  const [initial, setInitial] = useState<HexColor>()
  const close = () => document.getElementById(id)?.hidePopover()
  const cssToken = seed.startsWith('--')

  return (
    <>
      <button ref={trigger} type="button" className={`swatch${color ? ' swatch-current' : ' swatch-add'}`} aria-label={label}
        style={{ anchorName: anchor, background: color }} popoverTarget={id}>
        {!color && <Plus aria-hidden="true" />}
      </button>
      <div id={id} role="group" aria-label={label} popover="auto" className="popover"
        style={{ positionAnchor: anchor }} onBeforeToggle={(event) => {
          if (event.target !== event.currentTarget) return
          if (event.newState === 'closed') restoreFocus.current = event.currentTarget.contains(document.activeElement)
        }} onToggle={(event) => {
          if (event.target !== event.currentTarget) return
          if (event.newState === 'open') {
            const value = cssToken ? getComputedStyle(event.currentTarget).getPropertyValue(seed) : seed
            setInitial(normalizeHex(value) ?? '#426778')
          } else {
            setInitial(undefined)
            const focused = document.activeElement
            if (restoreFocus.current && (focused === document.body || event.currentTarget.contains(focused))) {
              trigger.current?.focus({ preventScroll: true })
            }
          }
        }}>
        {initial && children(initial, close)}
      </div>
    </>
  )
}

export function ColorSwatch({ label, color, selected, onSelect }: {
  label: string; color: string; selected: boolean; onSelect: () => void
}) {
  return <button type="button" className="swatch" aria-label={label} aria-pressed={selected}
    style={{ background: color }} onClick={onSelect} />
}

function AddColor({ seed, onSelect, controlRef }: {
  seed: string; onSelect: (color: HexColor) => void; controlRef: RefObject<HTMLButtonElement | null>
}) {
  return <ColorPopover label="Custom color" seed={seed} controlRef={controlRef}>
    {(initial, close) => <ColorEditor initial={initial} onCancel={close} onApply={(color) => { close(); onSelect(color) }} />}
  </ColorPopover>
}

function SavedSwatch({ hex, selected, onSelect, onDelete }: {
  hex: HexColor; selected: boolean; onSelect: () => void; onDelete: () => void
}) {
  const { forgetColor } = useAppearance()
  const id = useId()
  const anchor = `--swatch-${id.replace(/[^\w-]/g, '')}`
  const trigger = useRef<HTMLButtonElement>(null)
  const menu = useRef<HTMLDivElement>(null)
  const remove = useRef<HTMLButtonElement>(null)
  const label = `Color ${hex.toUpperCase()}`
  const open = () => {
    menu.current?.showPopover({ source: trigger.current ?? undefined })
    remove.current?.focus({ preventScroll: true })
  }
  return <>
    <button ref={trigger} type="button" className="swatch" aria-label={label} aria-pressed={selected}
      aria-keyshortcuts="Shift+F10" aria-description="Right-click or press Shift+F10 for options"
      style={{ background: hex, anchorName: anchor }} onClick={onSelect}
      onContextMenu={(event) => { event.preventDefault(); open() }}
      onKeyDown={(event) => {
        if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) { event.preventDefault(); open() }
      }} />
    <div ref={menu} className="popover swatch-menu" role="menu" aria-label={`${label} options`} popover="auto"
      style={{ positionAnchor: anchor }} onKeyDown={(event) => {
        if (event.key !== 'Escape') return
        event.preventDefault()
        menu.current?.hidePopover()
        trigger.current?.focus({ preventScroll: true })
      }}>
      <button ref={remove} type="button" className="menu-item danger" role="menuitem" onClick={() => {
        menu.current?.hidePopover()
        void forgetColor(hex).then((done) => { if (done) toast(`${label} deleted`, 'success', done) })
        onDelete()
      }}><Trash2 aria-hidden="true" />Delete color</button>
    </div>
  </>
}

export function ColorPalette({ seed, selected, onSelect, children }: {
  seed: string; selected?: HexColor; onSelect: (color: HexColor) => void; children?: ReactNode
}) {
  const palette = useAppearance().state?.palette ?? []
  const addButton = useRef<HTMLButtonElement>(null)
  const selectedHex = selected && normalizeHex(selected)
  return <div className="palette-row">
    <div className="swatches palette-swatches">
      {children}
      {palette.map((hex) => <SavedSwatch key={hex} hex={hex} selected={selectedHex === hex}
        onSelect={() => onSelect(hex)} onDelete={() => addButton.current?.focus({ preventScroll: true })} />)}
    </div>
    <AddColor seed={seed} onSelect={onSelect} controlRef={addButton} />
  </div>
}

export function SavedColorMenu({ label, seed, selection, onSelect }: {
  label: string; seed: string; selection: string; onSelect: (color: HexColor) => void
}) {
  const selected = isHexColor(selection) ? selection : undefined
  return <ColorPopover label={label} color={selected} seed={selected ?? seed}>
    {(initial, close) => <SavedColorContent initial={initial} selected={selected} close={close} onSelect={onSelect} />}
  </ColorPopover>
}

function SavedColorContent({ initial, selected, close, onSelect }: {
  initial: HexColor; selected?: HexColor; close: () => void; onSelect: (color: HexColor) => void
}) {
  const palette = useAppearance().state?.palette ?? []
  const [showPalette] = useState(() => palette.length > 0)
  const apply = (color: HexColor) => { close(); onSelect(color) }
  return showPalette ? <ColorPalette seed={initial} selected={selected} onSelect={apply} />
    : <ColorEditor initial={initial} onCancel={close} onApply={apply} />
}
