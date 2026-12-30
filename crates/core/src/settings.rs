//! User settings: one JSON file, written by the viewer and read by the recorder.

use std::io;
use std::path::{Path, PathBuf};

use end_countdown::CountdownSettings;
use end_countdown::settings::Hotkey;
use serde::{Deserialize, Serialize};

use crate::paths;
use crate::recording::VideoSettings;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardMode {
    /// Group ordinary typing and capture when it pauses (plus periodically while it continues).
    #[default]
    TypingPause,
    /// Request a capture for every keypress; requests are still coalesced.
    EveryKey,
    /// Ignore ordinary typing keys; capture only after action keys and shortcuts.
    ActionKeys,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CaptureScope {
    /// The foreground window alone, taken as [`WindowMethod`] says.
    #[default]
    ActiveWindow,
    /// The monitor that shows the foreground window.
    ActiveMonitor,
    /// The whole virtual desktop.
    AllMonitors,
}

/// How the picture of a window is made.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WindowMethod {
    /// The window draws itself, with its menus and dialogs laid over it: whatever covers it is not in the
    /// picture. Cut out of the screen when the program draws nothing and the window is in front.
    #[default]
    Window,
    /// Cut out of the screen, with whatever lies over the window.
    Screen,
    /// Both pictures are stored.
    Both,
}

/// A size of a picture in pixels.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    fn clamped(self) -> Self {
        Self {
            width: self.width.clamp(200, 16_000),
            height: self.height.clamp(150, 16_000),
        }
    }
}

/// A window size the user can give a window with one click.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WindowSize {
    pub name: String,
    #[serde(flatten)]
    pub size: Size,
}

/// Windows that get screenshots of their own whenever they change, also without focus.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct WatchRule {
    /// Executable name in lower case.
    pub app: String,
    /// Only windows whose title contains this, upper and lower case alike; empty means all.
    pub title: String,
    pub on: bool,
    /// Given once to a window of this rule when it is first seen.
    pub size: Option<Size>,
    /// Time between two looks at a window of this rule; none is `Settings::watch_interval_ms`.
    pub interval_ms: Option<u32>,
}

impl Default for WatchRule {
    fn default() -> Self {
        Self {
            app: String::new(),
            title: String::new(),
            on: true,
            size: None,
            interval_ms: None,
        }
    }
}

impl WatchRule {
    pub fn matches(&self, app: &str, title: &str) -> bool {
        self.on
            && self.app == app.to_lowercase()
            && title.to_lowercase().contains(&self.title.to_lowercase())
    }
}

/// Shorter is of no use: a window takes longer than this to draw itself.
pub const WATCH_INTERVAL_MIN_MS: u32 = 10;
pub const WATCH_INTERVAL_MAX_MS: u32 = 3_600_000;

fn watch_interval(ms: u32) -> u32 {
    ms.clamp(WATCH_INTERVAL_MIN_MS, WATCH_INTERVAL_MAX_MS)
}

/// Only the person at the viewer's window changes these, also by undo: what is recorded about
/// private things, and what agents and the AI get to see.
pub const OWNER_ONLY: [&str; 7] = [
    "watched_windows",
    "video",
    "excluded_apps",
    "excluded_sites",
    "excluded_titles",
    "agent_window_titles",
    "ai_window_titles",
];

/// Suggested breaks. Off until the user sets an interval.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct BreakSettings {
    /// Suggest a break after this much work; 0 is off. Also what a new session starts with.
    pub every_min: u32,
    pub length_min: u32,
    /// Also outside sessions.
    pub always: bool,
}

impl Default for BreakSettings {
    fn default() -> Self {
        Self {
            every_min: 0,
            length_min: 10,
            always: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Empty means the default location.
    pub archive_dir: String,
    pub keyboard_mode: KeyboardMode,
    /// Typing counts as paused after this long without a typing key.
    pub typing_pause_ms: u32,
    /// Longest stretch of continuous typing without a capture.
    pub typing_max_interval_ms: u32,
    /// Delay between a click, tap or drag end and its capture.
    pub click_delay_ms: u32,
    /// Delay between an action key or shortcut and its capture.
    pub key_delay_ms: u32,
    /// Delay between a foreground-window change and its capture.
    pub window_delay_ms: u32,
    /// Minimum spacing of captures during continuous scrolling.
    pub scroll_interval_ms: u32,
    /// Scrolling counts as finished after this long without a scroll event.
    pub scroll_settle_ms: u32,
    /// A stream of clicks or keys delays its capture at most this long.
    pub max_coalesce_ms: u32,
    /// Capture without input every this many seconds while the user is present; 0 disables.
    pub periodic_interval_s: u32,
    pub capture_scope: CaptureScope,
    pub window_method: WindowMethod,
    pub watched_windows: Vec<WatchRule>,
    /// How often each watched window is looked at.
    pub watch_interval_ms: u32,
    /// What the viewer offers as window sizes.
    pub window_sizes: Vec<WindowSize>,
    /// Recordings of windows, which the user starts and stops.
    #[serde(deserialize_with = "or_default")]
    pub video: VideoSettings,
    /// WebP quality, 1 to 100.
    pub quality: u8,
    /// Sharper edges on coloured text at roughly three times the encoding time.
    pub sharp_text: bool,
    /// Delete entries older than this many days; 0 keeps them.
    pub retention_days: u32,
    /// Delete the oldest entries when the archive exceeds this size; 0 means no limit.
    pub max_storage_mb: u64,
    /// Executable names (for example `keepass.exe`) that are never captured while in front.
    pub excluded_apps: Vec<String>,
    /// Record activity periods (which window was in front, for how long).
    pub track_activity: bool,
    /// No input for this long ends the open activity period at the last input.
    pub idle_after_s: u32,
    /// Delete activity periods older than this many days; 0 keeps them. Entries, projects and
    /// rules are never deleted by retention.
    pub activity_retention_days: u32,
    /// Agents may read window titles through the command-line program.
    pub agent_window_titles: bool,
    /// Endroll's own AI may receive window titles and application names. `None` until the user
    /// has been asked; only `Some(true)` allows it (see [`Settings::ai_titles_allowed`]).
    pub ai_window_titles: Option<bool>,
    /// When the user comes back after being away (idle past the threshold, locked or asleep)
    /// while their timer ran, offer to discard the time away.
    pub away_prompt: bool,
    /// Global shortcut that starts or stops the user's time entry timer.
    #[serde(deserialize_with = "or_default")]
    pub timer_hotkey: Hotkey,
    /// Countdown timers: tray indicator, presets, click action, notification, shortcut.
    #[serde(deserialize_with = "or_default")]
    pub countdown: CountdownSettings,
    /// Tell the user this long before a planned session starts; 0 is off.
    pub focus_notice_min: u32,
    /// "Allow for five minutes" works only after this many seconds.
    pub allow_wait_s: u32,
    pub breaks: BreakSettings,
    /// Check-in interval a new session starts with; 0 is off.
    pub checkin_every_min: u32,
    /// Count the user as present without input while the display is kept on or the microphone is
    /// in use, for at most `presence_limit_min` after the last input.
    pub presence: bool,
    pub presence_limit_min: u32,
    /// Name the website of a browser period (needs the extension).
    pub record_sites: bool,
    /// Host names whose periods, with those of their subdomains, are unnamed.
    pub excluded_sites: Vec<String>,
    /// Texts; a period whose window title contains one is unnamed.
    pub excluded_titles: Vec<String>,
}

/// Trimmed, in lower case, sorted, each once.
fn clean_names(names: &[String]) -> Vec<String> {
    let mut names: Vec<String> = names
        .iter()
        .map(|a| a.trim().to_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Read a value that may hold names this build does not know (a newer or hand-edited file):
/// it falls back to its own default instead of failing the whole settings file.
fn or_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            archive_dir: String::new(),
            keyboard_mode: KeyboardMode::TypingPause,
            typing_pause_ms: 1500,
            typing_max_interval_ms: 20_000,
            click_delay_ms: 400,
            key_delay_ms: 400,
            window_delay_ms: 600,
            scroll_interval_ms: 500,
            scroll_settle_ms: 400,
            max_coalesce_ms: 1000,
            periodic_interval_s: 60,
            capture_scope: CaptureScope::ActiveWindow,
            window_method: WindowMethod::Window,
            watched_windows: Vec::new(),
            watch_interval_ms: 5_000,
            window_sizes: [
                ("Full HD", 1920, 1080),
                ("HD", 1280, 720),
                ("QHD", 2560, 1440),
                ("Vertical", 1080, 1920),
            ]
            .map(|(name, width, height)| WindowSize {
                name: name.into(),
                size: Size { width, height },
            })
            .into(),
            video: VideoSettings::default(),
            quality: 80,
            sharp_text: false,
            retention_days: 0,
            max_storage_mb: 20 * 1024,
            excluded_apps: Vec::new(),
            track_activity: true,
            idle_after_s: 180,
            activity_retention_days: 0,
            agent_window_titles: false,
            ai_window_titles: None,
            away_prompt: true,
            timer_hotkey: Hotkey::Off,
            countdown: CountdownSettings::default(),
            focus_notice_min: 5,
            allow_wait_s: 5,
            breaks: BreakSettings::default(),
            checkin_every_min: 0,
            presence: true,
            presence_limit_min: 180,
            record_sites: true,
            excluded_sites: Vec::new(),
            excluded_titles: Vec::new(),
        }
    }
}

impl Settings {
    /// Bring every value into its supported range, so later code needs no checks.
    pub fn normalized(mut self) -> Self {
        self.archive_dir = self.archive_dir.trim().to_string();
        self.typing_pause_ms = self.typing_pause_ms.clamp(200, 10_000);
        self.typing_max_interval_ms = self
            .typing_max_interval_ms
            .clamp(self.typing_pause_ms.max(2_000), 600_000);
        self.click_delay_ms = self.click_delay_ms.clamp(0, 5_000);
        self.key_delay_ms = self.key_delay_ms.clamp(0, 5_000);
        self.window_delay_ms = self.window_delay_ms.clamp(0, 5_000);
        self.scroll_interval_ms = self.scroll_interval_ms.clamp(100, 10_000);
        self.scroll_settle_ms = self.scroll_settle_ms.clamp(100, 5_000);
        self.max_coalesce_ms = self.max_coalesce_ms.clamp(200, 10_000);
        if self.periodic_interval_s != 0 {
            self.periodic_interval_s = self.periodic_interval_s.clamp(5, 3_600);
        }
        self.quality = self.quality.clamp(1, 100);
        self.video = self.video.normalized();
        self.watch_interval_ms = watch_interval(self.watch_interval_ms);
        for rule in &mut self.watched_windows {
            rule.interval_ms = rule.interval_ms.map(watch_interval);
            rule.app = rule.app.trim().to_lowercase();
            rule.title = rule.title.trim().to_string();
            rule.size = rule.size.map(Size::clamped);
        }
        self.watched_windows.retain(|r| !r.app.is_empty());
        let mut seen = std::collections::HashSet::new();
        self.watched_windows
            .retain(|r| seen.insert((r.app.clone(), r.title.to_lowercase())));
        for size in &mut self.window_sizes {
            size.name = size.name.trim().chars().take(40).collect();
            size.size = size.size.clamped();
        }
        self.retention_days = self.retention_days.min(36_500);
        self.idle_after_s = self.idle_after_s.clamp(30, 3_600);
        self.activity_retention_days = self.activity_retention_days.min(36_500);
        self.excluded_apps = clean_names(&self.excluded_apps);
        self.excluded_sites = clean_names(&self.excluded_sites);
        self.excluded_titles = clean_names(&self.excluded_titles);
        self.focus_notice_min = self.focus_notice_min.min(60);
        self.allow_wait_s = self.allow_wait_s.min(120);
        if self.breaks.every_min != 0 {
            self.breaks.every_min = self.breaks.every_min.clamp(5, 480);
        }
        self.breaks.length_min = self.breaks.length_min.clamp(1, 120);
        if self.checkin_every_min != 0 {
            self.checkin_every_min = self.checkin_every_min.clamp(5, 480);
        }
        self.presence_limit_min = self.presence_limit_min.clamp(5, 720);
        self.countdown.validate();
        // One key combination cannot serve both shortcuts: the countdown keeps it.
        if self.timer_hotkey == self.countdown.hotkey {
            self.timer_hotkey = Hotkey::Off;
        }
        self
    }

    /// Load from the default path. A missing or unreadable file yields the defaults.
    pub fn load() -> Self {
        Self::load_from(&paths::settings_path())
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
            .unwrap_or_default()
            .normalized()
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&paths::settings_path())
    }

    /// Write through a temporary file so a reader never sees half a file.
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_vec_pretty(&self.clone().normalized())?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    pub fn archive_path(&self) -> PathBuf {
        if self.archive_dir.is_empty() {
            paths::default_archive_dir()
        } else {
            PathBuf::from(&self.archive_dir)
        }
    }

    /// Whether Endroll's AI may receive window titles. Off until the user says yes.
    pub fn ai_titles_allowed(&self) -> bool {
        self.ai_window_titles == Some(true)
    }

    /// The first rule that watches this window.
    pub fn watch_rule(&self, app: &str, title: &str) -> Option<&WatchRule> {
        self.watched_windows.iter().find(|r| r.matches(app, title))
    }

    pub fn is_excluded(&self, exe: &str) -> bool {
        !self.excluded_apps.is_empty()
            && self
                .excluded_apps
                .binary_search(&exe.to_lowercase())
                .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watched_windows_and_sizes_are_cleaned_and_matched() {
        let json = r#"{"watch_interval_ms": 0, "window_sizes": [{"name": " A ", "width": 5, "height": 99999}],
            "watched_windows": [{"app": " Code.exe ", "title": "Endroll", "interval_ms": 1}, {"app": "code.exe", "title": "endroll"},
            {"app": "", "title": "x"}, {"app": "b.exe", "on": false, "size": {"width": 1920, "height": 1080}}]}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        let s = s.normalized();
        assert_eq!(s.watch_interval_ms, 10);
        assert_eq!(s.watched_windows[0].interval_ms, Some(10));
        assert_eq!(s.watched_windows[1].interval_ms, None);
        assert_eq!(
            (s.window_sizes[0].name.as_str(), s.window_sizes[0].size),
            (
                "A",
                Size {
                    width: 200,
                    height: 16_000
                }
            )
        );
        assert_eq!(s.watched_windows.len(), 2);
        assert!(s.watch_rule("CODE.EXE", "main.rs - endroll").is_some());
        assert!(s.watch_rule("code.exe", "other").is_none());
        assert!(s.watch_rule("b.exe", "").is_none(), "off");
        let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(again, s);
    }

    #[test]
    fn defaults_are_already_normalized() {
        assert_eq!(Settings::default(), Settings::default().normalized());
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let s = Settings {
            typing_pause_ms: 5,
            typing_max_interval_ms: 10,
            quality: 0,
            scroll_interval_ms: 1,
            periodic_interval_s: 1,
            excluded_apps: vec![" KeePass.exe ".into(), "keepass.exe".into(), "".into()],
            ..Settings::default()
        }
        .normalized();
        assert_eq!(s.typing_pause_ms, 200);
        assert_eq!(s.typing_max_interval_ms, 2_000);
        assert_eq!(s.quality, 1);
        assert_eq!(s.scroll_interval_ms, 100);
        assert_eq!(s.periodic_interval_s, 5);
        assert_eq!(s.excluded_apps, vec!["keepass.exe".to_string()]);
        assert!(s.is_excluded("KeePass.exe"));
        assert!(!s.is_excluded("notepad.exe"));
    }

    #[test]
    fn ai_window_titles_is_off_until_the_user_says_yes() {
        let unasked: Settings = serde_json::from_slice(b"{}").unwrap();
        assert_eq!(unasked.ai_window_titles, None);
        assert!(!unasked.ai_titles_allowed());
        let refused: Settings = serde_json::from_slice(br#"{"ai_window_titles":false}"#).unwrap();
        assert!(!refused.ai_titles_allowed());
        let allowed: Settings = serde_json::from_slice(br#"{"ai_window_titles":true}"#).unwrap();
        assert!(allowed.ai_titles_allowed());
    }

    #[test]
    fn countdown_section_is_validated_and_shortcuts_do_not_collide() {
        let mut s = Settings::default();
        s.countdown.presets[0].name = "   ".into();
        s.countdown.hotkey = Hotkey::CtrlAltT;
        s.timer_hotkey = Hotkey::CtrlAltT;
        let s = s.normalized();
        assert_eq!(s.countdown.presets.len(), 4);
        assert_eq!(s.countdown.hotkey, Hotkey::CtrlAltT);
        assert_eq!(s.timer_hotkey, Hotkey::Off);
    }

    #[test]
    fn an_unknown_countdown_value_resets_only_that_section() {
        let json = br#"{"quality": 90, "timer_hotkey": "ctrl_alt_f13",
            "countdown": {"left_click": "explode"}}"#;
        let s: Settings = serde_json::from_slice(json).unwrap();
        assert_eq!(s.quality, 90);
        assert_eq!(s.timer_hotkey, Hotkey::Off);
        assert_eq!(s.countdown, CountdownSettings::default());
    }

    #[test]
    fn periodic_zero_stays_disabled() {
        let s = Settings {
            periodic_interval_s: 0,
            ..Settings::default()
        };
        assert_eq!(s.normalized().periodic_interval_s, 0);
    }

    #[test]
    fn save_and_load_round_trip_and_tolerate_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = Settings {
            keyboard_mode: KeyboardMode::ActionKeys,
            quality: 65,
            ..Settings::default()
        };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);

        std::fs::write(&path, br#"{"quality": 90, "unknown_key": true}"#).unwrap();
        let partial = Settings::load_from(&path);
        assert_eq!(partial.quality, 90);
        assert_eq!(partial.typing_pause_ms, Settings::default().typing_pause_ms);

        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
    }
}
