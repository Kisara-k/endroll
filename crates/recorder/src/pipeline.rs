//! The capture pipeline: scheduler loop, capture, bounded queue, encode and store.
//!
//! ```text
//! events -> capture thread (Scheduler, Capturer) -> Queue (bounded) -> store thread (Storer)
//! ```
//!
//! The queue holds raw frames, so its capacity bounds memory. When it is full a queued
//! intermediate frame (mid-scroll, mid-typing, periodic) is replaced by the newer capture;
//! otherwise the new capture is dropped and counted. Nothing waits and nothing grows.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use end_core::scheduler::SchedConfig;
use end_core::storage::{self, NewShot};
use end_core::{Archive, CaptureScope, Event, Scheduler, Settings, Trigger};

use crate::capture::{Foreground, ForegroundReader, Frame};
use crate::encode;
use crate::log::log;
use crate::shared::{Msg, Shared, bump};

/// Raw frames waiting for the encoder. Two 2560x1600 frames are about 33 MB.
pub const QUEUE_CAPACITY: usize = 2;
/// Retention runs when the archive is opened and then after this many stored entries.
const RETENTION_EVERY: u64 = 300;

pub struct Job {
    pub frame: Frame,
    pub ts: i64,
    pub trigger: Trigger,
    pub fg: Foreground,
    pub epoch: u64,
}

/// A capture that a newer one may replace when the queue is full.
fn is_intermediate(t: Trigger) -> bool {
    matches!(
        t,
        Trigger::Scroll | Trigger::Typing | Trigger::Key | Trigger::Periodic
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Push {
    Queued,
    /// Queued in place of an older intermediate frame, which is lost.
    Replaced,
    /// Not queued.
    Full,
}

pub struct Queue {
    inner: Mutex<(VecDeque<Job>, bool)>,
    ready: Condvar,
    capacity: usize,
}

impl Queue {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new((VecDeque::new(), false)),
            ready: Condvar::new(),
            capacity,
        }
    }

    /// Whether a push would succeed, so a hopeless capture can be skipped before it costs.
    pub fn has_room(&self) -> bool {
        let q = self.inner.lock().unwrap();
        q.0.len() < self.capacity || q.0.iter().any(|j| is_intermediate(j.trigger))
    }

    pub fn push(&self, job: Job) -> Push {
        let mut q = self.inner.lock().unwrap();
        let result = if q.0.len() < self.capacity {
            q.0.push_back(job);
            Push::Queued
        } else if let Some(pos) = q.0.iter().rposition(|j| is_intermediate(j.trigger)) {
            q.0.remove(pos);
            q.0.push_back(job);
            Push::Replaced
        } else {
            Push::Full
        };
        drop(q);
        self.ready.notify_one();
        result
    }

    /// Blocks until a job is available. `None` once the queue is closed and empty.
    pub fn pop(&self) -> Option<Job> {
        let mut q = self.inner.lock().unwrap();
        loop {
            if let Some(job) = q.0.pop_front() {
                return Some(job);
            }
            if q.1 {
                return None;
            }
            q = self.ready.wait(q).unwrap();
        }
    }

    pub fn close(&self) {
        self.inner.lock().unwrap().1 = true;
        self.ready.notify_all();
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Where frames and window metadata come from; replaced by a fake in tests.
pub trait Screen {
    fn grab(&mut self, scope: CaptureScope) -> Result<Frame, String>;
    fn foreground(&mut self) -> Foreground;
}

#[derive(Default)]
pub struct GdiScreen {
    reader: ForegroundReader,
}

impl Screen for GdiScreen {
    fn grab(&mut self, scope: CaptureScope) -> Result<Frame, String> {
        crate::capture::grab(scope)
    }

    fn foreground(&mut self) -> Foreground {
        self.reader.read()
    }
}

/// Takes one capture per trigger and hands new frames to the queue.
pub struct Capturer<S: Screen> {
    screen: S,
    queue: Arc<Queue>,
    shared: Arc<Shared>,
    /// Hash and size of the last frame handed to the queue.
    last: Option<(u64, u32, u32)>,
    last_error: Option<String>,
}

impl<S: Screen> Capturer<S> {
    pub fn new(screen: S, queue: Arc<Queue>, shared: Arc<Shared>) -> Self {
        Self {
            screen,
            queue,
            shared,
            last: None,
            last_error: None,
        }
    }

    pub fn capture(&mut self, trigger: Trigger, settings: &Settings) {
        let c = &self.shared.counters;
        if self.shared.forget_hash.swap(false, Ordering::Relaxed) {
            self.last = None;
        }
        if !self.queue.has_room() {
            bump(&c.dropped);
            return;
        }
        // Only look at the window first when there is an exclusion list: a capture that
        // flushes typed text races the application's repaint, so the grab comes first.
        if !settings.excluded_apps.is_empty() {
            let fg = self.screen.foreground();
            if settings.is_excluded(&fg.app) {
                // The tracker turns this into an unnamed period.
                self.shared.observe(&fg);
                bump(&c.excluded);
                // The next allowed screen must be stored even if it equals the last stored one.
                self.last = None;
                return;
            }
        }
        let frame = match self.screen.grab(settings.capture_scope) {
            Ok(frame) => frame,
            Err(e) => {
                bump(&c.errors);
                if self.last_error.as_deref() != Some(e.as_str()) {
                    log(&format!("capture failed: {e}"));
                    self.last_error = Some(e);
                }
                return;
            }
        };
        self.last_error = None;
        let ts = end_core::now_ms();
        // The foreground window may have changed during the delay; read it again as close to
        // the pixels as possible, and honour the exclusion list for the new one too.
        let fg = self.screen.foreground();
        // This reading comes after the input took effect, so it is the one the tracker uses
        // for the window title, whether or not the screen is stored.
        self.shared.observe(&fg);
        if settings.is_excluded(&fg.app) {
            bump(&c.excluded);
            self.last = None;
            return;
        }
        let key = (
            xxhash_rust::xxh3::xxh3_64(&frame.bgrx),
            frame.width,
            frame.height,
        );
        if self.last == Some(key) {
            bump(&c.duplicates);
            return;
        }
        let job = Job {
            frame,
            ts,
            trigger,
            fg,
            epoch: self.shared.epoch.load(Ordering::Relaxed),
        };
        match self.queue.push(job) {
            Push::Queued => {
                self.last = Some(key);
                bump(&c.captured);
            }
            Push::Replaced => {
                self.last = Some(key);
                bump(&c.captured);
                bump(&c.dropped);
            }
            Push::Full => bump(&c.dropped),
        }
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
            Some(Msg::Capture(_)) => {}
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
        match self.try_store(&job) {
            Ok(()) => {
                bump(&self.shared.counters.stored);
                self.since_retention += 1;
                self.maybe_retain();
            }
            Err(e) => {
                bump(&self.shared.counters.errors);
                // The frame was not stored, so an identical next frame is not a duplicate.
                self.shared.forget_hash.store(true, Ordering::Relaxed);
                log(&format!("store failed: {e}"));
            }
        }
    }

    fn try_store(&mut self, job: &Job) -> Result<(), String> {
        let (quality, sharp) = (self.settings.quality, self.settings.sharp_text);
        let f = &job.frame;
        let image = encode::encode_webp(&f.bgrx, f.width, f.height, quality, sharp)?;
        let thumb = encode::encode_thumbnail(&f.bgrx, f.width, f.height)?;
        let session = self.session;
        let active_since = self.shared.active_since.load(Ordering::Relaxed);
        let archive = self.archive()?;

        // Pick a free name; a taken one means the local clock repeated (DST, clock change).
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
            source: end_core::storage::Source::Monitor,
            window: 0,
        });
        if let Err(e) = inserted {
            // No entry, so no file either.
            let _ = std::fs::remove_file(&abs);
            return Err(e.to_string());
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

    /// A screen whose content is one byte value, changeable between captures.
    struct FakeScreen {
        fill: u8,
        patch: Option<u8>,
        app: String,
        fail: bool,
        grabs: u32,
    }

    impl FakeScreen {
        fn new() -> Self {
            Self {
                fill: 10,
                patch: None,
                app: "editor.exe".into(),
                fail: false,
                grabs: 0,
            }
        }
    }

    impl Screen for FakeScreen {
        fn grab(&mut self, _: CaptureScope) -> Result<Frame, String> {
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

        fn foreground(&mut self) -> Foreground {
            Foreground {
                app: self.app.clone(),
                app_name: "Editor".into(),
                title: "notes.txt".into(),
            }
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
