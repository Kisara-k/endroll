//! The settings file, "Start with Windows" and whether Franziska may use Endroll.

use std::io;
use std::path::Path;

use end_core::Settings;
use end_core::ipc::Request;
use serde::{Deserialize, Serialize};

use super::{Engine, Result, lock};
use crate::autostart;

pub const SETTINGS_CHANGED: &str = "settings-changed";
const SETTINGS_FILE: &str = "settings.json";
/// Settings of the viewer alone. `settings.json` drops keys its struct does not know.
const VIEWER_FILE: &str = "viewer.json";

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct ViewerSettings {
    franziska_access: bool,
}

impl Default for ViewerSettings {
    fn default() -> Self {
        Self {
            franziska_access: true,
        }
    }
}

/// The file's content; `None` when there is no file. A file that cannot be read or understood is
/// an error, so nothing replaces it with defaults.
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let unreadable = |e: &dyn std::fmt::Display| {
        format!(
            "The settings file {} could not be read: {e}. Correct or remove it.",
            path.display()
        )
    };
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| unreadable(&e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(unreadable(&e)),
    }
}

fn read_settings(path: &Path) -> Result<Settings> {
    Ok(read_json::<Settings>(path)?
        .unwrap_or_default()
        .normalized())
}

impl Engine {
    pub fn settings(&self) -> Result<Settings> {
        let mut slot = lock(&self.inner.settings);
        if let Some(settings) = &*slot {
            return Ok(settings.clone());
        }
        let settings = read_settings(&self.inner.home.join(SETTINGS_FILE))?;
        Ok(slot.insert(settings).clone())
    }

    pub fn default_settings(&self) -> Settings {
        Settings::default()
    }

    /// Save settings and tell a running recorder to apply them. Returns the stored values.
    pub fn save_settings(&self, settings: Settings) -> Result<Settings> {
        let settings = settings.normalized();
        let path = self.inner.home.join(SETTINGS_FILE);
        {
            let mut slot = lock(&self.inner.settings);
            // The file may have been edited since it was read.
            read_settings(&path)?;
            std::fs::create_dir_all(settings.archive_path())
                .map_err(|e| format!("The archive folder cannot be used: {e}"))?;
            settings
                .save_to(&path)
                .map_err(|e| format!("The settings could not be saved: {e}"))?;
            *slot = Some(settings.clone());
        }
        self.ask_recorder(Request::Reload);
        self.settings_changed("settings");
        Ok(settings)
    }

    pub fn autostart(&self) -> bool {
        autostart::is_enabled()
    }

    pub fn set_autostart(&self, enabled: bool) -> Result<()> {
        autostart::set_enabled(enabled)?;
        self.settings_changed("autostart");
        Ok(())
    }

    pub fn franziska_access(&self) -> Result<bool> {
        Ok(
            read_json::<ViewerSettings>(&self.inner.home.join(VIEWER_FILE))?
                .unwrap_or_default()
                .franziska_access,
        )
    }

    /// Only the viewer's own window calls this.
    pub fn set_franziska_access(&self, allowed: bool) -> Result<()> {
        let path = self.inner.home.join(VIEWER_FILE);
        let settings = ViewerSettings {
            franziska_access: allowed,
        };
        let save = || -> io::Result<()> {
            std::fs::create_dir_all(&self.inner.home)?;
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&settings)?)?;
            std::fs::rename(&tmp, &path)
        };
        save().map_err(|e| format!("The setting could not be saved: {e}"))?;
        self.settings_changed("franziska_access");
        Ok(())
    }

    fn settings_changed(&self, what: &str) {
        self.emit(SETTINGS_CHANGED, serde_json::json!({ "what": what }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::engine;

    #[test]
    fn saving_stores_the_values_and_says_so() {
        let t = engine();
        let mut settings = t.engine.settings().unwrap();
        settings.quality = 55;
        t.engine.save_settings(settings).unwrap();
        let stored = Settings::load_from(&t.dir.path().join(SETTINGS_FILE));
        assert_eq!(stored.quality, 55);
        let events = t.events.take();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, SETTINGS_CHANGED);
        assert_eq!(events[0].1["what"], "settings");
    }

    #[test]
    fn a_broken_file_is_an_error_and_is_left_alone() {
        let t = engine();
        let path = t.dir.path().join(SETTINGS_FILE);
        std::fs::write(&path, b"not json").unwrap();
        let error = t.engine.settings().unwrap_err();
        assert!(error.starts_with("The settings file"), "{error}");
        assert!(t.engine.save_settings(Settings::default()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"not json");
        assert!(t.events.take().is_empty());
    }

    #[test]
    fn a_file_broken_after_it_was_read_is_not_overwritten() {
        let t = engine();
        let settings = t.engine.settings().unwrap();
        let path = t.dir.path().join(SETTINGS_FILE);
        std::fs::write(&path, b"{").unwrap();
        assert!(t.engine.save_settings(settings).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
    }

    #[test]
    fn a_missing_file_means_the_defaults() {
        let t = engine();
        std::fs::remove_file(t.dir.path().join(SETTINGS_FILE)).unwrap();
        assert_eq!(t.engine.settings().unwrap(), Settings::default());
    }

    #[test]
    fn franziska_is_allowed_until_the_owner_says_no() {
        let t = engine();
        assert_eq!(t.engine.franziska_access(), Ok(true));
        t.engine.set_franziska_access(false).unwrap();
        assert_eq!(t.engine.franziska_access(), Ok(false));
        assert_eq!(t.events.take()[0].1["what"], "franziska_access");
        std::fs::write(t.dir.path().join(VIEWER_FILE), b"?").unwrap();
        assert!(t.engine.franziska_access().is_err());
    }
}
