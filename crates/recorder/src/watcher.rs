//! Watched windows: each is drawn by itself at its interval and queued when it changed, whether or
//! not it is in front or covered.
//!
//! Looks never pile up: one that takes longer than its interval is followed by the next at once,
//! and nothing is drawn while the picture before it waits for the encoder. The list of open
//! windows is read once a second at most, however short the intervals are.
//!
//! A thread of its own, so it never delays a capture that follows input. It waits in a plain
//! `recv` while screenshots are off or no rule is on (N13), and never tells the tracker anything.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use end_core::{Settings, Size, Trigger, WatchRule, WindowMethod};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;

use crate::capture::Foreground;
use crate::ledger::{Rule, Signature};
use crate::log::log;
use crate::pipeline::{Job, Queue, Taken, queue_job};
use crate::shared::{Shared, bump};
use crate::window_capture::{self, Grabber, Picture};
use crate::windows;

/// How often new windows are looked for at most.
const LIST_EVERY: Duration = Duration::from_secs(1);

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
    /// Title and minimized state now; false when the window is gone.
    fn refresh(&mut self, window: &mut Open) -> bool;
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

    fn refresh(&mut self, window: &mut Open) -> bool {
        let hwnd = window.hwnd as HWND;
        window.title = windows::title(hwnd);
        // SAFETY: plain query on a handle that may be stale.
        window.minimized = unsafe { IsIconic(hwnd) } != 0;
        window_capture::exists(window.hwnd)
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

/// Time between two looks at this window; `None` when it is not watched. One that is minimized is
/// only checked for being back.
fn every(window: &Open, settings: &Settings) -> Option<Duration> {
    let rule = settings.watch_rule(&window.app, &window.title)?;
    if settings.is_excluded(&window.app) {
        return None;
    }
    let every = interval(rule, settings);
    Some(if window.minimized {
        every.max(LIST_EVERY)
    } else {
        every
    })
}

/// Shortest time between two looks at a window that is also recorded, if the user wants fewer then.
const RECORDED_EVERY: Duration = Duration::from_secs(5);

fn interval(rule: &WatchRule, settings: &Settings) -> Duration {
    Duration::from_millis(u64::from(
        rule.interval_ms.unwrap_or(settings.watch_interval_ms),
    ))
}

struct Watcher<D: Desktop> {
    desktop: D,
    shared: Arc<Shared>,
    queue: Arc<Queue>,
    /// Windows that have had their size, by handle and process: Windows uses handles again.
    sized: HashSet<(isize, u32)>,
    /// Windows whose last picture failed, so a lasting failure is said once.
    failing: HashSet<isize>,
    /// The open windows when they were last listed, and when that was.
    open: Vec<Open>,
    listed: Option<Instant>,
    /// When each watched window was last looked at.
    looked: HashMap<isize, Instant>,
}

impl<D: Desktop> Watcher<D> {
    fn new(desktop: D, shared: Arc<Shared>, queue: Arc<Queue>) -> Self {
        Self {
            desktop,
            shared,
            queue,
            sized: HashSet::new(),
            failing: HashSet::new(),
            open: Vec::new(),
            listed: None,
            looked: HashMap::new(),
        }
    }

    /// Watching stops: when it starts again, everything is looked at at once.
    fn rest(&mut self) {
        self.listed = None;
        self.open.clear();
        self.looked.clear();
    }

    /// [`every`], and what a video of the window changes about it.
    fn every(&self, window: &Open, settings: &Settings) -> Option<Duration> {
        let every = every(window, settings)?;
        let fewer = settings.video.fewer_screenshots
            && every < RECORDED_EVERY
            && self.shared.videos.records(window.hwnd as i64);
        Some(if fewer { RECORDED_EVERY } else { every })
    }

    /// How often the open windows are listed: as often as the most frequent look, but not more
    /// than once a second.
    fn list_every(settings: &Settings) -> Duration {
        let shortest = settings
            .watched_windows
            .iter()
            .filter(|r| r.on)
            .map(|r| interval(r, settings))
            .min();
        shortest.unwrap_or(LIST_EVERY).max(LIST_EVERY)
    }

    /// How long until there is something to do.
    fn wait(&self, settings: &Settings, now: Instant) -> Duration {
        let left = |at: Instant, every: Duration| every.saturating_sub(now.duration_since(at));
        let Some(listed) = self.listed else {
            return Duration::ZERO;
        };
        self.open
            .iter()
            .filter_map(|w| {
                let every = self.every(w, settings)?;
                let looked = self.looked.get(&w.hwnd);
                Some(looked.map_or(Duration::ZERO, |at| left(*at, every)))
            })
            .fold(left(listed, Self::list_every(settings)), Duration::min)
    }

    /// Look at every watched window whose time has come. False when the recorder ends.
    fn round(&mut self, now: Instant) -> bool {
        let shared = self.shared.clone();
        let settings = shared.settings();
        // What is nearly due comes along, so that windows with the same interval share a wake-up.
        let due = |at: Option<Instant>, every: Duration| {
            at.is_none_or(|at| now.duration_since(at) >= every - every / 10)
        };
        if due(self.listed, Self::list_every(&settings)) {
            self.listed = Some(now);
            self.open = self.desktop.open_windows();
            let desktop = &mut self.desktop;
            shared.ledger.retain(|w| desktop.exists(w));
            self.failing.retain(|w| desktop.exists(*w));
            self.looked.retain(|w, _| desktop.exists(*w));
        }
        for i in 0..self.open.len() {
            let settings = shared.settings();
            let hwnd = self.open[i].hwnd;
            let looked = self.looked.get(&hwnd).copied();
            if !self
                .every(&self.open[i], &settings)
                .is_some_and(|every| due(looked, every))
            {
                continue;
            }
            self.looked.insert(hwnd, now);
            // The list may be a second old.
            let exists = self.desktop.refresh(&mut self.open[i]);
            let window = self.open[i].clone();
            if !exists || window.minimized {
                continue;
            }
            let Some(rule) = settings.watch_rule(&window.app, &window.title) else {
                continue;
            };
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
    loop {
        let settings = shared.settings();
        let watching = shared.is_active() && settings.watched_windows.iter().any(|r| r.on);
        let msg = if watching {
            match rx.recv_timeout(watcher.wait(&settings, Instant::now())) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => {
                    if !watcher.round(Instant::now()) {
                        return;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            watcher.rest();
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

        fn refresh(&mut self, window: &mut Open) -> bool {
            let state = self.0.lock().unwrap();
            let now = state.windows.iter().find(|w| w.hwnd == window.hwnd);
            if let Some(now) = now {
                *window = now.clone();
            }
            now.is_some()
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

    /// The windows queued by one round in which every window is due.
    fn round(watcher: &mut Watcher<FakeDesktop>) -> Vec<isize> {
        watcher.rest();
        round_at(watcher, Instant::now())
    }

    /// The windows queued by one round, taken out of the queue at once.
    fn round_at(watcher: &mut Watcher<FakeDesktop>, now: Instant) -> Vec<isize> {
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
        assert!(watcher.round(now));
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
        assert!(watcher.round(Instant::now()));
        assert!(watcher.queue.is_empty());
        // Nor was it recorded as stored: the next look takes it.
        watcher.shared.set_screenshots_paused(false);
        assert_eq!(round(&mut watcher), [1]);
    }

    #[test]
    fn watcher_looks_at_each_window_at_its_own_interval() {
        let mut settings = watched("code.exe");
        settings.watched_windows[0].interval_ms = Some(100);
        settings.watched_windows.push(rule("term.exe"));
        settings.watch_interval_ms = 5_000;
        let windows = vec![open(1, "code.exe"), open(2, "term.exe")];
        let (desktop, mut watcher) = setup(settings.clone(), windows);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let drawn = |watcher: &mut Watcher<FakeDesktop>, ms: u64| {
            round_at(watcher, at(ms));
            std::mem::take(&mut desktop.0.lock().unwrap().drawn)
        };
        assert_eq!(drawn(&mut watcher, 0), [1, 2]);
        assert_eq!(
            watcher.wait(&settings, at(30)),
            Duration::from_millis(70),
            "the shorter one is next"
        );
        assert_eq!(drawn(&mut watcher, 50), [] as [isize; 0]);
        assert_eq!(drawn(&mut watcher, 100), [1]);
        // A look that came late is not made up for.
        assert_eq!(drawn(&mut watcher, 950), [1]);
        assert_eq!(drawn(&mut watcher, 960), [] as [isize; 0]);
        assert_eq!(watcher.wait(&settings, at(2_000)), Duration::ZERO);
        assert_eq!(drawn(&mut watcher, 5_000), [1, 2]);
    }

    #[test]
    fn watcher_looks_less_often_at_a_window_being_recorded_only_when_asked_to() {
        let mut settings = watched("code.exe");
        settings.watch_interval_ms = 100;
        let (_, watcher) = setup(settings.clone(), vec![]);
        watcher.shared.videos.pretend(1);
        let every = |settings: &Settings, hwnd| {
            let every = watcher.every(&open(hwnd, "code.exe"), settings);
            every.unwrap().as_millis()
        };
        assert_eq!(every(&settings, 1), 100);
        settings.video.fewer_screenshots = true;
        assert_eq!((every(&settings, 1), every(&settings, 2)), (5_000, 100));
        settings.watch_interval_ms = 60_000;
        assert_eq!(every(&settings, 1), 60_000);
    }

    #[test]
    fn watcher_lists_the_windows_once_a_second_at_most_and_notices_one_that_closed() {
        let mut settings = watched("code.exe");
        settings.watch_interval_ms = 10;
        let (desktop, mut watcher) = setup(settings.clone(), vec![open(1, "code.exe")]);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        round_at(&mut watcher, at(0));
        desktop.0.lock().unwrap().windows = vec![open(2, "code.exe")];
        round_at(&mut watcher, at(500));
        assert_eq!(
            desktop.0.lock().unwrap().drawn,
            [1],
            "gone, and the new one not yet known"
        );
        round_at(&mut watcher, at(1_000));
        assert_eq!(desktop.0.lock().unwrap().drawn, [1, 2]);
        assert!(!watcher.looked.contains_key(&1));
        // A minimized one is not asked for at that pace.
        desktop.0.lock().unwrap().windows[0].minimized = true;
        round_at(&mut watcher, at(1_010));
        assert_eq!(desktop.0.lock().unwrap().drawn, [1, 2]);
        assert_eq!(
            watcher.wait(&settings, at(1_020)),
            Duration::from_millis(980)
        );
        // Nothing open to watch: only the list keeps it awake.
        desktop.0.lock().unwrap().windows.clear();
        round_at(&mut watcher, at(2_000));
        assert_eq!(watcher.wait(&settings, at(2_000)), Duration::from_secs(1));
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
