# ui-kit

Themed controls for apps that use theme-kit: a stylesheet of control classes, React components for the
controls a browser will not let CSS restyle, and the Appearance panel. Part of the library's `web`
folder, which an app copies whole and never edits.

**Rule for apps:** no control the browser draws. Use these instead of a bare `<select>`,
`<input type="number">`, `<input type="date">`, the `title` tooltip, `alert()` or `confirm()`.

**Rule for changes:** feedback about one screen is a rule for everything of the same kind. Make it once
here, as a token, a class or a component, and let every screen use it. Rules select by what a thing is
(a button, a link, `aria-pressed`), not by an app's class names. A page never repeats kit markup.

## Files

| File | What it is |
|---|---|
| `tokens.css` | Every repeatable styling value: type, spacing, borders, focus, motion, layers, icons, surfaces |
| `ui-kit.css` | Every control class |
| `NumberField.tsx` | Number field with step buttons and an optional unit (replaces `type="number"`) |
| `useWheel.ts` | The wheel over a slider, number or time field, or the color picker's hue bar changes it. A page scroll that only passes over one does not |
| `Slider.tsx` | Slider with its value in an editable field |
| `LevelSlider.tsx` | Slider over a few named levels |
| `LinkedSliders.tsx` | Slider rows that can follow the one above |
| `FieldRow.tsx` | Label with its control to the right, on a shared left edge |
| `ToggleBar.tsx` | One of a few choices, all visible |
| `Combobox.tsx` | Both dropdowns: `Select`, and `Combobox` with search for long lists |
| `SearchField.tsx` | Search field with its shortcut key, or a button that clears it |
| `DateField.tsx`, `Calendar.tsx` | Day field with a month grid (replaces `type="date"`) |
| `TimeField.tsx` | Time of day (replaces `type="time"`) |
| `fonts.ts` | Which of the fonts the panel offers are installed |
| `ColorPicker.tsx`, `colors.ts` | Color circles, the custom color menu and the picker (replaces `type="color"`) |
| `AppearanceSettings.tsx` | The whole Appearance panel |
| `AppearanceProvider.tsx`, `useAppearance.ts` | Gives the app its appearance; `ThemeScope` shows another app's look in one area |
| `Notice.tsx` | Message that stays in the page |
| `WindowControls.tsx` | Minimize, maximize and close for a window that draws its own title bar |
| `toast.ts`, `Toasts.tsx` | Notifications: `toast('Saved')`, one `<Toasts />` at the root |
| `UndoButton.tsx` | The Undo button, for a list of changes, with `redo` for one that was undone and `label` for several ("Undo all"); notifications have it built in |
| `Tooltips.tsx` | One delegated tooltip for every `title` and `data-tooltip` |

Needs: theme-kit's stylesheet (`--t-*`), React 19, `lucide-react` for icons, `react-colorful` for the picker.

## Controls

| Control | Use | Notes |
|---|---|---|
| Button | `<button class="btn">`, plus `primary`, `ghost`, `danger`, `small`, `icon` | |
| Button that stays on | `<button class="btn" aria-pressed>` | Accent text on a pale accent fill while on |
| Text field | `<input class="input">` | `aria-invalid="true"` shows the error edge |
| Search field | `<SearchField value onChange label="Search projects" shortcut="/">` | The key, or the clear button once there is text, stays inside the field at every size. Escape clears it. The app listens for the key itself |
| Keyboard key | `<kbd>` | |
| Dropdown | `<Select value onChange options={[{ value, label }]}>` | Opens on press. Up/Down, PageUp/PageDown, Home/End, Enter or Space, Escape, and typing jumps to an option. An option with `action` does something instead, below a line. Never a `<select>` |
| Searchable dropdown | `<Combobox value onChange options={[{ value, label }]}>` | For a list too long to scroll, such as time zones. Type to filter (spaces match `_` and `/`), Up/Down, PageUp/PageDown, Enter, Escape. ARIA combobox with a listbox popover |
| Number field | `<NumberField value onChange min max unit="days">` | `decimals` for places, `optional` for a field that can be empty (null). Up/Down, PageUp/PageDown, Home/End; hold a button to repeat; the wheel over it is one step a notch. The unit sits inside the field, not in the label |
| Slider | `<Slider value onChange onPreview min max unit="px">` | `onPreview` runs while dragging and saves nothing; `onChange` runs once on release, after typing or after the wheel over it |
| Switch | `<input type="checkbox" role="switch" class="switch">` | For a setting that takes effect at once. A checkbox is for options sent with a button |
| Checkbox, radio | plain `<input type="checkbox">`, `<input type="radio">` | Styled without a class; `<label class="check">` for the text |
| Icon, checkbox or dot before text | `.with-mark` on the row, the mark first; `data-mark` and `--mark-size` for one that is no icon, checkbox or `.dot` | Level with the first line, however many lines follow and at every text size. Never a `margin-top` in pixels. A smaller second line goes inside the text's own element |
| Text on one line | `.truncate` | Ends in an ellipsis. Cuts only the sides (`overflow-x: clip`): `overflow: hidden` also cuts the tops and tails of letters |
| Dot | `.dot` (`accent`, `good`, `warn`, `danger`, `info`) | Or a `background` of the app's own, for a project or kind |
| Nothing to show | `.empty` with an icon, `.empty-title`, text and a button, all optional | |
| Progress bar | `<span class="progress-bar" role="img" aria-label="3 of 8"><span style="width: 38%">` | |
| Message in the page | `<Notice kind="warn" action={<button class="btn">}>` (`info`, `good`, `warn`, `danger`) | Several buttons go in `.notice-actions`. For something that stays true until it is dealt with. News of an action is a toast |
| Main navigation | `<nav class="nav-tabs glide">` of buttons or links, `aria-current="page"` on the open one | An icon and a name each. The app hides names where the bar is narrow |
| Window buttons | `<WindowControls win={getCurrentWindow()}>` | Any object with those methods; the kit does not need Tauri |
| Loading icon | `.spin` on an icon | |
| Small note | `.hint`; `.muted` for the color alone | |
| App icon and name | `.brand` with `.brand-icon` around the icon | The app sets the colors and sizes |
| Level slider | `<LevelSlider aria-label="Density" value onChange levels={[{ value, label, marked }]}>` | Steps with names. The chosen name stands beside it; `marked` levels are also named under the track. `onChange` runs once, on release or after the wheel over it |
| Linked sliders | `<LinkedSliders what="corner rounding" min max unit rows={[{ label, value, linked, onChange, onPreview }]}>` | Linked rows move along while one is dragged. `onChange(null)` links a row again |
| Label and control row | `<FieldRow label id htmlFor note>` | Rows go in a `.field-rows` container: in a narrow panel its sliders, and what ends with them, get shorter before a row wraps. Every control starts on one left edge, `--ui-label-width` in, and ends where a slider or the value beside it ends. Boxes sit 1px further left, because their faint border makes them look indented. Several things after the label go in one `.field-fill` |
| Toggle bar | `<ToggleBar value onChange options={[{ value, label }]}>` | The highlight glides to the chosen button and reaches the bar's edge |
| Color circle | `<button class="swatch" aria-pressed>` in `.swatches` | The ring of the chosen one is inside the circle |
| Row, tile or tag that is a link or label | add `.pressable` | Shrinks when pressed; buttons do without it |
| Gliding highlight | `.glide` on any other group; the chosen item has `aria-pressed` or `aria-current="page"` | Color and corners: `--glide-bg`, `--glide-radius`. Without CSS anchor scopes the item keeps its own fill |
| Chip, badge | `.chip`, `.badge` (`accent`, `good`, `warn`, `danger`, `info`, `mini`) | |
| Popover | `<div popover="auto" class="popover">` anchored with `anchor-name` / `position-anchor` | The Popover API gives light dismiss, Escape and the top layer |
| Menu | `.menu` of `.menu-item` inside a popover | |
| Date field | `<DateField label value onChange>` | "YYYY-MM-DD" by typing or from the calendar. `<Calendar value onPick>` alone goes inside a popover |
| Time field | `<TimeField value onChange step>` | "HH:MM"; takes 9, 930 and 9:30. Up/Down, PageUp/PageDown |
| Question or short form in a popover | `<div popover role="dialog" class="popover popover-form">` | A `<strong>` title, text, `.btn.choice` for choices with a second line, and `.popover-actions` last |
| Custom color | `<SavedColorMenu label selection seed onSelect>` in `.swatches` | Colors saved here are the app's palette |
| Panel | `.card` (`flush` for one whose content or own class sets the padding), `.card-head`, `.subhead`, `.row`, `.stack` | |
| Title | `.page-title`, `.section-title`, `.card-title`, `.subhead`, or `font: var(--ui-title-<page, section, card or group>)` | By what it heads, whatever its tag |
| Toast | `toast(text, 'success' | 'info' | 'error', { undo, action })` | Errors stay until dismissed. `undo` adds an Undo button; pass it whenever the action can be taken back. Say what happened in a few plain words ("Task deleted"), and leave out a question before an action that Undo covers. `action: { label, run }` is another next step, such as Open. With a button the toast stays 8 seconds instead of 4.5, and no toast closes under the pointer or the focus. `<Toasts>` is an open popover: a check for `:popover-open` before Escape closes a dialog leaves out `.toasts` |
| Tooltip | `title="..."` or `data-tooltip="..."` on any element | On an icon button, the action in two to four words ("Exclude from preset"). It opens at an icon button's bottom right corner, else bottom left or above, so it never covers the icon below; on anything else it is centered |
| Dialog | `.dialog-backdrop` > `.dialog` | |

## Convention

Three tiers of CSS custom properties. This is the structure Material 3 (`--md-ref-*`, `--md-sys-*`,
`--md-<component>-*`), Primer (base, functional, component) and Web Awesome use, and what Obsidian
documents as Foundations and Components.

| Tier | Name | Set by | Example |
|---|---|---|---|
| 1 System | `--t-<role>` | theme-kit, from the app's appearance settings | `--t-accent`, `--t-control-border`, `--t-control-radius` |
| 2 Token | `--ui-<part>-<property>[-<state>]` | `tokens.css`, from tier 1. Themes and snippets may set these | `--ui-menu-item-bg-hover`, `--ui-button-bg-hover` |
| 3 Class | `.btn`, `.input`, `.select` ... | `ui-kit.css`, reading tiers 1 (colors) and 2 | |

**Colors with a meaning** are the first lines of `tokens.css`: `--ui-danger-color`, `--ui-warning-color`,
`--ui-success-color` and `--ui-info-color`, one value for dark and one for light mode. They are named by what
they say, not by their hue, and everything is made from them, so changing the value changes every app that
has the copy. Components use the results:

| Token | For |
|---|---|
| `--ui-danger` | Errors, wrong input, deleting. Text, icons and borders |
| `--ui-warning` | Needs attention, but nothing failed |
| `--ui-success` | Done, healthy, added |
| `--ui-info` | Neutral news, in progress |
| `--ui-<one of these>-subtle` | A pale fill behind that text |

A window's close button has the same hover color as minimize and maximize, not red.

Never write such a color in an app. A color that only tells things apart (chart series, projects, kinds of
note) has no such meaning: it is an app token named by position or kind. A color in a terminal, a diff or a
callout that means one of the four refers to it. Canvas, 3D and terminal views use `readColor(token)`.

- **Names** follow `--<prefix>-<component>-<property>[-<state>]`, the pattern shared by Shoelace
  (`--sl-input-border-color-focus`) and Web Awesome (`--wa-form-control-border-radius`). Properties
  use the CSS property's own words: `radius`, `border-color`, `border-width`, `bg`, `text`, `height`.
- **Families share a group token**, as Web Awesome's `form-control` and `panel` groups do. `control`
  is every single-line control, `field` is the editable ones (text, dropdown, number, toggle bar),
  `button` is buttons and chips, `popover` is every floating surface.
- **One setting drives all control corners**, as in Radix Themes (`--radius-factor`,
  `--radius-full`) and Web Awesome (`--wa-border-radius-scale`). Only single-line controls can
  become pills. Boxes that can wrap use `--ui-box-radius`, capped at 10 px, and the checkbox uses
  `--ui-mark-radius`, capped at 5 px. Radix makes the same split.
- **`tokens.css` is the only place for a repeatable value.** A color, text size, weight, border,
  focus style, shadow, duration, layer or spacing step is never written in `app.css` or a component.
  A value only one app needs is in that app's own tokens file, as `--app-...`.
  What stays where it is used: the size of one particular thing (a column, one page's grid), order
  inside one component (`z-index` 0 to 3), 1 to 5 px optical nudges, and chart geometry.
- **Masters move a whole group:** `--ui-text-scale`, `--ui-space-unit`, `--ui-motion-scale` and
  `--ui-border-width`. Obsidian spaces everything on a 4 px grid, Radix Themes has one `scaling`
  value, and Minimal has an animation speed.
- **Spacing is one scale with names by size:** `--ui-space-3xs` to `-3xl` are 2, 4, 6, 8, 10, 12, 16, 24 and
  32 px. Obsidian (`--size-4-2`) and Primer (`--base-size-8`) put pixels in the name; that would be wrong here,
  because the value depends on the Density setting. A gap, padding or margin takes the nearest step.
- **Compact shrinks space, not content.** `--ui-compact` is 1 for compact and 0 for comfortable. Every step becomes three quarters, rounded down to
  whole pixels (1, 3, 4, 6, 7, 9, 12, 18, 24), and controls, menu items and navigation items get 4 px lower. Text, icons, checkboxes,
  switches, borders and column widths stay. Cloudscape's compact mode does the same: less space between elements, comfortable by default.
  A row or bar with a fixed height does it in the app's tokens: `--app-row-height`, with the formula below.
- **Density has levels between and beyond those two:** spacious -0.5, cozy 0.5, tight 1.5 and tightest 2 (gaps half of
  comfortable, controls 8 px lower). Sizes come from the same formula, so a level needs none of its own. Take an even number of
  pixels off, so that half levels stay whole. A height that shrinks this way ends at the height of its text:
  `max(calc(36px - 6px * var(--ui-compact)), var(--ui-control-height-min))`. Check it with `scripts/check_layout.js`. The setting stores the level's name, so files keep their meaning if a number changes.
- **Text size and Zoom are different settings.** Text size changes `--ui-text-scale` alone. Zoom is the web
  view's own, so layouts adapt as in a browser; CSS `zoom` would leave `100vh` and media queries at the old size.
- **Titles have four roles**, `--ui-title-page`, `-section`, `-card` and `-group`, each a whole `font` value. Text a
  person wrote (notes, Markdown) keeps heading sizes of its own.
- **Focus is one line on every control**, from `--ui-focus-color`, `-width` and `-offset`. A control
  with a border recolors that border, one without gets the line on its edge, and one filled with the
  accent, or bare text, gets it 2 px outside. Never a line beside a border: it reads as a double border.
- **Motion answers the pointer, then gets out of the way.** A highlight appears at once and fades out;
  a press shrinks the control within 0.1 s; what opens starts at 96% and closes at once; what is chosen
  glides. Nothing is over 0.3 s, and moving through a list is never animated.
  `--ui-motion-scale` at 0 turns all of it off, loops and size changes included. It follows
  `prefers-reduced-motion` unless the app sets `--t-motion` to 1 or 0.
- **Not exposed as variables:** internal layout and structure. The class names and the `data-*`
  hooks in the table above are the stable contract for anything deeper.

### System variables this adds (tier 1)

| Variable | Setting | Values |
|---|---|---|
| `--t-compact` | Density | -0.5 to 2 in halves; 0 is comfortable, 1 compact |
| `--t-text-scale` | Text size | 0.85 to 1.3 |
| `--t-font` | Font | A quoted family name; unset for the Windows default |
| `--t-field-radius` | Corner rounding, Input fields | 0 to 20 px; linked (the default) it is the panel radius |
| `--t-button-radius` | Corner rounding, Buttons | 0 to 20 px; linked it is the field radius |
| `--t-outline` | Border opacity, Panels | 0 to 100% of `--t-control-border`; unset follows the outline setting |
| `--t-field-border-color` | Border opacity, Input fields | 0 to 100%; linked it is the panel border |
| `--t-button-border-color` | Border opacity, Buttons | 0 to 100%; linked it is the field border |
| `--t-scrollbar-opacity`, `--t-scrollbar-highlight` | Scrollbars | 0 to 100% of the accent text color; 55 and 100 by default |

The kit reads them as `--ui-field-radius` (inputs, dropdowns, number fields) and `--ui-button-radius`
(buttons, toggle bars, and chips and badges through `--ui-pill-radius`). A linked value is written
as a reference to the one it follows (`--t-button-radius: var(--t-field-radius)`), so it moves with it.

`--t-control-border` is the kit's 3:1 control edge, so a field border under 100% is below that
contrast. Increase contrast (the setting or the system's request) always restores the full field
border, and checkboxes and radios keep the full edge at every setting. None of this is explained
on screen: a settings page states what a setting does, not the standard behind it.

## Settings pages

Rules the Appearance and Preferences cards follow, each from a source below.

- **Wording and control come from shipping apps.** "Increase contrast" (macOS) and "Transparency
  effects" (Windows) are switches. Mode is System, Light, Dark. Colors are swatches with a custom
  picker (Radix Themes, Windows, GNOME), never a list of color names.
- **Every setting applies at once; no Save button** (Microsoft app settings guidelines). A page
  never mixes instant switches with fields that wait for a button (NN/g).
- **A switch for an instant on or off, a checkbox for options sent with a button** (Microsoft,
  NN/g, Material). A switch label reads correctly with "on" or "off" after it.
- **Sliders for corner rounding and border strength**, with the value editable beside them.
  Microsoft's slider guidance fits both: a range of more than a few values, a relative quantity,
  and instant feedback. Apple's adds an editable field for precision. Precedent is thin: Vivaldi has
  a Corner Rounding slider, while Radix Themes and shadcn/ui offer four or five named radius steps,
  and KDE's outline intensity is a five-step list. Sliders were chosen because the page restyles
  live while dragging, which shows more than a step named "Medium" can.
- **Groups of the same things have the same rows.** Corner rounding and Border opacity both list
  Panels, Input fields, Buttons. The last two each end with a link toggle after the value (`.link-toggle`, a bare
  pressed icon button with a tooltip): linked, the row follows the one above and its slider only
  shows the value; unlinked, it keeps that value and can be moved. All links start on, so one
  slider moves a whole group. Design tools use the same link icon for values that move together.
- **A lock keeps a color out of the preset**, in the same kind of button, with gray text beside it that says which it is. Coolors
  uses a lock for a color that stays while the rest of a palette changes. The link keeps its one meaning.
- **Units inside the field** ("30 days"), not in the label.
- **A disabled control says why** (Microsoft), for example when
  Increase contrast sets the field border.
- **A long list is searchable.** Past a few dozen options use `Combobox`, not `Select`.
- **No standards, storage or implementation notes on screen.**

## Injection: themes and snippets

Everything here sits in the `ui-kit` cascade layer. The app declares the order once:

```css
@layer ui-kit, app, theme, user;
```

A later layer wins whatever the selectors are, so an app rule beats a kit rule, a theme beats the
app, and a user snippet beats all of them, with no specificity fights. Web Awesome ships its theme
the same way (`@layer wa-theme`). Two consequences:

- App styles must be layered too (`@layer app`). An unlayered rule beats every layer, including
  `user`. The one exception is the kit's overrides of react-colorful, which injects unlayered
  styles.
- A theme or snippet should set tier 2 variables first and reach for classes second:

```css
@layer user {
  :root { --ui-control-height: 34px; --ui-popover-radius: 4px; --ui-button-bg: transparent; }
  .seg button[aria-pressed="true"] { background: var(--t-accent-subtle); }
}
```

Nothing is loaded into `theme` or `user` yet: the layers are reserved so that adding a snippets
folder later (Obsidian's model: a folder of CSS files, each switched on in Settings) needs no change
to this stylesheet.

## Sources

Read on 2026-12-15.

- Obsidian CSS variables (Foundations, Components): `en/Reference/CSS variables/` in https://github.com/obsidianmd/obsidian-developer-docs ; snippets: https://obsidian.md/help/snippets
- Read on 2026-12-24: Obsidian Foundations (borders, radiuses, spacing, typography, layers, icons, colors) and component pages at the same address; Primer sizes and focus outline, https://primer.style/product/primitives/size ; Radix Themes `scaling`, `radius` and `panelBackground`, https://www.radix-ui.com/themes/docs/components/theme ; Minimal's settings block, https://github.com/kepano/obsidian-minimal
- Read on 2026-12-27: Obsidian spacing and typography (same address); Primer sizes; Cloudscape content density, https://cloudscape.design/foundation/visual-foundation/content-density/ ; Tauri `set_zoom` (2.13.1), https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindow.html
- Motion and feel, read on 2026-12-24: https://emilkowal.ski/ui/great-animations ; https://emilkowal.ski/ui/7-practical-animation-tips ; https://interfaces.rauno.me/ ; https://www.nngroup.com/articles/animation-duration/ ; https://www.nngroup.com/articles/response-times-3-important-limits/ ; https://learn.microsoft.com/en-us/windows/apps/design/motion/timing-and-easing ; https://vercel.com/design/guidelines ; and Engram's `docs/LOOK-AND-FEEL.md` (branch `design/look-and-feel`)
- VS Code theme colors, color only, no shape: https://code.visualstudio.com/api/references/theme-color
- Shoelace tokens and parts: https://shoelace.style/getting-started/customizing ; Web Awesome's `default.css` theme (`@layer wa-theme`, group tokens)
- Material Web theming (ref, sys, component tokens): `docs/theming/README.md` in https://github.com/material-components/material-web
- Radix Themes radius tokens: `src/styles/tokens/radius.css` in https://github.com/radix-ui/themes
- Primer token names: https://primer.style/product/primitives/token-names
- Cascade layers: https://developer.mozilla.org/en-US/docs/Web/CSS/@layer
- Settings pages: https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings ; https://www.nngroup.com/articles/toggle-switch-guidelines/ ; https://learn.microsoft.com/en-us/windows/apps/design/controls/toggles
- Sliders: https://learn.microsoft.com/en-us/windows/apps/design/controls/slider ; https://developer.apple.com/design/human-interface-guidelines/sliders ; https://www.nngroup.com/articles/gui-slider-controls/
- Appearance wording: https://support.apple.com/guide/mac-help/change-display-settings-for-accessibility-unac089/mac ; https://support.microsoft.com/en-us/windows/personalize-your-colors-in-windows-3290d30f-d064-5cfe-6470-2fe9c6533e37 ; https://help.vivaldi.com/desktop/appearance-customization/themes/ ; Radix Themes `theme-panel.tsx` ; KDE Breeze outline intensity (invent.kde.org/plasma/breeze merge request 292)
