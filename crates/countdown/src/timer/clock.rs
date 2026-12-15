//! Time sources. Running timers use the monotonic clock; the wall clock is only used to persist
//! deadlines across restarts and to measure time lost while the PC was suspended.

use std::cell::Cell;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub trait Clock {
    /// Monotonic milliseconds since an arbitrary origin.
    fn mono_ms(&self) -> u64;
    /// Wall-clock milliseconds since the Unix epoch.
    fn wall_ms(&self) -> i64;
}

pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }

    /// Convert a monotonic millisecond value back to an `Instant` (for scheduling).
    pub fn instant_at(&self, mono_ms: u64) -> Instant {
        self.origin + std::time::Duration::from_millis(mono_ms)
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn mono_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    fn wall_ms(&self) -> i64 {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_millis() as i64,
            Err(e) => -(e.duration().as_millis() as i64),
        }
    }
}

/// Manually driven clock for tests.
#[derive(Default)]
pub struct ManualClock {
    mono: Cell<u64>,
    wall: Cell<i64>,
}

impl ManualClock {
    pub fn new(mono: u64, wall: i64) -> Self {
        Self {
            mono: Cell::new(mono),
            wall: Cell::new(wall),
        }
    }

    /// Time passes normally: both clocks advance.
    pub fn advance(&self, ms: u64) {
        self.mono.set(self.mono.get() + ms);
        self.wall.set(self.wall.get() + ms as i64);
    }

    /// The PC slept: only the wall clock advances.
    pub fn suspend(&self, ms: u64) {
        self.wall.set(self.wall.get() + ms as i64);
    }

    /// The user changed the system clock.
    pub fn jump_wall(&self, ms: i64) {
        self.wall.set(self.wall.get() + ms);
    }
}

impl Clock for ManualClock {
    fn mono_ms(&self) -> u64 {
        self.mono.get()
    }

    fn wall_ms(&self) -> i64 {
        self.wall.get()
    }
}
