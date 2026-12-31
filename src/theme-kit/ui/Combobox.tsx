import { Check, ChevronDown } from 'lucide-react'
import { useEffect, useId, useRef, useState, type CSSProperties, type KeyboardEvent, type RefObject } from 'react'

export interface ComboboxOption {
  value: string; label: string
  /** Does something instead of being a choice, such as "Save as new preset…". A line sets it apart. */
  action?: boolean
}

interface DropdownProps {
  value: string; onChange: (value: string) => void; options: ComboboxOption[]
  id?: string; className?: string; style?: CSSProperties; disabled?: boolean; 'aria-label'?: string; 'aria-labelledby'?: string
}

const fold = (text: string) => text.toLowerCase().replace(/[\s_/,.-]+/g, ' ').trim()

/** Dropdown (ui-kit README, "Dropdown"): the kit's only way to choose one of a short list. */
export const Select = (props: DropdownProps) => <Dropdown {...props} search={false} />

/**
 * Searchable dropdown: for a list too long to scroll. Type to filter; the field shows the chosen
 * option, and the text typed is only a search.
 */
export const Combobox = (props: DropdownProps) => <Dropdown {...props} search />

/**
 * Both share one list and one set of keys: Up/Down, PageUp/PageDown, Enter to choose, Escape to
 * close. Without search, Space also opens and chooses, Home/End go to the ends and typing jumps to
 * the next option that starts with what was typed.
 */
function Dropdown({ value, onChange, options, id, className = '', style, disabled, search, 'aria-label': label, 'aria-labelledby': labelledBy }: DropdownProps & { search: boolean }) {
  const uid = useId().replace(/[^\w-]/g, '')
  const anchor = `--combobox-${uid}`
  const listId = `combobox-${uid}`
  const field = useRef<HTMLElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const typed = useRef({ text: '', at: 0 })
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [active, setActive] = useState(0)

  const selected = options.find((option) => option.value === value)
  const words = fold(query).split(' ').filter(Boolean)
  const shown = words.length ? options.filter((option) => { const text = fold(option.label); return words.every((word) => text.includes(word)) }) : options
  const current = Math.min(active, shown.length - 1)

  useEffect(() => {
    const element = list.current
    if (!element) return
    if (open && !element.matches(':popover-open')) element.showPopover()
    if (!open && element.matches(':popover-open')) element.hidePopover()
  }, [open])
  useEffect(() => {
    if (open) list.current?.querySelector('[data-active]')?.scrollIntoView({ block: 'nearest' })
  }, [open, current, query])

  const show = () => {
    if (open || disabled) return
    setQuery('')
    setActive(Math.max(0, options.findIndex((option) => option.value === value)))
    setOpen(true)
  }
  const close = () => { setOpen(false); setQuery('') }
  const choose = (option: ComboboxOption | undefined) => {
    close()
    if (option && option.value !== value) onChange(option.value)
  }
  const move = (to: number) => setActive(Math.max(0, Math.min(shown.length - 1, to)))
  const jump = (key: string) => {
    const now = performance.now()
    const text = now - typed.current.at < 700 ? typed.current.text + key : key
    typed.current = { text, at: now }
    const from = open ? current : options.findIndex((option) => option.value === value)
    // One letter moves on to the next match; more letters narrow from where the list stands.
    const order = options.map((_, i) => (i + from + (text.length > 1 ? 0 : 1) + options.length) % options.length)
    const found = order.find((i) => options[i].label.toLowerCase().startsWith(text.toLowerCase()))
    if (!open) show()
    if (found !== undefined) setActive(found)
  }

  const onKeyDown = (event: KeyboardEvent) => {
    const { key } = event
    const printable = key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey
    const handled = () => event.preventDefault()
    if (key === 'ArrowDown' || key === 'ArrowUp') {
      handled()
      if (open) move(current + (key === 'ArrowDown' ? 1 : -1))
      else show()
    } else if (open && key === 'PageDown') { handled(); move(current + 8) }
    else if (open && key === 'PageUp') { handled(); move(current - 8) }
    else if (open && key === 'Enter') { handled(); choose(shown[current]) }
    else if (open && key === 'Escape') { handled(); event.stopPropagation(); close() }
    else if (search) { if (!open && printable) show() }
    else if (key === 'Enter' || (key === ' ' && performance.now() - typed.current.at > 700)) { handled(); if (open) choose(shown[current]); else show() }
    else if (open && key === 'Home') { handled(); move(0) }
    else if (open && key === 'End') { handled(); move(shown.length - 1) }
    else if (printable) { handled(); jump(key) }
  }

  const common = {
    id, disabled, role: 'combobox', onKeyDown, onBlur: close,
    'aria-label': label, 'aria-labelledby': labelledBy, 'aria-expanded': open, 'aria-controls': listId,
    'aria-activedescendant': open && shown[current] ? `${listId}-${current}` : undefined,
  }
  return (
    <span className={`combobox${search ? '' : ' select'} ${className}`.trimEnd()} style={{ anchorName: anchor, ...style } as CSSProperties}>
      {search
        ? <input {...common} ref={field as RefObject<HTMLInputElement>} className="input" type="text" autoComplete="off" spellCheck={false} aria-autocomplete="list"
          value={open ? query : selected?.label ?? ''} placeholder={open ? selected?.label ?? 'Search' : undefined}
          onChange={(event) => { setQuery(event.target.value); setActive(0); setOpen(true) }} onMouseDown={show} />
        : <button {...common} ref={field as RefObject<HTMLButtonElement>} className="input" type="button" aria-haspopup="listbox"
          // Opens on press, as native dropdowns do. A click without a press comes from assistive technology.
          onMouseDown={(event) => { if (event.button !== 0) return; event.preventDefault(); field.current?.focus(); if (open) close(); else show() }}
          onClick={(event) => { if (event.detail === 0 && !open) show() }}>
          <span className="combobox-value">{selected?.label ?? ''}</span>
        </button>}
      <ChevronDown className="combobox-icon" aria-hidden="true" />
      <div ref={list} id={listId} popover="manual" role="listbox" aria-label={label} aria-labelledby={labelledBy}
        className="popover menu combobox-list" style={{ positionAnchor: anchor } as CSSProperties}
        onMouseDown={(event) => event.preventDefault() /* keep focus in the field */}
        onClick={(event) => event.preventDefault() /* a wrapping label must not pass the click on to the field */}>
        {open && shown.map((option, index) => (
          <div key={option.value} id={`${listId}-${index}`} role="option" className={`menu-item${option.action ? ' menu-action' : ''}`} aria-selected={option.value === value}
            data-active={index === current ? '' : undefined} onMouseMove={() => { if (index !== current) setActive(index) }}
            onClick={() => choose(option)}><span>{option.label}</span>{option.value === value && <Check aria-hidden="true" />}</div>
        ))}
        {open && shown.length === 0 && <div className="combobox-empty" role="status">No matches</div>}
      </div>
    </span>
  )
}
