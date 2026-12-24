//! Seeds and style to role colors, with measured WCAG 2 contrast (DESIGN D4 to D7, pairing table).
//!
//! [`resolve`] solves roles in the order given in DESIGN.md. [`audit`] independently measures every
//! declared pair of a resolved variant.

use crate::color::{BLACK, Rgba, WHITE, contrast, delta_e_ok, oklch_of, oklch_to_rgb, over, parse_hex};
use crate::model::Look;
use serde_json::Value;

const STEP: f64 = 0.005;
const GLASS_MIN: f64 = 0.60;
const GLASS_MAX: f64 = 0.97;

macro_rules! roles {
    ($($variant:ident = $name:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Role { $($variant,)* }

        /// Role names in emission order (also the set allowed in `[settings.light.roles]`).
        pub const ROLES: [&str; [$($name),*].len()] = [$($name),*];
    };
}

roles! {
    Bg = "bg",
    Glow1 = "glow-1",
    Glow2 = "glow-2",
    Panel = "panel",
    PanelSolid = "panel-solid",
    Overlay = "overlay",
    OverlaySolid = "overlay-solid",
    Raised = "raised",
    RaisedHover = "raised-hover",
    Bar = "bar",
    Input = "input",
    Text = "text",
    Text2 = "text-2",
    Text3 = "text-3",
    Accent = "accent",
    AccentHover = "accent-hover",
    OnAccent = "on-accent",
    AccentText = "accent-text",
    AccentSubtle = "accent-subtle",
    Danger = "danger",
    DangerSubtle = "danger-subtle",
    Warning = "warning",
    WarningSubtle = "warning-subtle",
    Success = "success",
    SuccessSubtle = "success-subtle",
    Info = "info",
    InfoSubtle = "info-subtle",
    Line = "line",
    ControlBorder = "control-border",
    Focus = "focus",
}

impl Role {
    pub fn name(self) -> &'static str {
        ROLES[self as usize]
    }
}

const TEXT_ROLES: [Role; 3] = [Role::Text, Role::Text2, Role::Text3];
/// Role, its subtle fill, hue.
const STATUS: [(Role, Role, f64); 4] = [
    (Role::Danger, Role::DangerSubtle, 25.0),
    (Role::Warning, Role::WarningSubtle, 75.0),
    (Role::Success, Role::SuccessSubtle, 150.0),
    (Role::Info, Role::InfoSubtle, 245.0),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Standard,
    More,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Glass,
    Solid,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Light => "light",
            Mode::Dark => "dark",
        }
    }
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Standard => "standard",
            Level::More => "more",
        }
    }

    /// Contrast targets for text and for parts of controls.
    fn targets(self) -> (f64, f64) {
        match self {
            Level::Standard => (4.5, 3.0),
            Level::More => (7.0, 4.5),
        }
    }
}

impl Material {
    pub fn name(self) -> &'static str {
        match self {
            Material::Glass => "glass",
            Material::Solid => "solid",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub mode: Mode,
    pub level: Level,
    pub material: Material,
    roles: [Rgba; ROLES.len()],
    pub warnings: Vec<String>,
    pub accent_moved: f64,
}

impl Variant {
    pub fn get(&self, role: Role) -> Rgba {
        self.roles[role as usize]
    }

    fn set(&mut self, role: Role, color: Rgba) {
        self.roles[role as usize] = color;
    }

    /// Every role's name and color, in emission order.
    pub fn colors(&self) -> impl Iterator<Item = (&'static str, Rgba)> + '_ {
        ROLES.into_iter().zip(self.roles)
    }
}

/// Quantize alpha to 8 bits, as it is emitted (#rrggbbaa), so solving and auditing agree.
fn quantize(a: f64) -> f64 {
    (a * 255.0).round_ties_even() / 255.0
}

fn lch(l: f64, c: f64, h: f64, a: f64) -> Rgba {
    let color = oklch_to_rgb(l, c, h);
    if a < 1.0 { color.with_alpha(quantize(a)) } else { color }
}

/// Move L from `start` in `direction` until `ok(color)`; returns (color, met).
fn solve(make: impl Fn(f64) -> Rgba, start: f64, direction: f64, ok: impl Fn(Rgba) -> bool) -> (Rgba, bool) {
    let mut l = start;
    loop {
        let color = make(l);
        if ok(color) {
            return (color, true);
        }
        l += direction * STEP;
        if !(0.0..=1.0).contains(&l) {
            return (make(l.clamp(0.0, 1.0)), false);
        }
    }
}

fn ratio_on(fg: Rgba, bg: Rgba) -> f64 {
    contrast(if fg.a >= 1.0 { fg } else { over(fg, bg) }, bg)
}

fn min_ratio(fg: Rgba, bgs: &[Rgba]) -> f64 {
    bgs.iter().map(|&bg| ratio_on(fg, bg)).fold(f64::INFINITY, f64::min)
}

/// The page backdrop with no glow, each glow at its peak, and both (glow-1 is painted on top).
fn glow_cases(bg: Rgba, glow1: Rgba, glow2: Rgba) -> [Rgba; 4] {
    [bg, over(glow1, bg), over(glow2, bg), over(glow1, over(glow2, bg))]
}

/// Black or white, whichever reads better on both fills, and its contrast.
fn pick_on(fill: Rgba, hover: Rgba) -> (Rgba, f64) {
    let worst = |ink| contrast(ink, fill).min(contrast(ink, hover));
    let (black, white) = (worst(BLACK), worst(WHITE));
    if white > black { (WHITE, white) } else { (BLACK, black) }
}

pub fn resolve(look: &Look, mode: Mode, level: Level, material: Material) -> Variant {
    let dark = mode == Mode::Dark;
    let by_mode = |in_dark: f64, in_light: f64| if dark { in_dark } else { in_light };
    let seeds = look.seeds_for(mode.name());
    // The model only lets #rrggbb through; a caller's bad seed counts as black.
    let accent_seed = parse_hex(&seeds.accent).unwrap_or(BLACK);
    let [_, sc, sh] = oklch_of(parse_hex(&seeds.surface).unwrap_or(BLACK));
    let [al, ac, ah] = oklch_of(accent_seed);
    let away = by_mode(1.0, -1.0); // direction that increases contrast against the surfaces
    let (t_text, t_ui) = level.targets();
    let mut warnings: Vec<String> = Vec::new();
    let mut v = Variant { mode, level, material, roles: [BLACK; ROLES.len()], warnings: Vec::new(), accent_moved: 0.0 };

    let surface = |l: f64, cap: f64, a: f64| lch(l, sc.min(cap), sh, a);

    // 1. Page and glow.
    let bg = surface(by_mode(0.183, 0.962), by_mode(0.012, 0.014), 1.0);
    let glow1 = lch(by_mode(0.82, 0.75), ac.min(0.14), ah, by_mode(0.07, 0.14));
    let glow2 = lch(by_mode(0.49, 0.70), sc.min(0.074), sh, by_mode(0.16, 0.18));
    let backdrop = glow_cases(bg, glow1, glow2);

    // 2. Opaque surfaces and translucent fills (measured over the solid panel).
    let panel_solid = surface(by_mode(0.216, 0.993), by_mode(0.015, 0.006), 1.0);
    let overlay_solid = surface(by_mode(0.25, 0.99), by_mode(0.018, 0.008), 1.0);
    let (tint_l, tint_c) = (by_mode(0.9, 0.35), by_mode(0.04, 0.05));
    let raised = surface(tint_l, tint_c, by_mode(0.06, 0.055));
    let raised_hover = surface(tint_l, tint_c, by_mode(0.10, 0.095));
    let bar = surface(tint_l, tint_c, 0.05);
    let input = surface(by_mode(0.14, 0.995), by_mode(0.013, 0.006), by_mode(0.55, 0.8));
    let mut on_panel = vec![panel_solid];
    on_panel.extend([raised, raised_hover, bar, input].map(|f| over(f, panel_solid)));
    let backdrop_and = |more: &[Rgba]| [&backdrop[..], more].concat();

    // 3. Text.
    let starts = [
        (by_mode(0.945, 0.24), by_mode(0.011, 0.02)),
        (by_mode(0.76, 0.42), by_mode(0.024, 0.025)),
        (by_mode(0.64, 0.50), by_mode(0.026, 0.025)),
    ];
    let bgs = [&backdrop[..], &on_panel, &[overlay_solid]].concat();
    for (role, (start, cap)) in TEXT_ROLES.into_iter().zip(starts) {
        let (color, met) = solve(|l| surface(l, cap, 1.0), start, away, |c| min_ratio(c, &bgs) >= t_text);
        if !met {
            warnings.push(format!("{}: could not reach {t_text:?}:1", role.name()));
        }
        v.set(role, color);
    }

    // 4. Accent.
    let (lo, hi) = (by_mode(0.55, 0.35), by_mode(0.85, 0.62));
    let ac_fill = ac.min(0.2);
    let fill = |l: f64| lch(l, ac_fill, ah, 1.0);
    let fill_bgs = backdrop_and(&[panel_solid]);
    let (mut accent, met) = solve(fill, al.max(lo).min(hi), away, |c| min_ratio(c, &fill_bgs) >= t_ui);
    if !met {
        warnings.push(format!("accent: could not reach {t_ui:?}:1 against the panel"));
    }
    let hover_step = 0.05 * away;
    let accent_l = oklch_of(accent)[0];
    let mut hover = fill(accent_l + hover_step);
    let (mut on_accent, mut ratio) = pick_on(accent, hover);
    if ratio < t_text {
        // Move the fill further from the surfaces (which keeps its own 3:1) and re-pick black or white
        // at each step; at the far end one of them always passes.
        let mut l = accent_l;
        while ratio < t_text && (0.0..=1.0).contains(&l) {
            l += away * STEP;
            accent = fill(l);
            hover = fill(l + hover_step);
            (on_accent, ratio) = pick_on(accent, hover);
        }
        if ratio < t_text {
            warnings.push(format!("on-accent: could not reach {t_text:?}:1"));
        }
        if min_ratio(accent, &fill_bgs) < t_ui {
            warnings.push(format!(
                "accent: {t_ui:?}:1 against the panel and {t_text:?}:1 for its text cannot both hold for this seed"
            ));
        }
    }
    let accent_subtle = accent.with_alpha(quantize(by_mode(0.14, 0.12)));
    let text_accent_bgs = [&on_panel[..], &[over(accent_subtle, panel_solid), overlay_solid]].concat();
    let start = if dark { al.clamp(0.77, 0.86) } else { al.clamp(0.36, 0.46) };
    let accent_line = |l: f64| lch(l, ac.min(0.14), ah, 1.0);
    let (accent_text, met) = solve(accent_line, start, away, |c| min_ratio(c, &text_accent_bgs) >= t_text);
    if !met {
        warnings.push(format!("accent-text: could not reach {t_text:?}:1"));
    }

    // 5. Status.
    for (role, subtle_role, hue) in STATUS {
        let subtle = lch(by_mode(0.7, 0.5), 0.15, hue, 0.13);
        let bgs = [&on_panel[..], &[over(subtle, panel_solid)]].concat();
        let make = |l| lch(l, 0.15, hue, 1.0);
        let (color, met) = solve(make, by_mode(0.72, 0.5), away, |c| min_ratio(c, &bgs) >= t_text);
        if !met {
            warnings.push(format!("{}: could not reach {t_text:?}:1", role.name()));
        }
        v.set(role, color);
        v.set(subtle_role, subtle);
    }

    // 6. Lines.
    let (line_l, line_c) = (by_mode(0.9, 0.3), by_mode(0.04, 0.05));
    let line = surface(line_l, line_c, by_mode(0.09, 0.10));
    let border_bgs = backdrop_and(&[panel_solid, over(input, panel_solid), overlay_solid]);
    let mut alpha = 0.16;
    let mut control_border = surface(line_l, line_c, alpha);
    while min_ratio(control_border, &border_bgs) < t_ui && alpha < 1.0 {
        alpha = f64::min(1.0, alpha + 0.01);
        control_border = surface(line_l, line_c, alpha);
    }
    if min_ratio(control_border, &border_bgs) < t_ui {
        let make = |l| surface(l, line_c, 1.0);
        let (color, met) = solve(make, line_l, away, |c| min_ratio(c, &border_bgs) >= t_ui);
        control_border = color;
        if !met {
            warnings.push(format!("control-border: could not reach {t_ui:?}:1"));
        }
    }
    let focus_bgs = backdrop_and(&[panel_solid, over(raised, panel_solid), overlay_solid]);
    let (focus, met) = solve(accent_line, oklch_of(accent_text)[0], away, |c| min_ratio(c, &focus_bgs) >= t_ui);
    if !met {
        warnings.push(format!("focus: could not reach {t_ui:?}:1"));
    }

    for (role, color) in [
        (Role::Bg, bg),
        (Role::Glow1, glow1),
        (Role::Glow2, glow2),
        (Role::Panel, panel_solid),
        (Role::PanelSolid, panel_solid),
        (Role::Overlay, overlay_solid),
        (Role::OverlaySolid, overlay_solid),
        (Role::Raised, raised),
        (Role::RaisedHover, raised_hover),
        (Role::Bar, bar),
        (Role::Input, input),
        (Role::Accent, accent),
        (Role::AccentHover, hover),
        (Role::OnAccent, on_accent),
        (Role::AccentText, accent_text),
        (Role::AccentSubtle, accent_subtle),
        (Role::Line, line),
        (Role::ControlBorder, control_border),
        (Role::Focus, focus),
    ] {
        v.set(role, color);
    }

    // 7. Glass panel alpha, 8. overlay alpha (solid material: both opaque).
    if material == Material::Glass {
        if !most_translucent(&mut v, Role::Panel, panel_solid, (GLASS_MAX * 255.0).round_ties_even() as u8) {
            warnings.push("glass: panels would need to be nearly opaque for these colors; using solid panels".into());
        }
        most_translucent(&mut v, Role::Overlay, overlay_solid, 255);
    }
    v.warnings = warnings;
    v.accent_moved = delta_e_ok(accent, accent_seed);
    apply_role_overrides(&mut v, look);
    v
}

/// Give `role` the smallest 8-bit alpha in [GLASS_MIN, highest/255] at which every pair on it passes;
/// false (and the solid color) when there is none. Passing is monotonic in alpha (more opaque
/// approaches the solid color, which passes).
fn most_translucent(v: &mut Variant, role: Role, solid: Rgba, highest: u8) -> bool {
    let (mut lo, mut hi) = ((GLASS_MIN * 255.0).round_ties_even() as u8, highest);
    let mut best = None;
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let candidate = solid.with_alpha(f64::from(mid) / 255.0);
        v.set(role, candidate);
        if failures(v, Some(role.name())).is_empty() {
            best = Some(candidate);
            hi = mid - 1;
        } else if mid == u8::MAX {
            break;
        } else {
            lo = mid + 1;
        }
    }
    v.set(role, best.unwrap_or(solid));
    best.is_some()
}

fn apply_role_overrides(v: &mut Variant, look: &Look) {
    let own = &look.modes.get(v.mode.name()).roles;
    if own.is_empty() {
        return;
    }
    for (i, name) in ROLES.iter().enumerate() {
        if let Some(color) = own.get(*name).and_then(Value::as_str).and_then(parse_hex) {
            v.roles[i] = color;
        }
    }
    for pair in failures(v, None) {
        v.warnings.push(format!(
            "{} on {}: {:.2}:1 is below {:?}:1 (set by hand in the file)",
            pair.role.name(),
            pair.on.name(),
            pair.ratio,
            pair.target
        ));
    }
}

// Audit
/// What a foreground is painted on: a surface, perhaps with a fill on top of it.
#[derive(Clone, Copy, Debug)]
pub struct Background {
    fill: Option<&'static str>,
    surface: &'static str,
    pub color: Rgba,
}

impl Background {
    pub fn name(&self) -> String {
        match self.fill {
            Some(fill) => format!("{fill}/{}", self.surface),
            None => self.surface.into(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub role: Role,
    pub on: Background,
    pub ratio: f64,
    pub target: f64,
}

/// Every declared pair of DESIGN's pairing table.
pub fn audit(v: &Variant) -> Vec<Pair> {
    const PAGES: [&str; 4] = ["bg/0", "bg/1", "bg/2", "bg/3"];
    const PANELS: [&str; 4] = ["panel/0", "panel/1", "panel/2", "panel/3"];
    let (t_text, t_ui) = v.level.targets();
    let plain = |surface, color| Background { fill: None, surface, color };
    let backdrop = glow_cases(v.get(Role::Bg), v.get(Role::Glow1), v.get(Role::Glow2));
    let page: [_; 4] = std::array::from_fn(|i| plain(PAGES[i], backdrop[i]));
    let panels: [_; 4] = std::array::from_fn(|i| plain(PANELS[i], over(v.get(Role::Panel), backdrop[i])));
    let on_panels =
        |role: Role| panels.map(|p| Background { fill: Some(role.name()), color: over(v.get(role), p.color), ..p });
    let fills = [Role::Raised, Role::RaisedHover, Role::Bar, Role::Input].map(on_panels);
    let [raised, _, _, input] = fills;
    let worst = if v.mode == Mode::Dark { WHITE } else { BLACK };
    let overlay = v.get(Role::Overlay);
    let overlays = [plain("overlay/worst", over(overlay, worst)), plain("overlay/bg", over(overlay, v.get(Role::Bg)))];

    let mut out = Vec::with_capacity(200);
    let mut pair = |role: Role, target: f64, groups: &[&[Background]]| {
        let color = v.get(role);
        for &on in groups.iter().copied().flatten() {
            out.push(Pair { role, on, ratio: ratio_on(color, on.color), target });
        }
    };
    for role in TEXT_ROLES {
        pair(role, t_text, &[&page, &panels, fills.as_flattened(), &overlays]);
    }
    pair(Role::AccentText, t_text, &[&panels, &raised, &on_panels(Role::AccentSubtle), &overlays]);
    for (role, subtle, _) in STATUS {
        pair(role, t_text, &[&panels, &on_panels(subtle)]);
    }
    let accents = [Role::Accent, Role::AccentHover].map(|role| plain(role.name(), v.get(role)));
    pair(Role::OnAccent, t_text, &[&accents]);
    pair(Role::Accent, t_ui, &[&panels, &page]);
    pair(Role::ControlBorder, t_ui, &[&page, &panels, &input, &overlays]);
    pair(Role::Focus, t_ui, &[&page, &panels, &raised, &overlays]);
    out
}

/// The pairs below their target; with `only`, those on that surface.
fn failures(v: &Variant, only: Option<&str>) -> Vec<Pair> {
    let mut pairs = audit(v);
    pairs.retain(|p| p.ratio < p.target && only.is_none_or(|surface| p.on.surface.starts_with(surface)));
    pairs
}
