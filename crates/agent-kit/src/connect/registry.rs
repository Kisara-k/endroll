//! `<dir>/apps/<name>.json`, written atomically.
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Error, Registration, Result};

/// The name is used as a file name.
pub(super) fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if ok {
        Ok(())
    } else {
        Err(Error::Protocol(format!(
            "\"{name}\" is not a valid application name."
        )))
    }
}

fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join("apps").join(format!("{name}.json"))
}

fn failed(what: &str, path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Protocol(format!("Could not {what} {}: {e}", path.display()))
}

pub(super) fn read(dir: &Path, name: &str) -> Result<Option<Registration>> {
    check_name(name)?;
    let path = file(dir, name);
    let text = match fs::read(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(failed("read", &path, e)),
    };
    serde_json::from_slice(&text)
        .map(Some)
        .map_err(|e| failed("understand", &path, e))
}

/// Held while reading and writing, so one instance cannot clear what another just wrote.
fn lock(dir: &Path, name: &str) -> Result<File> {
    let path = dir.join("apps").join(format!("{name}.lock"));
    fs::create_dir_all(dir.join("apps")).map_err(|e| failed("create the folder of", &path, e))?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| failed("open", &path, e))?;
    file.lock().map_err(|e| failed("lock", &path, e))?;
    Ok(file)
}

fn write(dir: &Path, r: &Registration) -> Result<()> {
    let path = file(dir, &r.name);
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let text = serde_json::to_vec_pretty(r).map_err(|e| failed("write", &path, e))?;
    fs::write(&temp, text).map_err(|e| failed("write", &temp, e))?;
    // Windows can refuse the rename for a moment while another program has the file open.
    let mut tries = 0;
    loop {
        match fs::rename(&temp, &path) {
            Ok(()) => return Ok(()),
            Err(_) if tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(failed("write", &path, e));
            }
        }
    }
}

pub(super) fn register(dir: &Path, r: &Registration) -> Result<()> {
    let _lock = lock(dir, &r.name)?;
    write(dir, r)
}

/// Clears pid, port, token and start time, only while the file is still this server's.
pub(super) fn clear(dir: &Path, name: &str, started_at: &str) -> Result<()> {
    let _lock = lock(dir, name)?;
    match read(dir, name)? {
        Some(mut r) if r.started_at.as_deref() == Some(started_at) => {
            (r.pid, r.port, r.token, r.started_at) = (None, None, None, None);
            write(dir, &r)
        }
        _ => Ok(()),
    }
}
