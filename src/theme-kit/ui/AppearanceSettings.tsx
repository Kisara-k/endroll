import { createLucideIcon, MoreHorizontal } from 'lucide-react'
import { useId, useRef, useState, type RefObject } from 'react'
import { DENSITY, TEXT_SIZE, ZOOM, together, type AppearanceSettings as Settings, type ColorSetting, type Density, type Mode, type NumberSetting, type PresetSummary, type SystemSwitch } from '../appearance'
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
  { label: 'Green', value: '#5fe0a8' }, { label: 'Blue', value: '#5b9cf5' }, { label: 'Orange', value: '#f5a25b' },
  { label: 'Pink', value: '#f06b8f' }, { label: 'Purple', value: '#a78bfa' },
]
// In the order of ACCENTS: each background stands under the accent it goes with.
const BACKGROUNDS = [
  { label: 'Green', value: '#2f6f5a' }, { label: 'Blue', value: '#3d5a80' }, { label: 'Brown', value: '#7a5a3d' },
  { label: 'Gray', value: '#5f6368' }, { label: 'Purple', value: '#6a4c7a' },
]
const MODES: { label: string; value: Mode }[] = [{ label: 'System', value: 'system' }, { label: 'Light', value: 'light' }, { label: 'Dark', value: 'dark' }]
const SWITCH: { label: string; value: SystemSwitch }[] = [{ label: 'System', value: 'system' }, { label: 'On', value: 'on' }, { label: 'Off', value: 'off' }]
// Lucide's lock and lock-open with a narrower body, 14 wide instead of 18.
const LOCK_BODY = { width: 14, height: 11, x: 5, y: 11, rx: 2, key: 'body' }
const Lock = createLucideIcon('lock', [['rect', LOCK_BODY], ['path', { d: 'M7 11V7a5 5 0 0 1 10 0v4', key: 'shackle' }]])
const LockOpen = createLucideIcon('lock-open', [['rect', LOCK_BODY], ['path', { d: 'M7 11V7a5 5 0 0 1 9.9-1', key: 'shackle' }]])
const DENSITIES: Level<Density>[] = (Object.keys(DENSITY) as Density[]).map((value) => ({
  value, label: value[0].toUpperCase() + value.slice(1), marked: value === 'comfortable' || value === 'compact' || value === 'dense',
}))

/**
 * Every appearance setting of the app in the surrounding AppearanceProvider, its presets and a
 * working preview. Put it in a panel; every change applies and is saved at once. The lock beside
 * a color keeps it out of the preset.
 */
export function AppearanceSettings() {
  const { state, error, patch, preview, setOwnColor } = useAppearance()
  const reducedMotion = useReducedMotion()
  const id = useId()
  if (!state) return error ? <p className="field-problem" role="alert">{error}</p> : <p className="muted">Loading</p>
  const v = state.settings
  const switchRow = (key: 'animations' | 'transparency', label: string, systemOff: boolean) => (
    <FieldRow label={label} id={`${id}-${key}`} note={v[key] === 'system' && systemOff && 'Turned off in Windows settings'}>
      <ToggleBar aria-labelledby={`${id}-${key}`} value={v[key]} options={SWITCH} onChange={(value) => void patch({ [key]: value })} />
    </FieldRow>
  )
  // The link toggle's look with an icon of its own: a link means the value of the row above.
  const lockToggle = (key: ColorSetting, name: string, locked: boolean) => (
    <button type="button" className="link-toggle" aria-pressed={locked} aria-label={`Exclude ${name} from the preset`}
      data-tooltip={locked ? 'Include in preset' : 'Exclude from preset'}
      onClick={() => void setOwnColor(key, !locked)}>
      {locked ? <Lock aria-hidden="true" /> : <LockOpen aria-hidden="true" />}
    </button>
  )
  const colorRow = (key: ColorSetting, label: string, choices: typeof ACCENTS) => (
    <FieldRow label={label} id={`${id}-${key}`} note={state.own_colors.includes(key) ? 'Excluded from preset' : 'Included in preset'}>
      <div className="swatches" role="group" aria-labelledby={`${id}-${key}`}>
        {choices.map((c) => <ColorSwatch key={c.value} label={c.label} color={c.value} selected={v[key] === c.value} onSelect={() => void patch({ [key]: c.value })} />)}
        <SavedColorMenu label={`Custom ${label.toLowerCase()}`} selection={choices.some((c) => c.value === v[key]) ? '' : v[key]}
          seed={v[key]} onSelect={(color) => void patch({ [key]: color })} />
      </div>
      {lockToggle(key, label.toLowerCase(), state.own_colors.includes(key))}
    </FieldRow>
  )
  const scrollbarRow = (key: 'scrollbar_opacity' | 'scrollbar_highlight', label: string) => (
    <FieldRow label={label}>
      <Slider aria-label={`Scrollbar ${label.toLowerCase()}`} min={0} max={100} unit="%" value={v[key]}
        onPreview={(value) => preview(key, value)} onChange={(value) => void patch({ [key]: value })} />
    </FieldRow>
  )
  return (
    <div className="stack field-rows">
      <FieldRow label="Preview"><Preview /></FieldRow>
      <PresetRows />
      <FieldRow label="Mode" id={`${id}-mode`}>
        <ToggleBar aria-labelledby={`${id}-mode`} value={v.mode} onChange={(mode) => void patch({ mode })} options={MODES} />
      </FieldRow>
      {switchRow('animations', 'Animation effects', reducedMotion)}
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
      <h3 className="subhead">Border opacity</h3>
      <Sliders what="border opacity" max={100} unit="%" keys={['panel_border', 'field_border', 'button_border']}
        fixed={v.contrast === 'more' ? { value: 100, note: 'Always 100% while Increase contrast is on' } : undefined} />

      <h3 className="subhead">Scrollbars</h3>
      {scrollbarRow('scrollbar_opacity', 'Opacity')}
      {scrollbarRow('scrollbar_highlight', 'Opacity on hover')}

      {error && <p className="field-problem" role="alert">{error}</p>}
      {state.warnings.length > 0 && <ul className="theme-warnings" aria-label="Problems with the settings files">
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
    label: ['Panels', 'Input fields', 'Buttons'][i], value: state.effective[key], linked: i ? state.settings[key] === 'linked' : undefined,
    fixed: i === 1 ? fixed : undefined,
    onPreview: (value) => preview(key, value), onChange: (value) => void patch({ [key]: value ?? 'linked' } as Partial<Settings>),
  }))} />
}

const NEW_PRESET = '+' // no preset id: those are letters, digits and dashes

function PresetRows() {
  const { state, applyPreset, savePreset, reset, setSync } = useAppearance()
  const id = useId()
  const newPreset = useRef<HTMLDivElement>(null)
  const syncChoice = useRef<HTMLDivElement>(null)
  const pressedOpen = useRef(false) // the press itself closes the popover, before the switch reports the click
  if (!state) return null
  const preset = state.presets.find((p) => p.id === state.preset) ?? null
  const apply = async (next: string | null) => {
    const lost = next !== null && state.modified // settings that are in no preset
    const done = await applyPreset(next, state.synced)
    if (done && lost) toast(`Preset "${state.presets.find((p) => p.id === next)?.name}" applied`, 'success', done)
  }
  const anchor = (name: string) => `--${name}-${id.replace(/[^a-zA-Z0-9]/g, '')}`
  return (
    <>
      <FieldRow label="Preset" htmlFor={`${id}-preset`}>
        <div className="row field-fill" style={{ anchorName: anchor('preset') }}>
          <Select id={`${id}-preset`} value={preset?.id ?? ''}
            onChange={(next) => { if (next === NEW_PRESET) newPreset.current?.showPopover(); else void apply(next || null) }}
            options={[{ value: '', label: 'No preset' }, ...state.presets.map((p) => ({ value: p.id, label: p.name })),
              { value: NEW_PRESET, label: 'Save as new preset…', action: true }]} />
          <PresetMenu preset={preset} />
          {preset && state.modified && <span className="muted">Modified</span>}
          {preset && state.modified && <button className="btn" type="button" data-tooltip={`Save your changes to ${preset.name}`}
            onClick={() => void savePreset().then((done) => { if (done) toast(`Preset "${preset.name}" updated`, 'success', done) })}>Update preset</button>}
          {state.modified && <button className="btn ghost" type="button" onClick={() => void reset().then((done) => { if (done) toast(preset ? 'Changes discarded' : 'Default settings restored', 'success', done) })}
            data-tooltip={preset ? `Go back to the settings saved in ${preset.name}` : undefined}>{preset ? 'Discard changes' : 'Reset to defaults'}</button>}
        </div>
        <NewPreset ref={newPreset} anchor={anchor('preset')} />
      </FieldRow>
      <FieldRow label="Sync with preset" htmlFor={`${id}-sync`}>
        <input id={`${id}-sync`} type="checkbox" role="switch" className="switch" checked={state.synced} disabled={!preset}
          aria-describedby={`${id}-note`} style={{ anchorName: anchor('sync') }}
          onPointerDown={() => { pressedOpen.current = !!syncChoice.current?.matches(':popover-open') }}
          onChange={(e) => {
            if (state.synced) void setSync(false)
            else if (pressedOpen.current || syncChoice.current?.matches(':popover-open')) syncChoice.current?.hidePopover()
            else syncChoice.current?.showPopover({ source: e.currentTarget })
            pressedOpen.current = false
          }} />
        <span className="muted" id={`${id}-note`}>
          {!preset ? 'Select a preset first'
            : state.synced ? `Your changes are saved to ${preset.name} automatically`
              : `Your changes aren't saved to ${preset.name} automatically`}
        </span>
        {preset && <SyncChoice ref={syncChoice} anchor={anchor('sync')} preset={preset} modified={state.modified} />}
      </FieldRow>
    </>
  )
}

/** What sync does and, when the settings differ, which ones to keep. Nothing changes until a choice is made. */
function SyncChoice({ ref, anchor, preset, modified }: {
  ref: RefObject<HTMLDivElement | null>; anchor: string; preset: PresetSummary; modified: boolean
}) {
  const { savePreset, setSync } = useAppearance()
  const id = useId()
  const close = () => ref.current?.hidePopover()
  const start = async (keepMine: boolean) => {
    close()
    const saved = keepMine ? await savePreset() : { undo: null }
    const synced = saved && await setSync(true)
    if (synced && modified) toast(`Synced with ${preset.name}`, 'success', together([saved, synced]))
  }
  return (
    <div ref={ref} popover="auto" role="dialog" aria-labelledby={id} className="popover popover-form" style={{ positionAnchor: anchor }}>
      <strong id={id}>{`Sync with ${preset.name}?`}</strong>
      <p>{`Changes you make here will be saved to ${preset.name} and used by every app synced with it. Changes made to ${preset.name} in other apps will appear here.`}</p>
      {modified && <>
        <p>{`Your settings are different from ${preset.name}. Which ones do you want to keep?`}</p>
        <button type="button" className="btn choice" onClick={() => void start(false)}>
          {`Keep ${preset.name}'s settings`}<span>Your changes here will be lost</span>
        </button>
        <button type="button" className="btn choice" onClick={() => void start(true)}>
          Keep my settings<span>{`${preset.name} and every app synced with it will change`}</span>
        </button>
      </>}
      <div className="popover-actions">
        <button type="button" className="btn ghost" onClick={close}>Cancel</button>
        {!modified && <button type="button" className="btn primary" onClick={() => void start(false)}>Turn on sync</button>}
      </div>
    </div>
  )
}

/** Names and saves the current settings as a new preset. */
function NewPreset({ ref, anchor }: { ref: RefObject<HTMLDivElement | null>; anchor: string }) {
  const { createPreset } = useAppearance()
  const id = useId()
  const [name, setName] = useState('')
  const input = useRef<HTMLInputElement>(null)
  const close = () => ref.current?.hidePopover()
  return (
    <div ref={ref} popover="auto" role="dialog" aria-labelledby={id} className="popover popover-form" style={{ positionAnchor: anchor }}
      onToggle={(e) => { if (e.newState === 'open') input.current?.focus(); else setName('') }}>
      <strong id={id}>Save as new preset</strong>
      <form onSubmit={(e) => {
        e.preventDefault()
        const saved = name.trim()
        if (!saved) return
        close()
        void createPreset(saved).then((done) => { if (done) toast(`Preset "${saved}" saved`, 'success', done) })
      }}>
        <input ref={input} className="input" value={name} maxLength={60} placeholder="Preset name" aria-label="Preset name" autoComplete="off"
          onChange={(e) => setName(e.target.value)} />
        <div className="popover-actions">
          <button type="button" className="btn ghost" onClick={close}>Cancel</button>
          <button type="submit" className="btn primary" disabled={!name.trim()}>Save</button>
        </div>
      </form>
    </div>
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
          if (name.trim() && name.trim() !== preset.name) void renamePreset(preset.id, name.trim()).then((done) => { if (done) toast('Preset renamed', 'success', done) })
          close()
        }}>
          <input className="input" value={name} maxLength={60} aria-label="Preset name" onChange={(e) => setName(e.target.value)} />
          <button className="btn" type="submit" disabled={!name.trim() || name.trim() === preset.name}>Rename</button>
        </form>}
        {preset && !preset.built_in && <button type="button" className="menu-item danger" onClick={() => {
          close()
          void deletePreset(preset.id).then((done) => { if (done) toast(`Preset "${preset.name}" deleted`, 'success', done) })
        }}>Delete preset</button>}
        {preset?.edited && <button type="button" className="menu-item" onClick={() => {
          close()
          void resetPreset(preset.id).then((done) => { if (done) toast('Default settings restored', 'success', done) })
        }}>Restore default settings</button>}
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
    <div className="row field-fill appearance-preview" role="group" aria-label="Preview">
      <button type="button" className="btn primary">Primary</button>
      <button type="button" className="btn">Secondary</button>
      <button type="button" className="chip" aria-pressed={selected} onClick={() => setSelected(!selected)}>Toggle</button>
      <span className="badge accent">12</span>
      <input className="input" style={{ width: 80 }} defaultValue="Text" autoComplete="off" aria-label="Sample text field" />
      <Select aria-label="Sample dropdown" value={option} onChange={setOption} options={SAMPLE_OPTIONS} />
      <label className="check"><input type="checkbox" defaultChecked />Checkbox</label>
    </div>
  )
}
