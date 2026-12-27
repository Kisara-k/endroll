//! Time goals, the figures and the day review.

use end_core::focus::{DayReview, Figures, GoalProgress, NewTimeGoal, TimeGoal, TimeGoalPatch};
use end_core::now_ms;

use super::{Data, Engine, Result};

impl Engine {
    pub fn time_goals(&self) -> Result<Vec<TimeGoal>> {
        self.time(|db| db.time_goals())
    }

    /// The enabled ones with the time used in the present day or week.
    pub fn time_goal_progress(&self) -> Result<Vec<GoalProgress>> {
        self.time(|db| db.goal_progress(now_ms()))
    }

    pub fn time_goal_create(&self, new: &NewTimeGoal) -> Result<TimeGoal> {
        self.focus_write(&[Data::TimeGoals], |db| db.time_goal_create(new))
    }

    pub fn time_goal_update(&self, id: i64, patch: &TimeGoalPatch) -> Result<TimeGoal> {
        self.focus_write(&[Data::TimeGoals], |db| db.time_goal_update(id, patch))
    }

    pub fn time_goal_delete(&self, id: i64) -> Result<bool> {
        self.focus_remove(&[Data::TimeGoals], |db| db.time_goal_delete(id))
    }

    /// The local day YYYYMMDD.
    pub fn day_review(&self, day: u32) -> Result<DayReview> {
        self.time(|db| db.day_review(day, now_ms()))
    }

    pub fn day_figures(&self, from: i64, to: i64) -> Result<Figures> {
        self.time(|db| db.figures(from, to, now_ms()))
    }
}
