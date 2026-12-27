//! When a session asks how it goes: after every interval of time without pauses. Pure.

#[derive(Debug, Default)]
pub struct CheckinClock {}

impl CheckinClock {
    /// A session runs from `ts` with this much time without pauses before it; `every_ms: None` is
    /// off. Also called after a pause and after the interval was changed.
    pub fn running(&mut self, _every_ms: Option<i64>, _focused_ms: i64, _ts: i64) {}

    pub fn stopped(&mut self) {}

    /// It was asked, answered or left out: the next one is an interval later.
    pub fn done(&mut self, _now: i64) {}

    pub fn due(&self) -> Option<i64> {
        None
    }
}
