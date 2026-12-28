import { MoreHorizontal } from 'lucide-react'
import { useId, useRef, useState } from 'react'
import { DENSITY, TEXT_SIZE, ZOOM, type AppearanceSettings as Settings, type Density, type Mode, type NumberSetting, type PresetSummary, type SystemSwitch } from '../appearance'
import { ColorSwatch, SavedColorMenu } from './ColorPicker'
import { Combobox, Select } from './Combobox'
import { FieldRow } from './FieldRow'
import { installedFonts } from './fonts'
import { LevelSlider, type Level } from './LevelSlider'
import { LinkedSliders, type LinkedSliderRow } from './LinkedSliders'
import { Slider } from './Slider'
import { toast } from './toast'
import { ToggleBar } from './ToggleBar'
import { useAppearance, useReducedMotion } from './useAppearance'

const ACCENTS = [
  { label: 'Green', value: '#5fe0a8' }, { label: 'Blue', value: '#5b9cf5' }, { label: 'Amber', value: '#f5a25b' },
  { label: 'Rose', value: '#f06b8f' }, { label: 'Violet', value: '#a78bfa' },
]
const BACKGROUNDS = [
  { label: 'Green', value: '#2f6f5a' }, { label: 'Neutral', value: '#5f6368' }, { label: 'Blue', value: '#3d5a80' }, { label: 'Plum', value: '#6a4c7a' },
]
const MODES: { label: string; value: Mode }[] = [{ label: 'System', value: 'system' }, { label: 'Light', value: 'light' }, { label: 'Dark', value: 'dark' }]
const SWITCH: { label: string; value: SystemSwitch }[] = [{ label: 'System', value: 'system' }, { label: 'On', value: 'on' }, { label: 'Off', value: 'off' }]
const DENSITIES: Level<Density>[] = (Object.keys(DENSITY) as Density[]).map((value) => ({
  value, label: value[0].toUpperCase() + value.slice(1), marked: value === 'comfortable' || value === 'compact' || value === 'dense',
}))

/**
 * Every appearance setting of the app in the surrounding AppearanceProvider, its presets and a
 * working preview. Put it in a panel; every change applies and is saved at once.
 */
export function AppearanceSettings() {
  const { state, error, patch } = useAppearance()
  const reducedMotion = useReducedMotion()
  const id = useId()
  if (!state) return error ? <p className="field-problem" role="alert">{error}</p> : <p className="muted">Loading</p>
  const v = state.settings
  const switchRow = (key: 'animations' | 'transparency', label: string, systemOff: boolean) => (
    <FieldRow label={label} id={`${id}-${key}`} note={v[key] === 'system' && systemOff && 'Turned off in Windows settings'}>
      <ToggleBar aria-labelledby={`${id}-${key}`} value={v[key]} options={SWITCH} onChange={(value) => void patch({ [key]: value })} />
    </FieldRow>
  )
  const colorRow = (key: 'accent' | 'surface', label: string, choices: typeof ACCENTS) => (
    <FieldRow label={label} id={`${id}-${key}`}>
      <div className="swatches" role="group" aria-labelledby={`${id}-${key}`}>
        {choices.map((c) => <ColorSwatch key={c.value} label={c.label} color={c.value} selected={v[key] === c.value} onSelect={() => void patch({ [key]: c.value })} />)}
        <SavedColorMenu label={`Custom ${label.toLowerCase()}`} selection={choices.some((c) => c.value === v[key]) ? '' : v[key]}
          seed={v[key]} onSelect={(color) => void patch({ [key]: color })} />
      </div>
    </FieldRow>
  )
  return (
    <div className="stack">
      <PresetRows />
      <FieldRow label="Mode" id={`${id}-mode`}>
        <ToggleBar aria-labelledby={`${id}-mode`} value={v.mode} onChange={(mode) => void patch({ mode })} options={MODES} />
      </FieldRow>
      {switchRow('animations', 'Animations', reducedMotion)}
      {switchRow('transparency', 'Transparency effects', !state.transparency_available)}
      <FieldRow label="Increase contrast" htmlFor={`${id}-contrast`}>
        <input id={`${id}-contrast`} type="checkbox" role="switch" className="switch" checked={v.contrast === 'more'}
          onChange={(e) => void patch({ contrast: e.target.checked ? 'more' : 'standard' })} />
      </FieldRow>

      <h3 className="subhead">Text and layout</h3>
      <FieldRow label="Font" htmlFor={`${id}-font`}>
        <Combobox id={`${id}-font`} value={v.font} onChange={(font) => void patch({ font })} options={fontOptions(v.font)} />
      </FieldRow>
      {/* These apply on release: while dragging, the slider would move away from the pointer. */}
      <FieldRow label="Text size">
        <Slider aria-label="Text size" min={TEXT_SIZE.min} max={TEXT_SIZE.max} step={5} unit="%" value={v.text_size} onChange={(text_size) => void patch({ text_size })} />
      </FieldRow>
      {state.zoom_available && <FieldRow label="Zoom">
        <Slider aria-label="Zoom" min={ZOOM.min} max={ZOOM.max} step={5} unit="%" value={v.zoom} onChange={(zoom) => void patch({ zoom })} />
      </FieldRow>}
      <FieldRow label="Density">
        <LevelSlider aria-label="Density" value={v.density} onChange={(density) => void patch({ density })} levels={DENSITIES} />
      </FieldRow>

      <h3 className="subhead">Colors</h3>
      {colorRow('accent', 'Accent color', ACCENTS)}
      {colorRow('surface', 'Background color', BACKGROUNDS)}

      <h3 className="subhead">Corner rounding</h3>
      <Sliders what="corner rounding" max={20} unit="px" keys={['radius', 'field_corners', 'button_corners']} />
      <h3 className="subhead">Border strength</h3>
      <Sliders what="border strength" max={100} unit="%" keys={['panel_border', 'field_border', 'button_border']}
        fixed={v.contrast === 'more' ? { value: 100, note: 'Set by Increase contrast' } : undefined} />

      <h3 className="subhead">Preview</h3>
      <Preview />
      <SaveRow />
      {error && <p className="field-problem" role="alert">{error}</p>}
      {state.warnings.length > 0 && <ul className="theme-warnings" aria-label="Settings file problems">
        {state.warnings.map((w) => <li key={w}>{w}</li>)}
      </ul>}
    </div>
  )
}

/** The fonts to choose from. One set by hand in the settings file is listed too, installed or not. */
function fontOptions(current: string) {
  const names = installedFonts()
  const all = current === 'system' || names.includes(current) ? names : [current, ...names]
  return [{ value: 'system', label: 'Windows default' }, ...all.map((name) => ({ value: name, label: name }))]
}

/** Panels, fields and buttons, each of the last two linked to the one above or on its own. */
function Sliders({ what, max, unit, keys, fixed }: {
  what: string; max: number; unit: string; keys: [NumberSetting, NumberSetting, NumberSetting]
  /** What Increase contrast sets the field value to. */
  fixed?: LinkedSliderRow['fixed']
}) {
  const { state, patch, preview } = useAppearance()
  if (!state) return null
  return <LinkedSliders what={what} min={0} max={max} unit={unit} rows={keys.map((key, i) => ({
    label: ['Panels', 'Fields', 'Buttons'][i], value: state.effective[key], linked: i ? state.settings[key] === 'linked' : undefined,
    fixed: i === 1 ? fixed : undefined,
    onPreview: (value) => preview(key, value), onChange: (value) => void patch({ [key]: value ?? 'linked' } as Partial<Settings>),
  }))} />
}

function PresetRows() {
  const { state, applyPreset, setSync } = useAppearance()
  const id = useId()
  if (!state) return null
  const preset = state.presets.find((p) => p.id === state.preset) ?? null
  return (
    <>
      <FieldRow label="Preset" htmlFor={`${id}-preset`}>
        <div className="row">
          <Select id={`${id}-preset`} value={preset?.id ?? ''} onChange={(next) => void applyPreset(next || null, state.synced)}
            options={[{ value: '', label: 'No preset' }, ...state.presets.map((p) => ({ value: p.id, label: p.name }))]} />
          <PresetMenu preset={preset} />
          {preset && state.modified && <span className="muted">Changed</span>}
        </div>
      </FieldRow>
      <FieldRow label="Sync with preset" htmlFor={`${id}-sync`}>
        <input id={`${id}-sync`} type="checkbox" role="switch" className="switch" checked={state.synced} disabled={!preset}
          aria-describedby={`${id}-note`} onChange={(e) => void setSync(e.target.checked)} />
        <span className="muted" id={`${id}-note`}>
          {!preset ? 'Choose a preset first'
            : state.synced ? `Changes here and in ${preset.name} stay the same`
              : `${preset.name} was applied once`}
        </span>
      </FieldRow>
    </>
  )
}

/** Rename, reset or delete, and the folder for the chosen preset, in a popover beside the preset list. */
function PresetMenu({ preset }: { preset: PresetSummary | null }) {
  const { state, renamePreset, resetPreset, deletePreset, revealPresets } = useAppearance()
  const id = useId()
  const anchor = `--preset-menu-${id.replace(/[^a-zA-Z0-9]/g, '')}`
  const menu = useRef<HTMLDivElement>(null)
  const [name, setName] = useState(preset?.name ?? '')
  const [seen, setSeen] = useState(preset?.name)
  if (preset?.name !== seen) { setSeen(preset?.name); setName(preset?.name ?? '') }
  const close = () => menu.current?.hidePopover()
  return (
    <>
      <button type="button" className="btn ghost icon" popoverTarget={id} style={{ anchorName: anchor }} aria-label="Preset options" title="Preset options">
        <MoreHorizontal aria-hidden="true" />
      </button>
      <div ref={menu} id={id} popover="auto" className="popover menu preset-menu" style={{ positionAnchor: anchor }}>
        {preset && <form className="row" onSubmit={(e) => {
          e.preventDefault()
          if (name.trim() && name.trim() !== preset.name) void renamePreset(preset.id, name.trim()).then((ok) => { if (ok) toast('Preset renamed') })
          close()
        }}>
          <input className="input" value={name} maxLength={60} aria-label="Preset name" onChange={(e) => setName(e.target.value)} />
          <button className="btn" type="submit" disabled={!name.trim() || name.trim() === preset.name}>Rename</button>
        </form>}
        {preset && !preset.built_in && <button type="button" className="menu-item danger" onClick={() => {
          close()
          void deletePreset(preset.id).then((ok) => { if (ok) toast(`Preset "${preset.name}" deleted`) })
        }}>Delete preset</button>}
        {preset?.edited && <button type="button" className="menu-item" onClick={() => {
          close()
          void resetPreset(preset.id).then((ok) => { if (ok) toast('Preset reset to its original') })
        }}>Reset preset to original</button>}
        <button type="button" className="menu-item" title={state?.paths.presets} onClick={() => { close(); void revealPresets() }}>Open presets folder</button>
      </div>
    </>
  )
}

const SAMPLE_OPTIONS = ['Option 1', 'Option 2', 'Option 3'].map((label) => ({ value: label, label }))

/** Working sample controls: hover, focus, press and choose show what the settings above do. Nothing here is saved. */
function Preview() {
  const [selected, setSelected] = useState(true)
  const [option, setOption] = useState(SAMPLE_OPTIONS[0].value)
  return (
    <div className="row appearance-preview" role="group" aria-label="Preview">
      <button type="button" className="btn primary">Primary</button>
      <button type="button" className="btn">Secondary</button>
      <button type="button" className="chip" aria-pressed={selected} onClick={() => setSelected(!selected)}>Toggle</button>
      <span className="badge accent">12</span>
      <input className="input" style={{ width: 96 }} defaultValue="Text" autoComplete="off" aria-label="Sample text field" />
      <Select aria-label="Sample dropdown" value={option} onChange={setOption} options={SAMPLE_OPTIONS} />
      <label className="check"><input type="checkbox" defaultChecked />Check</label>
    </div>
  )
}

function SaveRow() {
  const { state, createPreset, savePreset, reset } = useAppearance()
  const [name, setName] = useState('')
  const preset = state?.presets.find((p) => p.id === state.preset)
  return (
    <form className="row" onSubmit={(e) => {
      e.preventDefault()
      const saved = name.trim()
      if (saved) { void createPreset(saved).then((ok) => { if (ok) toast(`Preset "${saved}" saved`) }); setName('') }
    }}>
      <input className="input" value={name} maxLength={60} placeholder="New preset name" aria-label="New preset name" onChange={(e) => setName(e.target.value)} />
      <button className="btn" type="submit" disabled={!name.trim()}>Save as new preset</button>
      {preset && state?.modified && <button className="btn" type="button"
        onClick={() => void savePreset().then((ok) => { if (ok) toast(`Preset "${preset.name}" saved`) })}>{`Save to ${preset.name}`}</button>}
      {state?.modified && <button className="btn ghost" type="button" onClick={() => void reset()}>{preset ? `Reset to ${preset.name}` : 'Reset to defaults'}</button>}
    </form>
  )
}
