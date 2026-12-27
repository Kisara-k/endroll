//! An app's `theme-kit.json`: its id and first look, in one file at the project's root.
//!
//! ```json
//! {"app": "engram", "defaults": {"accent": "#7aa2f7", "light": {"seeds": {"accent": "#3b5bdb"}}}}
//! ```
//!
//! `app` names the settings folder, `%APPDATA%\<app>`. `defaults` is a `[settings]` table; without it
//! the app starts with the default preset. `"zoom": true` says that the app zooms its own windows, so the
//! panel offers it; a web app leaves that to the browser. Atlas finds the apps to show by the same file.

use crate::store::Error;
use serde_json::Value;

pub const MANIFEST: &str = "theme-kit.json";

#[derive(Clone, Debug)]
pub struct Manifest {
    pub app: String,
    /// None when the app starts with the default preset.
    pub defaults: Option<Value>,
    /// The app zooms its own windows.
    pub zoom: bool,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Manifest, Error> {
        let data: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| Error::Invalid(format!("{MANIFEST} is not valid JSON: {e}")))?;
        let app = data.get("app").and_then(Value::as_str).unwrap_or_default();
        // It becomes a folder name under %APPDATA%.
        let plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_');
        if app.trim().is_empty() || app.starts_with('.') || !app.chars().all(plain) {
            return Err(Error::Invalid(format!("{MANIFEST}: \"app\" must be the name of the app's settings folder")));
        }
        let defaults = data.get("defaults").filter(|d| crate::service::truthy(d)).cloned();
        let zoom = data.get("zoom") == Some(&Value::Bool(true));
        Ok(Manifest { app: app.into(), defaults, zoom })
    }
}
