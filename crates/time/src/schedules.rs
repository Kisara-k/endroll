//! Planned sessions and what became of them on each day. When one starts is in `end_core::plan`.

use end_core::focus::{DayState, NewSchedule, Schedule, ScheduleDay, SchedulePatch};

use crate::db::TimeDb;
use crate::error::{Result, invalid};

impl TimeDb {
    /// All, by start time of the day and then id.
    pub fn schedules(&self) -> Result<Vec<Schedule>> {
        Ok(Vec::new())
    }

    pub fn schedule(&self, _id: i64) -> Result<Option<Schedule>> {
        Ok(None)
    }

    /// Exactly one of `day` and `weekdays`. Applies from today, or from tomorrow when its time has
    /// passed at `now`; a one-off time that has passed is refused.
    pub fn schedule_create(&self, _new: &NewSchedule, _now: i64) -> Result<Schedule> {
        invalid("not available yet")
    }

    /// Turning on and changing the time set `from_day` again.
    pub fn schedule_update(&self, _id: i64, _patch: &SchedulePatch, _now: i64) -> Result<Schedule> {
        invalid("not available yet")
    }

    pub fn schedule_delete(&self, _id: i64) -> Result<bool> {
        invalid("not available yet")
    }

    /// Recorded days in `[from_day, to_day]`, both YYYYMMDD.
    pub fn schedule_days(&self, _from_day: u32, _to_day: u32) -> Result<Vec<ScheduleDay>> {
        Ok(Vec::new())
    }

    /// Record a day as missed or skipped, or (`None`) take a skip back. A day that has started is
    /// refused.
    pub fn schedule_mark(&self, _id: i64, _day: u32, _state: Option<DayState>) -> Result<()> {
        invalid("not available yet")
    }
}
