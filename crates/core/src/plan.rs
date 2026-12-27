//! When planned sessions start. Pure: local wall time in, Unix milliseconds out.

use crate::focus::{MissedStart, NextStart, Schedule, ScheduleDay};

/// When the schedule starts on `day`; `None` when it does not apply to that day. A time the clock
/// change skips is the next minute that exists; of a time that comes twice the first counts.
pub fn start_on(_schedule: &Schedule, _day: u32) -> Option<i64> {
    None
}

/// The first start after `now` of the enabled schedules, leaving out days that are recorded.
pub fn next_start(_schedules: &[Schedule], _days: &[ScheduleDay], _now: i64) -> Option<NextStart> {
    None
}

/// Enabled schedules whose start of the day of `now` has passed without a recorded state, and those
/// recorded as missed on that day, earliest first. `until_ts` is the planned end, or
/// [`crate::focus::OPEN_OFFER_MS`] after the start.
pub fn missed(_schedules: &[Schedule], _days: &[ScheduleDay], _now: i64) -> Vec<MissedStart> {
    Vec::new()
}

/// What a schedule is called: its name, else the intention, else "Focus".
pub fn title(schedule: &Schedule) -> String {
    [&schedule.name, &schedule.session.intention]
        .into_iter()
        .find(|t| !t.is_empty())
        .cloned()
        .unwrap_or_else(|| "Focus".to_string())
}
