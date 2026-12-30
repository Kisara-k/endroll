//! Watched windows: every interval each one is drawn by itself and queued when it changed, whether
//! or not it is in front or covered.
//!
//! A thread of its own, so it never delays a capture that follows input. It waits in a plain
//! `recv` while screenshots are off or no rule is on (N13), and never tells the tracker anything.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use end_core::{Settings, Size, Trigger, WindowMethod};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;

use crate::capture::Foreground;
use crate::ledger::{Rule, Signature};
use crate::log::log;
use crate::pipeline::{Job, Queue, Taken, queue_job};
use crate::shared::{Shared, bump};
use crate::window_capture::{self, Grabber, Picture};
use crate::windows;

#[derive(Debug, PartialEq, Eq)]
pub enum WatchMsg {
    /// Screenshots were turned on or off, or the settings changed.
    Wake,
    Shutdown,
}

/// An open window of an application.
#[derive(Clone, Debug)]
pub struct Open {
    pub hwnd: isize,
    pub pid: u32,
    pub app: String,
    pub app_name: String,
    pub title: String,
    pub minimized: bool,
}

/// The windows the watcher works with; replaced by a fake in tests.
pub trait Desktop {
    /// Without those of Windows itself and of Endroll.
    fn open_windows(&mut self) -> Vec<Open>;
    fn exists(&mut self, hwnd: isize) -> bool;
    fn size(&mut self, hwnd: isize, size: Size) -> Result<(), String>;
    /// The window's own picture, or the cut-out when it draws none and is in front. Empty when
    /// it is passed over (not responding, or only the screen would do and it may not be copied).
    fn pictures(&mut self, hwnd: isize, settings: &Settings) -> Result<Vec<Picture>, String>;
}

#[derive(Default)]
pub struct GdiDesktop {
    grabber: Grabber,
}

impl Desktop for GdiDesktop {
    fn open_windows(&mut self) -> Vec<Open> {
        windows::open_windows()
            .into_iter()
            .filter(|w| !w.system)
            .map(|w| Open {
                title: windows::title(w.hwnd as HWND),
                // SAFETY: plain query on a handle that may be stale.
                minimized: unsafe { IsIconic(w.hwnd as HWND) } != 0,
                hwnd: w.hwnd,
                pid: w.pid,
                app: w.exe,
                app_name: w.name,
            })
            .collect()
    }

    fn exists(&mut self, hwnd: isize) -> bool {
        window_capture::exists(hwnd)
    }

    fn size(&mut self, hwnd: isize, size: Size) -> Result<(), String> {
        crate::sizing::apply(hwnd, size).map(|_| ())
    }

    fn pictures(&mut self, hwnd: isize, settings: &Settings) -> Result<Vec<Picture>, String> {
        if !window_capture::responsive(hwnd) {
            return Ok(Vec::new());
        }
        // Whatever the method: a watched window may be covered, so it draws itself.
        let front = window_capture::active_window() == Some(hwnd);
        self.grabber
            .pictures(hwnd, WindowMethod::Window, front, settings)
    }
}

struct Watcher<D: Desktop> {
    desktop: D,
    shared: Arc<Shared>,
    queue: Arc<Queue>,
    /// Windows that have had their size, by handle and process: Windows uses handles again.
    sized: HashSet<(isize, u32)>,
    /// Windows whose last picture failed, so a lasting failure is said once.
    failing: HashSet<isize>,
}

impl<D: Desktop> Watcher<D> {
    fn new(desktop: D, shared: Arc<Shared>, queue: Arc<Queue>) -> Self {
        Self {
            desktop,
            shared,
            queue,
            sized: HashSet::new(),
            failing: HashSet::new(),
        }
    }

    /// Look at every watched window once. False when the recorder ends.
    fn round(&mut self) -> bool {
        let shared = self.shared.clone();
        for window in self.desktop.open_windows() {
            let settings = shared.settings();
            let Some(rule) = settings.watch_rule(&window.app, &window.title) else {
                continue;
            };
            if window.minimized || settings.is_excluded(&window.app) {
                continue;
            }
            // Nothing is drawn before there is somewhere to put it.
            if !self.queue.wait_watch_free() {
                return false;
            }
            if !shared.is_active() {
                break;
            }
            let epoch = shared.epoch.load(Ordering::Relaxed);
            if let Some(size) = rule.size
                && self.sized.insert((window.hwnd, window.pid))
                && let Err(e) = self.desktop.size(window.hwnd, size)
            {
                log(&format!("window size not set: {e}"));
            }
            self.look(&window, epoch);
        }
        let desktop = &mut self.desktop;
        shared.ledger.retain(|w| desktop.exists(w));
        self.failing.retain(|w| desktop.exists(*w));
        true
    }

    fn look(&mut self, window: &Open, epoch: u64) {
        let shared = self.shared.clone();
        let pictures = match self.desktop.pictures(window.hwnd, &shared.settings()) {
            Ok(pictures) => pictures,
            Err(e) => {
                if self.failing.insert(window.hwnd) {
                    bump(&shared.counters.errors);
                    log(&format!(
                        "watched window of {} not captured: {e}",
                        window.app
                    ));
                }
                return;
            }
        };
        self.failing.remove(&window.hwnd);
        let ts = end_core::now_ms();
        // Screenshots may have been turned off, or the application excluded, meanwhile.
        let settings = shared.settings();
        if !shared.is_active()
            || shared.epoch.load(Ordering::Relaxed) != epoch
            || settings.is_excluded(&window.app)
            || settings.watch_rule(&window.app, &window.title).is_none()
        {
            return;
        }
        let changed: Vec<Taken> = pictures
            .into_iter()
            .filter_map(|Picture { source, frame }| {
                let signature = Signature::of(&frame, true);
                let hash = signature.hash();
                shared
                    .ledger
                    .record(window.hwnd, source, signature, Rule::Coarse)
                    .then_some(Taken {
                        source,
                        frame,
                        hash: Some(hash),
                    })
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        let job = Job {
            pictures: changed,
            ts,
            trigger: Trigger::Watch,
            fg: Foreground {
                app: window.app.clone(),
                app_name: window.app_name.clone(),
                title: window.title.clone(),
            },
            window: window.hwnd,
            epoch,
        };
        queue_job(&self.queue, &shared, job);
    }
}

/// The watcher thread. Returns after [`WatchMsg::Shutdown`]; `Queue::stop_watch` frees it while
/// it waits for its place.
pub fn run<D: Desktop>(rx: Receiver<WatchMsg>, shared: Arc<Shared>, queue: Arc<Queue>, desktop: D) {
    let mut watcher = Watcher::new(desktop, shared.clone(), queue);
    let mut last: Option<Instant> = None;
    loop {
        let settings = shared.settings();
        let watching = shared.is_active() && settings.watched_windows.iter().any(|r| r.on);
        let msg = if watching {
            let every = Duration::from_secs(u64::from(settings.watch_interval_s));
            let wait = last.map_or(Duration::ZERO, |at| every.saturating_sub(at.elapsed()));
            match rx.recv_timeout(wait) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => {
                    last = Some(Instant::now());
                    if !watcher.round() {
                        return;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            last = None;
            match rx.recv() {
                Ok(msg) => msg,
                Err(_) => return,
            }
        };
        if msg == WatchMsg::Shutdown {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::mpsc::channel;

    use end_core::WatchRule;
    use end_core::storage::Source;

    use super::*;
    use crate::capture::Frame;
    use crate::pipeline::{Push, QUEUE_CAPACITY};
    use crate::shared::testutil;

    #[derive(Default)]
    struct State {
        windows: Vec<Open>,
        /// What a window shows: how many blocks of its picture are black.
        black_blocks: HashMap<isize, usize>,
        hung: HashSet<isize>,
        broken: HashSet<isize>,
        sized: Vec<(isize, Size)>,
        drawn: Vec<isize>,
        /// Screenshots are turned off while a window draws.
        pause_on_draw: Option<Arc<Shared>>,
    }

    #[derive(Clone, Default)]
    struct FakeDesktop(Arc<Mutex<State>>);

    impl Desktop for FakeDesktop {
        fn open_windows(&mut self) -> Vec<Open> {
            self.0.lock().unwrap().windows.clone()
        }

        fn exists(&mut self, hwnd: isize) -> bool {
            self.0
                .lock()
                .unwrap()
                .windows
                .iter()
                .any(|w| w.hwnd == hwnd)
        }

        fn size(&mut self, hwnd: isize, size: Size) -> Result<(), String> {
            self.0.lock().unwrap().sized.push((hwnd, size));
            Ok(())
        }

        fn pictures(&mut self, hwnd: isize, _: &Settings) -> Result<Vec<Picture>, String> {
            let mut state = self.0.lock().unwrap();
            state.drawn.push(hwnd);
            if let Some(shared) = state.pause_on_draw.take() {
                shared.set_screenshots_paused(true);
            }
            if state.hung.contains(&hwnd) {
                return Ok(Vec::new());
            }
            if state.broken.contains(&hwnd) {
                return Err("draws only black".into());
            }
            let blocks = state.black_blocks.get(&hwnd).copied().unwrap_or(0);
            let mut bgrx = vec![255u8; 320 * 80 * 4];
            for block in 0..blocks {
                for y in 0..8 {
                    let at = (y * 320 + block * 8) * 4;
                    bgrx[at..at + 32].fill(0);
                }
            }
            Ok(vec![Picture {
                source: Source::Window,
                frame: Frame {
                    width: 320,
                    height: 80,
                    bgrx,
                },
            }])
        }
    }

    fn open(hwnd: isize, app: &str) -> Open {
        Open {
            hwnd,
            pid: 100,
            app: app.into(),
            app_name: app.into(),
            title: format!("{app} - project"),
            minimized: false,
        }
    }

    fn rule(app: &str) -> WatchRule {
        WatchRule {
            app: app.into(),
            ..WatchRule::default()
        }
    }

    fn setup(settings: Settings, windows: Vec<Open>) -> (FakeDesktop, Watcher<FakeDesktop>) {
        let (shared, rx, track) = testutil::shared(settings);
        std::mem::forget((rx, track));
        let queue = Arc::new(Queue::new(QUEUE_CAPACITY));
        let desktop = FakeDesktop::default();
        desktop.0.lock().unwrap().windows = windows;
        let watcher = Watcher::new(desktop.clone(), shared, queue);
        (desktop, watcher)
    }

    fn watched(app: &str) -> Settings {
        Settings {
            watched_windows: vec![rule(app)],
            ..Settings::default()
        }
    }

    /// The windows queued by one round, taken out of the queue at once.
    fn round(watcher: &mut Watcher<FakeDesktop>) -> Vec<isize> {
        let queue = watcher.queue.clone();
        // One place: a second window is only drawn once the first is stored.
        let consumer = std::thread::spawn(move || {
            let mut got = Vec::new();
            while let Some(job) = queue.pop() {
                if job.trigger != Trigger::Watch {
                    break;
                }
                got.push(job.window);
            }
            got
        });
        assert!(watcher.round());
        // Ends the consumer once the watched job before it is taken.
        assert!(watcher.queue.wait_watch_free());
        let end = Job {
            pictures: Vec::new(),
            ts: 0,
            trigger: Trigger::Click,
            fg: Foreground::default(),
            window: 0,
            epoch: 0,
        };
        assert!(matches!(watcher.queue.push(end), Push::Queued));
        consumer.join().unwrap()
    }

    #[test]
    fn watcher_stores_each_watched_window_when_it_changed_and_ignores_a_caret() {
        let mut settings = watched("code.exe");
        settings.watched_windows.push(rule("term.exe"));
        let windows = vec![
            open(1, "code.exe"),
            open(2, "term.exe"),
            open(3, "other.exe"),
        ];
        let (desktop, mut watcher) = setup(settings, windows);
        assert_eq!(round(&mut watcher), [1, 2]);
        assert_eq!(round(&mut watcher), [] as [isize; 0], "nothing changed");
        // A caret is a few blocks.
        desktop.0.lock().unwrap().black_blocks.insert(1, 12);
        assert_eq!(round(&mut watcher), [] as [isize; 0]);
        desktop.0.lock().unwrap().black_blocks.insert(1, 30);
        assert_eq!(round(&mut watcher), [1]);
        let c = watcher.shared.counters.snapshot();
        assert_eq!((c.captured, c.duplicates, c.errors), (3, 0, 0));
        assert!(!desktop.0.lock().unwrap().drawn.contains(&3), "not watched");
    }

    #[test]
    fn watcher_passes_over_excluded_minimized_hung_and_failing_windows() {
        let mut settings = watched("code.exe");
        settings.watched_windows.push(rule("keepass.exe"));
        settings.excluded_apps = vec!["keepass.exe".into()];
        let mut minimized = open(2, "code.exe");
        minimized.minimized = true;
        let windows = vec![
            open(1, "keepass.exe"),
            minimized,
            open(3, "code.exe"),
            open(4, "code.exe"),
            open(5, "code.exe"),
        ];
        let (desktop, mut watcher) = setup(settings, windows);
        desktop.0.lock().unwrap().hung.insert(3);
        desktop.0.lock().unwrap().broken.insert(4);
        assert_eq!(round(&mut watcher), [5]);
        assert_eq!(round(&mut watcher), [] as [isize; 0]);
        assert_eq!(desktop.0.lock().unwrap().drawn, [3, 4, 5, 3, 4, 5]);
        assert_eq!(
            watcher.shared.counters.snapshot().errors,
            1,
            "a lasting failure counts once"
        );
    }

    #[test]
    fn watcher_gives_a_window_its_size_once() {
        let mut settings = watched("code.exe");
        let size = Size {
            width: 1920,
            height: 1080,
        };
        settings.watched_windows[0].size = Some(size);
        let (desktop, mut watcher) = setup(settings, vec![open(1, "code.exe")]);
        round(&mut watcher);
        round(&mut watcher);
        // The handle used again by another process is another window.
        desktop.0.lock().unwrap().windows[0].pid = 101;
        round(&mut watcher);
        assert_eq!(desktop.0.lock().unwrap().sized, [(1, size), (1, size)]);
    }

    #[test]
    fn watcher_queues_nothing_when_screenshots_go_off_while_it_draws() {
        let (desktop, mut watcher) = setup(watched("code.exe"), vec![open(1, "code.exe")]);
        desktop.0.lock().unwrap().pause_on_draw = Some(watcher.shared.clone());
        assert!(watcher.round());
        assert!(watcher.queue.is_empty());
        // Nor was it recorded as stored: the next look takes it.
        watcher.shared.set_screenshots_paused(false);
        assert_eq!(round(&mut watcher), [1]);
    }

    #[test]
    fn watcher_waits_for_its_place_and_stops_while_it_waits() {
        let windows = vec![open(1, "code.exe"), open(2, "code.exe")];
        let (desktop, watcher) = setup(watched("code.exe"), windows);
        let (shared, queue) = (watcher.shared.clone(), watcher.queue.clone());
        let (tx, rx) = channel();
        let thread = std::thread::spawn({
            let (shared, queue, desktop) = (shared.clone(), queue.clone(), desktop.clone());
            move || run(rx, shared, queue, desktop)
        });
        let started = Instant::now();
        while queue.is_empty() {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(
            desktop.0.lock().unwrap().drawn,
            [1],
            "the second is not drawn before there is room"
        );
        // Captures that follow input keep both their places.
        assert!(queue.has_room());
        tx.send(WatchMsg::Shutdown).unwrap();
        queue.stop_watch();
        thread.join().unwrap();
        assert_eq!(queue.len(), 1);
    }
}
