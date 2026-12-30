//! Video of one window: the user's choices, what runs now, and the lines the helper program
//! (`endroll-video.exe`) writes. The recorder starts one helper per recording and ends it by closing
//! its standard input, so a recording is also finished when the recorder dies.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Folder of the recordings inside the archive folder.
pub const FOLDER: &str = "videos";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoQuality {
    #[default]
    Standard,
    /// Closer to the original at about twice the size.
    High,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct VideoSettings {
    /// Frames per second: 30 or 60.
    pub fps: u32,
    pub quality: VideoQuality,
    /// The sound of the recorded application, and of no other.
    pub sound: bool,
    pub cursor: bool,
    /// While a watched window is recorded, look at it for screenshots every five seconds at most.
    pub fewer_screenshots: bool,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            fps: 30,
            quality: VideoQuality::Standard,
            sound: false,
            cursor: true,
            fewer_screenshots: false,
        }
    }
}

impl VideoSettings {
    pub fn normalized(mut self) -> Self {
        self.fps = if self.fps > 45 { 60 } else { 30 };
        self
    }
}

/// A recording that runs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Recording {
    pub hwnd: i64,
    pub app: String,
    pub app_name: String,
    pub started_ts: i64,
    /// Being finished; no new frames are taken.
    pub stopping: bool,
}

/// One line of JSON from the helper.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum HelperLine {
    /// The first frame is on its way into the file.
    Started {
        width: u32,
        height: u32,
        encoder: String,
        sound: bool,
        /// What could not be had and was left out, for the user.
        note: Option<String>,
    },
    Finished {
        seconds: f64,
        frames: u64,
        /// Frames the encoder had no time for.
        left_out: u64,
        /// The window closed; nobody asked to stop.
        window_closed: bool,
    },
    Failed {
        message: String,
    },
}

pub fn folder(archive: &Path) -> PathBuf {
    archive.join(FOLDER)
}

/// What an unfinished recording is called.
pub const PARTIAL: &str = ".partial.mp4";

pub fn partial_path(out: &Path) -> PathBuf {
    out.with_extension(&PARTIAL[1..])
}

/// The name of the finished recording; `None` when this is none that was cut off.
pub fn final_path(partial: &Path) -> Option<PathBuf> {
    let name = partial.file_name()?.to_str()?.strip_suffix(PARTIAL)?;
    Some(partial.with_file_name(format!("{name}.mp4")))
}

/// A file name that sorts by time and says what it shows.
pub fn file_stem(local_time: &str, app_name: &str) -> String {
    let name: String = app_name
        .chars()
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
        .take(60)
        .collect();
    let name = name.trim().trim_end_matches('.');
    let name = name.strip_suffix(".exe").unwrap_or(name);
    if name.is_empty() {
        local_time.to_string()
    } else {
        format!("{local_time} {name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_file_names_are_safe_and_sort_by_time() {
        let t = "2026-12-30 14-05-09";
        assert_eq!(
            file_stem(t, "Google Chrome"),
            "2026-12-30 14-05-09 Google Chrome"
        );
        assert_eq!(file_stem(t, r"a/b\c:d*?."), "2026-12-30 14-05-09 abcd");
        assert_eq!(file_stem(t, "game.exe"), "2026-12-30 14-05-09 game");
        assert_eq!(file_stem(t, " \u{7} "), t);
        // No point is left in a name: what follows one would count as its type.
        let out = PathBuf::from("v").join(format!("{}.mp4", file_stem(t, "Node.js 1.2")));
        assert_eq!(final_path(&partial_path(&out)), Some(out.clone()));
        assert_eq!(final_path(&out), None);
    }

    #[test]
    fn video_settings_keep_to_the_two_rates() {
        for (asked, got) in [(0, 30), (30, 30), (50, 60), (144, 60)] {
            let s = VideoSettings {
                fps: asked,
                ..VideoSettings::default()
            };
            assert_eq!(s.normalized().fps, got);
        }
    }

    #[test]
    fn helper_lines_have_a_stable_format() {
        let line =
            r#"{"event":"finished","seconds":1.5,"frames":45,"left_out":0,"window_closed":true}"#;
        let parsed: HelperLine = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_string(&parsed).unwrap(), line);
    }
}
