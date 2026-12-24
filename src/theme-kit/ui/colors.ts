import type { HexColor } from '../appearance'

export function isHexColor(value: unknown): value is HexColor {
  return typeof value === 'string' && value.length === 7 && /^#[\da-f]{6}$/i.test(value)
}

export function normalizeHex(value: string): HexColor | undefined {
  const digits = value.trim().replace(/^#/, '').toLowerCase()
  const hex = `#${digits.length === 3 ? [...digits].map((digit) => digit.repeat(2)).join('') : digits}`
  return isHexColor(hex) ? hex : undefined
}
