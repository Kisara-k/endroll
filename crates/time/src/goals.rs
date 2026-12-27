//! Time goals and limits, and how far they are.

use end_core::focus::{GoalProgress, NewTimeGoal, TimeGoal, TimeGoalPatch};

use crate::db::TimeDb;
use crate::error::{Result, invalid};

impl TimeDb {
    pub fn time_goals(&self) -> Result<Vec<TimeGoal>> {
        Ok(Vec::new())
    }

    pub fn time_goal_create(&self, _new: &NewTimeGoal) -> Result<TimeGoal> {
        invalid("not available yet")
    }

    pub fn time_goal_update(&self, _id: i64, _patch: &TimeGoalPatch) -> Result<TimeGoal> {
        invalid("not available yet")
    }

    pub fn time_goal_delete(&self, _id: i64) -> Result<bool> {
        invalid("not available yet")
    }

    /// The enabled goals with the time of the day or week that `now` is in. From recorded activity
    /// for applications and websites, and for projects from activity sorted to them.
    pub fn goal_progress(&self, _now: i64) -> Result<Vec<GoalProgress>> {
        Ok(Vec::new())
    }
}
