//! Settings, presets and an app's appearance, with field-level, tolerant validation (DESIGN R8).
//!
//! - A *setting* is one configurable value ([`SETTING_KEYS`]).
//! - A *preset* is a named, partial set of settings: each setting has a value or is absent ("none"),
//!   and an absent setting leaves whatever the app already has.
//! - An app's *appearance* is its own settings plus an optional link to a preset.
//!
//! Readers never fail on bad input: invalid fields are dropped with a warning and defaults apply.
//! [`SchemaTooNew`] tells readers to skip a file and writers to refuse it (DESIGN D10).

use crate::resolve::ROLES;
use serde_json::{Map, Value, json};

pub const SCHEMA_VERSION: i64 = 3;
pub const MODES: [&str; 2] = ["light", "dark"];
/// Fields follow panels, buttons follow fields.
pub const LINKED: &str = "linked";
/// The kit's own list of Windows fonts.
pub const SYSTEM_FONT: &str = "system";
pub const SEED_KEYS: [&str; 2] = ["accent", "surface"];
pub const SETTING_KEYS: [&str; 18] = [
    "mode",
    "contrast",
    "animations",
    "transparency",
    "density",
    "font",
    "accent",
    "surface",
    "text_size",
    "zoom",
    "radius",
    "field_corners",
    "button_corners",
    "panel_border",
    "field_border",
    "button_border",
    "scrollbar_opacity",
    "scrollbar_highlight",
];

/// Settings by name, in file order; an app's own may be partial. A value is a string
/// or a whole number.
pub type Values = Map<String, Value>;
pub type Warnings = Vec<String>;

/// Density by name, and how far it is from comfortable (0) towards compact (1): `--t-compact`. Also in
/// model.py and web/appearance.ts.
const DENSITY: [(&str, f64); 7] = [
    ("spacious", -0.5),
    ("comfortable", 0.0),
    ("cozy", 0.5),
    ("compact", 1.0),
    ("tight", 1.5),
    ("dense", 2.0),
    ("densest", 2.5),
];
const DENSITY_NAMES: [&str; DENSITY.len()] = {
    let mut names = [""; DENSITY.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = DENSITY[i].0;
        i += 1;
    }
    names
};

/// How far a density is from comfortable towards compact.
pub fn density(name: &str) -> f64 {
    DENSITY.iter().find(|(n, _)| *n == name).map_or(0.0, |(_, level)| *level)
}

enum Kind {
    Choice(&'static [&'static str]),
    Number { lowest: i64, highest: i64, linkable: bool, unit: &'static str },
    Color,
    Font,
}

fn kind(key: &str) -> Option<Kind> {
    let corner = |linkable| Kind::Number { lowest: 0, highest: 20, linkable, unit: "pixels" };
    let border = |linkable| Kind::Number { lowest: 0, highest: 100, linkable, unit: "percent" };
    Some(match key {
        "mode" => Kind::Choice(&["system", "light", "dark"]),
        "contrast" => Kind::Choice(&["standard", "more"]),
        "animations" | "transparency" => Kind::Choice(&["system", "on", "off"]),
        "density" => Kind::Choice(&DENSITY_NAMES),
        "font" => Kind::Font,
        "text_size" => Kind::Number { lowest: 85, highest: 130, linkable: false, unit: "percent" },
        "zoom" => Kind::Number { lowest: 70, highest: 160, linkable: false, unit: "percent" },
        "accent" | "surface" => Kind::Color,
        "radius" => corner(false),
        "field_corners" | "button_corners" => corner(true),
        "panel_border" => border(false),
        "field_border" | "button_border" => border(true),
        "scrollbar_opacity" | "scrollbar_highlight" => {
            Kind::Number { lowest: 0, highest: 100, linkable: false, unit: "percent" }
        }
        _ => return None,
    })
}

/// Every setting with the kit's default value.
pub fn defaults() -> Values {
    let Value::Object(values) = json!({
        "mode": "system",
        "contrast": "standard",
        "animations": "system",
        "transparency": "system",
        "density": "comfortable",
        "font": SYSTEM_FONT,
        "text_size": 100,
        "zoom": 100,
        "accent": "#5fe0a8",
        "surface": "#2f6f5a",
        "radius": 8,
        "field_corners": LINKED,
        "button_corners": LINKED,
        "panel_border": 22,
        "field_border": LINKED,
        "button_border": LINKED,
        "scrollbar_opacity": 55,
        "scrollbar_highlight": 100,
    }) else {
        unreachable!("the literal above is an object")
    };
    values
}

/// A file declares a schema newer than this kit understands; readers fall back, writers refuse.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct SchemaTooNew(pub String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seeds {
    pub accent: String,
    pub surface: String,
}

/// Per-mode extras, written by hand in a file: seeds for one mode, and exact role colors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeBlock {
    pub seeds: Values,
    pub roles: Values,
}

impl ModeBlock {
    pub fn is_empty(&self) -> bool {
        self.seeds.is_empty() && self.roles.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Modes {
    pub light: ModeBlock,
    pub dark: ModeBlock,
}

impl Modes {
    pub fn get(&self, mode: &str) -> &ModeBlock {
        if mode == "dark" { &self.dark } else { &self.light }
    }

    pub fn get_mut(&mut self, mode: &str) -> &mut ModeBlock {
        if mode == "dark" { &mut self.dark } else { &mut self.light }
    }

    pub fn is_empty(&self) -> bool {
        self.light.is_empty() && self.dark.is_empty()
    }
}

/// A set of settings with its per-mode extras.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub values: Values,
    pub modes: Modes,
}

impl Settings {
    /// `top`'s settings over these. A seed set by `top` wins in every mode, unless `top` itself
    /// gives that seed per mode; roles are merged per mode.
    pub fn overlay(&self, top: &Settings) -> Settings {
        let mut out = self.clone();
        for mode in MODES {
            let (block, above) = (out.modes.get_mut(mode), top.modes.get(mode));
            block.seeds.retain(|k, _| !top.values.contains_key(k));
            merge(&mut block.seeds, &above.seeds);
            merge(&mut block.roles, &above.roles);
        }
        merge(&mut out.values, &top.values);
        out
    }

    /// These settings without some colors, also where a mode has its own.
    pub fn without(&self, colors: &[String]) -> Settings {
        let mut out = self.clone();
        out.values.retain(|k, _| !colors.contains(k));
        for mode in MODES {
            out.modes.get_mut(mode).seeds.retain(|k, _| !colors.contains(k));
        }
        out
    }
}

fn merge(into: &mut Values, from: &Values) {
    into.extend(from.iter().map(|(k, v)| (k.clone(), v.clone())));
}

/// What the resolver turns into colors: a color for each mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub seeds: Seeds,
    pub modes: Modes,
}

impl Look {
    /// `values` has every setting.
    pub fn of(values: &Values, modes: &Modes) -> Look {
        let seeds = Seeds { accent: text(values, "accent").into(), surface: text(values, "surface").into() };
        Look { seeds, modes: modes.clone() }
    }

    pub fn seeds_for(&self, mode: &str) -> Seeds {
        let own = &self.modes.get(mode).seeds;
        let pick = |key: &str, base: &str| own.get(key).and_then(Value::as_str).unwrap_or(base).to_string();
        Seeds { accent: pick("accent", &self.seeds.accent), surface: pick("surface", &self.seeds.surface) }
    }
}

/// A setting that is a word or a color. `values` has every setting.
pub fn text<'a>(values: &'a Values, key: &str) -> &'a str {
    values.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A setting that is a number; None when it is linked.
pub fn number(values: &Values, key: &str) -> Option<i64> {
    values.get(key).and_then(Value::as_i64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Bundled,
    User,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub id: String,
    pub name: String,
    /// Every setting: one the file leaves out has its default.
    pub settings: Settings,
    pub description: String,
    pub source: Source,
}

/// An app's own file: its settings, and the preset it last applied or keeps in sync with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Appearance {
    pub settings: Settings,
    pub preset: Option<String>,
    pub sync: bool,
    /// The [`SEED_KEYS`] the app keeps to itself: no preset changes them, and they change no preset.
    pub own_colors: Vec<String>,
    pub palette: Vec<String>,
}

/// A value as the warnings show it (the same text as in Python).
fn show(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => quoted(s),
        Value::Array(items) => format!("[{}]", items.iter().map(show).collect::<Vec<_>>().join(", ")),
        Value::Object(map) => {
            let items: Vec<_> = map.iter().map(|(k, v)| format!("{}: {}", quoted(k), show(v))).collect();
            format!("{{{}}}", items.join(", "))
        }
    }
}

pub(crate) fn quoted(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => out.extend(['\\', c]),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.bytes().skip(1).all(|c| c.is_ascii_hexdigit())
}

/// A font family by name. Its characters are limited because it is written into the stylesheet.
fn is_font(s: &str) -> bool {
    s.chars().count() <= 63
        && s.starts_with(char::is_alphanumeric)
        && !s.ends_with(' ')
        && s.chars().all(|c| c.is_alphanumeric() || " ._&+-".contains(c))
}

pub fn is_preset_id(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && !s.starts_with('-')
        && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn color(value: &Value, place: &str, warnings: &mut Warnings) -> Option<String> {
    if let Some(s) = value.as_str().filter(|s| is_hex(s)) {
        return Some(s.to_ascii_lowercase());
    }
    warnings.push(format!("{place} is {}. Use a color like \"#336699\".", show(value)));
    None
}

/// One setting, checked. None (with a warning) when it is not a valid value for that setting.
pub fn setting_value(key: &str, value: &Value, place: &str, warnings: &mut Warnings) -> Option<Value> {
    match kind(key) {
        None => warnings.push(format!("{place} is an unknown setting and was ignored.")),
        Some(Kind::Color) => return color(value, place, warnings).map(Value::from),
        Some(Kind::Choice(_)) if key == "density" && value == "tightest" => return Some("dense".into()), // its name in 5.3 and 5.4
        Some(Kind::Choice(allowed)) => {
            if value.as_str().is_some_and(|v| allowed.contains(&v)) {
                return Some(value.clone());
            }
            warnings.push(format!("{place} is {}. Use one of these: {}.", show(value), allowed.join(", ")));
        }
        Some(Kind::Font) => {
            if value.as_str().is_some_and(is_font) {
                return Some(value.clone());
            }
            warnings.push(format!("{place} is {}. Use a font name such as \"Verdana\", or \"system\".", show(value)));
        }
        Some(Kind::Number { lowest, highest, linkable, unit }) => {
            let in_range = value.as_i64().is_some_and(|n| (lowest..=highest).contains(&n));
            if in_range || (linkable && value == LINKED) {
                return Some(value.clone());
            }
            let also = if linkable { ", or \"linked\"" } else { "" };
            warnings.push(format!(
                "{place} is {}. Use a whole number from {lowest} to {highest} {unit}{also}.",
                show(value)
            ));
        }
    }
    None
}

pub fn check_schema(data: &Values, place: &str, warnings: &mut Warnings) -> Result<(), SchemaTooNew> {
    match data.get("schema") {
        None | Some(Value::Null) => {
            warnings.push(format!("{place} has no version number, so it was read as version {SCHEMA_VERSION}."));
        }
        Some(version) => match version.as_i64() {
            None => warnings.push(format!(
                "The version number in {place} isn't a whole number, so it was read as version {SCHEMA_VERSION}."
            )),
            Some(v) if v > SCHEMA_VERSION => {
                return Err(SchemaTooNew(format!("{place} was saved by a newer version of the app")));
            }
            Some(_) => {}
        },
    }
    Ok(())
}

fn warn_unknown<'a>(data: &'a Values, mut known: impl FnMut(&'a str) -> bool, place: &str, warnings: &mut Warnings) {
    for key in data.keys().filter(|k| !known(k)) {
        warnings.push(format!("{place}: unknown setting {} was ignored.", quoted(key)));
    }
}

/// The names schema 2 used, which [`upgraded`] replaces.
pub const OLD_KEYS: [&str; 2] = ["material", "outline"];

/// What a schema 2 `[settings]` table's old settings come to: material became transparency, outline
/// became the panel border.
pub fn upgraded(settings: &Values) -> Values {
    let mut out = Values::new();
    let old = |key: &str| settings.get(key).and_then(Value::as_str);
    if !settings.contains_key("transparency") {
        match old("material") {
            Some("glass") => _ = out.insert("transparency".into(), "system".into()),
            Some("solid") => _ = out.insert("transparency".into(), "off".into()),
            _ => {}
        }
    }
    if !settings.contains_key("panel_border") {
        match old("outline") {
            Some("none") => _ = out.insert("panel_border".into(), 0.into()),
            Some("subtle") => _ = out.insert("panel_border".into(), 22.into()),
            Some("strong") => _ = out.insert("panel_border".into(), 40.into()),
            _ => {}
        }
    }
    out
}

/// Written before schema 3 (or without a version, which is read as current).
pub fn outdated(data: &Values) -> bool {
    data.get("schema").and_then(Value::as_i64).is_some_and(|v| v < SCHEMA_VERSION)
}

/// The file's `[settings]`, under today's names.
fn current_settings(data: &Values) -> Option<Value> {
    let settings = data.get("settings")?;
    match settings {
        Value::Object(table) if outdated(data) => {
            let mut table = table.clone();
            let new = upgraded(&table);
            table.retain(|k, _| !OLD_KEYS.contains(&k.as_str()));
            table.extend(new);
            Some(Value::Object(table))
        }
        _ => Some(settings.clone()),
    }
}

/// A `[settings]` table: the settings that have a value, plus the optional per-mode extras.
pub fn parse_settings(data: Option<&Value>, place: &str, warnings: &mut Warnings) -> Settings {
    let mut out = Settings::default();
    let data = match data {
        None | Some(Value::Null) => return out,
        Some(Value::Object(table)) => table,
        Some(_) => {
            warnings.push(format!("{place} must be a section, not a single value."));
            return out;
        }
    };
    warn_unknown(data, |k| SETTING_KEYS.contains(&k) || MODES.contains(&k), place, warnings);
    for key in SETTING_KEYS {
        if let Some(raw) = data.get(key)
            && let Some(v) = setting_value(key, raw, &format!("{place}.{key}"), warnings)
        {
            out.values.insert(key.into(), v);
        }
    }
    for mode in MODES {
        let place = format!("{place}.{mode}");
        let raw = match data.get(mode) {
            None | Some(Value::Null) => continue,
            Some(Value::Object(table)) => table,
            Some(_) => {
                warnings.push(format!("{place} must be a section, not a single value."));
                continue;
            }
        };
        warn_unknown(raw, |k| k == "seeds" || k == "roles", &place, warnings);
        let block = out.modes.get_mut(mode);
        if let Some(Value::Object(seeds)) = raw.get("seeds") {
            warn_unknown(seeds, |k| SEED_KEYS.contains(&k), &format!("{place}.seeds"), warnings);
            for key in SEED_KEYS {
                if let Some(raw) = seeds.get(key)
                    && let Some(v) = color(raw, &format!("{place}.seeds.{key}"), warnings)
                {
                    block.seeds.insert(key.into(), v.into());
                }
            }
        }
        if let Some(Value::Object(roles)) = raw.get("roles") {
            for (role, raw) in roles {
                if !ROLES.contains(&role.as_str()) {
                    warnings.push(format!("{place}.roles: unknown color name {} was ignored.", quoted(role)));
                } else if let Some(v) = color(raw, &format!("{place}.roles.{role}"), warnings) {
                    block.roles.insert(role.clone(), v.into());
                }
            }
        }
    }
    out
}

pub fn parse_preset(data: &Values, id: &str, source: Source) -> Result<(Preset, Warnings), SchemaTooNew> {
    let mut warnings = Warnings::new();
    let place = format!("{id}.toml");
    check_schema(data, &place, &mut warnings)?;
    warn_unknown(data, |k| ["schema", "name", "description", "settings"].contains(&k), &place, &mut warnings);
    let parsed = parse_settings(current_settings(data).as_ref(), &format!("{place}: settings"), &mut warnings);
    let mut settings = Settings { values: defaults(), modes: parsed.modes };
    merge(&mut settings.values, &parsed.values);
    let name = data.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(id);
    let description = data.get("description").and_then(Value::as_str).unwrap_or_default();
    let preset = Preset { id: id.into(), name: name.into(), settings, description: description.into(), source };
    Ok((preset, warnings))
}

pub fn parse_appearance(data: &Values, place: &str) -> Result<(Appearance, Warnings), SchemaTooNew> {
    let mut warnings = Warnings::new();
    check_schema(data, place, &mut warnings)?;
    warn_unknown(
        data,
        |k| ["schema", "preset", "sync", "own_colors", "palette", "settings"].contains(&k),
        place,
        &mut warnings,
    );
    let settings = parse_settings(current_settings(data).as_ref(), &format!("{place}: settings"), &mut warnings);
    let mut out = Appearance { settings, ..Appearance::default() };
    if let Some(raw) = data.get("preset") {
        match raw.as_str().filter(|id| is_preset_id(id)) {
            Some(id) => out.preset = Some(id.into()),
            None => warnings.push(format!(
                "{place}: preset is {}. Use the preset's file name without \".toml\", such as \"glass-green\".",
                show(raw)
            )),
        }
    }
    match data.get("sync") {
        None => {}
        Some(Value::Bool(on)) => out.sync = *on && out.preset.is_some(),
        Some(raw) => warnings.push(format!("{place}: sync is {}. Use true or false.", show(raw))),
    }
    match data.get("own_colors") {
        None => {}
        Some(Value::Array(items)) if items.iter().all(|v| SEED_KEYS.iter().any(|k| v == k)) => {
            out.own_colors =
                SEED_KEYS.iter().filter(|k| items.iter().any(|v| v == *k)).map(|k| k.to_string()).collect();
        }
        Some(raw) => {
            warnings.push(format!("{place}: own_colors is {}. Use a list of \"accent\" and \"surface\".", show(raw)));
        }
    }
    match data.get("palette") {
        None => {}
        Some(Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                if let Some(v) = color(item, &format!("{place}: palette[{i}]"), &mut warnings)
                    && !out.palette.contains(&v)
                {
                    out.palette.push(v);
                }
            }
        }
        Some(_) => warnings.push(format!("{place}: palette must be a list of colors.")),
    }
    Ok((out, warnings))
}

/// What each corner and border setting comes to with its links followed.
pub fn effective(values: &Values) -> Values {
    let mut out = Values::new();
    for group in [["radius", "field_corners", "button_corners"], ["panel_border", "field_border", "button_border"]] {
        let mut above = 0;
        for key in group {
            above = number(values, key).unwrap_or(above);
            out.insert(key.into(), above.into());
        }
    }
    out
}
