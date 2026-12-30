//! State shared by the recorder's threads.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, RwLock};

use end_core::browser::SitePolicy;
use end_core::focus::FocusStatus;
use end_core::ipc::{Away, CaptureTarget, CountdownAction, CountdownView, Counters, Status};
use end_core::{Event, Settings};
use end_time::TimeDb;

use crate::capture::Foreground;
use crate::countdown::Host;
use crate::focus::FocusMsg;
use crate::ledger::Ledger;
use crate::log::log;
use crate::prompt::Ask;
use crate::watcher::WatchMsg;

/// Messages to the capture thread.
#[derive(Debug)]
pub enum Msg {
    Input(Event),
    /// Screenshots became active (start, resume, unlock, wake).
    Activated,
    /// Screenshots became inactive (pause, lock, sleep, display off).
    Deactivated,
    /// Settings changed.
    Reload,
    /// One screenshot now, also while screenshots are off.
    Capture(CaptureTarget),
    Shutdown,
}

/// Messages to the tracker thread. Input carries nothing: the tracker only needs to know that
/// the user is there.
#[derive(Debug)]
pub enum TrackMsg {
    /// The user did something (from the hook callbacks and the touchpad thread).
    Input,
    /// Another window came to the front (from the foreground hook).
    Foreground,
    /// The foreground window as the capture thread read it after its delay.
    Observed(Foreground),
    /// Tracking became active (start, resume, unlock, wake), with the time it happened.
    Activated(i64),
    /// Tracking became inactive (pause, lock, sleep, display off), with the time it happened.
    Deactivated(i64),
    /// Settings changed, or screenshots were paused or resumed.
    Reload,
    /// The extension of this browser (executable name) reports the tab in front, or that it has
    /// none.
    Tab {
        browser: String,
        title: String,
        host: String,
    },
    NoTab {
        browser: String,
    },
    /// The extension of this browser connected or went.
    Browser {
        browser: String,
        connected: bool,
    },
    Shutdown,
}

pub const SUSPEND_LOCKED: u32 = 1;
pub const SUSPEND_ASLEEP: u32 = 2;
pub const SUSPEND_DISPLAY_OFF: u32 = 4;

macro_rules! counters {
    ($($name:ident),* $(,)?) => {
        #[derive(Default)]
        pub struct AtomicCounters { $(pub $name: AtomicU64,)* }
        impl AtomicCounters {
            pub fn snapshot(&self) -> Counters {
                Counters { $($name: self.$name.load(Ordering::Relaxed),)* }
            }
        }
    };
}

counters!(
    captured,
    stored,
    duplicates,
    dropped,
    excluded,
    errors,
    clicks,
    drags,
    wheel,
    touchpad_scrolls,
    touchpad_reports,
    typing_keys,
    action_keys,
    shortcuts,
    window_changes,
    spans,
);

pub fn bump(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
struct Flags {
    screenshots_paused: bool,
    /// Screenshots were on when everything was paused, so Resume turns them on again.
    screenshots_return: bool,
    tracking_paused: bool,
    suspended: u32,
}

impl Flags {
    fn capturing(self) -> bool {
        !self.screenshots_paused && self.suspended == 0
    }

    fn tracking(self) -> bool {
        !self.tracking_paused && self.suspended == 0
    }
}

/// Something that wants to know when the recording state changes (the tray icon, the hooks).
pub type StateListener = Box<dyn Fn() + Send + Sync>;

pub struct Shared {
    flags: Mutex<Flags>,
    /// Screenshots run: not paused, not suspended.
    active: AtomicBool,
    /// Tracking may run: not paused, not suspended.
    tracking_active: AtomicBool,
    screenshots_paused: AtomicBool,
    tracking_paused: AtomicBool,
    suspended: AtomicU32,
    /// The `track_activity` setting, for readers that must not take the settings lock.
    track_setting: AtomicBool,
    /// The tracker wants to hear of input: `track_activity` or `away_prompt` is on.
    input_wanted: AtomicBool,
    /// The tracker thread has the time database open.
    tracking_ready: AtomicBool,
    /// Incremented at every activation of screenshots; one recording session per epoch.
    pub epoch: AtomicU64,
    /// When the current epoch started, Unix milliseconds.
    pub active_since: AtomicI64,
    pub counters: AtomicCounters,
    settings: RwLock<Settings>,
    /// Incremented whenever the settings change.
    pub settings_gen: AtomicU64,
    pub started_ts: i64,
    /// Events seen by the low-level hooks, for the liveness check.
    pub hook_events: AtomicU64,
    /// The picture stored last of each window, for the threads that queue and store.
    pub ledger: Ledger,
    /// Videos being recorded.
    pub videos: crate::video::Videos,
    watch_tx: Mutex<Option<Sender<WatchMsg>>>,
    /// Window of the main thread (tray), as an integer handle.
    pub main_hwnd: AtomicIsize,
    /// Thread id of the hook thread.
    pub hook_thread: AtomicU32,
    tx: Mutex<Sender<Msg>>,
    track_tx: Mutex<Sender<TrackMsg>>,
    listener: RwLock<Option<StateListener>>,
    /// The countdowns. Held only for pure work: no I/O, no Win32 call, no database under it.
    host: Mutex<Host>,
    /// Where the countdowns are saved; `None` (tests) saves nothing.
    countdown_file: Mutex<Option<PathBuf>>,
    /// Number of the newest snapshot written; an older one is skipped.
    countdown_saved: Mutex<u64>,
    away: Mutex<AwaySlot>,
    focus_tx: Mutex<Option<Sender<FocusMsg>>>,
    focus: Mutex<FocusStatus>,
    windows_wanted: AtomicBool,
    focus_input_wanted: AtomicBool,
    /// What the prompt window has not taken yet.
    asks: Mutex<Vec<Ask>>,
    site_policy: Mutex<SitePolicy>,
}

/// The pending time away and whether the tray has told the user about it.
#[derive(Default)]
struct AwaySlot {
    away: Option<Away>,
    /// `from_ts` of the absence the user was told about.
    announced: Option<i64>,
}

impl Shared {
    pub fn new(settings: Settings, tx: Sender<Msg>, track_tx: Sender<TrackMsg>) -> Self {
        Self {
            flags: Mutex::new(Flags {
                screenshots_paused: false,
                screenshots_return: false,
                tracking_paused: false,
                suspended: 0,
            }),
            active: AtomicBool::new(true),
            tracking_active: AtomicBool::new(true),
            screenshots_paused: AtomicBool::new(false),
            tracking_paused: AtomicBool::new(false),
            suspended: AtomicU32::new(0),
            track_setting: AtomicBool::new(settings.track_activity),
            input_wanted: AtomicBool::new(settings.track_activity || settings.away_prompt),
            tracking_ready: AtomicBool::new(false),
            epoch: AtomicU64::new(1),
            active_since: AtomicI64::new(end_core::now_ms()),
            counters: AtomicCounters::default(),
            settings: RwLock::new(settings),
            settings_gen: AtomicU64::new(1),
            started_ts: end_core::now_ms(),
            hook_events: AtomicU64::new(0),
            ledger: Ledger::default(),
            videos: Default::default(),
            watch_tx: Mutex::new(None),
            main_hwnd: AtomicIsize::new(0),
            hook_thread: AtomicU32::new(0),
            tx: Mutex::new(tx),
            track_tx: Mutex::new(track_tx),
            listener: RwLock::new(None),
            host: Mutex::new(Host::system()),
            countdown_file: Mutex::new(None),
            countdown_saved: Mutex::new(0),
            away: Mutex::new(AwaySlot::default()),
            focus_tx: Mutex::new(None),
            focus: Mutex::default(),
            windows_wanted: AtomicBool::new(false),
            focus_input_wanted: AtomicBool::new(false),
            asks: Mutex::default(),
            site_policy: Mutex::default(),
        }
    }

    // ----- focus --------------------------------------------------------------------------------

    /// Before the focus thread starts. Without it nothing is sent (tests of other parts).
    pub fn install_focus(&self, tx: Sender<FocusMsg>) {
        *self.focus_tx.lock().unwrap() = Some(tx);
    }

    /// False when there is no focus thread.
    pub fn send_focus(&self, msg: FocusMsg) -> bool {
        self.focus_tx
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|tx| tx.send(msg).is_ok())
    }

    /// A sender for the hook thread; avoids the mutex.
    pub fn focus_sender(&self) -> Option<Sender<FocusMsg>> {
        self.focus_tx.lock().unwrap().clone()
    }

    pub fn focus_status(&self) -> FocusStatus {
        self.focus.lock().unwrap().clone()
    }

    /// By the focus thread, whenever something it shows changed.
    pub fn set_focus_status(&self, status: FocusStatus) {
        let changed = {
            let mut slot = self.focus.lock().unwrap();
            let changed = *slot != status;
            *slot = status;
            changed
        };
        if changed {
            self.notify();
        }
    }

    /// The hooks send `FocusMsg::Window` only then.
    pub fn windows_wanted(&self) -> bool {
        self.windows_wanted.load(Ordering::Relaxed)
    }

    pub fn set_windows_wanted(&self, on: bool) {
        self.windows_wanted.store(on, Ordering::Relaxed);
    }

    /// The hooks send `FocusMsg::Input` only then.
    pub fn focus_input_wanted(&self) -> bool {
        self.focus_input_wanted.load(Ordering::Relaxed)
    }

    pub fn set_focus_input_wanted(&self, on: bool) {
        self.focus_input_wanted.store(on, Ordering::Relaxed);
    }

    /// Ask the prompt window for something; the main thread takes it at the next refresh.
    pub fn prompt(&self, ask: Ask) {
        self.asks.lock().unwrap().push(ask);
        self.notify();
    }

    pub fn take_asks(&self) -> Vec<Ask> {
        std::mem::take(&mut *self.asks.lock().unwrap())
    }

    pub fn site_policy(&self) -> SitePolicy {
        self.site_policy.lock().unwrap().clone()
    }

    /// By the focus thread: another policy goes to every connected browser.
    pub fn set_site_policy(&self, policy: SitePolicy) {
        {
            let mut slot = self.site_policy.lock().unwrap();
            if *slot == policy {
                return;
            }
            *slot = policy;
        }
        crate::browser::push_policy(self);
    }

    /// Before the watcher thread starts.
    pub fn install_watcher(&self, tx: Sender<WatchMsg>) {
        *self.watch_tx.lock().unwrap() = Some(tx);
    }

    pub fn send_watch(&self, msg: WatchMsg) {
        if let Some(tx) = self.watch_tx.lock().unwrap().as_ref() {
            let _ = tx.send(msg);
        }
    }

    pub fn send(&self, msg: Msg) {
        let _ = self.tx.lock().unwrap().send(msg);
    }

    pub fn send_track(&self, msg: TrackMsg) {
        let _ = self.track_tx.lock().unwrap().send(msg);
    }

    /// Input from a thread other than the hook thread (the touchpad): to the capture thread
    /// and, as presence, to the tracker.
    pub fn send_input(&self, event: Event) {
        self.send(Msg::Input(event));
        if self.input_wanted() {
            self.send_track(TrackMsg::Input);
        }
        if self.focus_input_wanted() {
            self.send_focus(FocusMsg::Input);
        }
    }

    /// A sender for threads that send often (hooks); avoids the mutex.
    pub fn sender(&self) -> Sender<Msg> {
        self.tx.lock().unwrap().clone()
    }

    /// The same for the tracker's channel.
    pub fn track_sender(&self) -> Sender<TrackMsg> {
        self.track_tx.lock().unwrap().clone()
    }

    /// The capture thread read the foreground window after its delay: let the tracker know.
    pub fn observe(&self, window: &Foreground) {
        if self.track_setting() && self.tracking_active() {
            self.send_track(TrackMsg::Observed(window.clone()));
        }
    }

    pub fn set_listener(&self, listener: StateListener) {
        *self.listener.write().unwrap() = Some(listener);
    }

    /// Screenshots run: not paused and not suspended.
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    /// Time tracking is not paused and not suspended. Says nothing about the setting or the
    /// database; see [`Shared::is_tracking`].
    pub fn tracking_active(&self) -> bool {
        self.tracking_active.load(Ordering::Relaxed)
    }

    /// The `track_activity` setting.
    pub fn track_setting(&self) -> bool {
        self.track_setting.load(Ordering::Relaxed)
    }

    /// The tracker wants to hear of input: periods are recorded (`track_activity`) or time
    /// away is looked for (`away_prompt`). Hooks send input to it only then.
    pub fn input_wanted(&self) -> bool {
        self.input_wanted.load(Ordering::Relaxed)
    }

    /// A period can be recorded right now: the setting is on, tracking is neither paused nor
    /// suspended, and the time database is open.
    pub fn is_tracking(&self) -> bool {
        self.track_setting()
            && self.tracking_active()
            && self.tracking_ready.load(Ordering::Relaxed)
    }

    /// Anything is being recorded, or would be with the user there: the tray shows "recording".
    pub fn is_recording(&self) -> bool {
        self.is_active() || (self.track_setting() && self.tracking_active())
    }

    /// Set by the tracker thread: whether it has the time database open.
    pub fn set_tracking_ready(&self, ready: bool) {
        if self.tracking_ready.swap(ready, Ordering::Relaxed) != ready {
            self.notify();
        }
    }

    /// Screenshots and time tracking are both paused by the user.
    pub fn is_paused(&self) -> bool {
        self.is_screenshots_paused() && self.is_tracking_paused()
    }

    pub fn is_screenshots_paused(&self) -> bool {
        self.screenshots_paused.load(Ordering::Relaxed)
    }

    pub fn is_tracking_paused(&self) -> bool {
        self.tracking_paused.load(Ordering::Relaxed)
    }

    pub fn suspended(&self) -> u32 {
        self.suspended.load(Ordering::Relaxed)
    }

    /// Pause everything, or resume time tracking. Resuming brings screenshots back only when
    /// this pause stopped them: screenshots that were off stay off.
    pub fn set_paused(&self, paused: bool) {
        self.change(|f| {
            if paused {
                f.screenshots_return |= !f.screenshots_paused;
                f.screenshots_paused = true;
            } else if std::mem::take(&mut f.screenshots_return) {
                f.screenshots_paused = false;
            }
            f.tracking_paused = paused;
        });
    }

    pub fn set_screenshots_paused(&self, paused: bool) {
        self.change(|f| {
            f.screenshots_paused = paused;
            f.screenshots_return = false;
        });
    }

    pub fn set_tracking_paused(&self, paused: bool) {
        self.change(|f| {
            f.tracking_paused = paused;
            f.screenshots_return = false;
        });
    }

    pub fn set_suspended(&self, reason: u32, on: bool) {
        self.change(|f| {
            if on {
                f.suspended |= reason
            } else {
                f.suspended &= !reason
            }
        });
    }

    fn change(&self, apply: impl FnOnce(&mut Flags)) {
        {
            let mut flags = self.flags.lock().unwrap();
            let before = *flags;
            apply(&mut flags);
            let after = *flags;
            self.screenshots_paused
                .store(after.screenshots_paused, Ordering::Relaxed);
            self.tracking_paused
                .store(after.tracking_paused, Ordering::Relaxed);
            self.suspended.store(after.suspended, Ordering::Relaxed);
            self.active.store(after.capturing(), Ordering::Relaxed);
            self.tracking_active
                .store(after.tracking(), Ordering::Relaxed);
            let now = end_core::now_ms();
            if after.capturing() != before.capturing() {
                if after.capturing() {
                    self.epoch.fetch_add(1, Ordering::Relaxed);
                    self.active_since.store(now, Ordering::Relaxed);
                    self.send(Msg::Activated);
                } else {
                    self.send(Msg::Deactivated);
                }
                self.send_watch(WatchMsg::Wake);
            }
            if after.screenshots_paused != before.screenshots_paused {
                // With screenshots paused nobody forwards window readings: the tracker takes
                // its own.
                self.send_track(TrackMsg::Reload);
            }
            if after.tracking() != before.tracking() {
                self.send_track(if after.tracking() {
                    TrackMsg::Activated(now)
                } else {
                    TrackMsg::Deactivated(now)
                });
            }
            if (after.suspended != 0) != (before.suspended != 0) {
                self.send_focus(if after.suspended != 0 {
                    FocusMsg::Suspended(now)
                } else {
                    FocusMsg::Resumed(now)
                });
            }
        }
        self.notify();
    }

    /// Tell the listener (the tray) that something it shows has changed.
    pub fn notify(&self) {
        if let Some(listener) = self.listener.read().unwrap().as_ref() {
            listener();
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    pub fn set_settings(&self, settings: Settings) {
        self.track_setting
            .store(settings.track_activity, Ordering::Relaxed);
        self.input_wanted.store(
            settings.track_activity || settings.away_prompt,
            Ordering::Relaxed,
        );
        self.videos.stop(|r| settings.is_excluded(&r.app));
        *self.settings.write().unwrap() = settings;
        self.settings_gen.fetch_add(1, Ordering::Relaxed);
        self.send(Msg::Reload);
        self.send_watch(WatchMsg::Wake);
        self.send_track(TrackMsg::Reload);
        self.send_focus(FocusMsg::Reload);
        self.notify();
    }

    pub fn status(&self) -> Status {
        Status {
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            paused: self.is_paused(),
            screenshots_paused: self.is_screenshots_paused(),
            tracking_paused: self.is_tracking_paused(),
            tracking: self.is_tracking(),
            suspended: self.suspended() != 0,
            started_ts: self.started_ts,
            archive_dir: self
                .settings()
                .archive_path()
                .to_string_lossy()
                .into_owned(),
            counters: self.counters.snapshot(),
            now_ts: end_core::now_ms(),
            countdowns: self.host().views(),
            away: self.away(),
            focus: crate::focus::at(self.focus_status(), end_core::now_ms()),
        }
    }

    // ----- countdowns -------------------------------------------------------------------------

    /// The countdown host. Keep the guard short and never call anything that can block while
    /// holding it (a Win32 call, a file, the database): take what is needed, drop it, then act.
    pub fn host(&self) -> MutexGuard<'_, Host> {
        // A panic under the lock leaves plain data behind; carry on with it.
        self.host.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Replace the host (start-up, before the pipe thread runs) and name the state file.
    pub fn install_countdowns(&self, host: Host, file: PathBuf) {
        *self.host() = host;
        *self.countdown_file.lock().unwrap() = Some(file);
    }

    /// Write the countdown state file, if one is set. Call without holding the host lock. A
    /// snapshot older than one already written is skipped, so two threads saving at once never
    /// leave the older state behind.
    pub fn save_countdowns(&self) {
        let Some(path) = self.countdown_file.lock().unwrap().clone() else {
            return;
        };
        let (number, state) = self.host().snapshot();
        let mut saved = self.countdown_saved.lock().unwrap();
        if number <= *saved {
            return;
        }
        match crate::countdown::write_state(&path, &state) {
            Ok(()) => *saved = number,
            Err(e) => {
                bump(&self.counters.errors);
                log(&format!("countdowns could not be saved: {e}"));
            }
        }
    }

    /// Record a countdown the tray added (a preset started for the first time) in the history.
    /// One that cannot be recorded is removed again. Call without holding the host lock, with a
    /// time record that records as the tray.
    pub fn record_added_countdown(
        &self,
        added: &CountdownView,
        open_time: impl FnOnce() -> Result<TimeDb, String>,
    ) -> Result<(), String> {
        let recorded = open_time().and_then(|db| {
            db.countdown_record(added.id, None, Some(added))
                .map_err(|e| e.to_string())
        });
        if let Err(message) = recorded {
            let removed = self.host().apply(&CountdownAction::Remove { id: added.id });
            if let Err(e) = removed {
                log(&e);
            }
            self.save_countdowns();
            return Err(format!("The countdown was not added: {message}"));
        }
        Ok(())
    }

    // ----- time away --------------------------------------------------------------------------

    /// The absence waiting for the user's answer.
    pub fn away(&self) -> Option<Away> {
        self.away.lock().unwrap().away
    }

    /// Store the latest absence (it replaces an unanswered one), or forget it with `None`.
    pub fn set_away(&self, away: Option<Away>) {
        let changed = {
            let mut slot = self.away.lock().unwrap();
            let changed = slot.away != away;
            slot.away = away;
            changed
        };
        if changed {
            self.notify();
        }
    }

    /// Answer the pending absence: forgotten when `from_ts` is still the pending one. Returns
    /// whether it matched; an answer to an absence that was replaced changes nothing.
    pub fn resolve_away(&self, from_ts: i64) -> bool {
        let matched = {
            let mut slot = self.away.lock().unwrap();
            let matched = slot.away.is_some_and(|a| a.from_ts == from_ts);
            if matched {
                slot.away = None;
            }
            matched
        };
        if matched {
            self.notify();
        }
        matched
    }

    /// The pending absence, once, if the user has not been told about it yet.
    pub fn take_away_notice(&self) -> Option<Away> {
        let mut slot = self.away.lock().unwrap();
        let away = slot.away?;
        if slot.announced == Some(away.from_ts) {
            return None;
        }
        slot.announced = Some(away.from_ts);
        Some(away)
    }
}

#[cfg(test)]
pub mod testutil {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};

    /// A `Shared` with both channels' receiving ends.
    pub fn shared(settings: Settings) -> (Arc<Shared>, Receiver<Msg>, Receiver<TrackMsg>) {
        let (tx, rx) = channel();
        let (track_tx, track_rx) = channel();
        (Arc::new(Shared::new(settings, tx, track_tx)), rx, track_rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_countdown_a_preset_that_adds_one_is_recorded_as_the_trays() {
        use end_core::countdown::timer::TimerCommand;
        use end_time::history::{Journal, Origin};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("time.db");
        let (s, _rx, _track) = testutil::shared(Settings::default());
        let added = s.host().quick_start("Tea", 180_000).expect("a new one");
        s.record_added_countdown(&added, || crate::timer::open_at(&path))
            .unwrap();
        let journal = Journal::open(&dir.path().join("history.db")).unwrap();
        let rows = journal.list(Default::default()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].origin, Origin::User);
        assert_eq!(rows[0].label, "Tray: Added the countdown Tea");
        assert_eq!(
            (rows[0].target.kind.as_str(), rows[0].target.id.clone()),
            ("countdown", added.id.to_string())
        );
        let (before, after) = journal.texts(rows[0].id).unwrap();
        assert_eq!(before, None);
        assert_eq!(
            after.unwrap(),
            r#"{"duration_ms":180000,"name":"Tea","overtime":false,"repeat":false}"#
        );

        // Stopping it and starting the preset again adds nothing; neither does a command.
        for command in [TimerCommand::Pause, TimerCommand::Stop] {
            s.host()
                .apply(&CountdownAction::Command {
                    id: added.id,
                    command,
                })
                .unwrap();
        }
        assert!(s.host().quick_start("Tea", 180_000).is_none());
        assert_eq!(journal.list(Default::default()).unwrap().len(), 1);

        // Without a history the new countdown is not kept.
        let second = s.host().quick_start("Eggs", 420_000).expect("a new one");
        let refused = s
            .record_added_countdown(&second, || Err("no time record".into()))
            .unwrap_err();
        assert!(refused.contains("no time record"), "{refused}");
        assert!(s.host().views().iter().all(|c| c.id != second.id));
    }

    #[test]
    fn pause_and_suspension_combine_into_one_active_state() {
        let (s, rx, _track) = testutil::shared(Settings::default());
        assert!(s.is_active());
        s.set_paused(true);
        assert!(!s.is_active());
        assert!(matches!(rx.try_recv(), Ok(Msg::Deactivated)));
        s.set_suspended(SUSPEND_LOCKED, true);
        assert!(
            rx.try_recv().is_err(),
            "already inactive: no second message"
        );
        s.set_paused(false);
        assert!(!s.is_active(), "still locked");
        assert!(rx.try_recv().is_err());
        let epoch = s.epoch.load(Ordering::Relaxed);
        s.set_suspended(SUSPEND_LOCKED, false);
        assert!(s.is_active());
        assert!(matches!(rx.try_recv(), Ok(Msg::Activated)));
        assert_eq!(s.epoch.load(Ordering::Relaxed), epoch + 1);
        let st = s.status();
        assert!(!st.paused && !st.suspended);
    }

    #[test]
    fn pausing_screenshots_alone_keeps_tracking_and_tells_the_tracker_to_read_for_itself() {
        let (s, rx, track) = testutil::shared(Settings::default());
        let epoch = s.epoch.load(Ordering::Relaxed);
        s.set_screenshots_paused(true);
        assert!(!s.is_active() && s.tracking_active());
        assert!(s.is_screenshots_paused() && !s.is_tracking_paused() && !s.is_paused());
        assert!(s.is_recording(), "time is still tracked");
        assert!(matches!(rx.try_recv(), Ok(Msg::Deactivated)));
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Reload)));
        assert!(track.try_recv().is_err(), "the tracker is not deactivated");
        let st = s.status();
        assert!(st.screenshots_paused && !st.tracking_paused && !st.paused);

        s.set_screenshots_paused(false);
        assert!(s.is_active());
        assert!(matches!(rx.try_recv(), Ok(Msg::Activated)));
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Reload)));
        assert_eq!(s.epoch.load(Ordering::Relaxed), epoch + 1);
    }

    #[test]
    fn pausing_tracking_alone_keeps_screenshots() {
        let (s, rx, track) = testutil::shared(Settings::default());
        let epoch = s.epoch.load(Ordering::Relaxed);
        s.set_tracking_paused(true);
        assert!(s.is_active() && !s.tracking_active());
        assert!(!s.is_screenshots_paused() && s.is_tracking_paused() && !s.is_paused());
        assert!(rx.try_recv().is_err(), "capture is not told anything");
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Deactivated(_))));
        assert_eq!(s.epoch.load(Ordering::Relaxed), epoch, "same session");
        let st = s.status();
        assert!(!st.screenshots_paused && st.tracking_paused && !st.paused && !st.tracking);

        // Turning the other one off too makes it "paused"; Resume leaves screenshots off.
        s.set_screenshots_paused(true);
        assert!(s.is_paused() && s.status().paused && !s.is_recording());
        s.set_paused(false);
        assert!(!s.is_active() && s.tracking_active() && !s.status().paused);
        let sent: Vec<TrackMsg> = track.try_iter().collect();
        assert!(matches!(sent.last(), Some(TrackMsg::Activated(_))));
    }

    #[test]
    fn resume_brings_screenshots_back_only_when_the_pause_stopped_them() {
        let (s, _rx, _track) = testutil::shared(Settings::default());
        // On, paused (twice), resumed: on again.
        s.set_paused(true);
        s.set_paused(true);
        s.set_paused(false);
        assert!(s.is_active() && s.tracking_active());

        // Off, paused, resumed: still off. Unlocking does not turn them on either.
        s.set_screenshots_paused(true);
        s.set_paused(true);
        s.set_paused(false);
        s.set_suspended(SUSPEND_LOCKED, true);
        s.set_suspended(SUSPEND_LOCKED, false);
        assert!(!s.is_active() && s.tracking_active());

        // Turned off during the pause: Resume respects that.
        s.set_screenshots_paused(false);
        s.set_paused(true);
        s.set_screenshots_paused(true);
        s.set_paused(false);
        assert!(!s.is_active() && s.tracking_active());

        // Tracking resumed on its own ends the pause: a later Resume turns nothing on.
        s.set_screenshots_paused(false);
        s.set_paused(true);
        s.set_tracking_paused(false);
        s.set_paused(false);
        assert!(!s.is_active() && s.tracking_active());
    }

    #[test]
    fn suspension_stops_both_and_ends_with_the_last_reason() {
        let (s, rx, track) = testutil::shared(Settings::default());
        s.set_suspended(SUSPEND_LOCKED, true);
        assert!(!s.is_active() && !s.tracking_active() && !s.is_recording());
        assert!(matches!(rx.try_recv(), Ok(Msg::Deactivated)));
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Deactivated(_))));
        s.set_suspended(SUSPEND_DISPLAY_OFF, true);
        s.set_suspended(SUSPEND_LOCKED, false);
        assert!(!s.tracking_active(), "the display is still off");
        assert!(track.try_recv().is_err());
        s.set_suspended(SUSPEND_DISPLAY_OFF, false);
        assert!(matches!(rx.try_recv(), Ok(Msg::Activated)));
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Activated(_))));
        assert!(!s.status().suspended);
    }

    #[test]
    fn status_reports_tracking_only_when_a_period_can_be_recorded() {
        let (s, _rx, _track) = testutil::shared(Settings::default());
        assert!(!s.status().tracking, "the database is not open yet");
        s.set_tracking_ready(true);
        assert!(s.status().tracking);
        s.set_tracking_paused(true);
        assert!(!s.status().tracking, "paused");
        s.set_tracking_paused(false);
        s.set_suspended(SUSPEND_ASLEEP, true);
        assert!(!s.status().tracking, "suspended");
        s.set_suspended(SUSPEND_ASLEEP, false);
        assert!(s.status().tracking);
        s.set_settings(Settings {
            track_activity: false,
            ..Settings::default()
        });
        assert!(!s.status().tracking, "turned off in the settings");
        assert!(s.is_recording(), "screenshots go on");
        s.set_settings(Settings::default());
        s.set_tracking_ready(false);
        assert!(!s.status().tracking, "the database could not be opened");
    }

    #[test]
    fn input_and_observations_reach_the_tracker_only_while_it_can_use_them() {
        let (s, rx, track) = testutil::shared(Settings::default());
        let window = Foreground {
            app: "editor.exe".into(),
            app_name: "Editor".into(),
            title: "notes.txt".into(),
        };
        s.send_input(Event::Scroll);
        s.observe(&window);
        assert!(matches!(rx.try_recv(), Ok(Msg::Input(Event::Scroll))));
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Input)));
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Observed(w)) if w == window));

        // Paused: presence is still wanted (a resume asks whether the user is there), window
        // readings are not.
        s.set_tracking_paused(true);
        let _ = track.try_iter().count();
        s.send_input(Event::Scroll);
        s.observe(&window);
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Input)));
        assert!(track.try_recv().is_err());

        // Tracking turned off but the away prompt on: presence still goes to the tracker (it
        // looks for time away), window readings do not.
        s.set_tracking_paused(false);
        s.set_settings(Settings {
            track_activity: false,
            ..Settings::default()
        });
        let _ = track.try_iter().count();
        s.send_input(Event::Scroll);
        s.observe(&window);
        assert!(matches!(track.try_recv(), Ok(TrackMsg::Input)));
        assert!(track.try_recv().is_err());

        // Both turned off: nothing at all.
        s.set_settings(Settings {
            track_activity: false,
            away_prompt: false,
            ..Settings::default()
        });
        let _ = track.try_iter().count();
        s.send_input(Event::Scroll);
        s.observe(&window);
        assert!(track.try_recv().is_err());
        assert!(!s.input_wanted());
    }

    #[test]
    fn away_is_replaced_by_a_newer_absence_and_cleared_only_by_a_matching_answer() {
        let (s, _rx, _track) = testutil::shared(Settings::default());
        let away = |from_ts| Away {
            entry_id: 7,
            from_ts,
            to_ts: from_ts + 600_000,
        };
        assert_eq!(s.status().away, None);
        s.set_away(Some(away(1_000)));
        s.set_away(Some(away(5_000)));
        assert_eq!(s.status().away, Some(away(5_000)));
        assert!(!s.resolve_away(1_000), "an answer to a replaced absence");
        assert_eq!(s.away(), Some(away(5_000)));
        assert!(s.resolve_away(5_000));
        assert_eq!(s.away(), None);
        assert!(!s.resolve_away(5_000), "answered twice");
    }

    #[test]
    fn away_is_announced_once_per_absence() {
        let (s, _rx, _track) = testutil::shared(Settings::default());
        assert_eq!(s.take_away_notice(), None);
        let away = Away {
            entry_id: 1,
            from_ts: 10,
            to_ts: 20,
        };
        s.set_away(Some(away));
        assert_eq!(s.take_away_notice(), Some(away));
        assert_eq!(s.take_away_notice(), None);
        let later = Away {
            from_ts: 30,
            ..away
        };
        s.set_away(Some(later));
        assert_eq!(s.take_away_notice(), Some(later));
    }
}
