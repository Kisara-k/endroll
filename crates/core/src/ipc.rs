//! Control protocol between the recorder (server) and the viewer or a second recorder start
//! (clients): one JSON request line and one JSON response line per pipe connection.

use std::io::{self, BufRead, BufReader, Write};
use std::time::Duration;

use end_countdown::timer::TimerCommand;
use serde::{Deserialize, Serialize};

use crate::focus::{FocusAction, FocusStatus};
use crate::paths;
use crate::recording::Recording;

/// A change to the countdown timers, which the recorder owns.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum CountdownAction {
    /// Create a countdown; `start` also starts it and shows it in the tray. The new countdown
    /// is the one with the highest id in the reply. Names are cut to 40 characters.
    Add {
        name: String,
        duration_ms: u64,
        #[serde(default)]
        start: bool,
    },
    /// Change name, duration and options. Changing the duration puts the countdown back to
    /// idle; changing only name or options leaves it running.
    Update {
        id: u64,
        name: String,
        duration_ms: u64,
        #[serde(default)]
        repeat: bool,
        #[serde(default)]
        overtime: bool,
    },
    Remove {
        id: u64,
    },
    /// Start, pause, resume, reset, restart, stop or add time. A command that changes nothing
    /// (pausing an idle countdown) is answered with the unchanged status, not an error; an
    /// unknown id is an error.
    Command {
        id: u64,
        command: TimerCommand,
    },
    /// Choose the countdown the tray icon shows.
    Show {
        id: u64,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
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
    /// Change a countdown. The reply's status carries the new countdown list.
    Countdown {
        #[serde(flatten)]
        action: CountdownAction,
    },
    /// Answer the pending time away. It is matched by `from_ts`, so an answer to an absence
    /// that has since been replaced changes nothing. `discard` ends the entry at `from_ts`
    /// and starts a like one at the return; otherwise the time is kept. Either way the
    /// pending absence is forgotten.
    ResolveAway {
        from_ts: i64,
        discard: bool,
    },
    /// Change focus sessions. The reply's status carries the result.
    Focus {
        /// Refuse unless this is the current session.
        #[serde(default)]
        session: Option<i64>,
        /// The agent that asks; `None` is the user.
        #[serde(default)]
        by: Option<String>,
        change: FocusAction,
    },
    /// The open windows; answered with [`Response::Windows`].
    Windows,
    /// Give a window's picture this size; answered with [`Response::Sized`].
    SizeWindow {
        hwnd: i64,
        width: u32,
        height: u32,
    },
    /// Put a window back to where it was before its first `SizeWindow`.
    RestoreWindow {
        hwnd: i64,
    },
    /// Take one screenshot now, also while screenshots are off.
    Capture {
        #[serde(flatten)]
        target: CaptureTarget,
    },
    /// Start a video of a window. The reply comes once it runs or has failed.
    StartVideo {
        hwnd: i64,
    },
    /// Finish the video of a window, or all; the files are complete a moment later.
    StopVideo {
        #[serde(default)]
        hwnd: Option<i64>,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "target", rename_all = "snake_case")]
pub enum CaptureTarget {
    /// The monitor with the foreground window.
    Monitor,
    AllMonitors,
    Window {
        hwnd: i64,
    },
}

/// An open window as the taskbar shows it. For the user's own window list: never given to agents.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: i64,
    pub app: String,
    pub app_name: String,
    pub title: String,
    /// Of the visible frame, in pixels: the size of its picture. While minimized, the size it comes back to.
    pub width: u32,
    pub height: u32,
    pub minimized: bool,
    /// Runs as administrator: its size cannot be changed.
    pub elevated: bool,
    /// Never captured.
    pub excluded: bool,
    /// A rule that is on watches it.
    pub watched: bool,
    /// `RestoreWindow` has something to put back.
    pub restorable: bool,
    /// The video being recorded of it.
    #[serde(default)]
    pub video: Option<Recording>,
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

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CountdownPhase {
    Idle,
    Running,
    Paused,
    Finished,
}

/// One countdown as other processes see it. Times are wall-clock based so a reader can
/// count down on its own between two status requests.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CountdownView {
    pub id: u64,
    pub name: String,
    pub duration_ms: u64,
    pub repeat: bool,
    pub overtime: bool,
    pub phase: CountdownPhase,
    /// Time left when the status was taken; negative while counting past zero.
    pub remaining_ms: i64,
    /// When it reaches (or reached) zero, Unix milliseconds; only while running or finished.
    pub ends_ts: Option<i64>,
    /// The tray icon shows this countdown.
    pub shown: bool,
}

/// Time the user was away while their timer kept running, waiting for keep or discard. Only
/// the latest absence is kept: a new one replaces an unanswered one. It lives in memory and
/// is forgotten when the recorder stops or the entry is no longer running.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Away {
    /// The running entry the absence belongs to.
    pub entry_id: i64,
    /// The last input before leaving, Unix milliseconds.
    pub from_ts: i64,
    /// The first input after coming back.
    pub to_ts: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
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
    /// When this status was taken, Unix milliseconds.
    #[serde(default)]
    pub now_ts: i64,
    #[serde(default)]
    pub countdowns: Vec<CountdownView>,
    #[serde(default)]
    pub away: Option<Away>,
    #[serde(default)]
    pub focus: FocusStatus,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "result", rename_all = "snake_case")]
// One short-lived value per request: boxing the status would only add an allocation.
#[allow(clippy::large_enum_variant)]
pub enum Response {
    Ok {
        status: Status,
    },
    Windows {
        windows: Vec<WindowInfo>,
    },
    /// The size the window has now, which may differ from the one asked for.
    Sized {
        width: u32,
        height: u32,
    },
    Error {
        message: String,
    },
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
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempts < 100 => {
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
    fn countdown_requests_use_a_stable_wire_format() {
        let start = Request::Countdown {
            action: CountdownAction::Command {
                id: 3,
                command: TimerCommand::Start,
            },
        };
        let json = r#"{"cmd":"countdown","action":"command","id":3,"command":"start"}"#;
        assert_eq!(serde_json::to_string(&start).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), start);

        let add: Request = serde_json::from_str(
            r#"{"cmd":"countdown","action":"command","id":3,"command":{"add_time":60000}}"#,
        )
        .unwrap();
        assert_eq!(
            add,
            Request::Countdown {
                action: CountdownAction::Command {
                    id: 3,
                    command: TimerCommand::AddTime(60_000),
                },
            }
        );
        let new: Request = serde_json::from_str(
            r#"{"cmd":"countdown","action":"add","name":"Tea","duration_ms":180000}"#,
        )
        .unwrap();
        assert_eq!(
            new,
            Request::Countdown {
                action: CountdownAction::Add {
                    name: "Tea".into(),
                    duration_ms: 180_000,
                    start: false,
                },
            }
        );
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
                now_ts: 9,
                countdowns: vec![CountdownView {
                    id: 1,
                    name: "Focus".into(),
                    duration_ms: 1_500_000,
                    repeat: false,
                    overtime: false,
                    phase: CountdownPhase::Running,
                    remaining_ms: 60_000,
                    ends_ts: Some(60_009),
                    shown: true,
                }],
                away: Some(Away {
                    entry_id: 7,
                    from_ts: 1,
                    to_ts: 2,
                }),
                focus: FocusStatus::default(),
            },
        };
        let json = serde_json::to_string(&resp).unwrap();
        assert_eq!(serde_json::from_str::<Response>(&json).unwrap(), resp);
    }

    #[test]
    fn a_missing_recorder_is_reported_as_not_running() {
        let err = send_to(r"\\.\pipe\Endroll.test.nobody-listens", Request::Status).unwrap_err();
        assert!(is_not_running(&err), "{err:?}");
    }
}
