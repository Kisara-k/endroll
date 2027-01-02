//! The operations a settings page needs, the same in every language and over every transport.
//!
//! [`handle`] runs one and returns the new state as JSON. The browser side (`web/appearance.ts`)
//! sends the same `op` and `args` over HTTP, a Tauri command or a pipe; `vectors/service.v1.json`
//! holds this and `python/theme_kit/service.py` to the same answers.

use crate::model::{Source, effective, number, quoted, text};
use crate::resolve::{Level, Material, Mode, Role, resolve};
use crate::store::{Error, Store, is_built_in};
use crate::system;
use serde_json::{Map, Value, json};
use std::io;
use std::path::Path;
use std::process::Command;

/// The stylesheet, and a version that changes when it or the state does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Css {
    pub css: String,
    pub version: String,
}

pub fn css(store: &Store) -> Css {
    css_with(store, system::transparency_enabled())
}

fn css_with(store: &Store, transparency: bool) -> Css {
    let (rendered, version, _) = store.render(transparency);
    Css { css: rendered.css, version }
}

pub fn state(store: &Store) -> Value {
    state_with(store, system::transparency_enabled())
}

pub(crate) fn state_with(store: &Store, transparency: bool) -> Value {
    let (rendered, version, st) = store.render(transparency);
    let mut presets: Vec<_> = st.presets.iter().collect();
    presets.sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
    let presets: Vec<Value> = presets
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "built_in": is_built_in(&p.id),
                "edited": p.source == Source::User && is_built_in(&p.id),
                "accent": p.settings.values.get("accent"),
                "surface": p.settings.values.get("surface"),
            })
        })
        .collect();
    let warnings = [st.warnings, rendered.warnings].concat();
    json!({
        "settings": st.values,
        "effective": effective(&st.values), // corners and borders with their links followed
        "preset": st.preset.map(|p| p.id),
        "synced": st.synced,
        "own_colors": st.appearance.own_colors,
        "modified": st.modified,
        "presets": presets,
        "palette": st.appearance.palette,
        "transparency_available": transparency,
        "zoom_available": store.zoom,
        "warnings": warnings,
        "version": version,
        "paths": {
            "settings": store.app_file().to_string_lossy(),
            "presets": store.presets_dir().to_string_lossy(),
        },
    })
}

/// The factor for the app's windows (Tauri: `window.set_zoom`), 1.0 for normal size.
pub fn zoom(store: &Store) -> f64 {
    number(&store.state().values, "zoom").unwrap_or(100) as f64 / 100.0
}

/// Whether the app is dark now; `system_dark` is the OS setting, used when the app follows it.
pub fn is_dark(store: &Store, system_dark: bool) -> bool {
    dark(text(&store.state().values, "mode"), system_dark)
}

fn dark(mode: &str, system_dark: bool) -> bool {
    match mode {
        "dark" => true,
        "light" => false,
        _ => system_dark,
    }
}

/// The page background (`bg`) as `#rrggbb`, for a window's background before its page has loaded.
pub fn background(store: &Store, system_dark: bool) -> String {
    let st = store.state();
    let mode = if dark(text(&st.values, "mode"), system_dark) { Mode::Dark } else { Mode::Light };
    // Neither contrast nor transparency changes this role.
    resolve(&st.look, mode, Level::Standard, Material::Solid).get(Role::Bg).hex()
}

/// Not null, false, zero or empty.
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn required<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, Error> {
    match args.get(key).and_then(Value::as_str) {
        Some(value) if !value.trim().is_empty() && value.chars().count() <= 63 => Ok(value),
        _ => Err(Error::Invalid(format!("{key} must be 1 to 63 characters"))),
    }
}

/// Run one operation and return the new state (for `css`, the stylesheet and its version). `args`
/// is an object, or null for none. After a change, `undo` in the answer is its number for the `undo`
/// operation, or null if nothing changed.
pub fn handle(store: &Store, op: &str, args: &Value) -> Result<Value, Error> {
    handle_with(store, op, args, system::transparency_enabled())
}

pub(crate) fn handle_with(store: &Store, op: &str, args: &Value, transparency: bool) -> Result<Value, Error> {
    let none = Map::new();
    let args = match args {
        Value::Object(args) => args,
        other if !truthy(other) => &none,
        _ => return Err(Error::Invalid("arguments must be an object".into())),
    };
    match op {
        "state" => {}
        "css" => {
            let Css { css, version } = css_with(store, transparency);
            return Ok(json!({"css": css, "version": version}));
        }
        "undo" => match args.get("change").and_then(Value::as_u64) {
            Some(change) => store.undo(change)?, // the number a change was answered with
            None => return Err(Error::Invalid("change must be a number".into())),
        },
        "reveal" => {
            store.ensure_dirs()?;
            open_folder(store.presets_dir())?;
        }
        _ => {
            let undo = store.recorded(|| change(store, op, args))?;
            let mut state = state_with(store, transparency);
            state["undo"] = json!(undo);
            return Ok(state);
        }
    }
    Ok(state_with(store, transparency))
}

fn change(store: &Store, op: &str, args: &Map<String, Value>) -> Result<(), Error> {
    let is_on = |key: &str| args.get(key) == Some(&Value::Bool(true));
    match op {
        "patch" => {
            let mut body = Map::new();
            for key in ["settings", "palette_add", "palette_remove"] {
                if let Some(value) = args.get(key).filter(|v| truthy(v)) {
                    body.insert(key.into(), value.clone());
                }
            }
            if !body.is_empty() {
                store.patch(&Value::Object(body))?;
            }
        }
        // preset null: no preset
        "apply" => match args.get("preset") {
            None | Some(Value::Null) => store.apply(None, false)?,
            Some(_) => store.apply(Some(required(args, "preset")?), is_on("sync"))?,
        },
        "sync" => store.set_sync(is_on("on"))?,
        "own_color" => store.set_own_color(required(args, "setting")?, is_on("on"))?,
        "reset" => store.reset()?,
        "create_preset" => _ = store.create_preset(required(args, "name")?, None, true)?,
        "rename_preset" => store.rename_preset(required(args, "preset")?, required(args, "name")?)?,
        "save_preset" => store.save_preset()?,
        "reset_preset" => store.reset_preset(required(args, "preset")?)?,
        "delete_preset" => store.delete_preset(required(args, "preset")?)?,
        _ => return Err(Error::Invalid(format!("unknown operation {}", quoted(op)))),
    }
    Ok(())
}

#[cfg(windows)]
fn open_folder(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Explorer splits an unquoted argument at commas, and std quotes only for spaces.
    Command::new("explorer.exe").raw_arg(format!("\"{}\"", path.display())).spawn().map(drop)
}

#[cfg(not(windows))]
fn open_folder(path: &Path) -> io::Result<()> {
    Command::new("xdg-open").arg(path).spawn().map(drop)
}
