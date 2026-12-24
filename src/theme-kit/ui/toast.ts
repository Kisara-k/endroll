/**
 * Notifications (ui-kit README, "Toast"). Call `toast('Saved')` from anywhere; mount <Toasts />
 * (Toasts.tsx) once near the root. Success and info close after a few seconds, errors stay until dismissed.
 */
export type ToastKind = 'success' | 'info' | 'error'
export interface ToastItem { id: number; text: string; kind: ToastKind; leaving?: boolean }

const LEAVE = 150 // ms, as long as the toast's leaving animation (ui-kit.css)

let items: ToastItem[] = []
let nextId = 1
const listeners = new Set<() => void>()
const publish = (next: ToastItem[]) => { items = next; listeners.forEach((l) => l()) }

export function dismissToast(id: number) {
  publish(items.map((item) => (item.id === id ? { ...item, leaving: true } : item)))
  window.setTimeout(() => publish(items.filter((item) => item.id !== id)), LEAVE)
}

export function toast(text: string, kind: ToastKind = 'success') {
  const id = nextId++
  publish([...items.slice(-3), { id, text, kind }])
  if (kind !== 'error') window.setTimeout(() => dismissToast(id), 4500)
  return id
}

export function subscribeToasts(listener: () => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

export const currentToasts = () => items
