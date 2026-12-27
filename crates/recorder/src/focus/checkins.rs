//! When a session asks how it goes: after every interval of time without pauses. Pure.

#[derive(Debug, Default)]
pub struct CheckinClock {
    every: Option<i64>,
    /// Time without pauses before `since`.
    focused: i64,
    /// Running from then on.
    since: Option<i64>,
    /// The time without pauses at which the next one is due.
    next: i64,
}

impl CheckinClock {
    /// A session runs from `ts` with this much time without pauses before it; `every_ms: None` is
    /// off. Also called after a pause and after the interval was changed.
    pub fn running(&mut self, every_ms: Option<i64>, focused_ms: i64, ts: i64) {
        let every_ms = every_ms.filter(|e| *e > 0);
        if let Some(every) = every_ms
            // Another interval, or less time than at the last one: another session.
            && (every_ms != self.every || focused_ms < self.next - every)
        {
            self.next = (focused_ms / every + 1) * every;
        }
        self.every = every_ms;
        self.focused = focused_ms;
        self.since = Some(ts);
    }

    pub fn stopped(&mut self) {
        self.since = None;
    }

    /// It was asked, answered or left out: the next one is an interval later.
    pub fn done(&mut self, now: i64) {
        if let Some(every) = self.every {
            let running = self.since.map_or(0, |since| (now - since).max(0));
            self.next = self.focused + running + every;
        }
    }

    pub fn due(&self) -> Option<i64> {
        self.every?;
        Some(self.since? + (self.next - self.focused).max(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: i64 = 60_000;

    #[test]
    fn checkin_is_due_after_every_interval_without_pauses() {
        let mut c = CheckinClock::default();
        c.running(Some(60 * M), 0, 0);
        assert_eq!(c.due(), Some(60 * M));
        c.stopped();
        assert_eq!(c.due(), None);
        c.running(Some(60 * M), 40 * M, 100 * M);
        assert_eq!(c.due(), Some(120 * M), "the pause does not count");
        c.done(125 * M);
        assert_eq!(c.due(), Some(185 * M), "an interval after it was asked");
        c.stopped();
        c.running(Some(60 * M), 80 * M, 200 * M);
        assert_eq!(c.due(), Some(245 * M), "a pause keeps it");
    }

    #[test]
    fn checkin_follows_the_interval_a_new_session_and_off() {
        let mut c = CheckinClock::default();
        c.running(Some(60 * M), 90 * M, 0);
        assert_eq!(c.due(), Some(30 * M), "after a restart of the recorder");
        c.running(Some(20 * M), 90 * M, 0);
        assert_eq!(c.due(), Some(10 * M));
        c.done(10 * M);
        c.stopped();
        c.running(Some(20 * M), 0, 500 * M);
        assert_eq!(c.due(), Some(520 * M), "a new session");
        c.running(None, 0, 500 * M);
        assert_eq!(c.due(), None);
        c.done(600 * M);
        assert_eq!(c.due(), None);
    }
}
