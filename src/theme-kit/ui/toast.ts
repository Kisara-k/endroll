/**
 * Notifications (ui-kit README, "Toast"). Call `toast('Saved')` from anywhere; mount <Toasts />
 * (Toasts.tsx) once near the root. A change that can be taken back passes `undo`, which puts an Undo
 * button on it; one that fails throws an Error, or anything with a `message`, which is shown. Success and info close after a
 * few seconds, not while the pointer or the keyboard is on them; errors stay until dismissed.
 */
export type ToastKind = 'success' | 'info' | 'error'
export type Undo = () => void | Promise<void>
export interface ToastItem { id: number; text: string; kind: ToastKind; undo?: Undo; leaving?: boolean }

const LEAVE = 150 // ms, as long as the toast's leaving animation (ui-kit.css)
const SHOWN = 4500
const SHOWN_WITH_UNDO = 8000 // time to read it, decide and reach the button

let items: ToastItem[] = []
let nextId = 1
let held = false
const timers = new Map<number, number>()
const listeners = new Set<() => void>()
const publish = (next: ToastItem[]) => { items = next; listeners.forEach((l) => l()) }

function closeLater(item: ToastItem) {
  if (item.kind === 'error' || item.leaving || held) return
  timers.set(item.id, window.setTimeout(() => dismissToast(item.id), item.undo ? SHOWN_WITH_UNDO : SHOWN))
}

/** Keeps every notification open while the pointer or the keyboard is on them. */
export function holdToasts(on: boolean) {
  if (held === on) return
  held = on
  timers.forEach((timer) => window.clearTimeout(timer))
  timers.clear()
  if (!on) items.forEach(closeLater)
}

export function dismissToast(id: number) {
  window.clearTimeout(timers.get(id))
  timers.delete(id)
  publish(items.map((item) => (item.id === id ? { ...item, leaving: true } : item)))
  window.setTimeout(() => publish(items.filter((item) => item.id !== id)), LEAVE)
  holdToasts(false) // one that closes under the pointer or with the focus does not report either as gone
}

export function toast(text: string, kind: ToastKind = 'success', { undo }: { undo?: Undo | null } = {}) {
  const item: ToastItem = { id: nextId++, text, kind, undo: undo ?? undefined }
  publish([...items.slice(-3), item])
  closeLater(item)
  return item.id
}

/** Runs a notification's undo, once. */
export async function undoToast({ id, undo }: ToastItem) {
  dismissToast(id)
  try {
    await undo?.()
  } catch (err) {
    const message = typeof err === 'object' && err !== null && 'message' in err ? err.message : err // a Tauri command rejects with a plain object
    toast(String(message), 'error')
  }
}

export function subscribeToasts(listener: () => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

export const currentToasts = () => items
