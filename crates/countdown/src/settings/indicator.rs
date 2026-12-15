//! Tray indicator appearance model. Pure data plus validation.

use serde::{Deserialize, Serialize};

pub type Rgba = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProgressStyle {
    #[default]
    Ring,
    Pie,
    BarHorizontal,
    BarVertical,
    Fill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Content {
    None,
    #[default]
    Time,
    Percent,
    Symbol,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TimeFormat {
    /// Minutes (or seconds under a minute, hours over 99 minutes) without separators.
    #[default]
    Compact,
    /// m:ss or h:mm.
    Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProgressMode {
    /// The indicator drains as time runs out.
    #[default]
    Remaining,
    /// The indicator fills as time passes.
    Elapsed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundShape {
    None,
    #[default]
    Circle,
    RoundedSquare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LineCap {
    #[default]
    Round,
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Clockwise,
    CounterClockwise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WarningKind {
    #[default]
    Percent,
    Minutes,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndicatorStyle {
    pub style: ProgressStyle,
    pub content: Content,
    pub time_format: TimeFormat,
    /// Up to 3 characters, used by `Content::Custom`.
    pub custom_text: String,
    pub progress_mode: ProgressMode,

    pub progress_color: Rgba,
    pub track_color: Rgba,
    pub background_color: Rgba,
    pub text_color: Rgba,
    pub paused_color: Rgba,
    pub finished_color: Rgba,
    pub warning_color: Rgba,

    pub background_shape: BackgroundShape,
    /// Corner radius of the rounded square, fraction of the icon size (0..0.5).
    pub corner_radius: f32,
    /// Stroke thickness as a fraction of the icon size.
    pub thickness: f32,
    /// Space between the icon edge and the indicator, in pixels at 32 px (scaled with size).
    pub padding: f32,
    pub line_cap: LineCap,
    /// Degrees clockwise from 12 o'clock where the ring or pie starts.
    pub start_angle: f32,
    pub direction: Direction,

    pub text_auto_size: bool,
    /// Text height as a fraction of the icon size when `text_auto_size` is off.
    pub text_scale: f32,
    pub text_bold: bool,

    pub warning_enabled: bool,
    pub warning_kind: WarningKind,
    /// Percent (1..=99) or minutes (1..=999) depending on `warning_kind`.
    pub warning_value: f32,

    pub blink_finished: bool,
}

impl Default for IndicatorStyle {
    fn default() -> Self {
        Self {
            style: ProgressStyle::Ring,
            content: Content::Time,
            time_format: TimeFormat::Compact,
            custom_text: String::new(),
            progress_mode: ProgressMode::Remaining,
            progress_color: [0x4C, 0xC2, 0xFF, 0xFF],
            track_color: [0xFF, 0xFF, 0xFF, 0x38],
            background_color: [0x20, 0x20, 0x20, 0xFF],
            text_color: [0xFF, 0xFF, 0xFF, 0xFF],
            paused_color: [0xFF, 0xB9, 0x00, 0xFF],
            finished_color: [0x6C, 0xCB, 0x5F, 0xFF],
            warning_color: [0xFF, 0x6B, 0x6B, 0xFF],
            background_shape: BackgroundShape::Circle,
            corner_radius: 0.28,
            thickness: 0.15,
            padding: 0.0,
            line_cap: LineCap::Flat,
            start_angle: 0.0,
            direction: Direction::Clockwise,
            text_auto_size: true,
            text_scale: 0.5,
            text_bold: true,
            warning_enabled: true,
            warning_kind: WarningKind::Percent,
            warning_value: 10.0,
            blink_finished: true,
        }
    }
}

impl IndicatorStyle {
    /// Clamp every value into its valid range; never fails.
    pub fn validate(&mut self) {
        fn fin(v: f32, default: f32) -> f32 {
            if v.is_finite() { v } else { default }
        }
        self.custom_text = self
            .custom_text
            .chars()
            .filter(|c| !c.is_control())
            .take(3)
            .collect();
        self.corner_radius = fin(self.corner_radius, 0.28).clamp(0.0, 0.5);
        self.thickness = fin(self.thickness, 0.17).clamp(0.04, 0.5);
        self.padding = fin(self.padding, 0.0).clamp(0.0, 8.0);
        self.start_angle = fin(self.start_angle, 0.0).rem_euclid(360.0);
        self.text_scale = fin(self.text_scale, 0.5).clamp(0.2, 1.0);
        self.warning_value = match self.warning_kind {
            WarningKind::Percent => fin(self.warning_value, 10.0).clamp(1.0, 99.0),
            WarningKind::Minutes => fin(self.warning_value, 1.0).clamp(1.0, 999.0),
        };
    }

    /// Built-in themes: (name, style).
    pub fn themes() -> Vec<(&'static str, IndicatorStyle)> {
        let base = IndicatorStyle::default();
        vec![
            ("Windows blue ring", base.clone()),
            (
                "Minimal ring",
                IndicatorStyle {
                    background_shape: BackgroundShape::None,
                    thickness: 0.14,
                    padding: 1.0,
                    track_color: [0x80, 0x80, 0x80, 0x60],
                    ..base.clone()
                },
            ),
            (
                "Bold pie",
                IndicatorStyle {
                    style: ProgressStyle::Pie,
                    content: Content::None,
                    background_shape: BackgroundShape::Circle,
                    progress_color: [0xFF, 0x8A, 0x3D, 0xFF],
                    track_color: [0xFF, 0xFF, 0xFF, 0x28],
                    padding: 3.0,
                    ..base.clone()
                },
            ),
            (
                "Bar with minutes",
                IndicatorStyle {
                    style: ProgressStyle::BarHorizontal,
                    background_shape: BackgroundShape::RoundedSquare,
                    thickness: 0.22,
                    padding: 2.0,
                    line_cap: LineCap::Flat,
                    progress_color: [0x6C, 0xCB, 0x5F, 0xFF],
                    ..base.clone()
                },
            ),
            (
                "Filling tile",
                IndicatorStyle {
                    style: ProgressStyle::Fill,
                    background_shape: BackgroundShape::RoundedSquare,
                    corner_radius: 0.22,
                    progress_mode: ProgressMode::Elapsed,
                    progress_color: [0x9B, 0x6B, 0xFF, 0xFF],
                    track_color: [0x40, 0x40, 0x48, 0xFF],
                    ..base
                },
            ),
        ]
    }
}

pub fn parse_hex(s: &str) -> Option<Rgba> {
    let h = s.trim().trim_start_matches('#');
    let v = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some([v(0)?, v(2)?, v(4)?, 255]),
        8 => Some([v(0)?, v(2)?, v(4)?, v(6)?]),
        3 => {
            let d = |i: usize| {
                u8::from_str_radix(h.get(i..i + 1)?, 16)
                    .ok()
                    .map(|x| x * 17)
            };
            Some([d(0)?, d(1)?, d(2)?, 255])
        }
        _ => None,
    }
}

pub fn to_hex(c: Rgba) -> String {
    if c[3] == 255 {
        format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
    } else {
        format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        assert_eq!(parse_hex("#4CC2FF"), Some([0x4C, 0xC2, 0xFF, 255]));
        assert_eq!(parse_hex("4cc2ff80"), Some([0x4C, 0xC2, 0xFF, 0x80]));
        assert_eq!(parse_hex("#fa0"), Some([0xFF, 0xAA, 0x00, 255]));
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(parse_hex("#GG0000"), None);
        assert_eq!(to_hex([1, 2, 3, 255]), "#010203");
        assert_eq!(to_hex([1, 2, 3, 4]), "#01020304");
    }

    #[test]
    fn validate_clamps() {
        let mut s = IndicatorStyle {
            thickness: 9.0,
            corner_radius: -1.0,
            padding: f32::NAN,
            start_angle: -90.0,
            text_scale: 0.0,
            custom_text: "abcdef".into(),
            warning_value: 500.0,
            ..Default::default()
        };
        s.validate();
        assert_eq!(s.thickness, 0.5);
        assert_eq!(s.corner_radius, 0.0);
        assert_eq!(s.padding, 0.0);
        assert_eq!(s.start_angle, 270.0);
        assert_eq!(s.text_scale, 0.2);
        assert_eq!(s.custom_text, "abc");
        assert_eq!(s.warning_value, 99.0);
    }

    #[test]
    fn themes_are_valid_and_distinct() {
        let themes = IndicatorStyle::themes();
        assert!(themes.len() >= 3);
        for (_, t) in &themes {
            let mut c = t.clone();
            c.validate();
            assert_eq!(&c, t);
        }
        assert_ne!(themes[0].1, themes[1].1);
    }
}
