//! What the process is doing, for the rule that ends a viewer without a window: how much work is
//! running and when something last happened.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{Engine, lock};

pub(super) struct Activity(Mutex<State>);

struct State {
    working: u32,
    last: Instant,
}

impl Default for Activity {
    fn default() -> Self {
        Self(Mutex::new(State {
            working: 0,
            last: Instant::now(),
        }))
    }
}

/// Work in progress; it ends when dropped.
pub struct WorkGuard(Engine);

impl Drop for WorkGuard {
    fn drop(&mut self) {
        let mut state = lock(&self.0.inner.activity.0);
        state.working -= 1;
        state.last = Instant::now();
    }
}

impl Engine {
    /// A call or a request starts working; the process stays while it does.
    pub fn begin_work(&self) -> WorkGuard {
        lock(&self.inner.activity.0).working += 1;
        WorkGuard(self.clone())
    }

    pub fn is_working(&self) -> bool {
        lock(&self.inner.activity.0).working > 0
    }

    /// Something happened: the idle time starts again.
    pub fn touch(&self) {
        lock(&self.inner.activity.0).last = Instant::now();
    }

    pub fn idle_for(&self) -> Duration {
        lock(&self.inner.activity.0).last.elapsed()
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::testutil::engine;

    #[test]
    fn work_lasts_as_long_as_its_guards() {
        let t = engine();
        assert!(!t.engine.is_working());
        let first = t.engine.begin_work();
        let second = t.engine.begin_work();
        drop(first);
        assert!(t.engine.is_working());
        drop(second);
        assert!(!t.engine.is_working());
    }
}
