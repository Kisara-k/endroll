//! State shared by the recorder's threads.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, RwLock};

use ch_core::ipc::{Counters, Status};
use ch_core::{Event, Settings};

/// Messages to the capture thread.
#[derive(Debug)]
pub enum Msg {
    Input(Event),
    /// Recording became active (start, resume, unlock, wake).
    Activated,
    /// Recording became inactive (pause, lock, sleep, display off).
    Deactivated,
    /// Settings changed.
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

struct Flags {
    paused: bool,
    suspended: u32,
}

/// Something that wants to know when the recording state changes (the tray icon, the hooks).
pub type StateListener = Box<dyn Fn() + Send + Sync>;

pub struct Shared {
    flags: Mutex<Flags>,
    active: AtomicBool,
    paused: AtomicBool,
    suspended: AtomicU32,
    /// Incremented at every activation; one recording session per epoch.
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
    listener: RwLock<Option<StateListener>>,
}

impl Shared {
    pub fn new(settings: Settings, tx: Sender<Msg>) -> Self {
        Self {
            flags: Mutex::new(Flags {
                paused: false,
                suspended: 0,
            }),
            active: AtomicBool::new(true),
            paused: AtomicBool::new(false),
            suspended: AtomicU32::new(0),
            epoch: AtomicU64::new(1),
            active_since: AtomicI64::new(ch_core::now_ms()),
            counters: AtomicCounters::default(),
            settings: RwLock::new(settings),
            settings_gen: AtomicU64::new(1),
            started_ts: ch_core::now_ms(),
            hook_events: AtomicU64::new(0),
            forget_hash: AtomicBool::new(false),
            main_hwnd: AtomicIsize::new(0),
            hook_thread: AtomicU32::new(0),
            tx: Mutex::new(tx),
            listener: RwLock::new(None),
        }
    }

    pub fn send(&self, msg: Msg) {
        let _ = self.tx.lock().unwrap().send(msg);
    }

    /// A sender for threads that send often (hooks); avoids the mutex.
    pub fn sender(&self) -> Sender<Msg> {
        self.tx.lock().unwrap().clone()
    }

    pub fn set_listener(&self, listener: StateListener) {
        *self.listener.write().unwrap() = Some(listener);
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn suspended(&self) -> u32 {
        self.suspended.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, paused: bool) {
        self.change(|f| f.paused = paused);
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
            let was_active = !flags.paused && flags.suspended == 0;
            apply(&mut flags);
            let active = !flags.paused && flags.suspended == 0;
            self.paused.store(flags.paused, Ordering::Relaxed);
            self.suspended.store(flags.suspended, Ordering::Relaxed);
            self.active.store(active, Ordering::Relaxed);
            if active != was_active {
                if active {
                    self.epoch.fetch_add(1, Ordering::Relaxed);
                    self.active_since
                        .store(ch_core::now_ms(), Ordering::Relaxed);
                    self.send(Msg::Activated);
                } else {
                    self.send(Msg::Deactivated);
                }
            }
        }
        if let Some(listener) = self.listener.read().unwrap().as_ref() {
            listener();
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    pub fn set_settings(&self, settings: Settings) {
        *self.settings.write().unwrap() = settings;
        self.settings_gen.fetch_add(1, Ordering::Relaxed);
        self.send(Msg::Reload);
    }

    pub fn status(&self) -> Status {
        Status {
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            paused: self.is_paused(),
            screenshots_paused: self.is_paused(),
            tracking_paused: self.is_paused(),
            tracking: false,
            suspended: self.suspended() != 0,
            started_ts: self.started_ts,
            archive_dir: self
                .settings()
                .archive_path()
                .to_string_lossy()
                .into_owned(),
            counters: self.counters.snapshot(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn pause_and_suspension_combine_into_one_active_state() {
        let (tx, rx) = channel();
        let s = Shared::new(Settings::default(), tx);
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
}
