import { useEffect, useRef, type RefObject } from 'react'

/**
 * Calls `onRelease` once when a range input is let go or moved with the keys. React's onChange fires all
 * the while it is dragged; the DOM's own "change" fires once. Returns the newest `onRelease`, for a caller
 * that also saves in another way.
 */
export function useRelease(range: RefObject<HTMLInputElement | null>, onRelease: (value: number) => void) {
  const latest = useRef(onRelease)
  useEffect(() => { latest.current = onRelease })
  useEffect(() => {
    const element = range.current
    if (!element) return
    const released = () => latest.current(Number(element.value))
    element.addEventListener('change', released)
    return () => element.removeEventListener('change', released)
  }, [range])
  return latest
}
