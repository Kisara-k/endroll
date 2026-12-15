//! Countdown settings data model: defaults and validation. No file access: the values are a
//! section of the application's settings file (`end-core::settings`).

pub mod indicator;

pub use indicator::IndicatorStyle;
use serde::{Deserialize, Serialize};

/// What a left click on the tray icon does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClickAction {
    #[default]
    OpenWindow,
    ToggleStartPause,
    ShowMenu,
    None,
}

/// A global keyboard shortcut, chosen from a short fixed list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Hotkey {
    #[default]
    Off,
    CtrlAltSpace,
    CtrlAltT,
    CtrlShiftF9,
    CtrlAltS,
    CtrlShiftF10,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CountdownSettings {
    pub indicator: IndicatorStyle,
    pub presets: Vec<Preset>,
    pub left_click: ClickAction,
    /// Show a notification when a countdown finishes.
    pub notifications: bool,
    /// Play the notification sound with it.
    pub sound: bool,
    /// Starts or pauses the countdown shown in the tray.
    pub hotkey: Hotkey,
}

impl Default for CountdownSettings {
    fn default() -> Self {
        let preset = |name: &str, minutes: u64| Preset {
            name: name.into(),
            duration_ms: minutes * 60_000,
        };
        Self {
            indicator: IndicatorStyle::default(),
            presets: vec![
                preset("Focus", 25),
                preset("Short break", 5),
                preset("Long break", 15),
                preset("Tea", 3),
                preset("Quick", 1),
            ],
            left_click: ClickAction::OpenWindow,
            notifications: true,
            sound: true,
            hotkey: Hotkey::Off,
        }
    }
}

pub const MAX_PRESETS: usize = 20;

impl CountdownSettings {
    pub fn validate(&mut self) {
        self.indicator.validate();
        self.presets.truncate(MAX_PRESETS);
        for p in &mut self.presets {
            p.name = p.name.trim().chars().take(40).collect();
            p.duration_ms = p
                .duration_ms
                .clamp(crate::timer::MIN_DURATION_MS, crate::timer::MAX_DURATION_MS);
        }
        self.presets.retain(|p| !p.name.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let mut s = CountdownSettings::default();
        let before = s.clone();
        s.validate();
        assert_eq!(s, before);
    }

    #[test]
    fn validate_cleans_presets() {
        let mut s = CountdownSettings {
            presets: vec![
                Preset {
                    name: "  ".into(),
                    duration_ms: 5,
                },
                Preset {
                    name: " Ok ".into(),
                    duration_ms: 5,
                },
            ],
            ..CountdownSettings::default()
        };
        s.validate();
        assert_eq!(s.presets.len(), 1);
        assert_eq!(s.presets[0].name, "Ok");
        assert_eq!(s.presets[0].duration_ms, crate::timer::MIN_DURATION_MS);
    }

    #[test]
    fn a_settings_file_without_the_section_reads_as_defaults() {
        let s: CountdownSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, CountdownSettings::default());
    }
}
