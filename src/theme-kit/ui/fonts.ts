/** Fonts that read well at interface sizes, from Windows and from common downloads. */
const FONTS = [
  'Aptos', 'Arial', 'Atkinson Hyperlegible', 'Bahnschrift', 'Calibri', 'Cambria', 'Candara', 'Cascadia Code', 'Consolas', 'Corbel',
  'Fira Sans', 'Georgia', 'IBM Plex Sans', 'Inter', 'JetBrains Mono', 'Lato', 'Lexend', 'Noto Sans', 'Nunito', 'Open Sans', 'OpenDyslexic',
  'Roboto', 'Segoe UI', 'Sitka Text', 'Source Sans 3', 'Tahoma', 'Times New Roman', 'Trebuchet MS', 'Ubuntu', 'Verdana', 'Work Sans',
]

let found: string[] | undefined

/** Those of them that are installed. A missing font falls back, so its text is as wide as the fallback's. */
export function installedFonts(): string[] {
  if (found) return found
  const context = document.createElement('canvas').getContext('2d')
  if (!context) return []
  const width = (family: string) => {
    context.font = `72px ${family}`
    return context.measureText('mmmmwwwwiiiill10&Qg').width
  }
  const fallbacks = ['monospace', 'serif'].map((name) => ({ name, width: width(name) }))
  return found = FONTS.filter((font) => fallbacks.some((fallback) => width(`"${font}", ${fallback.name}`) !== fallback.width))
}
