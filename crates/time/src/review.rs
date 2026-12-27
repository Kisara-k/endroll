//! Figures and the page of one day, computed from periods, entries and sessions when asked.

use end_core::focus::{DayReview, Figures};

use crate::db::TimeDb;
use crate::error::Result;

impl TimeDb {
    /// Figures of `[from, to)`; what is still going on counts up to `now`.
    pub fn figures(&self, _from: i64, _to: i64, _now: i64) -> Result<Figures> {
        Ok(Figures::default())
    }

    /// Everything the page of the local day YYYYMMDD shows.
    pub fn day_review(&self, day: u32, _now: i64) -> Result<DayReview> {
        Ok(DayReview {
            day,
            ..DayReview::default()
        })
    }
}
