//! Locations and per-instance names.
//!
//! `CHRONICLE_HOME` moves the application home (settings, log, default archive) and,
//! because the instance name is derived from it, gives tests and development runs their own
//! mutex, pipe and events so they never collide with the real recorder.

use std::path::PathBuf;

pub const HOME_ENV: &str = "CHRONICLE_HOME";
pub const RECORDER_EXE: &str = "chronicle.exe";
pub const VIEWER_EXE: &str = "chronicle-viewer.exe";
pub const CLI_EXE: &str = "chronicle-cli.exe";

fn home_override() -> Option<PathBuf> {
    std::env::var_os(HOME_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Directory of `settings.json` and `recorder.log`.
pub fn home_dir() -> PathBuf {
    home_override().unwrap_or_else(|| env_dir("APPDATA").join("Chronicle"))
}

pub fn settings_path() -> PathBuf {
    home_dir().join("settings.json")
}

pub fn log_path() -> PathBuf {
    home_dir().join("recorder.log")
}

/// The time record: activity periods, entries, projects and rules. It stays in the home
/// directory whatever the archive location is.
pub fn time_db_path() -> PathBuf {
    home_dir().join("time.db")
}

/// Archive location used when the setting is empty.
pub fn default_archive_dir() -> PathBuf {
    match home_override() {
        Some(home) => home.join("archive"),
        None => env_dir("LOCALAPPDATA").join("Chronicle").join("archive"),
    }
}

/// Suffix that separates instances: the user name, plus a hash of an overridden home.
pub fn instance_name() -> String {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_else(|_| "user".into())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match home_override() {
        None => user,
        Some(home) => {
            // FNV-1a, stable across processes (std's hasher is not guaranteed to be).
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for b in home.to_string_lossy().to_lowercase().bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            format!("{user}.{h:016x}")
        }
    }
}

pub fn pipe_name() -> String {
    format!(r"\\.\pipe\Chronicle.{}", instance_name())
}

pub fn recorder_mutex_name() -> String {
    format!(r"Local\Chronicle.Recorder.{}", instance_name())
}

/// The other executable is expected beside the running one.
pub fn sibling_exe(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join(name);
    path.is_file().then_some(path)
}
