//! The capture pipeline: scheduler loop, capture, bounded queue, encode and store.
//!
//! ```text
//! events -> capture thread (Scheduler, Capturer) -> Queue (bounded) -> store thread (Storer)
//!                              watcher thread ---^
//! ```
//!
//! The queue holds raw frames, so its capacity bounds memory. When it is full a queued
//! intermediate frame (mid-scroll, mid-typing, periodic) is replaced by the newer capture;
//! otherwise the new capture is dropped and counted. Nothing waits and nothing grows. Watched
//! windows have one place of their own, served only when no other job waits.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use end_core::ipc::CaptureTarget;
use end_core::scheduler::SchedConfig;
use end_core::storage::{self, NewShot, Source};
use end_core::{Archive, CaptureScope, Event, Scheduler, Settings, Trigger};
use windows_sys::Win32::Foundation::HWND;

use crate::capture::{Foreground, ForegroundReader, Frame};
use crate::encode;
use crate::ledger::{Rule, Signature};
use crate::log::log;
use crate::shared::{Msg, Shared, bump};
use crate::window_capture::{self, Grabber, Picture};

/// Raw frames of captures that follow input waiting for the encoder. Two 2560x1600 frames are
/// about 33 MB.
pub const QUEUE_CAPACITY: usize = 2;
/// Retention runs when the archive is opened and then after this many stored entries.
const RETENTION_EVERY: u64 = 300;

/// One picture of a job.
pub struct Taken {
    pub source: Source,
    pub frame: Frame,
    /// Its entry in the ledger; `None` for a screenshot taken by hand, which has none.
    pub hash: Option<u64>,
}

pub struct Job {
    /// One, or the window's own picture and the cut-out.
    pub pictures: Vec<Taken>,
    pub ts: i64,
    pub trigger: Trigger,
    pub fg: Foreground,
    /// Handle of the window shown, 0 for monitors.
    pub window: isize,
    pub epoch: u64,
}

/// A capture that a newer one may replace when the queue is full.
fn is_intermediate(t: Trigger) -> bool {
    matches!(
        t,
        Trigger::Scroll | Trigger::Typing | Trigger::Key | Trigger::Periodic
    )
}

pub enum Push {
    Queued,
    /// Queued in place of an older intermediate frame, which is lost.
    Replaced(Job),
    /// Not queued.
    Full(Job),
}

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Job>,
    /// The one place for a watched window.
    watch: Option<Job>,
    closed: bool,
    watch_stopped: bool,
}

pub struct Queue {
    inner: Mutex<Waiting>,
    ready: Condvar,
    watch_free: Condvar,
    capacity: usize,
}

impl Queue {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::default(),
            ready: Condvar::new(),
            watch_free: Condvar::new(),
            capacity,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.inner.lock().unwrap()
    }

    /// Whether a push would succeed, so a hopeless capture can be skipped before it costs.
    pub fn has_room(&self) -> bool {
        let q = self.lock();
        q.jobs.len() < self.capacity || q.jobs.iter().any(|j| is_intermediate(j.trigger))
    }

    pub fn push(&self, job: Job) -> Push {
        let mut q = self.lock();
        let result = if job.trigger == Trigger::Watch {
            if q.watch.is_none() {
                q.watch = Some(job);
                Push::Queued
            } else {
                Push::Full(job)
            }
        } else if q.jobs.len() < self.capacity {
            q.jobs.push_back(job);
            Push::Queued
        } else if let Some(lost) = q
            .jobs
            .iter()
            .rposition(|j| is_intermediate(j.trigger))
            .and_then(|at| q.jobs.remove(at))
        {
            q.jobs.push_back(job);
            Push::Replaced(lost)
        } else {
            Push::Full(job)
        };
        drop(q);
        self.ready.notify_one();
        result
    }

    /// Blocks until a job is available. `None` once the queue is closed and empty.
    pub fn pop(&self) -> Option<Job> {
        let mut q = self.lock();
        loop {
            if let Some(job) = q.jobs.pop_front() {
                return Some(job);
            }
            if let Some(job) = q.watch.take() {
                self.watch_free.notify_all();
                return Some(job);
            }
            if q.closed {
                return None;
            }
            q = self.ready.wait(q).unwrap();
        }
    }

    /// Blocks until the place for a watched window is free. False when the watcher is to stop.
    pub fn wait_watch_free(&self) -> bool {
        let mut q = self.lock();
        loop {
            if q.watch_stopped || q.closed {
                return false;
            }
            if q.watch.is_none() {
                return true;
            }
            q = self.watch_free.wait(q).unwrap();
        }
    }

    /// The recorder ends: a watcher waiting for its place gives up.
    pub fn stop_watch(&self) {
        self.lock().watch_stopped = true;
        self.watch_free.notify_all();
    }

    pub fn close(&self) {
        self.lock().closed = true;
        self.ready.notify_all();
        self.watch_free.notify_all();
    }

    pub fn len(&self) -> usize {
        let q = self.lock();
        q.jobs.len() + usize::from(q.watch.is_some())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Queue a job whose pictures are recorded in the ledger. What is lost takes its entry back and
/// is counted.
pub fn queue_job(queue: &Queue, shared: &Shared, job: Job) {
    let c = &shared.counters;
    let new = job.pictures.len();
    let (captured, lost) = match queue.push(job) {
        Push::Queued => (new, None),
        Push::Replaced(lost) => (new, Some(lost)),
        Push::Full(job) => (0, Some(job)),
    };
    for _ in 0..captured {
        bump(&c.captured);
    }
    let Some(lost) = lost else { return };
    for taken in &lost.pictures {
        bump(&c.dropped);
        if let Some(hash) = taken.hash {
            shared.ledger.take_back(lost.window, taken.source, hash);
        }
    }
}

/// Where frames and window metadata come from; replaced by a fake in tests.
pub trait Screen {
    /// One or all monitors.
    fn grab(&mut self, scope: CaptureScope) -> Result<Frame, String>;
    fn foreground(&mut self) -> Foreground;
    /// The window a picture of the active window shows; `None` when there is none to show.
    fn active_window(&mut self) -> Option<isize>;
    /// Program and title of this window.
    fn window(&mut self, hwnd: isize) -> Foreground;
    /// Its pictures as `settings.window_method` asks; empty when an excluded application's
    /// window is in the way.
    fn pictures(&mut self, hwnd: isize, settings: &Settings) -> Result<Vec<Picture>, String>;
    fn exists(&mut self, hwnd: isize) -> bool;
}

#[derive(Default)]
pub struct GdiScreen {
    reader: ForegroundReader,
    grabber: Grabber,
}

impl Screen for GdiScreen {
    fn grab(&mut self, scope: CaptureScope) -> Result<Frame, String> {
        crate::capture::grab(scope)
    }

    fn foreground(&mut self) -> Foreground {
        self.reader.read()
    }

    fn active_window(&mut self) -> Option<isize> {
        window_capture::active_window()
    }

    fn window(&mut self, hwnd: isize) -> Foreground {
        self.reader.read_window(hwnd as HWND)
    }

    fn pictures(&mut self, hwnd: isize, settings: &Settings) -> Result<Vec<Picture>, String> {
        let front = window_capture::active_window() == Some(hwnd);
        self.grabber
            .pictures(hwnd, settings.window_method, front, settings)
    }

    fn exists(&mut self, hwnd: isize) -> bool {
        window_capture::exists(hwnd)
    }
}

/// Takes one capture per trigger and hands new frames to the queue.
pub struct Capturer<S: Screen> {
    screen: S,
    queue: Arc<Queue>,
    shared: Arc<Shared>,
    last_error: Option<String>,
}

impl<S: Screen> Capturer<S> {
    pub fn new(screen: S, queue: Arc<Queue>, shared: Arc<Shared>) -> Self {
        Self {
            screen,
            queue,
            shared,
            last_error: None,
        }
    }

    fn failed(&mut self, error: String) {
        bump(&self.shared.counters.errors);
        if self.last_error.as_deref() != Some(error.as_str()) {
            log(&format!("capture failed: {error}"));
            self.last_error = Some(error);
        }
    }

    /// A capture that follows input or a window change.
    pub fn capture(&mut self, trigger: Trigger, settings: &Settings) {
        let shared = self.shared.clone();
        let c = &shared.counters;
        if !self.queue.has_room() {
            bump(&c.dropped);
            return;
        }
        // The window is chosen once; picture, title, program and exclusion all come from it.
        let target = (settings.capture_scope == CaptureScope::ActiveWindow)
            .then(|| self.screen.active_window());
        // Only look at the window first when there is an exclusion list: a capture that
        // flushes typed text races the application's repaint, so the grab comes first.
        if !settings.excluded_apps.is_empty() {
            let fg = self.screen.foreground();
            let of_target = target
                .flatten()
                .map(|w| self.screen.window(w).app)
                .unwrap_or_default();
            if settings.is_excluded(&fg.app) || settings.is_excluded(&of_target) {
                // The tracker turns this into an unnamed period.
                shared.observe(&fg);
                bump(&c.excluded);
                // The next allowed screen must be stored even if it equals the last stored one.
                shared.ledger.forget(0, Source::Monitor);
                return;
            }
        }
        let pictures = match target {
            None => self.screen.grab(settings.capture_scope).map(|frame| {
                vec![Picture {
                    source: Source::Monitor,
                    frame,
                }]
            }),
            Some(Some(hwnd)) => self.screen.pictures(hwnd, settings),
            // The desktop, the taskbar or another shell window is in front.
            Some(None) => Ok(Vec::new()),
        };
        let pictures = match pictures {
            Ok(pictures) => pictures,
            Err(e) => return self.failed(e),
        };
        self.last_error = None;
        let ts = end_core::now_ms();
        // The foreground window may have changed during the delay; read it again as close to
        // the pixels as possible, and honour the exclusion list for the new one too.
        let fg = self.screen.foreground();
        // This reading comes after the input took effect, so it is the one the tracker uses
        // for the window title, whether or not the screen is stored.
        shared.observe(&fg);
        let window = target.flatten().unwrap_or(0);
        let info = if window == 0 {
            fg.clone()
        } else {
            self.screen.window(window)
        };
        if settings.is_excluded(&fg.app) || settings.is_excluded(&info.app) {
            bump(&c.excluded);
            shared.ledger.forget(0, Source::Monitor);
            return;
        }
        if pictures.is_empty() {
            // Only an excluded application's window over the target leaves it without one.
            if window != 0 {
                bump(&c.excluded);
            }
            return;
        }
        // Watched windows compare coarsely with whatever was stored last, also from here.
        let coarse = window != 0 && !settings.watched_windows.is_empty();
        let mut new = Vec::new();
        for Picture { source, frame } in pictures {
            let signature = Signature::of(&frame, coarse);
            let hash = signature.hash();
            if shared.ledger.record(window, source, signature, Rule::Exact) {
                new.push(Taken {
                    source,
                    frame,
                    hash: Some(hash),
                });
            } else {
                bump(&c.duplicates);
            }
        }
        if window != 0 {
            let screen = &mut self.screen;
            shared.ledger.retain(|w| screen.exists(w));
        }
        if new.is_empty() {
            return;
        }
        let job = Job {
            pictures: new,
            ts,
            trigger,
            fg: info,
            window,
            epoch: shared.epoch.load(Ordering::Relaxed),
        };
        queue_job(&self.queue, &shared, job);
    }

    /// A screenshot the user asked for, also while screenshots are off: no duplicate check, no
    /// recording session, and nothing replaces it. Not while locked or asleep.
    pub fn capture_by_hand(&mut self, target: CaptureTarget, settings: &Settings) {
        let shared = self.shared.clone();
        let c = &shared.counters;
        if shared.suspended() != 0 {
            return;
        }
        if !self.queue.has_room() {
            bump(&c.dropped);
            return;
        }
        let window = match target {
            CaptureTarget::Window { hwnd } => hwnd as isize,
            _ => 0,
        };
        // The window shown, or for monitors the one in front.
        let look = |screen: &mut S| {
            if window == 0 {
                screen.foreground()
            } else {
                screen.window(window)
            }
        };
        if settings.is_excluded(&look(&mut self.screen).app) {
            bump(&c.excluded);
            return;
        }
        let pictures = if window != 0 {
            self.screen.pictures(window, settings)
        } else {
            let scope = if target == CaptureTarget::AllMonitors {
                CaptureScope::AllMonitors
            } else {
                CaptureScope::ActiveMonitor
            };
            self.screen.grab(scope).map(|frame| {
                vec![Picture {
                    source: Source::Monitor,
                    frame,
                }]
            })
        };
        let pictures = match pictures {
            Ok(pictures) => pictures,
            // Asked for by hand, so every failure is said.
            Err(e) => {
                bump(&c.errors);
                log(&format!("screenshot failed: {e}"));
                return;
            }
        };
        let ts = end_core::now_ms();
        let info = look(&mut self.screen);
        if settings.is_excluded(&info.app) || pictures.is_empty() {
            bump(&c.excluded);
            return;
        }
        let job = Job {
            pictures: pictures
                .into_iter()
                .map(|p| Taken {
                    source: p.source,
                    frame: p.frame,
                    hash: None,
                })
                .collect(),
            ts,
            trigger: Trigger::Manual,
            fg: info,
            window,
            epoch: shared.epoch.load(Ordering::Relaxed),
        };
        queue_job(&self.queue, &shared, job);
    }
}

/// Hook liveness: foreground changes normally follow a click or key seen by the low-level
/// hooks. Several in a row without any hook event suggest that Windows removed the hooks.
#[derive(Default)]
pub struct HookWatch {
    hook_events_at_last_window: u64,
    silent_window_changes: u32,
}

impl HookWatch {
    /// Call for every foreground change with the number of hook events seen so far. True when
    /// the hooks should be installed again.
    pub fn on_foreground(&mut self, hook_events: u64) -> bool {
        let silent = hook_events == self.hook_events_at_last_window;
        self.hook_events_at_last_window = hook_events;
        if !silent {
            self.silent_window_changes = 0;
            return false;
        }
        self.silent_window_changes += 1;
        if self.silent_window_changes < 3 {
            return false;
        }
        self.silent_window_changes = 0;
        true
    }
}

/// The capture thread: owns the scheduler and sleeps until an event or the next deadline.
pub fn capture_loop<S: Screen>(
    rx: Receiver<Msg>,
    shared: Arc<Shared>,
    queue: Arc<Queue>,
    screen: S,
) {
    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64;
    let mut settings = shared.settings();
    let mut sched = Scheduler::new(SchedConfig::from(&settings));
    let mut capturer = Capturer::new(screen, queue, shared.clone());
    let mut hook_watch = HookWatch::default();
    if shared.is_active() {
        sched.on_event(Event::Resume, now());
    }

    loop {
        let msg = match sched.next_deadline() {
            Some(deadline) => {
                let wait = Duration::from_millis(deadline.saturating_sub(now()));
                match rx.recv_timeout(wait) {
                    Ok(msg) => Some(msg),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            None => match rx.recv() {
                Ok(msg) => Some(msg),
                Err(_) => return,
            },
        };
        match msg {
            Some(Msg::Input(event)) => {
                // The hooks also feed the tracker, so they are watched while screenshots are
                // paused; with everything stopped nothing depends on them.
                if event == Event::Foreground
                    && shared.is_recording()
                    && hook_watch.on_foreground(shared.hook_events.load(Ordering::Relaxed))
                {
                    crate::input::request_hook_reinstall(&shared);
                }
                if shared.is_active()
                    && let Some(trigger) = sched.on_event(event, now())
                {
                    capturer.capture(trigger, &settings);
                }
            }
            Some(Msg::Activated) => {
                sched.clear(now());
                sched.on_event(Event::Resume, now());
            }
            Some(Msg::Deactivated) => sched.clear(now()),
            Some(Msg::Reload) => {
                settings = shared.settings();
                sched.set_config(SchedConfig::from(&settings));
            }
            Some(Msg::Capture(target)) => capturer.capture_by_hand(target, &settings),
            Some(Msg::Shutdown) => return,
            None => {}
        }
        if shared.is_active() {
            while let Some(trigger) = sched.poll(now()) {
                capturer.capture(trigger, &settings);
            }
        }
    }
}

/// Encodes jobs and writes them to the archive.
pub struct Storer {
    shared: Arc<Shared>,
    settings: Settings,
    settings_gen: u64,
    archive: Option<(PathBuf, Archive)>,
    session: Option<(u64, i64)>,
    since_retention: u64,
}

impl Storer {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            settings: shared.settings(),
            settings_gen: shared.settings_gen.load(Ordering::Relaxed),
            shared,
            archive: None,
            session: None,
            since_retention: 0,
        }
    }

    fn refresh_settings(&mut self) {
        let generation = self.shared.settings_gen.load(Ordering::Relaxed);
        if generation != self.settings_gen {
            self.settings_gen = generation;
            self.settings = self.shared.settings();
            // Limits may have changed.
            self.since_retention = RETENTION_EVERY;
        }
    }

    fn archive(&mut self) -> Result<&Archive, String> {
        let dir = self.settings.archive_path();
        if self.archive.as_ref().is_none_or(|(open, _)| *open != dir) {
            let archive = Archive::open(&dir)
                .map_err(|e| format!("cannot open archive {}: {e}", dir.display()))?;
            archive.sweep_tmp(end_core::now_ms());
            self.archive = Some((dir, archive));
            self.session = None;
            self.since_retention = RETENTION_EVERY;
        }
        Ok(&self.archive.as_ref().unwrap().1)
    }

    /// Open the archive and apply retention once, without waiting for the first capture.
    pub fn warm_up(&mut self) {
        self.refresh_settings();
        if let Err(e) = self.archive() {
            log(&e);
            return;
        }
        self.maybe_retain();
    }

    fn maybe_retain(&mut self) {
        if self.since_retention < RETENTION_EVERY {
            return;
        }
        self.since_retention = 0;
        let (days, max) = (
            self.settings.retention_days,
            self.settings.max_storage_mb.saturating_mul(1024 * 1024),
        );
        if let Some((_, archive)) = &self.archive {
            match archive.apply_retention(end_core::now_ms(), days, max) {
                Ok(0) => {}
                Ok(n) => log(&format!("retention removed {n} entries")),
                Err(e) => log(&format!("retention failed: {e}")),
            }
        }
    }

    pub fn store(&mut self, job: Job) {
        self.refresh_settings();
        for taken in &job.pictures {
            match self.try_store(&job, taken) {
                Ok(()) => {
                    bump(&self.shared.counters.stored);
                    self.since_retention += 1;
                    self.maybe_retain();
                }
                Err(e) => {
                    bump(&self.shared.counters.errors);
                    // Not stored, so an identical next picture is not a duplicate.
                    if let Some(hash) = taken.hash {
                        self.shared.ledger.take_back(job.window, taken.source, hash);
                    }
                    log(&format!("store failed: {e}"));
                }
            }
        }
    }

    fn try_store(&mut self, job: &Job, taken: &Taken) -> Result<(), String> {
        let (quality, sharp) = (self.settings.quality, self.settings.sharp_text);
        let f = &taken.frame;
        let image = encode::encode_webp(&f.bgrx, f.width, f.height, quality, sharp)?;
        let thumb = encode::encode_thumbnail(&f.bgrx, f.width, f.height)?;
        let session = self.session;
        let active_since = self.shared.active_since.load(Ordering::Relaxed);
        let archive = self.archive()?;

        // Pick a free name; a taken one means a second picture of this moment, or that the local
        // clock repeated (DST, clock change).
        let base = storage::image_rel_path(job.ts);
        let mut rel = base.clone();
        let mut n = 1;
        while archive.abs(&rel).exists() {
            n += 1;
            rel = storage::alt_rel_path(&base, n);
        }
        let abs = archive.abs(&rel);
        storage::write_atomic(&abs, &image).map_err(|e| format!("{}: {e}", abs.display()))?;
        let inserted = archive.insert(&NewShot {
            ts: job.ts,
            trigger: job.trigger.as_str(),
            app: &job.fg.app,
            app_name: &job.fg.app_name,
            title: &job.fg.title,
            path: &rel,
            width: f.width,
            height: f.height,
            bytes: image.len() as u64,
            thumb: &thumb,
            source: taken.source,
            window: job.window as i64,
        });
        if let Err(e) = inserted {
            // No entry, so no file either.
            let _ = std::fs::remove_file(&abs);
            return Err(e.to_string());
        }
        // A screenshot by hand is no recording.
        if job.trigger == Trigger::Manual {
            return Ok(());
        }
        // Recording time: one session per activation, extended by every stored capture.
        let session = match session {
            Some((epoch, id)) if epoch == job.epoch => Some((epoch, id)),
            _ => archive
                .session_start(active_since.min(job.ts))
                .ok()
                .map(|id| (job.epoch, id)),
        };
        if let Some((_, id)) = session {
            let _ = archive.session_touch(id, job.ts);
        }
        self.session = session;
        Ok(())
    }
}

/// The store thread: runs until the queue is closed and drained.
pub fn store_loop(queue: Arc<Queue>, shared: Arc<Shared>) {
    crate::win::make_thread_efficient();
    let mut storer = Storer::new(shared);
    storer.warm_up();
    while let Some(job) = queue.pop() {
        storer.store(job);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::TrackMsg;
    use end_core::WindowMethod;

    /// A screen whose content is one byte value, changeable between captures.
    struct FakeScreen {
        fill: u8,
        patch: Option<u8>,
        app: String,
        fail: bool,
        grabs: u32,
        /// The window in front; `None` for the desktop and the like.
        active: Option<isize>,
        /// The application of windows other than the one in front.
        owners: std::collections::HashMap<isize, String>,
        /// Whether the screen is not to be copied: an excluded window lies over it.
        covered: bool,
    }

    impl FakeScreen {
        fn new() -> Self {
            Self {
                fill: 10,
                patch: None,
                app: "editor.exe".into(),
                fail: false,
                grabs: 0,
                active: Some(1),
                owners: Default::default(),
                covered: false,
            }
        }

        fn frame(&mut self) -> Result<Frame, String> {
            self.grabs += 1;
            if self.fail {
                return Err("no desktop".into());
            }
            let mut bgrx = vec![self.fill; 64 * 40 * 4];
            if let Some(v) = self.patch {
                bgrx[1234] = v; // a single differing pixel channel
            }
            Ok(Frame {
                width: 64,
                height: 40,
                bgrx,
            })
        }
    }

    impl Screen for FakeScreen {
        fn grab(&mut self, _: CaptureScope) -> Result<Frame, String> {
            self.frame()
        }

        fn foreground(&mut self) -> Foreground {
            Foreground {
                app: self.app.clone(),
                app_name: "Editor".into(),
                title: "notes.txt".into(),
            }
        }

        fn active_window(&mut self) -> Option<isize> {
            self.active
        }

        fn window(&mut self, hwnd: isize) -> Foreground {
            let mut window = self.foreground();
            if let Some(app) = self.owners.get(&hwnd) {
                window.app = app.clone();
                window.title = format!("window {hwnd}");
            }
            window
        }

        fn pictures(&mut self, _: isize, settings: &Settings) -> Result<Vec<Picture>, String> {
            let frame = self.frame()?;
            let mut pictures = Vec::new();
            if settings.window_method != WindowMethod::Screen {
                pictures.push(Picture {
                    source: Source::Window,
                    frame,
                });
            }
            if settings.window_method != WindowMethod::Window && !self.covered {
                pictures.push(Picture {
                    source: Source::Screen,
                    frame: self.frame()?,
                });
            }
            Ok(pictures)
        }

        fn exists(&mut self, _: isize) -> bool {
            true
        }
    }

    thread_local! {
        /// The tracker's end of the channel of the `Shared` made last by `setup`.
        static TRACK: std::cell::RefCell<Option<Receiver<TrackMsg>>> =
            const { std::cell::RefCell::new(None) };
    }

    fn setup(settings: Settings) -> (Arc<Shared>, Arc<Queue>, Capturer<FakeScreen>, Settings) {
        let (shared, rx, track_rx) = crate::shared::testutil::shared(settings.clone());
        std::mem::forget(rx);
        TRACK.with(|t| *t.borrow_mut() = Some(track_rx));
        let queue = Arc::new(Queue::new(QUEUE_CAPACITY));
        let capturer = Capturer::new(FakeScreen::new(), queue.clone(), shared.clone());
        (shared, queue, capturer, settings)
    }

    /// The windows forwarded to the tracker since the last call, as `(app, title)`.
    fn observed() -> Vec<(String, String)> {
        TRACK.with(|t| {
            t.borrow()
                .as_ref()
                .unwrap()
                .try_iter()
                .filter_map(|msg| match msg {
                    TrackMsg::Observed(w) => Some((w.app, w.title)),
                    _ => None,
                })
                .collect()
        })
    }

    #[test]
    fn pipeline_forwards_the_window_read_after_the_delay_to_the_tracker() {
        let window = |app: &str| (app.to_string(), "notes.txt".to_string());
        let settings = Settings {
            excluded_apps: vec!["keepass.exe".into()],
            ..Settings::default()
        };
        let (shared, queue, mut cap, s) = setup(settings);
        cap.capture(Trigger::Click, &s);
        assert_eq!(observed(), vec![window("editor.exe")], "stored screen");
        // A duplicate screen is not stored, but its window is still reported.
        cap.capture(Trigger::Click, &s);
        assert_eq!(shared.counters.snapshot().duplicates, 1);
        assert_eq!(observed(), vec![window("editor.exe")], "duplicate screen");
        // So is an excluded one, which the tracker turns into an unnamed period.
        cap.screen.app = "keepass.exe".into();
        cap.capture(Trigger::Click, &s);
        assert_eq!(shared.counters.snapshot().excluded, 1);
        assert_eq!(observed(), vec![window("keepass.exe")], "excluded screen");
        assert_eq!(queue.len(), 1);

        // Nothing is forwarded while tracking is paused or turned off.
        cap.screen.app = "editor.exe".into();
        shared.set_tracking_paused(true);
        cap.screen.fill = 20;
        cap.capture(Trigger::Click, &s);
        assert_eq!(queue.len(), 2, "screenshots go on");
        assert_eq!(observed(), vec![]);
    }

    #[test]
    fn pipeline_hook_watch_asks_for_new_hooks_after_three_silent_window_changes() {
        let mut watch = HookWatch::default();
        // Window changes that each follow input: the hooks are alive.
        for events in [5, 9, 12] {
            assert!(!watch.on_foreground(events));
        }
        // Three changes without a single hook event in between.
        assert!(!watch.on_foreground(12));
        assert!(!watch.on_foreground(12));
        assert!(watch.on_foreground(12));
        // Counting starts over, and one hook event clears the suspicion.
        assert!(!watch.on_foreground(12));
        assert!(!watch.on_foreground(12));
        assert!(!watch.on_foreground(13));
        assert!(!watch.on_foreground(13));
        assert!(!watch.on_foreground(13));
        assert!(watch.on_foreground(13));
    }

    #[test]
    fn pipeline_unchanged_screen_is_a_duplicate_but_one_pixel_is_not() {
        let (shared, queue, mut cap, s) = setup(Settings::default());
        cap.capture(Trigger::Click, &s);
        cap.capture(Trigger::Click, &s);
        let c = shared.counters.snapshot();
        assert_eq!((c.captured, c.duplicates), (1, 1));
        assert_eq!(queue.len(), 1);

        cap.screen.patch = Some(11);
        cap.capture(Trigger::Click, &s);
        let c = shared.counters.snapshot();
        assert_eq!((c.captured, c.duplicates), (2, 1));
        assert_eq!(queue.len(), 2);
    }

    #[test]
    fn pipeline_full_queue_drops_and_counts_and_never_grows() {
        let (shared, queue, mut cap, s) = setup(Settings::default());
        for i in 0..6u8 {
            cap.screen.fill = i;
            cap.capture(Trigger::Click, &s);
        }
        let c = shared.counters.snapshot();
        assert_eq!(queue.len(), QUEUE_CAPACITY);
        assert_eq!(c.captured, QUEUE_CAPACITY as u64);
        assert_eq!(c.dropped, 4);
        assert_eq!(c.stored, 0, "a dropped capture is never reported as stored");
        // Saturation is detected before the screen is read.
        assert_eq!(cap.screen.grabs, QUEUE_CAPACITY as u32);

        // After a drop the same screen is captured again once there is room.
        queue.pop();
        cap.capture(Trigger::Click, &s);
        assert_eq!(shared.counters.snapshot().captured, 3);
    }

    #[test]
    fn pipeline_full_queue_replaces_an_intermediate_scroll_frame_with_the_final_one() {
        let (shared, queue, mut cap, s) = setup(Settings::default());
        for (i, t) in [Trigger::Click, Trigger::Scroll, Trigger::ScrollEnd]
            .into_iter()
            .enumerate()
        {
            cap.screen.fill = i as u8;
            cap.capture(t, &s);
        }
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.pop().unwrap().trigger, Trigger::Click);
        assert_eq!(queue.pop().unwrap().trigger, Trigger::ScrollEnd);
        assert_eq!(shared.counters.snapshot().dropped, 1);
    }

    #[test]
    fn pipeline_excluded_application_is_not_captured() {
        let settings = Settings {
            excluded_apps: vec!["editor.exe".into()],
            ..Settings::default()
        };
        let (shared, queue, mut cap, s) = setup(settings);
        cap.capture(Trigger::Click, &s);
        assert_eq!(cap.screen.grabs, 0);
        assert_eq!(shared.counters.snapshot().excluded, 1);
        cap.screen.app = "browser.exe".into();
        cap.capture(Trigger::Window, &s);
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn pipeline_capture_failure_is_counted_not_queued() {
        let (shared, queue, mut cap, s) = setup(Settings::default());
        cap.screen.fail = true;
        cap.capture(Trigger::Click, &s);
        cap.capture(Trigger::Click, &s);
        assert_eq!(shared.counters.snapshot().errors, 2);
        assert!(queue.is_empty());
    }

    #[test]
    fn pipeline_stores_a_job_as_file_row_thumbnail_and_session() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            archive_dir: dir.path().to_string_lossy().into_owned(),
            ..Settings::default()
        };
        let (shared, queue, mut cap, s) = setup(settings);
        cap.capture(Trigger::TypingPause, &s);
        cap.screen.fill = 99;
        cap.capture(Trigger::Click, &s);
        queue.close();
        store_loop(queue, shared.clone());

        assert_eq!(shared.counters.snapshot().stored, 2);
        let archive = Archive::open(dir.path()).unwrap();
        let day = archive.days().unwrap()[0].day;
        let shots = archive.shots_for_day(day).unwrap();
        assert_eq!(shots.len(), 2);
        let shot = &shots[0];
        assert_eq!(shot.trigger, "typing_pause");
        assert_eq!(
            (shot.app.as_str(), shot.title.as_str()),
            ("editor.exe", "notes.txt")
        );
        assert_eq!((shot.width, shot.height), (64, 40));
        assert_eq!((shot.source.as_str(), shot.window), ("window", 1));
        let file = std::fs::read(archive.abs(&shot.path)).unwrap();
        assert_eq!(&file[8..12], b"WEBP");
        assert_eq!(file.len() as u64, shot.bytes);
        assert!(archive.thumb(shot.id).unwrap().is_some());
        // One session, and no temporary files left behind.
        assert!(archive.stats().unwrap().recording_ms >= 0);
        let leftovers = std::fs::read_dir(archive.abs(&shot.path).parent().unwrap())
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().extension().unwrap() == "tmp")
            .count();
        assert_eq!(leftovers, 0);
    }

    fn archived(dir: &std::path::Path) -> Vec<end_core::storage::Shot> {
        let archive = Archive::open(dir).unwrap();
        let days = archive.days().unwrap();
        days.iter()
            .flat_map(|d| archive.shots_for_day(d.day).unwrap())
            .collect()
    }

    fn into_dir(dir: &std::path::Path) -> Settings {
        Settings {
            archive_dir: dir.to_string_lossy().into_owned(),
            ..Settings::default()
        }
    }

    #[test]
    fn pipeline_both_is_one_job_and_two_rows_of_one_moment() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            window_method: WindowMethod::Both,
            ..into_dir(dir.path())
        };
        let (shared, queue, mut cap, s) = setup(settings);
        cap.capture(Trigger::Click, &s);
        cap.capture(Trigger::Click, &s);
        assert_eq!(queue.len(), 1);
        queue.close();
        store_loop(queue, shared.clone());
        let c = shared.counters.snapshot();
        assert_eq!((c.captured, c.stored, c.duplicates), (2, 2, 2));
        let shots = archived(dir.path());
        assert_eq!(shots[0].ts, shots[1].ts);
        assert_ne!(shots[0].path, shots[1].path);
        let mut sources: Vec<_> = shots.iter().map(|s| s.source.as_str()).collect();
        sources.sort_unstable();
        assert_eq!(sources, ["screen", "window"]);
    }

    #[test]
    fn pipeline_duplicates_are_told_apart_by_window() {
        let (shared, queue, mut cap, s) = setup(Settings::default());
        cap.capture(Trigger::Click, &s);
        cap.screen.active = Some(2);
        cap.capture(Trigger::Window, &s);
        assert_eq!(queue.pop().unwrap().window, 1);
        assert_eq!(queue.pop().unwrap().window, 2);
        // Back to the first one, which has not changed.
        cap.screen.active = Some(1);
        cap.capture(Trigger::Window, &s);
        let c = shared.counters.snapshot();
        assert_eq!((c.captured, c.duplicates), (2, 1));
        assert!(queue.is_empty());
    }

    #[test]
    fn pipeline_shell_window_in_front_gives_no_picture_but_is_still_observed() {
        let (shared, queue, mut cap, s) = setup(Settings::default());
        cap.screen.active = None;
        cap.capture(Trigger::Click, &s);
        assert!(queue.is_empty());
        assert_eq!(observed().len(), 1);
        let c = shared.counters.snapshot();
        assert_eq!((c.excluded, c.errors, cap.screen.grabs), (0, 0, 0));
    }

    #[test]
    fn pipeline_exclusion_holds_for_the_target_and_for_what_lies_over_it() {
        let settings = Settings {
            excluded_apps: vec!["keepass.exe".into()],
            ..Settings::default()
        };
        let (shared, queue, mut cap, s) = setup(settings);
        // The window in front is a dialog of an excluded application's main window.
        cap.screen.owners.insert(1, "keepass.exe".into());
        cap.capture(Trigger::Click, &s);
        assert_eq!(cap.screen.grabs, 0);
        assert_eq!(shared.counters.snapshot().excluded, 1);
        cap.screen.owners.clear();
        // Nothing left to store: the cut-out is refused.
        let screen_only = Settings {
            window_method: WindowMethod::Screen,
            ..s
        };
        cap.screen.covered = true;
        cap.capture(Trigger::Click, &screen_only);
        assert_eq!(shared.counters.snapshot().excluded, 2);
        assert!(queue.is_empty());
    }

    #[test]
    fn pipeline_replaced_job_is_taken_back_from_the_ledger() {
        let (shared, queue, mut cap, s) = setup(Settings::default());
        cap.screen.fill = 1;
        cap.capture(Trigger::Click, &s);
        cap.screen.active = Some(2);
        cap.screen.fill = 2;
        cap.capture(Trigger::Scroll, &s);
        cap.screen.active = Some(3);
        cap.capture(Trigger::Click, &s);
        assert_eq!(shared.counters.snapshot().dropped, 1);
        queue.pop();
        queue.pop();
        // The scrolled picture of window 2 was never stored, so it is no duplicate.
        cap.screen.active = Some(2);
        cap.capture(Trigger::Click, &s);
        assert_eq!(queue.len(), 1);
        assert_eq!(shared.counters.snapshot().duplicates, 0);
    }

    #[test]
    fn pipeline_watched_picture_waits_behind_the_others_in_its_own_place() {
        let (shared, queue, mut cap, s) = setup(Settings::default());
        let watched = |window| Job {
            pictures: Vec::new(),
            ts: 0,
            trigger: Trigger::Watch,
            fg: Foreground::default(),
            window,
            epoch: 1,
        };
        assert!(matches!(queue.push(watched(7)), Push::Queued));
        assert!(matches!(queue.push(watched(8)), Push::Full(_)));
        for fill in [1, 2] {
            cap.screen.fill = fill;
            cap.capture(Trigger::Click, &s);
        }
        assert_eq!(shared.counters.snapshot().dropped, 0);
        let order: Vec<_> = std::iter::from_fn(|| (!queue.is_empty()).then(|| queue.pop()))
            .flatten()
            .map(|j| j.trigger)
            .collect();
        assert_eq!(order, [Trigger::Click, Trigger::Click, Trigger::Watch]);
    }

    #[test]
    fn pipeline_by_hand_takes_a_picture_while_off_and_leaves_sessions_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, queue, mut cap, s) = setup(into_dir(dir.path()));
        shared.set_screenshots_paused(true);
        cap.screen.owners.insert(9, "paint.exe".into());
        cap.capture_by_hand(CaptureTarget::Window { hwnd: 9 }, &s);
        cap.capture_by_hand(CaptureTarget::Window { hwnd: 9 }, &s);
        assert_eq!(queue.len(), 2, "no duplicate check");
        // Both places are taken and neither picture can be replaced.
        cap.capture_by_hand(CaptureTarget::Monitor, &s);
        assert_eq!(shared.counters.snapshot().dropped, 1);
        let job = queue.pop().unwrap();
        assert_eq!((job.window, job.trigger), (9, Trigger::Manual));
        let mut storer = Storer::new(shared.clone());
        storer.store(job);
        storer.store(queue.pop().unwrap());
        cap.capture_by_hand(CaptureTarget::AllMonitors, &s);
        storer.store(queue.pop().unwrap());
        let shots = archived(dir.path());
        assert_eq!(shots.len(), 3);
        assert!(shots.iter().all(|s| s.trigger == "manual"));
        assert!(shots.iter().any(|s| s.app == "paint.exe" && s.window == 9));
        assert!(shots.iter().any(|s| s.source == "monitor" && s.window == 0));
        let archive = Archive::open(dir.path()).unwrap();
        assert_eq!(archive.stats().unwrap().recording_ms, 0);
        assert!(observed().is_empty());

        // Not while locked; a failure is counted.
        shared.set_suspended(crate::shared::SUSPEND_LOCKED, true);
        cap.capture_by_hand(CaptureTarget::Monitor, &s);
        assert!(queue.is_empty());
        shared.set_suspended(crate::shared::SUSPEND_LOCKED, false);
        cap.screen.fail = true;
        cap.capture_by_hand(CaptureTarget::Monitor, &s);
        assert_eq!(shared.counters.snapshot().errors, 1);
    }

    #[test]
    fn pipeline_by_hand_respects_exclusions() {
        let settings = Settings {
            excluded_apps: vec!["keepass.exe".into()],
            ..Settings::default()
        };
        let (shared, queue, mut cap, s) = setup(settings);
        cap.screen.owners.insert(9, "keepass.exe".into());
        cap.capture_by_hand(CaptureTarget::Window { hwnd: 9 }, &s);
        assert!(queue.is_empty());
        assert_eq!(shared.counters.snapshot().excluded, 1);
        assert_eq!(cap.screen.grabs, 0);
    }

    #[test]
    fn pipeline_store_failure_is_counted_and_resets_the_duplicate_hash() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the archive directory should be makes every store fail.
        let blocker = dir.path().join("not-a-dir");
        std::fs::write(&blocker, b"x").unwrap();
        let settings = Settings {
            archive_dir: blocker.to_string_lossy().into_owned(),
            ..Settings::default()
        };
        let (shared, queue, mut cap, s) = setup(settings);
        cap.capture(Trigger::Click, &s);
        let job = queue.pop().unwrap();
        Storer::new(shared.clone()).store(job);
        let c = shared.counters.snapshot();
        assert_eq!((c.stored, c.errors), (0, 1));
        // The identical screen is captured again instead of being called a duplicate.
        cap.capture(Trigger::Click, &s);
        let c = shared.counters.snapshot();
        assert_eq!((c.captured, c.duplicates), (2, 0));
    }
}
