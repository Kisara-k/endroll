//! Control protocol between the recorder (server) and the viewer or a second recorder start
//! (clients): one JSON request line and one JSON response line per pipe connection.

use std::io::{self, BufRead, BufReader, Write};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Status,
    /// Pause screenshots and time tracking.
    Pause,
    /// Resume screenshots and time tracking.
    Resume,
    PauseScreenshots,
    ResumeScreenshots,
    PauseTracking,
    ResumeTracking,
    /// Re-read `settings.json`.
    Reload,
    OpenViewer,
    Exit,
}

/// Activity counters since the recorder started. Counts only; no content.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Frames handed to the encoder.
    pub captured: u64,
    /// Entries written to the archive.
    pub stored: u64,
    /// Captures skipped because the screen was identical to the previous one.
    pub duplicates: u64,
    /// Captures lost because the encode queue was full.
    pub dropped: u64,
    /// Captures skipped because an excluded application was in front.
    pub excluded: u64,
    /// Failed captures or writes.
    pub errors: u64,
    pub clicks: u64,
    pub drags: u64,
    /// Wheel events seen by the mouse hook (mouse wheel, and touchpad where Windows
    /// translates it).
    pub wheel: u64,
    /// Multi-finger touchpad movement seen through Raw Input.
    pub touchpad_scrolls: u64,
    /// Touchpad reports seen through Raw Input (any contact).
    pub touchpad_reports: u64,
    pub typing_keys: u64,
    pub action_keys: u64,
    pub shortcuts: u64,
    pub window_changes: u64,
    /// Activity periods opened.
    #[serde(default)]
    pub spans: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub pid: u32,
    pub version: String,
    /// Screenshots and time tracking are both paused by the user.
    pub paused: bool,
    /// Screenshots are paused by the user.
    #[serde(default)]
    pub screenshots_paused: bool,
    /// Time tracking is paused by the user.
    #[serde(default)]
    pub tracking_paused: bool,
    /// An activity period can be recorded right now: the setting is on, tracking is not
    /// paused or suspended, and the time database is open.
    #[serde(default)]
    pub tracking: bool,
    /// Not capturing because the session is locked or the machine is asleep.
    pub suspended: bool,
    /// When the recorder started, milliseconds since the Unix epoch.
    pub started_ts: i64,
    pub archive_dir: String,
    pub counters: Counters,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Response {
    Ok { status: Status },
    Error { message: String },
}

const ERROR_PIPE_BUSY: i32 = 231;

/// Send one request to the running recorder. `NotFound` means no recorder is running.
pub fn send(req: Request) -> io::Result<Response> {
    send_to(&paths::pipe_name(), req)
}

pub fn send_to(pipe: &str, req: Request) -> io::Result<Response> {
    let mut attempts = 0;
    let file = loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe)
        {
            Ok(f) => break f,
            // The single server instance is talking to another client; it will be back.
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempts < 50 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(e),
        }
    };
    let mut line = serde_json::to_string(&req)?;
    line.push('\n');
    (&file).write_all(line.as_bytes())?;
    let mut reply = String::new();
    BufReader::new(&file).read_line(&mut reply)?;
    serde_json::from_str(&reply).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// True when the error from [`send`] means that no recorder is listening.
pub fn is_not_running(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_use_a_stable_wire_format() {
        assert_eq!(
            serde_json::to_string(&Request::OpenViewer).unwrap(),
            r#"{"cmd":"open_viewer"}"#
        );
        let r: Request = serde_json::from_str(r#"{"cmd":"pause"}"#).unwrap();
        assert_eq!(r, Request::Pause);
        assert!(serde_json::from_str::<Request>(r#"{"cmd":"format_disk"}"#).is_err());
    }

    #[test]
    fn separate_pause_requests_have_their_own_wire_names() {
        for (request, wire) in [
            (Request::PauseScreenshots, "pause_screenshots"),
            (Request::ResumeScreenshots, "resume_screenshots"),
            (Request::PauseTracking, "pause_tracking"),
            (Request::ResumeTracking, "resume_tracking"),
        ] {
            let json = format!(r#"{{"cmd":"{wire}"}}"#);
            assert_eq!(serde_json::to_string(&request).unwrap(), json);
            assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request);
        }
    }

    #[test]
    fn a_status_from_an_older_recorder_reads_as_not_tracking() {
        let json = r#"{"result":"ok","status":{"pid":1,"version":"0.1.0","paused":false,
            "suspended":false,"started_ts":5,"archive_dir":"C:/x","counters":{"captured":0,
            "stored":0,"duplicates":0,"dropped":0,"excluded":0,"errors":0,"clicks":0,"drags":0,
            "wheel":0,"touchpad_scrolls":0,"touchpad_reports":0,"typing_keys":0,"action_keys":0,
            "shortcuts":0,"window_changes":0}}}"#;
        let Response::Ok { status } = serde_json::from_str::<Response>(json).unwrap() else {
            panic!("not ok");
        };
        assert!(!status.tracking && !status.tracking_paused && !status.screenshots_paused);
        assert_eq!(status.counters.spans, 0);
    }

    #[test]
    fn responses_round_trip() {
        let resp = Response::Ok {
            status: Status {
                pid: 1,
                version: "0.1.0".into(),
                paused: true,
                screenshots_paused: true,
                tracking_paused: true,
                tracking: false,
                suspended: false,
                started_ts: 5,
                archive_dir: "C:/x".into(),
                counters: Counters {
                    stored: 3,
                    ..Counters::default()
                },
            },
        };
        let json = serde_json::to_string(&resp).unwrap();
        assert_eq!(serde_json::from_str::<Response>(&json).unwrap(), resp);
    }

    #[test]
    fn a_missing_recorder_is_reported_as_not_running() {
        let err = send_to(r"\\.\pipe\Chronicle.test.nobody-listens", Request::Status).unwrap_err();
        assert!(is_not_running(&err), "{err:?}");
    }
}
