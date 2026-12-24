import { useEffect, useRef, type ComponentProps, type ReactNode } from 'react'
import type { Appearance } from '../appearance'
import { AppearanceContext } from './useAppearance'

/** Gives everything below it the appearance to read and change. An app wraps itself in one. */
export function AppearanceProvider({ appearance, children }: { appearance: Appearance; children: ReactNode }) {
  return <AppearanceContext.Provider value={appearance}>{children}</AppearanceContext.Provider>
}

/** An area that looks like another app: `appearance` is that app's, created with the same `scope`. */
export function ThemeScope({ appearance, scope, ...rest }: ComponentProps<'div'> & { appearance: Appearance; scope: string }) {
  const element = useRef<HTMLDivElement>(null)
  useEffect(() => {
    appearance.attach(element.current)
    return () => appearance.attach(null)
  }, [appearance])
  return <AppearanceContext.Provider value={appearance}><div ref={element} data-theme-scope={scope} {...rest} /></AppearanceContext.Provider>
}
