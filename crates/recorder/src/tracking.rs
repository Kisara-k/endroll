//! The tracker thread: owns the [`Tracker`] state machine and the connection to the time
//! database, and turns the tracker's commands into rows.
//!
//! The thread blocks on its channel. It waits with a timeout only while the tracker asks for a
//! wake-up, which it does only while a period is open or pending, so an idle or paused recorder
//! has no timer here (SPEC N6).

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use end_core::Settings;
use end_core::ipc::Away;
use end_time::{Entry, NewSpan, OwnerFilter, TimeDb};

use crate::capture::{Foreground, ForegroundReader};
use crate::focus::{Activity, FocusMsg};
use crate::log::log;
use crate::shared::{Shared, TrackMsg, bump};
use crate::tracker::{Command, TrackEvent, Tracker, TrackerConfig};

const DAY_MS: i64 = 86_400_000;

/// Everything the tracker thread does, apart from waiting. `R` reads the foreground window and
/// `O` opens the time database; tests replace both.
pub struct Tracking<R, O> {
    shared: Arc<Shared>,
    tracker: Tracker,
    settings: Settings,
    read: R,
    open: O,
    db: Option<TimeDb>,
    /// The failure to open the database has been logged.
    open_failure_logged: bool,
    /// The open period as it was written, to write it again should its row be gone.
    current: Option<NewSpan>,
    /// Its row.
    row: Option<i64>,
    /// Local day (YYYYMMDD) of the last retention run.
    pruned_day: Option<u32>,
    last_error: Option<String>,
    /// Whether something keeps the user there; `run` asks Windows, tests answer themselves.
    presence: Box<dyn FnMut() -> bool>,
    /// The focus thread heard of a period that has not ended for it, and when it was closed.
    focus_open: bool,
    closed_at: i64,
}

impl<R, O> Tracking<R, O>
where
    R: FnMut() -> Foreground,
    O: FnMut() -> end_time::Result<TimeDb>,
{
    pub fn new(shared: Arc<Shared>, read: R, open: O) -> Self {
        let settings = shared.settings();
        // Disabled until `start` has tried to open the database.
        let tracker = Tracker::new(TrackerConfig::from_settings(&settings, false, false));
        Self {
            shared,
            tracker,
            settings,
            read,
            open,
            db: None,
            open_failure_logged: false,
            current: None,
            row: None,
            pruned_day: None,
            last_error: None,
            presence: Box::new(|| false),
            focus_open: false,
            closed_at: 0,
        }
    }

    /// Open the database, apply retention and take over the current state.
    pub fn start(&mut self, now: i64) {
        self.ensure_db(now);
        self.configure(now);
        if self.shared.tracking_active() {
            self.feed(TrackEvent::Activated, now);
        }
    }

    /// When the thread must call [`Tracking::step`] with `None`, if no message comes first.
    pub fn next_wake(&self) -> Option<i64> {
        self.tracker.next_wake()
    }

    /// Handle one message, or a wake-up (`None`), at the time `now`.
    pub fn step(&mut self, msg: Option<TrackMsg>, now: i64) {
        match msg {
            None => self.feed(TrackEvent::Wake, now),
            Some(TrackMsg::Input) => self.feed(TrackEvent::Input, now),
            Some(TrackMsg::Foreground) => self.feed(TrackEvent::ForegroundChanged, now),
            Some(TrackMsg::Observed(window)) => self.feed(TrackEvent::Observed(window), now),
            Some(TrackMsg::Activated(at)) => {
                // A database that could not be opened gets another chance at every activation.
                self.ensure_db(now);
                self.configure(now);
                self.feed(TrackEvent::Activated, at);
            }
            Some(TrackMsg::Deactivated(at)) => self.feed(TrackEvent::Deactivated, at),
            Some(TrackMsg::Reload) => {
                let settings = self.shared.settings();
                let retention_changed =
                    settings.activity_retention_days != self.settings.activity_retention_days;
                self.settings = settings;
                if !self.settings.away_prompt {
                    self.shared.set_away(None);
                }
                self.ensure_db(now);
                if retention_changed && self.db.is_some() {
                    self.prune(now);
                }
                self.configure(now);
            }
            Some(TrackMsg::Tab {
                browser,
                title,
                host,
            }) => self.feed(
                TrackEvent::Tab {
                    browser,
                    title,
                    host,
                },
                now,
            ),
            Some(TrackMsg::NoTab { browser }) => self.feed(TrackEvent::NoTab { browser }, now),
            Some(TrackMsg::Browser { browser, connected }) => {
                self.feed(TrackEvent::Browser { browser, connected }, now)
            }
            Some(TrackMsg::Shutdown) => self.feed(TrackEvent::Shutdown, now),
        }
    }

    fn ensure_db(&mut self, now: i64) {
        if self.db.is_some() {
            return;
        }
        match (self.open)() {
            Ok(db) => {
                if self.open_failure_logged {
                    log("time database opened; tracking is available again");
                }
                self.open_failure_logged = false;
                self.db = Some(db);
                self.prune(now);
            }
            Err(e) => {
                if !self.open_failure_logged {
                    self.open_failure_logged = true;
                    log(&format!(
                        "time database could not be opened, activity is not tracked: {e}"
                    ));
                }
            }
        }
        self.shared.set_tracking_ready(self.db.is_some());
    }

    /// Give the tracker the configuration that follows from the settings and the current state.
    fn configure(&mut self, now: i64) {
        let cfg = TrackerConfig::from_settings(
            &self.settings,
            self.db.is_some(),
            self.shared.is_screenshots_paused(),
        );
        if cfg != *self.tracker.config() {
            self.feed(TrackEvent::Config(cfg), now);
        }
    }

    fn feed(&mut self, event: TrackEvent, now: i64) {
        // Input cannot change it, and comes too often to copy the policy each time.
        if event != TrackEvent::Input {
            let listed = !self.shared.site_policy().is_free();
            self.tracker.set_sites_listed(listed);
        }
        let mut events = VecDeque::from([event]);
        let mut commands = Vec::new();
        while let Some(event) = events.pop_front() {
            self.tracker.handle(event, now, &mut commands);
            for command in commands.drain(..) {
                match command {
                    Command::ReadForeground => {
                        events.push_back(TrackEvent::Observed((self.read)()));
                    }
                    Command::Open {
                        start_ts,
                        end_ts,
                        app,
                        app_name,
                        title,
                        site,
                        passive,
                    } => {
                        self.focus_open = true;
                        self.shared.send_focus(FocusMsg::Activity(Activity {
                            ts: start_ts,
                            app: app.clone(),
                            app_name: app_name.clone(),
                            title: title.clone(),
                            site: site.clone(),
                            passive,
                        }));
                        self.open_period(
                            NewSpan {
                                start_ts,
                                app,
                                app_name,
                                title,
                                site,
                                passive,
                            },
                            end_ts,
                        );
                    }
                    Command::ReadPresence => {
                        events.push_back(TrackEvent::Presence((self.presence)()));
                    }
                    Command::Uncovered(exe) => {
                        self.shared.send_focus(FocusMsg::Uncovered(exe));
                    }
                    Command::Away { from_ts, to_ts } => self.on_away(from_ts, to_ts),
                    Command::Touch { end_ts } => self.write_end(end_ts),
                    Command::Close { end_ts } => {
                        self.write_end(end_ts);
                        self.closed_at = end_ts;
                        self.current = None;
                        self.row = None;
                    }
                }
            }
        }
        // Nobody there, or tracking stopped: no period follows the one that was closed.
        if self.focus_open && !self.tracker.has_period() {
            self.focus_open = false;
            self.shared
                .send_focus(FocusMsg::ActivityEnded(self.closed_at));
        }
    }

    /// The user is back after `from_ts` to `to_ts`. If their timer has been running since before
    /// they left, remember the absence for them to keep or discard (R41). The time record is
    /// asked here and only here, so a countdown or a recorder without absences never reads it.
    fn on_away(&mut self, from_ts: i64, to_ts: i64) {
        self.shared.send_focus(FocusMsg::Back { from_ts, to_ts });
        if !self.settings.away_prompt {
            return;
        }
        self.ensure_db(to_ts);
        let Some(db) = &self.db else {
            return;
        };
        let running = match db.running() {
            Ok(running) => running,
            Err(e) => {
                self.report(format!("the running timer could not be read: {e}"));
                return;
            }
        };
        // Also the entries that ended during the absence: a session's may have.
        let entries = db.entries_between(from_ts, to_ts, &OwnerFilter::User);
        let entries = match entries {
            Ok(entries) => entries,
            Err(e) => {
                self.report(format!("the time entries could not be read: {e}"));
                return;
            }
        };
        // An unanswered absence whose entry has since stopped is no longer a question, unless
        // its session ended during that absence.
        if let Some(pending) = self.shared.away()
            && !running.iter().any(|e| e.id == pending.entry_id)
            && !matches!(
                db.entry(pending.entry_id),
                Ok(Some(e)) if session_ended_within(&e, pending.from_ts, pending.to_ts)
            )
        {
            self.shared.set_away(None);
        }
        if let Some(entry_id) = away_entry(&running, &entries, from_ts, to_ts) {
            self.shared.set_away(Some(Away {
                entry_id,
                from_ts,
                to_ts,
            }));
        }
    }

    fn open_period(&mut self, span: NewSpan, end_ts: i64) {
        let day = end_core::storage::day_of(span.start_ts);
        if self.pruned_day != Some(day) {
            self.prune(span.start_ts);
        }
        self.row = None;
        self.current = Some(span);
        if self.insert_current() {
            bump(&self.shared.counters.spans);
            self.write_end(end_ts);
        }
    }

    /// Insert the open period as a new row.
    fn insert_current(&mut self) -> bool {
        let (Some(db), Some(span)) = (&self.db, &self.current) else {
            return false;
        };
        match db.span_open(span) {
            Ok(id) => {
                self.row = Some(id);
                self.last_error = None;
                true
            }
            Err(e) => {
                self.row = None;
                self.report(format!("activity period could not be written: {e}"));
                false
            }
        }
    }

    fn write_end(&mut self, end_ts: i64) {
        let Some(start_ts) = self.current.as_ref().map(|s| s.start_ts) else {
            return;
        };
        if self.row.is_none() && !self.insert_current() {
            return;
        }
        if end_ts <= start_ts {
            return;
        }
        let (Some(db), Some(id)) = (&self.db, self.row) else {
            return;
        };
        match db.span_touch(id, end_ts) {
            Ok(()) => self.last_error = None,
            // The row is gone (retention, or the user deleted it): write the period again.
            Err(end_time::Error::NotFound) => {
                self.row = None;
                if self.insert_current()
                    && let (Some(db), Some(id)) = (&self.db, self.row)
                    && let Err(e) = db.span_touch(id, end_ts)
                {
                    self.report(format!("activity period could not be extended: {e}"));
                }
            }
            Err(e) => self.report(format!("activity period could not be extended: {e}")),
        }
    }

    /// Delete periods older than the retention setting. Runs when the database is opened and
    /// when a period opens on a new local day.
    fn prune(&mut self, now: i64) {
        self.pruned_day = Some(end_core::storage::day_of(now));
        let days = i64::from(self.settings.activity_retention_days);
        let Some(db) = &self.db else {
            return;
        };
        if days == 0 {
            return;
        }
        match db.prune_spans(now - days * DAY_MS) {
            Ok(0) => {}
            Ok(n) => log(&format!("activity retention removed {n} periods")),
            Err(e) => self.report(format!("activity retention failed: {e}")),
        }
    }

    /// Log a failure, but not the same one over and over.
    fn report(&mut self, message: String) {
        bump(&self.shared.counters.errors);
        if self.last_error.as_deref() != Some(message.as_str()) {
            log(&message);
            self.last_error = Some(message);
        }
    }
}

/// The entry an absence is asked about: the user's running one, or one of a session that ended
/// during the absence (R61). Either must have started before the user left.
fn away_entry(running: &[Entry], others: &[Entry], from_ts: i64, to_ts: i64) -> Option<i64> {
    running
        .iter()
        .find(|e| e.owner == end_time::USER && e.start_ts < from_ts)
        .or_else(|| {
            others
                .iter()
                .find(|e| session_ended_within(e, from_ts, to_ts))
        })
        .map(|e| e.id)
}

fn session_ended_within(e: &Entry, from_ts: i64, to_ts: i64) -> bool {
    e.owner == end_time::USER
        && e.session_id.is_some()
        && e.start_ts < from_ts
        && e.end_ts.is_some_and(|end| end > from_ts && end <= to_ts)
}

/// Body of the tracker thread. Returns after [`TrackMsg::Shutdown`], with the open period
/// closed.
pub fn run(rx: Receiver<TrackMsg>, shared: Arc<Shared>) {
    let mut reader = ForegroundReader::default();
    let mut tracking = Tracking::new(shared, move || reader.read(), TimeDb::open_default);
    tracking.presence = Box::new(|| crate::presence::read().there());
    tracking.start(end_core::now_ms());
    loop {
        let msg = match tracking.next_wake() {
            Some(at) => {
                let wait = Duration::from_millis((at - end_core::now_ms()).max(0) as u64);
                match rx.recv_timeout(wait) {
                    Ok(msg) => Some(msg),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => Some(TrackMsg::Shutdown),
                }
            }
            None => Some(rx.recv().unwrap_or(TrackMsg::Shutdown)),
        };
        let stop = matches!(msg, Some(TrackMsg::Shutdown));
        tracking.step(msg, end_core::now_ms());
        if stop {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::Receiver;

    use end_time::Span;

    use crate::shared::{Msg, testutil};

    const S: i64 = 1000;

    fn win(app: &str, title: &str) -> Foreground {
        Foreground {
            app: app.into(),
            app_name: "App".into(),
            title: title.into(),
        }
    }

    type Reader = Box<dyn FnMut() -> Foreground>;
    type Opener = Box<dyn FnMut() -> end_time::Result<TimeDb>>;

    struct Rig {
        dir: tempfile::TempDir,
        shared: Arc<Shared>,
        front: Rc<RefCell<Foreground>>,
        reads: Rc<Cell<u32>>,
        /// While set, opening the database fails.
        broken: Rc<Cell<bool>>,
        opens: Rc<Cell<u32>>,
        tracking: Tracking<Reader, Opener>,
        /// Now: a recent local noon, so `T0 + minutes` stays on one day.
        t0: i64,
        _rx: Receiver<Msg>,
        track_rx: Receiver<TrackMsg>,
    }

    impl Rig {
        fn new(settings: Settings) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let (shared, rx, track_rx) = testutil::shared(settings);
            let front = Rc::new(RefCell::new(win("editor.exe", "notes.txt")));
            let reads = Rc::new(Cell::new(0));
            let broken = Rc::new(Cell::new(false));
            let opens = Rc::new(Cell::new(0));
            let read: Reader = Box::new({
                let (front, reads) = (front.clone(), reads.clone());
                move || {
                    reads.set(reads.get() + 1);
                    front.borrow().clone()
                }
            });
            let open: Opener = Box::new({
                let (path, broken, opens) =
                    (dir.path().join("time.db"), broken.clone(), opens.clone());
                move || {
                    opens.set(opens.get() + 1);
                    if broken.get() {
                        Err(end_time::Error::Invalid(
                            "written by a newer version".into(),
                        ))
                    } else {
                        TimeDb::open(&path)
                    }
                }
            });
            let tracking = Tracking::new(shared.clone(), read, open);
            let today = end_core::storage::day_of(end_core::now_ms());
            let t0 = end_time::local_day_range(today).0 + 12 * 3600 * S;
            Self {
                dir,
                shared,
                front,
                reads,
                broken,
                opens,
                tracking,
                t0,
                _rx: rx,
                track_rx,
            }
        }

        fn started(settings: Settings) -> Self {
            let mut rig = Self::new(settings);
            rig.tracking.start(rig.t0);
            rig
        }

        fn step(&mut self, secs: i64, msg: TrackMsg) {
            self.tracking.step(Some(msg), self.t0 + secs * S);
        }

        /// What `Shared` sent to the tracker's channel, delivered at `secs`.
        fn deliver(&mut self, secs: i64) {
            while let Ok(msg) = self.track_rx.try_recv() {
                let msg = match msg {
                    TrackMsg::Activated(_) => TrackMsg::Activated(self.t0 + secs * S),
                    TrackMsg::Deactivated(_) => TrackMsg::Deactivated(self.t0 + secs * S),
                    other => other,
                };
                self.step(secs, msg);
            }
        }

        fn db(&self) -> TimeDb {
            TimeDb::open(&self.dir.path().join("time.db")).unwrap()
        }

        /// `(start, end, app, title)` in seconds after `t0`.
        fn rows(&self) -> Vec<(i64, i64, String, String)> {
            self.db()
                .spans_between(self.t0 - 400 * DAY_MS, self.t0 + DAY_MS)
                .unwrap()
                .into_iter()
                .map(|s: Span| {
                    (
                        (s.start_ts - self.t0) / S,
                        (s.end_ts - self.t0) / S,
                        s.app,
                        s.title,
                    )
                })
                .collect()
        }

        fn spans(&self) -> u64 {
            self.shared.counters.spans.load(Ordering::Relaxed)
        }
    }

    fn row(start: i64, end: i64, app: &str, title: &str) -> (i64, i64, String, String) {
        (start, end, app.into(), title.into())
    }

    #[test]
    fn tracker_thread_writes_periods_and_counts_them() {
        let mut rig = Rig::started(Settings::default());
        assert!(rig.shared.status().tracking);
        assert_eq!(rig.tracking.next_wake(), None, "nothing to wait for yet");
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        assert_eq!(rig.rows(), vec![row(0, 10, "editor.exe", "notes.txt")]);
        *rig.front.borrow_mut() = win("browser.exe", "News");
        rig.step(60, TrackMsg::Foreground);
        rig.step(61, TrackMsg::Observed(win("browser.exe", "News")));
        rig.step(90, TrackMsg::Input);
        rig.step(100, TrackMsg::Shutdown);
        assert_eq!(
            rig.rows(),
            vec![
                row(0, 60, "editor.exe", "notes.txt"),
                row(60, 100, "browser.exe", "News")
            ]
        );
        assert_eq!(rig.spans(), 2);
        assert_eq!(rig.reads.get(), 2, "first input and the window change");
        assert_eq!(rig.tracking.next_wake(), None);
    }

    #[test]
    fn tracker_thread_wakes_at_the_idle_deadline_and_ends_the_period_at_the_last_input() {
        let mut rig = Rig::started(Settings::default());
        rig.step(0, TrackMsg::Input);
        rig.step(20, TrackMsg::Input);
        let wake = rig.tracking.next_wake().unwrap();
        assert_eq!(wake, rig.t0 + 200 * S);
        rig.tracking.step(None, wake);
        assert_eq!(
            rig.tracking.next_wake(),
            None,
            "idle: the thread just blocks"
        );
        assert_eq!(rig.rows(), vec![row(0, 20, "editor.exe", "notes.txt")]);
    }

    #[test]
    fn tracker_thread_excluded_application_is_stored_without_name_or_title() {
        let settings = Settings {
            excluded_apps: vec!["keepass.exe".into()],
            ..Settings::default()
        };
        let mut rig = Rig::started(settings);
        *rig.front.borrow_mut() = win("keepass.exe", "secret.kdbx");
        rig.step(0, TrackMsg::Input);
        rig.step(30, TrackMsg::Input);
        rig.step(40, TrackMsg::Shutdown);
        let spans = rig.db().spans_between(rig.t0, rig.t0 + DAY_MS).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(
            (
                spans[0].app.as_str(),
                spans[0].app_name.as_str(),
                spans[0].title.as_str()
            ),
            (end_time::EXCLUDED_APP, end_time::EXCLUDED_NAME, "")
        );
    }

    #[test]
    fn tracker_thread_pause_and_resume_through_shared_close_and_reopen() {
        let mut rig = Rig::started(Settings::default());
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        rig.shared.set_tracking_paused(true);
        rig.deliver(30);
        rig.step(40, TrackMsg::Input);
        rig.step(45, TrackMsg::Foreground);
        assert_eq!(rig.rows(), vec![row(0, 30, "editor.exe", "notes.txt")]);
        assert_eq!(rig.tracking.next_wake(), None, "paused: no wake-up");

        rig.shared.set_tracking_paused(false);
        rig.deliver(50);
        rig.step(70, TrackMsg::Input);
        rig.step(80, TrackMsg::Shutdown);
        assert_eq!(rig.rows()[1], row(50, 80, "editor.exe", "notes.txt"));
    }

    #[test]
    fn tracker_thread_reads_for_itself_only_while_screenshots_are_paused() {
        let mut rig = Rig::started(Settings::default());
        rig.step(0, TrackMsg::Input);
        rig.step(5, TrackMsg::Input);
        assert_eq!(rig.reads.get(), 1);
        assert_eq!(rig.tracking.next_wake(), Some(rig.t0 + 185 * S));

        rig.shared.set_screenshots_paused(true);
        rig.deliver(6);
        rig.step(10, TrackMsg::Input);
        // A wake-up shortly after the input (click delay 400 ms), then a read.
        let wake = rig.tracking.next_wake().unwrap();
        assert_eq!(wake, rig.t0 + 10 * S + 400);
        *rig.front.borrow_mut() = win("editor.exe", "plan.md");
        rig.tracking.step(None, wake);
        assert_eq!(rig.reads.get(), 2);
        rig.step(20, TrackMsg::Shutdown);
        assert_eq!(
            rig.rows(),
            vec![
                row(0, 10, "editor.exe", "notes.txt"),
                row(10, 20, "editor.exe", "plan.md")
            ]
        );
    }

    #[test]
    fn tracker_thread_reload_applies_exclusions_and_the_setting() {
        let mut rig = Rig::started(Settings::default());
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        rig.shared.set_settings(Settings {
            excluded_apps: vec!["editor.exe".into()],
            ..Settings::default()
        });
        rig.deliver(20);
        rig.step(30, TrackMsg::Input);
        rig.shared.set_settings(Settings {
            track_activity: false,
            ..Settings::default()
        });
        rig.deliver(40);
        assert!(!rig.shared.status().tracking);
        rig.step(50, TrackMsg::Input);
        rig.step(60, TrackMsg::Shutdown);
        assert_eq!(
            rig.rows(),
            vec![
                row(0, 20, "editor.exe", "notes.txt"),
                row(20, 40, end_time::EXCLUDED_APP, "")
            ]
        );
    }

    #[test]
    fn tracker_thread_retries_a_database_that_could_not_be_opened() {
        let mut rig = Rig::new(Settings::default());
        rig.broken.set(true);
        rig.tracking.start(rig.t0);
        assert!(!rig.shared.status().tracking, "status tells the truth");
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        assert_eq!(
            rig.reads.get(),
            0,
            "nothing is looked at without a database"
        );
        assert_eq!(rig.tracking.next_wake(), None);
        assert_eq!(rig.opens.get(), 1, "input does not retry");

        // Retried on reload ...
        rig.step(20, TrackMsg::Reload);
        assert_eq!(rig.opens.get(), 2);
        // ... and on every activation.
        rig.broken.set(false);
        rig.step(29, TrackMsg::Deactivated(rig.t0 + 29 * S));
        rig.step(30, TrackMsg::Activated(rig.t0 + 30 * S));
        assert_eq!(rig.opens.get(), 3);
        assert!(rig.shared.status().tracking);
        rig.step(40, TrackMsg::Input);
        rig.step(50, TrackMsg::Shutdown);
        // The user was there (input at 10 s), so the period starts when tracking became possible.
        assert_eq!(rig.rows(), vec![row(30, 50, "editor.exe", "notes.txt")]);
        rig.step(60, TrackMsg::Reload);
        assert_eq!(rig.opens.get(), 3, "an open database is not opened again");
    }

    #[test]
    fn tracker_thread_prunes_old_periods_at_start_and_on_a_new_day() {
        let settings = Settings {
            activity_retention_days: 30,
            ..Settings::default()
        };
        let mut rig = Rig::new(settings);
        let old = |rig: &Rig, days: i64| {
            let db = rig.db();
            let start = rig.t0 - days * DAY_MS;
            let id = db
                .span_open(&NewSpan {
                    start_ts: start,
                    app: "old.exe".into(),
                    app_name: "Old".into(),
                    title: format!("{days} days ago"),
                    ..Default::default()
                })
                .unwrap();
            db.span_touch(id, start + 60 * S).unwrap();
        };
        old(&rig, 40);
        old(&rig, 10);
        rig.tracking.start(rig.t0);
        let titles = |rig: &Rig| -> Vec<String> { rig.rows().into_iter().map(|r| r.3).collect() };
        assert_eq!(titles(&rig), vec!["10 days ago"], "pruned at start");

        // Same day: a period opening does not prune again.
        old(&rig, 50);
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        assert_eq!(titles(&rig).len(), 3);

        // 25 days later the first period of the day prunes: both old rows are over 30 days old.
        let later = 25 * 86_400;
        rig.step(later, TrackMsg::Input);
        rig.step(later + 10, TrackMsg::Input);
        assert_eq!(
            rig.db()
                .spans_between(rig.t0 - 400 * DAY_MS, rig.t0 + 400 * DAY_MS)
                .unwrap()
                .into_iter()
                .map(|s| s.title)
                .collect::<Vec<_>>(),
            vec!["notes.txt", "notes.txt"]
        );
    }

    #[test]
    fn tracker_thread_without_retention_keeps_everything() {
        let mut rig = Rig::new(Settings::default());
        let db = rig.db();
        let id = db
            .span_open(&NewSpan {
                start_ts: rig.t0 - 3000 * DAY_MS,
                app: "old.exe".into(),
                app_name: "Old".into(),
                title: "ancient".into(),
                ..Default::default()
            })
            .unwrap();
        db.span_touch(id, rig.t0 - 3000 * DAY_MS + S).unwrap();
        rig.tracking.start(rig.t0);
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        let all = rig
            .db()
            .spans_between(rig.t0 - 4000 * DAY_MS, rig.t0 + DAY_MS)
            .unwrap();
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn tracker_thread_writes_the_period_again_when_its_row_is_gone() {
        let mut rig = Rig::started(Settings::default());
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        assert_eq!(rig.rows().len(), 1);
        // Someone removes the row under the recorder.
        assert_eq!(rig.db().prune_spans(rig.t0 + DAY_MS).unwrap(), 1);
        rig.step(50, TrackMsg::Input);
        rig.step(60, TrackMsg::Shutdown);
        assert_eq!(rig.rows(), vec![row(0, 60, "editor.exe", "notes.txt")]);
        assert_eq!(rig.spans(), 1, "one period, written twice");
    }

    /// Start the user's timer `before` seconds before `t0`.
    fn start_user_timer(rig: &Rig, before: i64) -> end_time::Entry {
        rig.db()
            .timer_start(
                &end_time::NewTimer {
                    start_ts: Some(rig.t0 - before * S),
                    owner: end_time::USER.into(),
                    created_by: end_time::USER.into(),
                    ..Default::default()
                },
                rig.t0,
            )
            .unwrap()
    }

    fn away(entry_id: i64, from: i64, to: i64, rig: &Rig) -> Away {
        Away {
            entry_id,
            from_ts: rig.t0 + from * S,
            to_ts: rig.t0 + to * S,
        }
    }

    #[test]
    fn tracker_thread_away_is_stored_when_the_users_timer_ran_since_before_the_gap() {
        let mut rig = Rig::started(Settings::default());
        let entry = start_user_timer(&rig, 600);
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        assert_eq!(rig.shared.away(), None, "present all the time");
        rig.step(900, TrackMsg::Input);
        assert_eq!(rig.shared.away(), Some(away(entry.id, 10, 900, &rig)));
        assert_eq!(rig.shared.status().away, rig.shared.away());
        // The answer clears it; the next input is ordinary.
        assert!(rig.shared.resolve_away(rig.t0 + 10 * S));
        rig.step(901, TrackMsg::Input);
        assert_eq!(rig.shared.away(), None);
    }

    #[test]
    fn tracker_thread_away_needs_the_users_own_timer_running_since_before_the_gap() {
        // No timer at all.
        let mut rig = Rig::started(Settings::default());
        rig.step(0, TrackMsg::Input);
        rig.step(900, TrackMsg::Input);
        assert_eq!(rig.shared.away(), None);

        // A timer that was started after the user left: nothing to discard.
        let mut rig = Rig::started(Settings::default());
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        rig.db()
            .timer_start(
                &end_time::NewTimer {
                    start_ts: Some(rig.t0 + 100 * S),
                    owner: end_time::USER.into(),
                    created_by: end_time::USER.into(),
                    ..Default::default()
                },
                rig.t0 + 100 * S,
            )
            .unwrap();
        rig.step(900, TrackMsg::Input);
        assert_eq!(rig.shared.away(), None);

        // An agent's timer is not the user's.
        let mut rig = Rig::started(Settings::default());
        rig.db()
            .timer_start(
                &end_time::NewTimer {
                    start_ts: Some(rig.t0 - 600 * S),
                    owner: "claude".into(),
                    created_by: "claude".into(),
                    ..Default::default()
                },
                rig.t0,
            )
            .unwrap();
        rig.step(0, TrackMsg::Input);
        rig.step(900, TrackMsg::Input);
        assert_eq!(rig.shared.away(), None);
    }

    #[test]
    fn tracker_thread_away_is_looked_for_with_tracking_turned_off_but_not_with_the_prompt_off() {
        let off = Settings {
            track_activity: false,
            ..Settings::default()
        };
        let mut rig = Rig::started(off);
        let entry = start_user_timer(&rig, 600);
        rig.step(0, TrackMsg::Input);
        rig.step(900, TrackMsg::Input);
        assert_eq!(rig.shared.away(), Some(away(entry.id, 0, 900, &rig)));
        assert!(rig.rows().is_empty(), "no period is recorded");

        let quiet = Settings {
            away_prompt: false,
            ..Settings::default()
        };
        let mut rig = Rig::started(quiet);
        start_user_timer(&rig, 600);
        rig.step(0, TrackMsg::Input);
        rig.step(900, TrackMsg::Input);
        assert_eq!(rig.shared.away(), None);
    }

    #[test]
    fn tracker_thread_away_replaces_an_unanswered_one_and_drops_one_whose_timer_stopped() {
        let mut rig = Rig::started(Settings::default());
        let entry = start_user_timer(&rig, 600);
        rig.step(0, TrackMsg::Input);
        rig.step(500, TrackMsg::Input);
        assert_eq!(rig.shared.away(), Some(away(entry.id, 0, 500, &rig)));
        rig.step(1000, TrackMsg::Input);
        assert_eq!(
            rig.shared.away(),
            Some(away(entry.id, 500, 1000, &rig)),
            "the latest absence replaces the unanswered one"
        );
        // The timer is stopped elsewhere; the next absence finds nothing running and the old
        // question goes.
        rig.db()
            .timer_stop(end_time::USER, rig.t0 + 1100 * S)
            .unwrap();
        rig.step(1500, TrackMsg::Input);
        assert_eq!(rig.shared.away(), None);
    }

    #[test]
    fn tracker_thread_away_is_forgotten_when_the_prompt_is_turned_off() {
        let mut rig = Rig::started(Settings::default());
        start_user_timer(&rig, 600);
        rig.step(0, TrackMsg::Input);
        rig.step(900, TrackMsg::Input);
        assert!(rig.shared.away().is_some());
        rig.shared.set_settings(Settings {
            away_prompt: false,
            ..Settings::default()
        });
        rig.deliver(901);
        assert_eq!(rig.shared.away(), None);
    }

    #[test]
    fn tracker_thread_away_asks_about_a_session_entry_that_ended_meanwhile() {
        let entry = |id, start_ts, end_ts, session_id| Entry {
            id,
            start_ts,
            end_ts,
            project_id: None,
            description: String::new(),
            owner: end_time::USER.into(),
            created_by: end_time::USER.into(),
            created_ts: 0,
            updated_ts: 0,
            tags: Vec::new(),
            session_id,
            todo_id: None,
        };
        let ended = entry(2, 0, Some(500), Some(1));
        assert_eq!(
            away_entry(&[], std::slice::from_ref(&ended), 100, 900),
            Some(2)
        );
        let running = entry(3, 0, None, None);
        assert_eq!(
            away_entry(&[running], std::slice::from_ref(&ended), 100, 900),
            Some(3)
        );
        // Ended at the last input (a pause), or no session's: nothing to ask.
        assert_eq!(away_entry(&[], &[ended], 500, 900), None);
        let plain = entry(4, 0, Some(500), None);
        assert_eq!(away_entry(&[], &[plain], 100, 900), None);
    }

    #[test]
    fn tracker_thread_marks_passive_periods_and_tells_the_focus_thread() {
        let mut rig = Rig::started(Settings::default());
        let (tx, focus) = std::sync::mpsc::channel();
        rig.shared.install_focus(tx);
        let there = Rc::new(Cell::new(true));
        rig.tracking.presence = Box::new({
            let there = there.clone();
            move || there.get()
        });
        rig.step(0, TrackMsg::Input);
        rig.step(10, TrackMsg::Input);
        let wake = rig.tracking.next_wake().unwrap();
        rig.tracking.step(None, wake);
        there.set(false);
        let wake = rig.tracking.next_wake().unwrap();
        rig.tracking.step(None, wake);
        assert_eq!(rig.tracking.next_wake(), None);
        rig.step(1000, TrackMsg::Input);
        let passive: Vec<bool> = rig
            .db()
            .spans_between(rig.t0, rig.t0 + DAY_MS)
            .unwrap()
            .iter()
            .map(|s| s.passive)
            .collect();
        assert_eq!(passive, vec![false, true]);

        let sent: Vec<String> = focus
            .try_iter()
            .map(|m| match m {
                FocusMsg::Activity(a) => format!("activity {} {}", (a.ts - rig.t0) / S, a.passive),
                FocusMsg::ActivityEnded(ts) => format!("ended {}", (ts - rig.t0) / S),
                FocusMsg::Back { from_ts, to_ts } => {
                    format!("back {} {}", (from_ts - rig.t0) / S, (to_ts - rig.t0) / S)
                }
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(
            sent,
            [
                "activity 0 false",
                "activity 10 true",
                "ended 190",
                "back 190 1000"
            ]
        );
    }
}
