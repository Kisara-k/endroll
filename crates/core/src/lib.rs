//! Shared core of Endroll: everything the recorder and the viewer both need,
//! and nothing that touches Windows input or screen capture.

pub mod block;
pub mod browser;
pub mod focus;
pub mod ipc;
pub mod paths;
pub mod plan;
pub mod recording;
pub mod scheduler;
pub mod settings;
pub mod storage;

pub use end_countdown as countdown;
pub use scheduler::{Event, Scheduler, Trigger};
pub use settings::{
    CaptureScope, KeyboardMode, Settings, Size, WatchRule, WindowMethod, WindowSize,
};
pub use storage::{Archive, DaySummary, NewShot, Shot, Stats};

/// Local wall-clock time for log lines.
pub fn local_time_string() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Milliseconds since the Unix epoch, UTC.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
