import { Search, X } from 'lucide-react'
import { type Ref, useImperativeHandle, useRef } from 'react'

/**
 * Search field (ui-kit README): a magnifier, the text, and at the end the key that jumps to the field or, once
 * there is text, a button that clears it. Escape clears it too. The app itself listens for the key.
 */
export function SearchField({ value, onChange, label, placeholder = label, shortcut, id, title, ref, className = '' }: {
  value: string; onChange: (value: string) => void
  /** The accessible name, and the placeholder unless one is given. */
  label: string; placeholder?: string
  /** The key as it is printed on a keyboard, such as "/". */
  shortcut?: string
  id?: string; title?: string; className?: string
  /** The input itself, to focus it. */
  ref?: Ref<HTMLInputElement>
}) {
  const input = useRef<HTMLInputElement>(null)
  useImperativeHandle(ref, () => input.current as HTMLInputElement)
  return (
    <span className={`search-field ${className}`}>
      <Search aria-hidden="true" />
      <input ref={input} id={id} title={title} type="search" className="input" autoComplete="off" spellCheck={false} placeholder={placeholder}
        aria-label={label} aria-keyshortcuts={shortcut} value={value} onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== 'Escape' || !value) return
          event.preventDefault()
          event.stopPropagation() // the first Escape empties the field, the next one closes what it is in
          onChange('')
        }} />
      {value ? (
        <button type="button" className="btn ghost icon" aria-label="Clear search" title="Clear search"
          onClick={() => { onChange(''); input.current?.focus() }}><X aria-hidden="true" /></button>
      ) : shortcut && <kbd aria-hidden="true">{shortcut}</kbd>}
    </span>
  )
}
