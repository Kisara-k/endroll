import { createContext, useContext, useSyncExternalStore } from 'react'
import type { Appearance, AppearanceSnapshot } from '../appearance'

export const AppearanceContext = createContext<Appearance | null>(null)

/** The appearance of the surrounding AppearanceProvider: its state, and the functions that change it. */
export function useAppearance(): Appearance & AppearanceSnapshot {
  const appearance = useContext(AppearanceContext)
  if (!appearance) throw new Error('theme-kit: wrap the app in <AppearanceProvider appearance={createAppearance(...)}>')
  return { ...appearance, ...useSyncExternalStore(appearance.subscribe, appearance.snapshot) }
}

const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)')

/** The system asks for no animations. */
export function useReducedMotion(): boolean {
  return useSyncExternalStore((listener) => {
    const query = reducedMotion()
    query.addEventListener('change', listener)
    return () => query.removeEventListener('change', listener)
  }, () => reducedMotion().matches)
}
