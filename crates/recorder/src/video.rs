//! Videos of windows. Each is made by a helper program (`endroll-video.exe`), so that this process
//! loads no graphics driver and takes no memory for it (N3). Here: starting and stopping the helpers,
//! what runs, and what to tell the user. A helper finishes its file by itself when this process ends.

use std::io::{BufRead, BufReader};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use end_core::recording::{self, HelperLine, Recording, VideoQuality, VideoSettings};
use end_core::{Settings, paths};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::log::log;
use crate::shared::Shared;
use crate::windows::{self, AppWindow};

/// How long a helper gets for its first frame.
const START_LIMIT: Duration = Duration::from_secs(15);

struct Running {
    about: Recording,
    /// Closing it asks the helper to finish.
    stdin: Option<ChildStdin>,
}

/// A line for the notification area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: &'static str,
    pub text: String,
}

#[derive(Default)]
struct State {
    running: Vec<Running>,
    notices: Vec<Notice>,
}

#[derive(Default)]
pub struct Videos(Mutex<State>);

impl Videos {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn list(&self) -> Vec<Recording> {
        self.state()
            .running
            .iter()
            .map(|r| r.about.clone())
            .collect()
    }

    pub fn of(&self, hwnd: i64) -> Option<Recording> {
        self.list().into_iter().find(|r| r.hwnd == hwnd)
    }

    pub fn records(&self, hwnd: i64) -> bool {
        self.state().running.iter().any(|r| r.about.hwnd == hwnd)
    }

    /// A recording without a helper.
    #[cfg(test)]
    pub fn pretend(&self, hwnd: i64) {
        self.state().running.push(Running {
            about: Recording {
                hwnd,
                app: "a.exe".into(),
                app_name: "A".into(),
                started_ts: 0,
                stopping: false,
            },
            stdin: None,
        });
    }

    /// Finish the recordings `which` says; false when there is none.
    pub fn stop(&self, which: impl Fn(&Recording) -> bool) -> bool {
        let mut any = false;
        for r in &mut self.state().running {
            if which(&r.about) {
                any = true;
                r.stdin = None;
                r.about.stopping = true;
            }
        }
        any
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut self.state().notices)
    }

    fn ended(&self, hwnd: i64, notice: Notice) {
        let mut state = self.state();
        state.running.retain(|r| r.about.hwnd != hwnd);
        state.notices.push(notice);
    }

    /// At the end of the recorder: ask all to finish and give short ones the time for it.
    pub fn shut_down(&self) {
        self.stop(|_| true);
        let since = Instant::now();
        while !self.state().running.is_empty() && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn arguments(window: &AppWindow, out: &Path, settings: &VideoSettings) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = vec![
        "record".into(),
        "--hwnd".into(),
        window.hwnd.to_string().into(),
        "--out".into(),
        out.into(),
        "--fps".into(),
        settings.fps.to_string().into(),
    ];
    if settings.quality == VideoQuality::High {
        args.push("--high".into());
    }
    if settings.cursor {
        args.push("--cursor".into());
    }
    if settings.sound {
        args.extend(["--sound".into(), window.pid.to_string().into()]);
    }
    args
}

fn helper(args: Vec<std::ffi::OsString>) -> Result<Child, String> {
    let exe = paths::sibling_exe(paths::VIDEO_EXE)
        .ok_or_else(|| format!("{} was not found beside the recorder.", paths::VIDEO_EXE))?;
    Command::new(exe)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("The video program could not be started: {e}"))
}

/// The lines of a helper; the channel ends with the process.
fn lines(child: &mut Child) -> Receiver<HelperLine> {
    let (tx, rx) = channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(line) = serde_json::from_str(&line)
                    && tx.send(line).is_err()
                {
                    break;
                }
            }
        });
    }
    rx
}

/// A name that is not taken.
fn free_name(folder: &Path, stem: &str) -> PathBuf {
    (1..)
        .map(|n| {
            folder.join(if n == 1 {
                format!("{stem}.mp4")
            } else {
                format!("{stem} {n}.mp4")
            })
        })
        .find(|p| !p.exists() && !recording::partial_path(p).exists())
        .expect("some name is free")
}

/// Start a video of a window that may be captured. Returns once the first frame is recorded.
pub fn start(shared: &Arc<Shared>, hwnd: i64) -> Result<(), String> {
    if shared.videos.records(hwnd) {
        return Err("This window is being recorded already.".into());
    }
    let window = windows::describe(hwnd as isize).ok_or("That window is not open any more.")?;
    let settings = shared.settings();
    let folder = recording::folder(&settings.archive_path());
    let time = end_core::local_time_string().replace(':', "-");
    let out = free_name(&folder, &recording::file_stem(&time, &window.name));

    let mut child = helper(arguments(&window, &out, &settings.video))?;
    let stdin = child.stdin.take();
    let said = lines(&mut child);
    let note = match said.recv_timeout(START_LIMIT) {
        Ok(HelperLine::Started {
            width,
            height,
            encoder,
            note,
            ..
        }) => {
            log(&format!("video started: {width} x {height}, {encoder}"));
            note
        }
        Ok(HelperLine::Failed { message }) => {
            log(&format!("video not started: {message}"));
            return Err(format!("The window could not be recorded: {message}"));
        }
        _ => {
            // Our own helper, which gave no sign of life.
            let _ = child.kill();
            log("video not started: no answer");
            return Err(
                "The window could not be recorded: the video program did not answer.".into(),
            );
        }
    };
    {
        let mut state = shared.videos.state();
        if let Some(text) = note {
            log(&text);
            state.notices.push(Notice {
                title: "Recording without sound",
                text,
            });
        }
        state.running.push(Running {
            about: Recording {
                hwnd,
                app: window.exe,
                app_name: window.name.clone(),
                started_ts: end_core::now_ms(),
                stopping: false,
            },
            stdin,
        });
    }
    let watched = shared.clone();
    std::thread::spawn(move || {
        let last = said.iter().last();
        let _ = child.wait();
        let notice = outcome(&window.name, last, &out);
        log(&format!("{}: {}", notice.title, notice.text));
        watched.videos.ended(hwnd, notice);
        watched.notify();
    });
    shared.notify();
    Ok(())
}

fn length_text(seconds: f64) -> String {
    let s = seconds.round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn outcome(app: &str, last: Option<HelperLine>, out: &Path) -> Notice {
    match last {
        Some(HelperLine::Finished {
            seconds,
            left_out,
            window_closed,
            ..
        }) => {
            let mut text = format!("{app}, {}", length_text(seconds));
            if window_closed {
                text.push_str(". The window was closed.");
            }
            if left_out > 0 {
                text.push_str(&format!(
                    "\n{left_out} frames are missing: the computer was too busy."
                ));
            }
            Notice {
                title: "Video saved",
                text,
            }
        }
        Some(HelperLine::Failed { message }) => Notice {
            title: "Recording stopped",
            text: format!("{app}: {message}"),
        },
        // The helper is gone without a word: a graphics driver took it down.
        _ => {
            let partial = recording::partial_path(out);
            let saved = partial.exists() && finish(&partial);
            Notice {
                title: "Recording stopped",
                text: if saved {
                    format!("{app}: the video program ended early. What it recorded is saved.")
                } else {
                    format!("{app}: the video program ended early.")
                },
            }
        }
    }
}

/// Make an ordinary video of one that was cut off.
fn finish(partial: &Path) -> bool {
    let done = helper(vec!["finish".into(), partial.into()]).map(|mut child| {
        let last = lines(&mut child).iter().last();
        let _ = child.wait();
        matches!(last, Some(HelperLine::Finished { .. }))
    });
    done.unwrap_or(false)
}

/// Finish what a crash or a power cut left behind. Files that are in use belong to a helper.
pub fn recover(settings: &Settings) {
    let Ok(entries) = std::fs::read_dir(recording::folder(&settings.archive_path())) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        let left = recording::final_path(&path).is_some_and(|out| !out.exists())
            && std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&path)
                .is_ok();
        if left {
            let done = finish(&path);
            log(&format!(
                "unfinished video {}: {}",
                path.display(),
                if done { "saved" } else { "could not be read" }
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_a_video_touches_only_the_ones_asked_for() {
        let videos = Videos::default();
        videos.pretend(1);
        videos.pretend(2);
        assert!(videos.stop(|r| r.hwnd == 2));
        assert!(!videos.stop(|r| r.hwnd == 3));
        let stopping = |hwnd| videos.of(hwnd).unwrap().stopping;
        assert!(stopping(2) && !stopping(1));
    }

    fn window() -> AppWindow {
        AppWindow {
            hwnd: 7,
            pid: 42,
            exe: "a.exe".into(),
            name: "A".into(),
            started_ts: 0,
            system: false,
            elevated: false,
        }
    }

    #[test]
    fn video_arguments_follow_the_settings() {
        let text = |s: &VideoSettings| {
            arguments(&window(), Path::new("v.mp4"), s)
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            text(&VideoSettings::default()),
            "record --hwnd 7 --out v.mp4 --fps 30 --cursor"
        );
        let all = VideoSettings {
            fps: 60,
            quality: VideoQuality::High,
            sound: true,
            cursor: false,
            fewer_screenshots: true,
        };
        assert_eq!(
            text(&all),
            "record --hwnd 7 --out v.mp4 --fps 60 --high --sound 42"
        );
    }

    #[test]
    fn video_notices_say_what_happened() {
        let done = |seconds, left_out, window_closed| {
            let line = HelperLine::Finished {
                seconds,
                frames: 1,
                left_out,
                window_closed,
            };
            outcome("Edge", Some(line), Path::new("v.mp4")).text
        };
        assert_eq!(done(83.4, 0, false), "Edge, 1:23");
        assert_eq!(
            done(3725.0, 0, true),
            "Edge, 1:02:05. The window was closed."
        );
        assert!(done(5.0, 12, false).contains("12 frames are missing"));
        let gone = outcome("Edge", None, Path::new("no such folder/v.mp4"));
        assert_eq!(gone.title, "Recording stopped");
        assert!(!gone.text.contains("is saved"));
    }

    #[test]
    fn video_names_are_never_used_twice() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(free_name(dir.path(), "x"), dir.path().join("x.mp4"));
        std::fs::write(dir.path().join("x.mp4"), b"").unwrap();
        std::fs::write(dir.path().join("x 2.partial.mp4"), b"").unwrap();
        assert_eq!(free_name(dir.path(), "x"), dir.path().join("x 3.mp4"));
    }
}
