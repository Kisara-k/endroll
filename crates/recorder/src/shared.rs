//! State shared by the recorder's threads.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, RwLock};

use end_core::ipc::{Counters, Status};
use end_core::{Event, Settings};

use crate::capture::Foreground;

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
    /// Set by the store thread when a frame could not be stored, so the capture thread
    /// forgets its duplicate hash.
    pub forget_hash: AtomicBool,
    /// Window of the main thread (tray), as an integer handle.
    pub main_hwnd: AtomicIsize,
    /// Thread id of the hook thread.
    pub hook_thread: AtomicU32,
    tx: Mutex<Sender<Msg>>,
    track_tx: Mutex<Sender<TrackMsg>>,
    listener: RwLock<Option<StateListener>>,
}

impl Shared {
    pub fn new(settings: Settings, tx: Sender<Msg>, track_tx: Sender<TrackMsg>) -> Self {
        Self {
            flags: Mutex::new(Flags {
                screenshots_paused: false,
                tracking_paused: false,
                suspended: 0,
            }),
            active: AtomicBool::new(true),
            tracking_active: AtomicBool::new(true),
            screenshots_paused: AtomicBool::new(false),
            tracking_paused: AtomicBool::new(false),
            suspended: AtomicU32::new(0),
            track_setting: AtomicBool::new(settings.track_activity),
            tracking_ready: AtomicBool::new(false),
            epoch: AtomicU64::new(1),
            active_since: AtomicI64::new(end_core::now_ms()),
            counters: AtomicCounters::default(),
            settings: RwLock::new(settings),
            settings_gen: AtomicU64::new(1),
            started_ts: end_core::now_ms(),
            hook_events: AtomicU64::new(0),
            forget_hash: AtomicBool::new(false),
            main_hwnd: AtomicIsize::new(0),
            hook_thread: AtomicU32::new(0),
            tx: Mutex::new(tx),
            track_tx: Mutex::new(track_tx),
            listener: RwLock::new(None),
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
        if self.track_setting() {
            self.send_track(TrackMsg::Input);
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

    /// Pause or resume screenshots and time tracking together.
    pub fn set_paused(&self, paused: bool) {
        self.change(|f| {
            f.screenshots_paused = paused;
            f.tracking_paused = paused;
        });
    }

    pub fn set_screenshots_paused(&self, paused: bool) {
        self.change(|f| f.screenshots_paused = paused);
    }

    pub fn set_tracking_paused(&self, paused: bool) {
        self.change(|f| f.tracking_paused = paused);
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
        }
        self.notify();
    }

    fn notify(&self) {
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
        *self.settings.write().unwrap() = settings;
        self.settings_gen.fetch_add(1, Ordering::Relaxed);
        self.send(Msg::Reload);
        self.send_track(TrackMsg::Reload);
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
            countdowns: Vec::new(),
            away: None,
        }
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

        // Pausing the other one too makes it "paused"; Resume undoes both.
        s.set_screenshots_paused(true);
        assert!(s.is_paused() && s.status().paused && !s.is_recording());
        s.set_paused(false);
        assert!(s.is_active() && s.tracking_active() && !s.status().paused);
        let sent: Vec<TrackMsg> = track.try_iter().collect();
        assert!(matches!(sent.last(), Some(TrackMsg::Activated(_))));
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

        // Turned off: nothing at all.
        s.set_tracking_paused(false);
        s.set_settings(Settings {
            track_activity: false,
            ..Settings::default()
        });
        let _ = track.try_iter().count();
        s.send_input(Event::Scroll);
        s.observe(&window);
        assert!(track.try_recv().is_err());
    }
}
