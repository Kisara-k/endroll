//! Resolved variants to a stylesheet (DESIGN "Rendered CSS").
//!
//! Every block is complete and carries one fully qualified media condition, so each environment
//! matches exactly one block whatever the source order. More contrast (setting or media query) always
//! implies solid surfaces.

use crate::model::{Look, Modes, SYSTEM_FONT, Values, density, number, text};
use crate::resolve::{Level, Material, Mode, Variant, resolve};

const FORCED: &str = "(forced-colors: active)";
const REDUCED: &str = "(prefers-reduced-transparency: reduce)";
const BLUR: &str = "blur(18px) saturate(1.2)";

#[derive(Clone, Debug)]
pub struct Rendered {
    pub css: String,
    pub variants: Vec<Variant>,
    pub warnings: Vec<String>,
    pub accent_moved: f64,
}

/// A border strength as a color: a share of the control border's, which is the 3:1 one.
fn edge(share: i64) -> String {
    match share {
        100.. => "var(--t-control-border)".into(),
        ..=0 => "transparent".into(),
        _ => format!("color-mix(in srgb, var(--t-control-border) {share}%, transparent)"),
    }
}

/// Corners, borders, scroll bars, density, text and motion. A linked value is written as a reference to the one it follows.
/// More contrast (setting or system) always restores the full field border, since that border
/// carries the 3:1 control boundary.
fn shape(values: &Values) -> String {
    let corner = |key, above| number(values, key).map_or(format!("var({above})"), |n| format!("{n}px"));
    let border = |key, above| number(values, key).map_or(format!("var({above})"), edge);
    let radius = number(values, "radius").unwrap_or_default() as f64;
    let full = edge(100);
    let field_border =
        if text(values, "contrast") == "more" { full.clone() } else { border("field_border", "--t-outline") };
    let mut lines = vec![
        ":root {".to_string(),
        format!(
            "  --t-radius: {radius}px; --t-radius-lg: {}px; --t-radius-sm: {}px; --t-radius-xs: {}px;",
            radius * 1.5,
            radius * 0.625,
            radius * 0.5
        ),
        format!("  --t-field-radius: {};", corner("field_corners", "--t-radius")),
        format!("  --t-button-radius: {};", corner("button_corners", "--t-field-radius")),
        "  --t-control-radius: var(--t-field-radius);".into(),
        format!("  --t-outline: {};", edge(number(values, "panel_border").unwrap_or_default())),
        format!("  --t-field-border-color: {field_border};"),
        format!("  --t-button-border-color: {};", border("button_border", "--t-field-border-color")),
        format!(
            "  --t-scrollbar-opacity: {}%; --t-scrollbar-highlight: {}%;",
            number(values, "scrollbar_opacity").unwrap_or(55),
            number(values, "scrollbar_highlight").unwrap_or(100)
        ),
        format!(
            "  --t-compact: {}; --t-text-scale: {};",
            density(text(values, "density")),
            number(values, "text_size").unwrap_or(100) as f64 / 100.0
        ),
    ];
    if text(values, "font") != SYSTEM_FONT {
        lines.push(format!("  --t-font: \"{}\";", text(values, "font")));
    }
    match text(values, "animations") {
        "on" => lines.push("  --t-motion: 1;".into()),
        "off" => lines.push("  --t-motion: 0;".into()),
        _ => {} // unset, the stylesheet follows the system's reduced motion setting
    }
    lines.push("}".into());
    if field_border != full {
        lines.push(format!("@media (prefers-contrast: more), {FORCED} {{"));
        lines.push(format!("  :root {{ --t-field-border-color: {full}; }}"));
        lines.push("}".into());
    }
    lines.join("\n")
}

/// `values` has every setting; `transparency` is whether the OS allows it.
pub fn render(values: &Values, modes_extra: &Modes, transparency: bool) -> Rendered {
    let look = Look::of(values, modes_extra);
    let by_system = text(values, "mode") == "system";
    let modes = match text(values, "mode") {
        "light" => vec![Mode::Light],
        "dark" => vec![Mode::Dark],
        _ => vec![Mode::Light, Mode::Dark],
    };
    let more = text(values, "contrast") == "more";
    let wanted = text(values, "transparency");
    let glass = wanted == "on" || (wanted == "system" && transparency);
    // When glass is shown, and when not. "on" ignores the browser's reduced transparency, which
    // Windows' own switch also sets; forced colors still give solid panels.
    let (glass_env, solid_env) = if wanted == "on" {
        (format!("(not {FORCED})"), FORCED.to_string())
    } else {
        (format!("(not {REDUCED}) and (not {FORCED})"), format!("({REDUCED} or {FORCED})"))
    };
    let combos: &[(Level, Material)] = match (more, glass) {
        (true, _) => &[(Level::More, Material::Solid)],
        (false, true) => {
            &[(Level::Standard, Material::Glass), (Level::Standard, Material::Solid), (Level::More, Material::Solid)]
        }
        (false, false) => &[(Level::Standard, Material::Solid), (Level::More, Material::Solid)],
    };
    let mut variants = Vec::new();
    let mut blocks = Vec::new();
    // Fallback for engines that do not know one of these media features (every conditioned block is
    // then false): the first variant of each mode, at zero specificity, before the real blocks.
    let mut fallback = Vec::new();
    for mode in modes {
        let scheme = format!("(prefers-color-scheme: {})", mode.name());
        for (i, &(level, material)) in combos.iter().enumerate() {
            let v = resolve(&look, mode, level, material);
            let mut conditions = Vec::new();
            if by_system {
                conditions.push(scheme.as_str());
            }
            if !more {
                conditions.push(match level {
                    Level::More => "(prefers-contrast: more)",
                    Level::Standard => "(not (prefers-contrast: more))",
                });
                if glass && level == Level::Standard {
                    conditions.push(if material == Material::Glass { &glass_env } else { &solid_env });
                }
            }
            if i == 0 {
                let block = block(&v, ":where(:root)");
                fallback.push(if by_system { wrap(&block, &scheme) } else { block });
            }
            let block = block(&v, ":root");
            blocks.push(if conditions.is_empty() { block } else { wrap(&block, &conditions.join(" and ")) });
            variants.push(v);
        }
    }
    let mut parts =
        vec!["/* Generated by theme-kit from the appearance settings; do not edit. */".to_string(), shape(values)];
    parts.append(&mut fallback);
    parts.append(&mut blocks);
    parts.push(
        "@media (forced-colors: active) {\n  :root { --t-glow-1: transparent; --t-glow-2: transparent; --t-blur: none; }\n}\n"
            .into(),
    );
    let mut warnings: Vec<String> = variants.iter().flat_map(|v| v.warnings.clone()).collect();
    warnings.sort();
    warnings.dedup();
    let accent_moved = variants.iter().map(|v| v.accent_moved).fold(0.0, f64::max);
    Rendered { css: parts.join("\n"), variants, warnings, accent_moved }
}

fn block(v: &Variant, selector: &str) -> String {
    let mode = v.mode.name();
    let blur = if v.material == Material::Glass { BLUR } else { "none" };
    // How much text color the stylesheet mixes into the status colors, which are in web/ui/tokens.css.
    let status_mix = if v.level == Level::More { "50%" } else { "0%" };
    let mut out = format!(
        "{selector} {{\n  --t-mode: {mode}; color-scheme: {mode};\n  --t-blur: {blur};\n  --t-status-mix: {status_mix};\n"
    );
    for (name, color) in v.colors() {
        out += &format!("  --t-{name}: {};\n", color.hex());
    }
    out + "}"
}

fn wrap(body: &str, condition: &str) -> String {
    let lines: Vec<String> = body.lines().map(|line| format!("  {line}")).collect();
    format!("@media {condition} {{\n{}\n}}", lines.join("\n"))
}
