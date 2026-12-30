//! Process lifecycle: single instance, thread start-up, orderly shutdown.

use std::ptr::null;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use end_core::ipc::{self, Request};
use end_core::{Settings, paths};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;

use crate::countdown;
use crate::focus::{self, FocusMsg};
use crate::log::log;
use crate::pipeline::{self, GdiScreen, QUEUE_CAPACITY, Queue};
use crate::shared::{Msg, Shared, TrackMsg};
use crate::watcher::{self, WatchMsg};
use crate::win::wide;
use crate::{browser, input, ipc_server, touchpad, tracking, tray, video};

/// Run the recorder until Exit. `background` (autostart) suppresses opening the viewer.
pub fn run(background: bool) {
    crate::win::set_dpi_aware();

    // One recorder per user. The mutex lives as long as the process.
    let name = wide(&paths::recorder_mutex_name());
    // SAFETY: valid name; the handle is intentionally never closed.
    let already_running = unsafe {
        let mutex = CreateMutexW(null(), 0, name.as_ptr());
        mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS
    };
    if already_running {
        if !background {
            // The first instance may still be starting its pipe: retry briefly.
            for _ in 0..25 {
                if ipc::send(Request::OpenViewer).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        return;
    }

    crate::log::init(&paths::log_path());
    log(&format!("recorder {} started", env!("CARGO_PKG_VERSION")));
    let (tx, rx) = channel();
    let (track_tx, track_rx) = channel();
    let shared = Arc::new(Shared::new(Settings::load(), tx, track_tx));
    // Every start is time tracking only: screenshots run when the user turns them on.
    shared.set_screenshots_paused(true);
    let queue = Arc::new(Queue::new(QUEUE_CAPACITY));

    // The countdowns are loaded before the pipe thread exists, so no request ever sees them
    // half restored; the file is written again right away (what ended while the recorder was
    // off is then finished in the file too, and announced only once).
    let countdown_file = paths::countdowns_path();
    shared.install_countdowns(countdown::load_host(&countdown_file), countdown_file);
    shared.save_countdowns();

    let (focus_tx, focus_rx) = channel();
    shared.install_focus(focus_tx);
    let focus = spawn("focus", {
        let shared = shared.clone();
        move || focus::run(focus_rx, shared)
    });
    spawn("browser", {
        let shared = shared.clone();
        move || browser::run(shared)
    });

    // Before the hooks, so the tracker is in its initial state when the first input arrives.
    let tracker = spawn("tracker", {
        let shared = shared.clone();
        move || tracking::run(track_rx, shared)
    });

    let store = spawn("store", {
        let (queue, shared) = (queue.clone(), shared.clone());
        move || pipeline::store_loop(queue, shared)
    });
    let (watch_tx, watch_rx) = channel();
    shared.install_watcher(watch_tx);
    let watch = spawn("watcher", {
        let (queue, shared) = (queue.clone(), shared.clone());
        move || watcher::run(watch_rx, shared, queue, watcher::GdiDesktop::default())
    });
    let capture = spawn("capture", {
        let (queue, shared) = (queue.clone(), shared.clone());
        move || pipeline::capture_loop(rx, shared, queue, GdiScreen::default())
    });
    let hooks = spawn("hooks", {
        let shared = shared.clone();
        move || input::run(shared)
    });
    let pad = spawn("touchpad", {
        let shared = shared.clone();
        move || touchpad::run(shared)
    });
    spawn("ipc", {
        let shared = shared.clone();
        move || ipc_server::run(shared)
    });

    spawn("video recovery", {
        let settings = shared.settings();
        move || video::recover(&settings)
    });

    if !background && let Err(message) = tray::open_viewer() {
        log(&message);
    }
    tray::run(shared.clone());

    // Exit: stop taking input, finish what is queued, then leave.
    shared.videos.shut_down();
    input::request_stop(&shared);
    touchpad::request_stop();
    // The tracker closes the open period at this moment.
    shared.send_track(TrackMsg::Shutdown);
    shared.send(Msg::Shutdown);
    shared.send_focus(FocusMsg::Shutdown);
    // The watcher may be waiting for its place in the queue: it must be gone before that closes.
    shared.send_watch(WatchMsg::Shutdown);
    queue.stop_watch();
    let _ = tracker.join();
    let _ = focus.join();
    let _ = capture.join();
    let _ = watch.join();
    queue.close();
    let _ = store.join();
    let _ = hooks.join();
    let _ = pad.join();
    log("recorder stopped");
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .expect("thread start")
}
