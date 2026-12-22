//! Reports and suggestions: every total comes from `end-time`.

use end_core::now_ms;
use end_time::{
    ActivityGroup, ActivityTotal, DayProjectTotal, DayTotal, EntryTotal, RangeTotals,
    SuggestOptions, Suggestion,
};

use super::time::{all_owners, clean_filter};
use super::{Engine, Result};

impl Engine {
    /// Time of activity periods in `[from, to)` per application, window or project.
    pub fn activity_summary(
        &self,
        from: i64,
        to: i64,
        by: ActivityGroup,
    ) -> Result<Vec<ActivityTotal>> {
        self.time(|db| db.activity_summary(from, to, by))
    }

    /// Entry time in `[from, to)` per project and owner, for every owner.
    pub fn entry_summary(
        &self,
        from: i64,
        to: i64,
        tag: Option<String>,
    ) -> Result<Vec<EntryTotal>> {
        self.time(|db| db.entry_summary_filtered(from, to, &all_owners(tag), now_ms()))
    }

    /// Entry time in `[from, to)` per local day, project and owner, for every owner.
    pub fn entry_summary_by_day(
        &self,
        from: i64,
        to: i64,
        tag: Option<String>,
    ) -> Result<Vec<DayProjectTotal>> {
        self.time(|db| db.entry_summary_by_day_filtered(from, to, &all_owners(tag), now_ms()))
    }

    /// Active, user and agent time per local day in `[from, to)`.
    pub fn daily_totals(&self, from: i64, to: i64, tag: Option<String>) -> Result<Vec<DayTotal>> {
        let tag = clean_filter(tag);
        self.time(|db| db.daily_totals_filtered(from, to, now_ms(), tag.as_deref()))
    }

    /// The totals of `[from, to)` as a whole and per local day.
    pub fn range_totals(&self, from: i64, to: i64, tag: Option<String>) -> Result<RangeTotals> {
        let tag = clean_filter(tag);
        self.time(|db| db.range_totals(from, to, now_ms(), tag.as_deref()))
    }

    /// Entries the activity in `[from, to)` suggests for the user.
    pub fn suggestions(&self, from: i64, to: i64) -> Result<Vec<Suggestion>> {
        self.time(|db| db.suggest(from, to, now_ms(), &SuggestOptions::default()))
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::Caller;
    use crate::engine::testutil::engine;

    #[test]
    fn reports_range_totals_count_overlaps_once_and_each_entry_in_full() {
        let t = engine();
        for start in [0, 30_000] {
            t.engine
                .entry_add(
                    Caller::VIEWER,
                    start,
                    start + 60_000,
                    None,
                    "Work".into(),
                    vec![],
                )
                .unwrap();
        }
        let totals = t.engine.range_totals(0, 1_000_000, None).unwrap();
        assert_eq!(totals.user_ms, 90_000);
        assert_eq!(totals.entered_ms, 120_000);
        assert_eq!(totals.owners.len(), 1);
        assert_eq!((totals.owners[0].ms, totals.owners[0].count), (120_000, 2));
        // The days add up to the range, whatever the local time zone.
        let days = &totals.days;
        assert_eq!(days.iter().map(|d| d.user_ms).sum::<i64>(), 90_000);
        assert_eq!(days.iter().map(|d| d.entered_ms).sum::<i64>(), 120_000);
    }

    #[test]
    fn reports_range_totals_take_the_tag_filter() {
        let t = engine();
        for (start, tags) in [(0, vec!["Client".to_string()]), (100_000, vec![])] {
            t.engine
                .entry_add(
                    Caller::VIEWER,
                    start,
                    start + 60_000,
                    None,
                    "Work".into(),
                    tags,
                )
                .unwrap();
        }
        let all = t
            .engine
            .range_totals(0, 1_000_000, Some(" ".into()))
            .unwrap();
        assert_eq!(all.entered_ms, 120_000);
        let one = t
            .engine
            .range_totals(0, 1_000_000, Some("client".into()))
            .unwrap();
        assert_eq!(one.entered_ms, 60_000);
    }
}
