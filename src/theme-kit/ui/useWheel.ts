import { useEffect, useRef, type RefObject } from 'react'

const PAUSE = 250 // ms without a wheel event that end one scroll
const NOTCH = 120 // wheelDeltaY of one notch, whatever the display scale and the Windows scroll setting; a touchpad sends smaller parts

// The current scroll and where it began. A page scrolled past a control keeps scrolling and changes nothing.
let began: EventTarget | null = null
let scroll = 0
let last = -Infinity
if (typeof document !== 'undefined') {
  document.addEventListener('wheel', (event) => {
    if (event.timeStamp - last > PAUSE) {
      began = event.target
      scroll++
    }
    last = event.timeStamp
  }, { capture: true, passive: true })
}

/** Calls `onStep` with 1 or -1 for each wheel notch up or down over the element, which then does not scroll the page. */
export function useWheel(element: RefObject<HTMLElement | null>, onStep: (direction: 1 | -1) => void, disabled = false) {
  const latest = useRef(onStep)
  useEffect(() => { latest.current = onStep })
  useEffect(() => {
    const target = element.current
    if (!target || disabled) return
    let rest = 0 // moved, and not yet a whole notch
    let counted = scroll
    const wheel = (event: WheelEvent) => {
      if (event.ctrlKey || !event.deltaY || !(began instanceof Node && target.contains(began))) return
      event.preventDefault()
      const moved = (event as WheelEvent & { wheelDeltaY?: number }).wheelDeltaY || -event.deltaY * 1.2
      if (counted !== scroll || rest * moved < 0) rest = 0
      counted = scroll
      rest += moved
      const direction = rest > 0 ? 1 : -1
      for (; Math.abs(rest) >= NOTCH; rest -= direction * NOTCH) latest.current(direction)
    }
    target.addEventListener('wheel', wheel, { passive: false })
    return () => target.removeEventListener('wheel', wheel)
  }, [element, disabled])
}
