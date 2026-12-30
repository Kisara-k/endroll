//! Control pipe server: one blocking thread, one client at a time, one request per connection.

use std::ptr::{null, null_mut};
use std::sync::Arc;

use end_core::ipc::{CaptureTarget, Request, Response};
use end_core::{Settings, Size, paths};
use end_time::Actor;
use end_time::history::Origin;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};

use crate::log::log;
use crate::shared::{Msg, Shared};
use crate::win::wide;

/// Largest request line. A countdown name is cut to 40 characters later, so a longer one is
/// still a request, not garbage.
const MAX_REQUEST: usize = 64 * 1024;

pub fn handle(request: Request, shared: &Arc<Shared>) -> Response {
    handle_with(request, shared, crate::timer::open)
}

/// As [`handle`], with the way to open the time record given: tests pass a temporary one so
/// they never touch real data.
pub fn handle_with(
    request: Request,
    shared: &Arc<Shared>,
    open_time: impl Fn() -> Result<end_time::TimeDb, String>,
) -> Response {
    match request {
        Request::Status => {}
        Request::Pause => shared.set_paused(true),
        Request::Resume => shared.set_paused(false),
        Request::PauseScreenshots => shared.set_screenshots_paused(true),
        Request::ResumeScreenshots => shared.set_screenshots_paused(false),
        Request::PauseTracking => shared.set_tracking_paused(true),
        Request::ResumeTracking => shared.set_tracking_paused(false),
        Request::Reload => shared.set_settings(Settings::load()),
        Request::OpenViewer => {
            if let Err(message) = crate::tray::open_viewer() {
                return Response::Error { message };
            }
        }
        Request::Exit => crate::tray::request_exit(shared),
        Request::Countdown { action } => {
            // Applied under the lock; the lock is released before the file is written and
            // before the tray is asked to show the change.
            let applied = shared.host().apply(&action);
            if let Err(message) = applied {
                return Response::Error { message };
            }
            shared.save_countdowns();
            shared.notify();
        }
        Request::ResolveAway { from_ts, discard } => {
            if discard && let Err(message) = discard_away(shared, from_ts, &open_time) {
                return Response::Error { message };
            }
            shared.resolve_away(from_ts);
        }
        Request::Focus {
            session,
            by,
            change,
        } => {
            if let Err(message) = crate::focus::call(shared, session, by, change) {
                return Response::Error { message };
            }
        }
        Request::Windows => {
            return Response::Windows {
                windows: crate::sizing::list(&shared.settings(), &shared.videos),
            };
        }
        Request::SizeWindow {
            hwnd,
            width,
            height,
        } => return sized(crate::sizing::apply(hwnd as isize, Size { width, height })),
        Request::RestoreWindow { hwnd } => return sized(crate::sizing::restore(hwnd as isize)),
        Request::Capture { target } => {
            if let CaptureTarget::Window { hwnd } = target
                && let Err(message) = capturable(hwnd, shared)
            {
                return Response::Error { message };
            }
            shared.send(Msg::Capture(target));
        }
        Request::StartVideo { hwnd } => {
            if let Err(message) =
                capturable(hwnd, shared).and_then(|()| crate::video::start(shared, hwnd))
            {
                return Response::Error { message };
            }
        }
        Request::StopVideo { hwnd } => {
            if !shared.videos.stop(|r| hwnd.is_none_or(|h| h == r.hwnd)) {
                return Response::Error {
                    message: "This window is not being recorded.".into(),
                };
            }
            shared.notify();
        }
    }
    Response::Ok {
        status: shared.status(),
    }
}

fn sized(result: Result<Size, String>) -> Response {
    match result {
        Ok(Size { width, height }) => Response::Sized { width, height },
        Err(message) => Response::Error { message },
    }
}

fn capturable(hwnd: i64, shared: &Shared) -> Result<(), String> {
    let window = crate::sizing::list(&shared.settings(), &shared.videos)
        .into_iter()
        .find(|w| w.hwnd == hwnd)
        .ok_or("That window is not open any more.")?;
    if window.excluded {
        Err("This application is never captured. Settings has the list.".into())
    } else if window.minimized {
        Err("A minimized window has no picture. Open it first.".into())
    } else {
        Ok(())
    }
}

/// Discarding time away: end the running entry at the last input and start a like one at the
/// return, but only for the absence that is still pending. On an error the absence stays
/// pending, so the user can still keep the time or try again.
fn discard_away(
    shared: &Arc<Shared>,
    from_ts: i64,
    open_time: &impl Fn() -> Result<end_time::TimeDb, String>,
) -> Result<(), String> {
    let Some(away) = shared.away().filter(|a| a.from_ts == from_ts) else {
        // Already answered or replaced by a newer absence: nothing to cut.
        return Ok(());
    };
    let db = open_time()?;
    // The answer comes from the viewer's question, not from the tray.
    db.set_actor(Actor::new(Origin::User, "viewer"));
    crate::timer::discard_away(&db, &away, "viewer", end_core::now_ms())
}

/// Read one line (up to a size limit) from the connected client.
fn read_line(pipe: HANDLE) -> Option<String> {
    let mut line = Vec::new();
    let mut chunk = [0u8; 256];
    while line.len() < MAX_REQUEST {
        let mut read = 0u32;
        // SAFETY: the buffer is valid for its length.
        let ok = unsafe {
            ReadFile(
                pipe,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &mut read,
                null_mut(),
            )
        };
        if ok == 0 || read == 0 {
            break;
        }
        line.extend_from_slice(&chunk[..read as usize]);
        if line.contains(&b'\n') {
            break;
        }
    }
    let end = line.iter().position(|b| *b == b'\n')?;
    String::from_utf8(line[..end].to_vec()).ok()
}

/// Body of the pipe thread. Blocks in `ConnectNamedPipe` between clients; ends with the
/// process.
pub fn run(shared: Arc<Shared>) {
    let name = wide(&paths::pipe_name());
    // SAFETY: the pipe handle is used only on this thread and closed at the end.
    unsafe {
        let pipe = CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            null(),
        );
        if pipe == INVALID_HANDLE_VALUE {
            log(&format!(
                "control pipe could not be created ({})",
                GetLastError()
            ));
            return;
        }
        loop {
            if ConnectNamedPipe(pipe, null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED {
                log(&format!("control pipe failed ({})", GetLastError()));
                break;
            }
            let response = match read_line(pipe).map(|l| serde_json::from_str::<Request>(&l)) {
                Some(Ok(request)) => handle(request, &shared),
                _ => Response::Error {
                    message: "unknown request".into(),
                },
            };
            let mut reply = serde_json::to_string(&response).unwrap_or_default();
            reply.push('\n');
            let mut written = 0u32;
            WriteFile(
                pipe,
                reply.as_ptr(),
                reply.len() as u32,
                &mut written,
                null_mut(),
            );
            FlushFileBuffers(pipe);
            DisconnectNamedPipe(pipe);
        }
        CloseHandle(pipe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::testutil;

    fn status(request: Request, shared: &Arc<Shared>) -> end_core::ipc::Status {
        match handle(request, shared) {
            Response::Ok { status } => status,
            Response::Error { message } => panic!("{message}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn ipc_pause_requests_act_on_screenshots_tracking_or_both() {
        let (shared, _rx, _track) = testutil::shared(Settings::default());
        shared.set_tracking_ready(true);
        let st = status(Request::Status, &shared);
        assert!(!st.paused && !st.screenshots_paused && !st.tracking_paused && st.tracking);

        let st = status(Request::PauseScreenshots, &shared);
        assert!(st.screenshots_paused && !st.tracking_paused && !st.paused && st.tracking);
        assert!(!shared.is_active() && shared.tracking_active());

        let st = status(Request::PauseTracking, &shared);
        assert!(st.screenshots_paused && st.tracking_paused && !st.tracking);
        assert!(st.paused, "both paused one by one is paused");

        let st = status(Request::ResumeScreenshots, &shared);
        assert!(!st.screenshots_paused && st.tracking_paused && !st.paused && !st.tracking);
        assert!(shared.is_active() && !shared.tracking_active());

        let st = status(Request::ResumeTracking, &shared);
        assert!(!st.screenshots_paused && !st.tracking_paused && st.tracking);

        let st = status(Request::Pause, &shared);
        assert!(st.paused && st.screenshots_paused && st.tracking_paused && !st.tracking);

        // Resume undoes that pause, and also a pause of time tracking alone.
        let st = status(Request::Resume, &shared);
        assert!(!st.paused && !st.screenshots_paused && !st.tracking_paused && st.tracking);
        status(Request::PauseTracking, &shared);
        let st = status(Request::Resume, &shared);
        assert!(!st.tracking_paused && st.tracking);
    }

    fn countdown(action: end_core::ipc::CountdownAction, shared: &Arc<Shared>) -> Response {
        handle(Request::Countdown { action }, shared)
    }

    #[test]
    fn ipc_countdown_requests_change_the_list_save_the_file_and_tell_the_tray() {
        use end_core::countdown::timer::TimerCommand;
        use end_core::ipc::{CountdownAction, CountdownPhase};

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("countdowns.json");
        let (shared, _rx, _track) = testutil::shared(Settings::default());
        shared.install_countdowns(crate::countdown::load_host(&file), file.clone());
        let refreshed = Arc::new(std::sync::atomic::AtomicU32::new(0));
        shared.set_listener(Box::new({
            let refreshed = refreshed.clone();
            move || {
                refreshed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }));

        let st = status(Request::Status, &shared);
        assert_eq!(st.countdowns.len(), 2, "Focus and Short break");
        assert!(st.now_ts > 0 && st.away.is_none());
        assert!(!file.exists(), "reading changes nothing");

        let reply = countdown(
            CountdownAction::Add {
                name: "Tea".into(),
                duration_ms: 180_000,
                start: true,
            },
            &shared,
        );
        let Response::Ok { status: st } = reply else {
            panic!("{reply:?}")
        };
        let tea = st.countdowns.last().unwrap();
        assert_eq!(
            (tea.name.as_str(), tea.phase, tea.shown),
            ("Tea", CountdownPhase::Running, true)
        );
        assert!(file.exists(), "saved before the reply");
        assert!(refreshed.load(std::sync::atomic::Ordering::Relaxed) >= 1);
        let saved: end_core::countdown::timer::PersistedEngine =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved.timers.len(), 3);

        // A command that changes nothing is Ok; an unknown id is an error with a sentence.
        let paused = countdown(
            CountdownAction::Command {
                id: 1,
                command: TimerCommand::Pause,
            },
            &shared,
        );
        assert!(matches!(paused, Response::Ok { .. }));
        let Response::Error { message } = countdown(CountdownAction::Remove { id: 42 }, &shared)
        else {
            panic!("expected an error")
        };
        assert!(message.contains("42"));
        assert_eq!(status(Request::Status, &shared).countdowns.len(), 3);
    }

    #[test]
    fn ipc_resolve_away_keeps_the_time_by_forgetting_the_matching_absence() {
        use end_core::ipc::Away;
        let (shared, _rx, _track) = testutil::shared(Settings::default());
        let away = Away {
            entry_id: 3,
            from_ts: 1_000,
            to_ts: 9_000,
        };
        shared.set_away(Some(away));
        assert_eq!(status(Request::Status, &shared).away, Some(away));
        // An answer to another absence changes nothing, and is not an error.
        let st = status(
            Request::ResolveAway {
                from_ts: 500,
                discard: false,
            },
            &shared,
        );
        assert_eq!(st.away, Some(away));
        let st = status(
            Request::ResolveAway {
                from_ts: 1_000,
                discard: false,
            },
            &shared,
        );
        assert_eq!(st.away, None);
    }

    #[test]
    fn ipc_resolve_away_with_discard_cuts_the_entry_and_clears_the_absence() {
        use end_core::ipc::Away;
        use end_time::{NewTimer, OwnerFilter, TimeDb, USER};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("time.db");
        let open = || TimeDb::open(&path).map_err(|e| e.to_string());
        let entry = open()
            .unwrap()
            .timer_start(
                &NewTimer {
                    owner: USER.into(),
                    created_by: "viewer".into(),
                    ..NewTimer::default()
                },
                0,
            )
            .unwrap();
        let (shared, _rx, _track) = testutil::shared(Settings::default());

        // An absence that names another entry is refused and stays pending.
        let stale = Away {
            entry_id: entry.id + 1,
            from_ts: 1_000,
            to_ts: 9_000,
        };
        shared.set_away(Some(stale));
        let request = Request::ResolveAway {
            from_ts: 1_000,
            discard: true,
        };
        assert!(matches!(
            handle_with(request.clone(), &shared, open),
            Response::Error { .. }
        ));
        assert_eq!(shared.away(), Some(stale), "nothing was cleared");

        let away = Away {
            entry_id: entry.id,
            ..stale
        };
        shared.set_away(Some(away));
        assert!(matches!(
            handle_with(request, &shared, open),
            Response::Ok { .. }
        ));
        assert_eq!(shared.away(), None);
        let entries = open()
            .unwrap()
            .entries_between(0, 10_000, &OwnerFilter::User)
            .unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].end_ts, Some(1_000));
        assert_eq!((entries[1].start_ts, entries[1].end_ts), (9_000, None));
    }

    #[test]
    fn history_tray_writes_and_the_away_answer_are_recorded_with_their_maker() {
        use end_core::ipc::Away;
        use end_time::history::{Filter, Journal};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("time.db");
        let open = || crate::timer::open_at(&path);
        let tray = open().unwrap();
        crate::timer::start_empty(&tray, 0).unwrap();
        // A second start stops the first: one request.
        crate::timer::start_empty(&tray, 1_000).unwrap();
        let journal = Journal::open(&dir.path().join("history.db")).unwrap();
        let requests = journal.requests(10).unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].changes, 2);
        assert_eq!(requests[0].text, "Tray: Started timer");
        assert!(
            journal
                .list(Filter::default())
                .unwrap()
                .iter()
                .all(|c| c.origin == Origin::User && c.label.starts_with("Tray: "))
        );

        let running = tray.running().unwrap().remove(0);
        let (shared, _rx, _track) = testutil::shared(Settings::default());
        shared.set_away(Some(Away {
            entry_id: running.id,
            from_ts: 5_000,
            to_ts: 9_000,
        }));
        let request = Request::ResolveAway {
            from_ts: 5_000,
            discard: true,
        };
        assert!(matches!(
            handle_with(request, &shared, open),
            Response::Ok { .. }
        ));
        let cut = journal.requests(1).unwrap().remove(0);
        assert_eq!(cut.changes, 2);
        assert_eq!(cut.text, "Cut time away from the timer");
    }

    #[test]
    fn ipc_status_changes_nothing() {
        let (shared, rx, track) = testutil::shared(Settings::default());
        status(Request::Status, &shared);
        assert!(rx.try_recv().is_err() && track.try_recv().is_err());
        assert!(shared.is_active() && shared.tracking_active());
    }
}
