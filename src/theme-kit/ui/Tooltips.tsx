import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties } from 'react'
import { createPortal } from 'react-dom'

const triggerSelector = '[data-tooltip], [title]'
const delay = 350
const hideDelay = 120
const warm = 300 // after a tooltip closes, the next one opens at once and without motion
const gap = 8

const isIconButton = (element: Element) => element.matches('button, a') && !element.textContent.trim()

type Target = { anchor: Element; text: string; instant?: boolean }
type Placement = { left: number; top: number; arrow: number; below: boolean; corner: boolean }

/**
 * Give built-in titles and explicit data-tooltip triggers one themed, delegated tooltip. It shows for
 * the control under the pointer, or for keyboard focus; its text follows the trigger's attributes.
 * An icon button has it off its bottom right corner, or bottom left without room there, so that it
 * never covers the icon below; anything else has it centered.
 */
export function Tooltips() {
  const id = useId()
  const [target, setTarget] = useState<Target | null>(null)
  const [placement, setPlacement] = useState<Placement | null>(null)
  const tooltip = useRef<HTMLDivElement>(null)

  useEffect(() => {
    // The tooltip follows the pointer, or keyboard focus when nothing is hovered. A click changes
    // neither, so the tooltip stays while the pointer is on the control and goes when it leaves.
    let hovered: Element | null = null
    let focused: Element | null = null // keyboard focus only
    let dismissed: Element | null = null // Escape: hidden until the pointer and focus have both left it
    let active: Element | null = null // the trigger the tooltip is for, shown or waiting out the delay
    let visible = false
    let title: string | null = null // the active trigger's native title, held back so the browser's own tooltip stays away
    let timer = 0
    let closeTimer = 0
    let closedAt = -Infinity
    let instant = false

    const removeDescription = (anchor: Element) => {
      const ids = (anchor.getAttribute('aria-describedby') ?? '').split(/\s+/).filter((value) => value && value !== id)
      if (ids.length) anchor.setAttribute('aria-describedby', ids.join(' '))
      else anchor.removeAttribute('aria-describedby')
    }

    /** Read the active trigger's text again; runs whenever its data-tooltip or title changes. */
    const sync = () => {
      if (!active) return
      const own = active.getAttribute('title')
      if (own !== null) {
        title = own
        active.removeAttribute('title')
      }
      if (!visible) return
      // Not over the menu, list or calendar its own trigger has opened.
      const open = active.getAttribute('aria-expanded') === 'true'
        || (active instanceof HTMLButtonElement && !!active.popoverTargetElement?.matches(':popover-open'))
      const text = open ? '' : (active.getAttribute('data-tooltip') ?? title)?.trim()
      setTarget(text ? { anchor: active, text, instant } : null)
    }
    const watcher = new MutationObserver(sync)

    const release = () => {
      if (!active) return
      watcher.disconnect()
      removeDescription(active)
      if (title !== null && !active.hasAttribute('title')) active.setAttribute('title', title)
      if (visible) closedAt = performance.now()
      active = null
      title = null
      visible = false
      setTarget(null)
      setPlacement(null)
    }

    const update = () => {
      window.clearTimeout(closeTimer)
      const next = hovered ?? focused
      if (next === active) return
      window.clearTimeout(timer)
      release()
      if (!next || next === dismissed) return
      active = next
      watcher.observe(next, { attributes: true, attributeFilter: ['data-tooltip', 'title', 'aria-expanded'] })
      sync()
      instant = performance.now() - closedAt < warm
      timer = window.setTimeout(() => {
        if (!next.isConnected) return
        const ids = next.getAttribute('aria-describedby')
        next.setAttribute('aria-describedby', ids ? `${ids} ${id}` : id)
        visible = true
        sync()
      }, next === focused || instant ? 0 : delay)
    }

    const forgetDismissed = () => {
      if (dismissed && dismissed !== hovered && dismissed !== focused) dismissed = null
    }

    const findTrigger = (node: EventTarget | null) => {
      if (!(node instanceof Element)) return null
      // The active trigger has lost its title, and the tooltip itself counts as part of it.
      if (active?.contains(node) || tooltip.current?.contains(node)) return active
      return node.closest(triggerSelector)
    }

    const onPointerOver = (event: PointerEvent) => {
      if (event.pointerType === 'touch') return
      const next = findTrigger(event.target)
      if (next === hovered) return
      hovered = next
      update()
    }
    const onPointerOut = (event: PointerEvent) => {
      if (event.pointerType === 'touch') return
      const next = findTrigger(event.relatedTarget)
      if (next === hovered) return
      hovered = next
      forgetDismissed()
      // A short grace period lets the pointer cross the gap onto the tooltip.
      if (!hovered && !focused && visible) closeTimer = window.setTimeout(update, hideDelay)
      else update()
    }
    const onFocusIn = (event: FocusEvent) => {
      const target = event.target
      focused = target instanceof Element && target.matches(':focus-visible') ? findTrigger(target) : null
      forgetDismissed()
      update()
    }
    const onFocusOut = () => {
      focused = null
      forgetDismissed()
      update()
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || !active) return
      dismissed = active
      window.clearTimeout(timer)
      release()
    }
    const onBlur = () => {
      hovered = null
      focused = null
      dismissed = null
      update()
    }

    document.addEventListener('pointerover', onPointerOver)
    document.addEventListener('pointerout', onPointerOut)
    document.addEventListener('focusin', onFocusIn)
    document.addEventListener('focusout', onFocusOut)
    document.addEventListener('toggle', sync, true) // a popover opened or closed
    document.addEventListener('keydown', onKeyDown, true)
    window.addEventListener('blur', onBlur)
    return () => {
      document.removeEventListener('pointerover', onPointerOver)
      document.removeEventListener('pointerout', onPointerOut)
      document.removeEventListener('focusin', onFocusIn)
      document.removeEventListener('focusout', onFocusOut)
      document.removeEventListener('toggle', sync, true)
      document.removeEventListener('keydown', onKeyDown, true)
      window.removeEventListener('blur', onBlur)
      window.clearTimeout(timer)
      window.clearTimeout(closeTimer)
      release()
    }
  }, [id])

  useLayoutEffect(() => {
    if (!target || !tooltip.current) return
    const element = tooltip.current
    // The top layer, above an open modal dialog; opened again for each trigger, as the newest is on top.
    if (element.matches(':popover-open')) element.hidePopover()
    element.showPopover()
    const update = () => {
      if (!target.anchor.isConnected) {
        setTarget(null)
        return
      }
      const anchor = target.anchor.getBoundingClientRect()
      const viewportWidth = document.documentElement.clientWidth
      const viewportHeight = document.documentElement.clientHeight
      if (anchor.bottom <= 0 || anchor.top >= viewportHeight || anchor.right <= 0 || anchor.left >= viewportWidth) {
        setPlacement(null)
        return
      }
      const { offsetWidth: width, offsetHeight: height } = element
      if (isIconButton(target.anchor)) {
        const right = anchor.right + width + gap <= viewportWidth || anchor.left - width < gap
        const below = anchor.bottom + height + gap <= viewportHeight
        setPlacement({
          left: right ? Math.min(anchor.right, viewportWidth - width - gap) : anchor.left - width,
          top: below ? anchor.bottom + gap / 2 : Math.max(gap, anchor.top - height - gap / 2),
          arrow: right ? 0 : width, below, corner: true,
        })
        return
      }
      const center = anchor.left + anchor.width / 2
      const left = Math.min(Math.max(gap, center - width / 2), viewportWidth - width - gap)
      const below = anchor.bottom + height + 2 * gap <= viewportHeight
      const top = below ? anchor.bottom + gap : Math.max(gap, anchor.top - height - gap)
      const arrow = Math.max(gap, Math.min(width - gap, center - left))
      setPlacement({ left, top, arrow, below, corner: false })
    }
    update()
    const observer = new ResizeObserver(update)
    observer.observe(element)
    observer.observe(target.anchor)
    window.addEventListener('resize', update)
    window.addEventListener('scroll', update, true)
    return () => {
      observer.disconnect()
      window.removeEventListener('resize', update)
      window.removeEventListener('scroll', update, true)
    }
  }, [target])

  if (!target) return null
  const color = target.anchor.getAttribute('data-tooltip-color')
  const style = { left: placement?.left, top: placement?.top, '--tooltip-arrow': `${placement?.arrow ?? 0}px`, '--tooltip-color': color ?? undefined } as CSSProperties
  return createPortal(
    <div id={id} ref={tooltip} role="tooltip" popover="manual" className="tooltip anchored-tooltip"
      data-below={placement?.below || undefined} data-corner={placement?.corner || undefined} data-ready={!!placement} data-instant={target.instant || undefined} style={style}>
      {color && <span className="tooltip-color" aria-hidden="true" />}
      {target.text}
    </div>,
    document.body,
  )
}
