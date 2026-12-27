//! The settings file, "Start with Windows" and whether a connected agent may use Endroll. Every change is
//! recorded in the history as `setting/<key>` with the value before and after.

use std::io;
use std::path::Path;

use end_core::Settings;
use end_core::ipc::Request;
use end_time::Error;
use end_time::history::{NewChange, Origin, RequestState, Target};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::history::{Noted, current_acting, current_origin};
use super::{Engine, Result, lock};
use crate::autostart;

pub const SETTINGS_CHANGED: &str = "settings-changed";
const SETTINGS_FILE: &str = "settings.json";
/// Target kind of a setting in the history.
pub(super) const SETTING: &str = "setting";
const AUTOSTART: &str = "autostart";
const AGENT_ACCESS: &str = "agent_access";
/// Only the person at the viewer's window changes these, also by undo: the privacy switches and
/// the agents' access. They are recorded like every other setting.
pub(crate) fn owner_only(key: &str) -> bool {
    key == AGENT_ACCESS || end_core::settings::OWNER_ONLY.contains(&key)
}
/// Settings of the viewer alone. `settings.json` drops keys its struct does not know.
const VIEWER_FILE: &str = "viewer.json";

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct ViewerSettings {
    #[serde(alias = "franziska_access")]
    agent_access: bool,
}

impl Default for ViewerSettings {
    fn default() -> Self {
        Self { agent_access: true }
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

/// A setting as a person calls it.
pub(super) fn setting_name(key: &str) -> String {
    match key {
        "archive_dir" => "archive folder",
        "keyboard_mode" => "keyboard capture",
        "typing_pause_ms" => "typing pause (ms)",
        "typing_max_interval_ms" => "longest typing without a capture (ms)",
        "click_delay_ms" => "delay after a click (ms)",
        "key_delay_ms" => "delay after a key (ms)",
        "window_delay_ms" => "delay after a window change (ms)",
        "scroll_interval_ms" => "capture spacing while scrolling (ms)",
        "scroll_settle_ms" => "end of scrolling (ms)",
        "max_coalesce_ms" => "longest capture delay (ms)",
        "periodic_interval_s" => "periodic capture (s)",
        "capture_scope" => "captured monitors",
        "quality" => "image quality",
        "sharp_text" => "sharp text",
        "retention_days" => "screenshot retention (days)",
        "max_storage_mb" => "storage limit (MB)",
        "excluded_apps" => "excluded applications",
        "excluded_sites" => "excluded websites",
        "excluded_titles" => "excluded window titles",
        "record_sites" => "websites in the time record",
        "presence" => "presence without input",
        "presence_limit_min" => "longest presence without input (min)",
        "breaks" => "suggested breaks",
        "checkin_every_min" => "check-in interval (min)",
        "focus_notice_min" => "notice before a planned session (min)",
        "allow_wait_s" => "wait before allowing something blocked (s)",
        "track_activity" => "time tracking",
        "idle_after_s" => "idle threshold (s)",
        "activity_retention_days" => "activity retention (days)",
        "agent_window_titles" => "window titles for agents",
        "ai_window_titles" => "window titles for Endroll's AI",
        "away_prompt" => "time away prompt",
        "timer_hotkey" => "timer shortcut",
        "countdown" => "countdown timers",
        AUTOSTART => "Start with Windows",
        AGENT_ACCESS => "access for connected agents",
        other => return other.replace('_', " "),
    }
    .to_string()
}

struct Edit {
    key: String,
    before: Value,
    after: Value,
}

fn fields(settings: &Settings) -> Result<serde_json::Map<String, Value>> {
    match serde_json::to_value(settings) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err("The settings could not be written down.".to_string()),
    }
}

fn edits(before: &Settings, after: &Settings) -> Result<Vec<Edit>> {
    let before = fields(before)?;
    Ok(fields(after)?
        .into_iter()
        .filter_map(|(key, after)| {
            let before = before.get(&key).cloned().unwrap_or(Value::Null);
            (before != after).then_some(Edit { key, before, after })
        })
        .collect())
}

fn switch(key: &str, before: bool, after: bool) -> Vec<Edit> {
    let edit = Edit {
        key: key.to_string(),
        before: Value::Bool(before),
        after: Value::Bool(after),
    };
    if before == after { vec![] } else { vec![edit] }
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
        // The file may have been edited since it was read.
        let stored = read_settings(&path)?;
        std::fs::create_dir_all(settings.archive_path())
            .map_err(|e| format!("The archive folder cannot be used: {e}"))?;
        let noted = self.record_settings(edits(&stored, &settings)?, || {
            self.write_settings(&settings)
        })?;
        self.ask_recorder(Request::Reload);
        self.settings_changed("settings");
        self.history_noted(noted);
        Ok(settings)
    }

    fn write_settings(&self, settings: &Settings) -> Result<()> {
        let mut slot = lock(&self.inner.settings);
        settings
            .save_to(&self.inner.home.join(SETTINGS_FILE))
            .map_err(|e| format!("The settings could not be saved: {e}"))?;
        *slot = Some(settings.clone());
        Ok(())
    }

    /// Record `edits` in the history and run `write`; a change that cannot be recorded is not
    /// made, and a failed write takes the records back.
    fn record_settings(
        &self,
        edits: Vec<Edit>,
        write: impl FnOnce() -> Result<()>,
    ) -> Result<Option<Noted>> {
        if edits.is_empty() {
            write()?;
            return Ok(None);
        }
        let origin = current_origin();
        if origin != Origin::User && edits.iter().any(|e| owner_only(&e.key)) {
            return Err("Only you can change that, in Endroll's window.".to_string());
        }
        let acting = current_acting();
        let prefix = match &acting {
            Some(a) if matches!(origin, Origin::Agent(_)) && !a.actor.name.is_empty() => {
                format!("{}: ", a.actor.name)
            }
            _ => String::new(),
        };
        let person = acting.is_none();
        let given = acting.and_then(|a| a.request);
        let count = edits.len();
        let title = match edits.as_slice() {
            [one] => format!("Changed {}", setting_name(&one.key)),
            _ => format!("Changed {count} settings"),
        };
        self.time(|db| {
            let journal = db.journal()?;
            let failed = |e: end_time::history::Error| Error::Invalid(e.to_string());
            let request = match given {
                Some(id) => id,
                None => journal
                    .begin_request(origin, &format!("{prefix}{title}"))
                    .map_err(failed)?,
            };
            let mut ids = Vec::with_capacity(count);
            let written = edits
                .into_iter()
                .try_for_each(|e| {
                    let id = journal
                        .record(NewChange {
                            request: Some(request),
                            origin,
                            target: Target::new(SETTING, e.key.as_str()),
                            before: Some(e.before.to_string()),
                            after: Some(e.after.to_string()),
                            label: format!("{prefix}Changed {}", setting_name(&e.key)),
                            depends_on: None,
                        })
                        .map_err(failed)?;
                    ids.push(id);
                    Ok(())
                })
                .and_then(|()| write().map_err(Error::Invalid));
            if written.is_err() {
                for id in ids.iter().rev() {
                    // A record that stays behind undoes to nothing.
                    let _ = journal.retract(*id);
                }
            }
            if given.is_none() {
                let state = match &written {
                    Ok(()) => RequestState::Done,
                    Err(e) => RequestState::Stopped(e.to_string()),
                };
                // The change is made by now; marking the request must not fail it.
                let _ = journal.set_request_state(request, state);
            }
            written?;
            let notice = person.then(|| match ids.as_slice() {
                [_] => super::history::notice(db, &ids).ok().flatten(),
                _ => Some(title.clone()),
            });
            Ok(Some(Noted {
                ids,
                notice: notice.flatten(),
            }))
        })
    }

    /// A setting as the history holds it.
    pub(super) fn setting_content(&self, key: &str) -> Result<Option<String>> {
        Ok(match key {
            AUTOSTART => Some(Value::Bool(self.autostart()).to_string()),
            AGENT_ACCESS => Some(Value::Bool(self.agent_access()?).to_string()),
            _ => fields(&read_settings(&self.inner.home.join(SETTINGS_FILE))?)?
                .get(key)
                .map(Value::to_string),
        })
    }

    /// Put a recorded value back, without recording. The history calls it for an undo.
    pub(super) fn put_setting(&self, key: &str, content: Option<&str>) -> Result<()> {
        let gone = || format!("The setting {} no longer exists.", setting_name(key));
        let unfit = || "The earlier value no longer fits this setting.".to_string();
        let value: Value = serde_json::from_str(content.ok_or_else(gone)?).map_err(|_| unfit())?;
        match key {
            AUTOSTART => autostart::set_enabled(value.as_bool().ok_or_else(unfit)?),
            AGENT_ACCESS => self.write_agent_access(value.as_bool().ok_or_else(unfit)?),
            _ => {
                let mut map = fields(&read_settings(&self.inner.home.join(SETTINGS_FILE))?)?;
                *map.get_mut(key).ok_or_else(gone)? = value;
                let settings: Settings =
                    serde_json::from_value(Value::Object(map)).map_err(|_| unfit())?;
                std::fs::create_dir_all(settings.archive_path())
                    .map_err(|e| format!("The archive folder cannot be used: {e}"))?;
                self.write_settings(&settings.normalized())
            }
        }
    }

    /// Tell the recorder and the screens after an undo wrote settings.
    pub(super) fn settings_restored(&self) {
        self.ask_recorder(Request::Reload);
        self.settings_changed("settings");
    }

    pub fn autostart(&self) -> bool {
        autostart::is_enabled()
    }

    pub fn set_autostart(&self, enabled: bool) -> Result<()> {
        let noted = self.record_settings(switch(AUTOSTART, self.autostart(), enabled), || {
            autostart::set_enabled(enabled)
        })?;
        self.settings_changed(AUTOSTART);
        self.history_noted(noted);
        Ok(())
    }

    pub fn agent_access(&self) -> Result<bool> {
        Ok(
            read_json::<ViewerSettings>(&self.inner.home.join(VIEWER_FILE))?
                .unwrap_or_default()
                .agent_access,
        )
    }

    /// Only the viewer's own window calls this.
    pub fn set_agent_access(&self, allowed: bool) -> Result<()> {
        let before = self.agent_access()?;
        let noted = self.record_settings(switch(AGENT_ACCESS, before, allowed), || {
            self.write_agent_access(allowed)
        })?;
        self.settings_changed(AGENT_ACCESS);
        self.history_noted(noted);
        Ok(())
    }

    fn write_agent_access(&self, allowed: bool) -> Result<()> {
        let path = self.inner.home.join(VIEWER_FILE);
        let settings = ViewerSettings {
            agent_access: allowed,
        };
        let save = || -> io::Result<()> {
            std::fs::create_dir_all(&self.inner.home)?;
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&settings)?)?;
            std::fs::rename(&tmp, &path)
        };
        save().map_err(|e| format!("The setting could not be saved: {e}"))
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
        let names: Vec<_> = events.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(names, [SETTINGS_CHANGED, "history-changed"]);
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
    fn agents_are_allowed_until_the_owner_says_no() {
        let t = engine();
        assert_eq!(t.engine.agent_access(), Ok(true));
        t.engine.set_agent_access(false).unwrap();
        assert_eq!(t.engine.agent_access(), Ok(false));
        assert_eq!(t.events.take()[0].1["what"], "agent_access");
        std::fs::write(t.dir.path().join(VIEWER_FILE), b"?").unwrap();
        assert!(t.engine.agent_access().is_err());
    }

    #[test]
    fn access_saved_under_its_earlier_name_is_kept_and_can_be_undone() {
        use end_time::history::{Journal, NewChange, Origin, Target};
        let t = engine();
        std::fs::write(
            t.dir.path().join(VIEWER_FILE),
            r#"{"franziska_access":false}"#,
        )
        .unwrap();
        let id = Journal::open(&t.dir.path().join("history.db"))
            .unwrap()
            .record(NewChange {
                request: None,
                origin: Origin::User,
                target: Target::new(SETTING, "franziska_access"),
                before: Some("true".into()),
                after: Some("false".into()),
                label: "Changed access".into(),
                depends_on: None,
            })
            .unwrap();
        assert_eq!(t.engine.agent_access(), Ok(false));
        t.engine.history_undo(&[id.0]).unwrap();
        assert_eq!(t.engine.agent_access(), Ok(true));
    }
}
