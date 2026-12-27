//! When a break is suggested: time worked since the last one. Pure.

/// Lengths in milliseconds; `every_ms: None` is off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub every_ms: Option<i64>,
    pub break_ms: i64,
}

/// Counts work. Time away or on a break of at least the break's length starts the count again.
#[derive(Debug, Default)]
pub struct BreakClock {}

impl BreakClock {
    /// Another rule (a session began or ended, or the settings changed); what was worked stays.
    pub fn set_rule(&mut self, _rule: Rule, _now: i64) {}

    /// Work goes on from `ts` (activity that is no break).
    pub fn working(&mut self, _ts: i64) {}

    /// Not working from `ts`: away, or activity of a break project.
    pub fn resting(&mut self, _ts: i64) {}

    /// A break was taken: count from here.
    pub fn taken(&mut self, _now: i64) {}

    /// "10 more minutes", or this one is skipped.
    pub fn postpone(&mut self, _now: i64) {}
    pub fn skip(&mut self, _now: i64) {}

    /// When the suggestion is due if work goes on; `None` when off or not working.
    pub fn due(&self) -> Option<i64> {
        None
    }

    pub fn worked_ms(&self, _now: i64) -> i64 {
        0
    }
}
