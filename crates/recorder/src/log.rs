//! A small append-only log file for problems; the recorder has no console.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const MAX_BYTES: u64 = 512 * 1024;

static LOG: OnceLock<Mutex<File>> = OnceLock::new();

/// Open the log, starting over when it has grown large.
pub fn init(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(path);
    }
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = LOG.set(Mutex::new(file));
    }
}

pub fn log(message: &str) {
    if let Some(file) = LOG.get() {
        let _ = writeln!(
            file.lock().unwrap(),
            "[{}] {message}",
            end_core::local_time_string()
        );
    }
}
