//! Reports: time per application, window and project from activity periods, and time per
//! project, owner and day from entries. Everything is clipped to the asked range `[from, to)`;
//! a running entry ends at `now`.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::days::{DayOf, local_day, split_days};
use crate::db::TimeDb;
use crate::error::Result;
use crate::intervals::{Interval, clip, union};
use crate::model::{
    ActivityGroup, ActivityTotal, DayProjectTotal, DayTotal, Entry, EntryFilter, EntryTotal,
    OwnerFilter, OwnerTotal, RangeDay, RangeTotals, Span,
};
use crate::redact::Exclusions;
use crate::sorter::Sorter;
use crate::{EXCLUDED_APP, USER};

/// Label of activity that no assignment or rule gives a project.
pub(crate) const NO_PROJECT_LABEL: &str = "No project";

/// Key of a group of the `Title` grouping. Unnamed periods have no title to tell apart.
pub(crate) fn title_key(app: &str, title: &str) -> String {
    if app == EXCLUDED_APP {
        app.to_string()
    } else {
        format!("{app}\t{title}")
    }
}

/// Longest first; the key settles ties so the order is stable.
pub(crate) fn sort_totals(totals: &mut [ActivityTotal]) {
    totals.sort_by(|a, b| b.ms.cmp(&a.ms).then_with(|| a.key.cmp(&b.key)));
}

/// The part of an entry inside `[from, to)`. A running entry ends at `now`, or at its start
/// when that lies after `now`.
pub(crate) fn clip_entry(e: &Entry, from: i64, to: i64, now: i64) -> Option<Interval> {
    let end = e.end_ts.unwrap_or_else(|| now.max(e.start_ts));
    clip(e.start_ts, end, from, to)
}

impl TimeDb {
    /// Ids of the projects whose activity counts as a break.
    pub(crate) fn break_projects(&self) -> Result<HashSet<i64>> {
        Ok(self
            .projects(true)?
            .into_iter()
            .filter(|p| p.is_break)
            .map(|p| p.id)
            .collect())
    }

    /// Time of the activity periods in `[from, to)` per application, per window, per website or
    /// per project (as the [`crate::Sorter`] decides), longest first. See [`ActivityTotal`] for
    /// what each grouping fills in.
    pub fn activity_summary(
        &self,
        from: i64,
        to: i64,
        by: ActivityGroup,
    ) -> Result<Vec<ActivityTotal>> {
        self.summarize(self.spans_between(from, to)?, from, to, by)
    }

    /// [`TimeDb::activity_summary`] for agents and models: a period that `excluded` covers, also
    /// one recorded before it was excluded, counts as an unnamed one.
    pub fn activity_summary_excluding(
        &self,
        from: i64,
        to: i64,
        by: ActivityGroup,
        excluded: &Exclusions,
    ) -> Result<Vec<ActivityTotal>> {
        let mut spans = self.spans_between(from, to)?;
        for s in &mut spans {
            if excluded.covers(&s.app, &s.title, &s.site) {
                excluded.unname(s);
            }
        }
        self.summarize(spans, from, to, by)
    }

    fn summarize(
        &self,
        spans: Vec<Span>,
        from: i64,
        to: i64,
        by: ActivityGroup,
    ) -> Result<Vec<ActivityTotal>> {
        let (sorter, names) = if by == ActivityGroup::Project {
            let names: HashMap<i64, (String, bool)> = self
                .projects(true)?
                .into_iter()
                .map(|p| (p.id, (p.name, p.is_break)))
                .collect();
            (self.sorter()?, names)
        } else {
            (Sorter::default(), HashMap::new())
        };
        let mut groups: HashMap<String, ActivityTotal> = HashMap::new();
        for s in &spans {
            let Some((start, end)) = clip(s.start_ts, s.end_ts, from, to) else {
                continue;
            };
            let total = match by {
                ActivityGroup::App => {
                    let t = groups
                        .entry(s.app.clone())
                        .or_insert_with(|| ActivityTotal {
                            key: s.app.clone(),
                            label: String::new(),
                            app: s.app.clone(),
                            app_name: String::new(),
                            project_id: None,
                            ms: 0,
                            site: String::new(),
                            is_break: false,
                        });
                    // The most recent display name wins.
                    if !s.app_name.is_empty() {
                        t.label = s.app_name.clone();
                        t.app_name = s.app_name.clone();
                    }
                    t
                }
                ActivityGroup::Title => {
                    let key = title_key(&s.app, &s.title);
                    let t = groups.entry(key.clone()).or_insert_with(|| ActivityTotal {
                        key,
                        label: s.title.clone(),
                        app: s.app.clone(),
                        app_name: String::new(),
                        project_id: None,
                        ms: 0,
                        site: String::new(),
                        is_break: false,
                    });
                    if !s.app_name.is_empty() {
                        t.app_name = s.app_name.clone();
                    }
                    t
                }
                ActivityGroup::Project => {
                    let project_id = sorter.project_of(s);
                    let key = project_id.map(|id| id.to_string()).unwrap_or_default();
                    groups.entry(key.clone()).or_insert_with(|| ActivityTotal {
                        key,
                        label: project_id
                            .and_then(|id| names.get(&id).map(|p| p.0.clone()))
                            .unwrap_or_else(|| NO_PROJECT_LABEL.to_string()),
                        app: String::new(),
                        app_name: String::new(),
                        project_id,
                        ms: 0,
                        site: String::new(),
                        is_break: project_id
                            .and_then(|id| names.get(&id))
                            .is_some_and(|p| p.1),
                    })
                }
                ActivityGroup::Site => {
                    groups
                        .entry(s.site.clone())
                        .or_insert_with(|| ActivityTotal {
                            key: s.site.clone(),
                            label: s.site.clone(),
                            app: String::new(),
                            app_name: String::new(),
                            project_id: None,
                            ms: 0,
                            site: s.site.clone(),
                            is_break: false,
                        })
                }
            };
            total.ms += end - start;
        }
        let mut totals: Vec<ActivityTotal> = groups
            .into_values()
            .map(|mut t| {
                if t.label.is_empty() {
                    t.label = if t.app_name.is_empty() {
                        t.app.clone()
                    } else {
                        t.app_name.clone()
                    };
                }
                t
            })
            .collect();
        sort_totals(&mut totals);
        Ok(totals)
    }

    /// Entry time in `[from, to)` per project and owner, longest first. Each entry counts in
    /// full, also where entries of one owner overlap; owners are never added together.
    pub fn entry_summary(
        &self,
        from: i64,
        to: i64,
        owner: &OwnerFilter,
        now: i64,
    ) -> Result<Vec<EntryTotal>> {
        self.entry_summary_filtered(from, to, &EntryFilter::owner(owner.clone()), now)
    }

    /// [`TimeDb::entry_summary`] narrowed by owner and, when given, by tag.
    pub fn entry_summary_filtered(
        &self,
        from: i64,
        to: i64,
        filter: &EntryFilter,
        now: i64,
    ) -> Result<Vec<EntryTotal>> {
        let mut groups: BTreeMap<(String, Option<i64>), (i64, u64)> = BTreeMap::new();
        for e in self.entries_filtered(from, to, filter)? {
            let ms = clip_entry(&e, from, to, now).map_or(0, |(s, end)| end - s);
            let g = groups.entry((e.owner, e.project_id)).or_default();
            g.0 += ms;
            g.1 += 1;
        }
        let mut totals: Vec<EntryTotal> = groups
            .into_iter()
            .map(|((owner, project_id), (ms, count))| EntryTotal {
                project_id,
                owner,
                ms,
                count,
            })
            .collect();
        // Stable: equal times keep the owner and project order of the map.
        totals.sort_by_key(|t| std::cmp::Reverse(t.ms));
        Ok(totals)
    }

    /// Entry time in `[from, to)` per local day, owner and project, in that order; for week and
    /// month reports. Each entry counts in full; days without entry time are left out.
    pub fn entry_summary_by_day(
        &self,
        from: i64,
        to: i64,
        owner: &OwnerFilter,
        now: i64,
    ) -> Result<Vec<DayProjectTotal>> {
        self.entry_summary_by_day_filtered(from, to, &EntryFilter::owner(owner.clone()), now)
    }

    /// [`TimeDb::entry_summary_by_day`] narrowed by owner and, when given, by tag.
    pub fn entry_summary_by_day_filtered(
        &self,
        from: i64,
        to: i64,
        filter: &EntryFilter,
        now: i64,
    ) -> Result<Vec<DayProjectTotal>> {
        self.entry_summary_by_day_with(from, to, filter, now, &local_day)
    }

    pub(crate) fn entry_summary_by_day_with(
        &self,
        from: i64,
        to: i64,
        filter: &EntryFilter,
        now: i64,
        day_of: DayOf,
    ) -> Result<Vec<DayProjectTotal>> {
        let mut groups: BTreeMap<(u32, String, Option<i64>), i64> = BTreeMap::new();
        for e in self.entries_filtered(from, to, filter)? {
            let Some((start, end)) = clip_entry(&e, from, to, now) else {
                continue;
            };
            split_days(start, end, day_of, |day, s, e_end| {
                *groups
                    .entry((day, e.owner.clone(), e.project_id))
                    .or_default() += e_end - s;
            });
        }
        Ok(groups
            .into_iter()
            .map(|((day, owner, project_id), ms)| DayProjectTotal {
                day,
                project_id,
                owner,
                ms,
            })
            .collect())
    }

    /// The totals of the whole range and of each of its local days. `tag` narrows everything that
    /// is about entries, as in [`TimeDb::daily_totals_filtered`]; a running entry ends at `now`.
    pub fn range_totals(
        &self,
        from: i64,
        to: i64,
        now: i64,
        tag: Option<&str>,
    ) -> Result<RangeTotals> {
        self.range_totals_with(from, to, now, tag, &local_day)
    }

    pub(crate) fn range_totals_with(
        &self,
        from: i64,
        to: i64,
        now: i64,
        tag: Option<&str>,
        day_of: DayOf,
    ) -> Result<RangeTotals> {
        let filter = EntryFilter {
            owner: OwnerFilter::All,
            tag: tag.map(str::to_string),
        };
        let mut out = RangeTotals::default();
        let mut entered: BTreeMap<u32, i64> = BTreeMap::new();
        for t in self.entry_summary_by_day_with(from, to, &filter, now, day_of)? {
            if t.owner == USER {
                *entered.entry(t.day).or_default() += t.ms;
                out.entered_ms += t.ms;
            }
        }
        let mut owners: BTreeMap<String, (i64, u64)> = BTreeMap::new();
        for t in self.entry_summary_filtered(from, to, &filter, now)? {
            let o = owners.entry(t.owner).or_default();
            o.0 += t.ms;
            o.1 += t.count;
        }
        out.owners = owners
            .into_iter()
            .map(|(owner, (ms, count))| OwnerTotal { owner, ms, count })
            .collect();
        out.owners.sort_by_key(|o| std::cmp::Reverse(o.ms));
        for d in self.daily_totals_with(from, to, now, tag, day_of)? {
            out.active_ms += d.active_ms;
            out.break_ms += d.break_ms;
            out.passive_ms += d.passive_ms;
            out.user_ms += d.user_ms;
            out.agent_ms += d.agent_ms;
            out.days.push(RangeDay {
                day: d.day,
                active_ms: d.active_ms,
                break_ms: d.break_ms,
                passive_ms: d.passive_ms,
                user_ms: d.user_ms,
                agent_ms: d.agent_ms,
                entered_ms: entered.get(&d.day).copied().unwrap_or(0),
            });
        }
        Ok(out)
    }

    /// Totals per local day in `[from, to)`, oldest first; days without any time are left out.
    /// `active_ms` and `break_ms` come from activity periods. `user_ms` and `agent_ms` come from entries and
    /// count the time an owner's entries cover once, however many of them overlap.
    pub fn daily_totals(&self, from: i64, to: i64, now: i64) -> Result<Vec<DayTotal>> {
        self.daily_totals_filtered(from, to, now, None)
    }

    /// [`TimeDb::daily_totals`] where the entry times (`user_ms`, `agent_ms`) count only entries
    /// with `tag`; `active_ms` is not about entries and stays as it is.
    pub fn daily_totals_filtered(
        &self,
        from: i64,
        to: i64,
        now: i64,
        tag: Option<&str>,
    ) -> Result<Vec<DayTotal>> {
        self.daily_totals_with(from, to, now, tag, &local_day)
    }

    pub(crate) fn daily_totals_with(
        &self,
        from: i64,
        to: i64,
        now: i64,
        tag: Option<&str>,
        day_of: DayOf,
    ) -> Result<Vec<DayTotal>> {
        fn day(days: &mut BTreeMap<u32, DayTotal>, day: u32) -> &mut DayTotal {
            days.entry(day).or_insert(DayTotal {
                day,
                active_ms: 0,
                break_ms: 0,
                passive_ms: 0,
                user_ms: 0,
                agent_ms: 0,
            })
        }
        let mut days: BTreeMap<u32, DayTotal> = BTreeMap::new();
        let sorter = self.sorter()?;
        let breaks = self.break_projects()?;
        for s in self.spans_between(from, to)? {
            if let Some((start, end)) = clip(s.start_ts, s.end_ts, from, to) {
                let is_break = sorter.project_of(&s).is_some_and(|p| breaks.contains(&p));
                split_days(start, end, day_of, |d, a, b| {
                    let t = day(&mut days, d);
                    if is_break {
                        t.break_ms += b - a;
                    } else {
                        t.active_ms += b - a;
                        if s.passive {
                            t.passive_ms += b - a;
                        }
                    }
                });
            }
        }
        let mut by_owner: BTreeMap<String, Vec<Interval>> = BTreeMap::new();
        let filter = EntryFilter {
            owner: OwnerFilter::All,
            tag: tag.map(str::to_string),
        };
        for e in self.entries_filtered(from, to, &filter)? {
            if let Some(part) = clip_entry(&e, from, to, now) {
                by_owner.entry(e.owner).or_default().push(part);
            }
        }
        for (owner, parts) in by_owner {
            for (start, end) in union(parts) {
                split_days(start, end, day_of, |d, a, b| {
                    let t = day(&mut days, d);
                    if owner == USER {
                        t.user_ms += b - a;
                    } else {
                        t.agent_ms += b - a;
                    }
                });
            }
        }
        Ok(days.into_values().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::days::testutil::fixed_day;
    use crate::db::testutil::*;
    use crate::entries::testutil::{entry, timer};
    use crate::rules::testutil::rule;
    use crate::spans::testutil::span;
    use crate::{NewSpan, NewTimer, ProjectPatch, RuleField, local_day_range};

    fn brief(totals: &[ActivityTotal]) -> Vec<(&str, &str, i64)> {
        totals
            .iter()
            .map(|t| (t.key.as_str(), t.label.as_str(), t.ms))
            .collect()
    }

    /// One hour of activity, with periods reaching over both ends of `[T0, T0 + HOUR)`.
    fn activity(db: &TimeDb) {
        span(db, T0 - 10 * MIN, T0 + 10 * MIN, "code.exe", "main.rs"); // 10 inside
        span(
            db,
            T0 + 10 * MIN,
            T0 + 15 * MIN,
            "firefox.exe",
            "Endroll docs",
        );
        span(db, T0 + 15 * MIN, T0 + 30 * MIN, "code.exe", "lib.rs");
        span(db, T0 + 30 * MIN, T0 + 34 * MIN, "firefox.exe", "News");
        span(db, T0 + 34 * MIN, T0 + 36 * MIN, EXCLUDED_APP, "");
        span(db, T0 + 40 * MIN, T0 + 45 * MIN, "code.exe", "main.rs");
        span(db, T0 + 50 * MIN, T0 + 80 * MIN, "slack.exe", "general"); // 10 inside
        span(db, T0 + 2 * HOUR, T0 + 3 * HOUR, "code.exe", "outside");
    }

    #[test]
    fn activity_per_application_is_clipped_to_the_range_and_longest_first() {
        let (_d, db) = open();
        activity(&db);
        let totals = db
            .activity_summary(T0, T0 + HOUR, ActivityGroup::App)
            .unwrap();
        assert_eq!(
            brief(&totals),
            vec![
                ("code.exe", "Code", 30 * MIN),
                ("slack.exe", "Slack", 10 * MIN),
                ("firefox.exe", "Firefox", 9 * MIN),
                (EXCLUDED_APP, "(excluded)", 2 * MIN),
            ]
        );
        assert_eq!(
            totals[0],
            ActivityTotal {
                key: "code.exe".into(),
                label: "Code".into(),
                app: "code.exe".into(),
                app_name: "Code".into(),
                project_id: None,
                ms: 30 * MIN,
                site: String::new(),
                is_break: false,
            }
        );
        assert!(
            db.activity_summary(T0 - 2 * HOUR, T0 - HOUR, ActivityGroup::App)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn an_unnamed_period_from_the_recorder_is_labelled_excluded() {
        let (_d, db) = open();
        let id = db
            .span_open(&NewSpan {
                start_ts: T0,
                app: EXCLUDED_APP.into(),
                app_name: crate::EXCLUDED_NAME.into(),
                title: String::new(),
                ..Default::default()
            })
            .unwrap();
        db.span_touch(id, T0 + MIN).unwrap();
        for by in [ActivityGroup::App, ActivityGroup::Title] {
            let totals = db.activity_summary(T0, T0 + HOUR, by).unwrap();
            assert_eq!(brief(&totals), vec![(EXCLUDED_APP, "Excluded", MIN)]);
        }
    }

    #[test]
    fn activity_per_window_groups_by_application_and_title() {
        let (_d, db) = open();
        activity(&db);
        let totals = db
            .activity_summary(T0, T0 + HOUR, ActivityGroup::Title)
            .unwrap();
        assert_eq!(
            brief(&totals),
            vec![
                ("code.exe\tlib.rs", "lib.rs", 15 * MIN),
                ("code.exe\tmain.rs", "main.rs", 15 * MIN),
                ("slack.exe\tgeneral", "general", 10 * MIN),
                ("firefox.exe\tEndroll docs", "Endroll docs", 5 * MIN),
                ("firefox.exe\tNews", "News", 4 * MIN),
                (EXCLUDED_APP, "(excluded)", 2 * MIN),
            ]
        );
        assert_eq!(totals[0].app, "code.exe");
        assert_eq!(totals[0].app_name, "Code");
    }

    #[test]
    fn activity_per_project_follows_the_rules_and_keeps_unmatched_time_apart() {
        let (_d, db) = open();
        activity(&db);
        let endroll = db.project_create("Endroll", None, T0).unwrap();
        let chat = db.project_create("Chat", None, T0).unwrap();
        rule(&db, endroll.id, RuleField::App, "code", 1);
        rule(&db, endroll.id, RuleField::Title, "endroll", 1);
        rule(&db, chat.id, RuleField::App, "Slack", 0);
        let totals = db
            .activity_summary(T0, T0 + HOUR, ActivityGroup::Project)
            .unwrap();
        let endroll_key = endroll.id.to_string();
        let chat_key = chat.id.to_string();
        assert_eq!(
            brief(&totals),
            vec![
                (endroll_key.as_str(), "Endroll", 35 * MIN),
                (chat_key.as_str(), "Chat", 10 * MIN),
                // Firefox news and the unnamed period.
                ("", "No project", 6 * MIN),
            ]
        );
        assert_eq!(totals[0].project_id, Some(endroll.id));
        assert_eq!(totals[2].project_id, None);
        assert!(totals.iter().all(|t| t.app.is_empty()));
    }

    #[test]
    fn entry_totals_are_clipped_per_project_and_owner_and_running_entries_end_at_now() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let q = db.project_create("Q", None, T0).unwrap();
        entry(&db, T0 - 30 * MIN, T0 + 30 * MIN, USER, Some(p.id)); // 30 inside
        entry(&db, T0 + 20 * MIN, T0 + 40 * MIN, USER, Some(p.id)); // overlaps: still 20
        entry(&db, T0 + 40 * MIN, T0 + 45 * MIN, USER, None);
        entry(&db, T0 + 10 * MIN, T0 + 50 * MIN, "codex", Some(p.id));
        entry(&db, T0 + 50 * MIN, T0 + 90 * MIN, "claude", Some(q.id)); // 10 inside
        entry(&db, T0 + 3 * HOUR, T0 + 4 * HOUR, USER, Some(q.id)); // outside
        // A running timer of codex, 15 minutes old at `now`.
        db.timer_start(
            &NewTimer {
                start_ts: Some(T0 + 40 * MIN),
                project_id: Some(q.id),
                ..timer("codex")
            },
            T0 + 40 * MIN,
        )
        .unwrap();
        let now = T0 + 55 * MIN;
        let get = |f: &OwnerFilter| -> Vec<(Option<i64>, String, i64, u64)> {
            db.entry_summary(T0, T0 + HOUR, f, now)
                .unwrap()
                .into_iter()
                .map(|t| (t.project_id, t.owner, t.ms, t.count))
                .collect()
        };
        let row = |p: Option<i64>, owner: &str, min: i64, count: u64| {
            (p, owner.to_string(), min * MIN, count)
        };
        assert_eq!(
            get(&OwnerFilter::User),
            vec![row(Some(p.id), USER, 50, 2), row(None, USER, 5, 1)]
        );
        assert_eq!(
            get(&OwnerFilter::Agents),
            vec![
                row(Some(p.id), "codex", 40, 1),
                row(Some(q.id), "codex", 15, 1),
                row(Some(q.id), "claude", 10, 1),
            ]
        );
        assert_eq!(
            get(&OwnerFilter::Owner("claude".into())),
            vec![row(Some(q.id), "claude", 10, 1)]
        );
        // The same project stays apart per owner.
        assert_eq!(
            get(&OwnerFilter::All),
            vec![
                row(Some(p.id), USER, 50, 2),
                row(Some(p.id), "codex", 40, 1),
                row(Some(q.id), "codex", 15, 1),
                row(Some(q.id), "claude", 10, 1),
                row(None, USER, 5, 1),
            ]
        );
        // Later, the running entry has grown up to the end of the range and no further.
        let later = db
            .entry_summary(
                T0,
                T0 + HOUR,
                &OwnerFilter::Owner("codex".into()),
                T0 + 5 * HOUR,
            )
            .unwrap();
        assert_eq!(later[1].ms, 20 * MIN);
        // Before its start it has no length, and still counts as an entry.
        let earlier = db
            .entry_summary(T0, T0 + HOUR, &OwnerFilter::Owner("codex".into()), T0)
            .unwrap();
        assert_eq!((earlier[1].ms, earlier[1].count), (0, 1));
    }

    #[test]
    fn daily_totals_split_at_midnight_and_count_overlapping_entries_once() {
        let (_d, db) = open();
        let utc = fixed_day(0);
        let midnight = T0 + 12 * HOUR; // 2026-06-16 00:00 UTC
        // Activity: one hour on the 15th, and two hours across midnight.
        span(&db, T0, T0 + HOUR, "code.exe", "a");
        span(&db, midnight - HOUR, midnight + HOUR, "code.exe", "b");
        // The user: 10:00-11:00 and 10:30-12:00 after T0 overlap: 2 h covered, not 2.5.
        entry(&db, T0 + 10 * HOUR, T0 + 11 * HOUR, USER, None);
        entry(&db, T0 + 10 * HOUR + 30 * MIN, midnight, USER, None);
        // And one entry across midnight: 30 min on each side.
        entry(&db, midnight - 30 * MIN, midnight + 30 * MIN, USER, None);
        // Two agents at the same time, one of them with overlapping entries.
        entry(&db, T0, T0 + 2 * HOUR, "codex", None);
        entry(&db, T0 + HOUR, T0 + 3 * HOUR, "codex", None);
        entry(&db, T0, T0 + HOUR, "claude", None);
        // A running timer of the user on the 16th, three hours old at `now`.
        db.timer_start(
            &NewTimer {
                start_ts: Some(midnight + 2 * HOUR),
                ..timer(USER)
            },
            midnight + 2 * HOUR,
        )
        .unwrap();
        let now = midnight + 5 * HOUR;

        let totals = db
            .daily_totals_with(T0 - DAY, T0 + 3 * DAY, now, None, &utc)
            .unwrap();
        assert_eq!(
            totals,
            vec![
                DayTotal {
                    day: 20260615,
                    active_ms: 2 * HOUR,
                    break_ms: 0,
                    passive_ms: 0,
                    user_ms: 2 * HOUR,
                    agent_ms: 4 * HOUR,
                },
                DayTotal {
                    day: 20260616,
                    active_ms: HOUR,
                    break_ms: 0,
                    passive_ms: 0,
                    user_ms: 3 * HOUR + 30 * MIN,
                    agent_ms: 0,
                },
            ]
        );
        // Clipped to the asked range: only the last hour before midnight.
        let clipped = db
            .daily_totals_with(midnight - HOUR, midnight, now, None, &utc)
            .unwrap();
        assert_eq!(
            clipped,
            vec![DayTotal {
                day: 20260615,
                active_ms: HOUR,
                break_ms: 0,
                passive_ms: 0,
                user_ms: HOUR,
                agent_ms: 0,
            }]
        );
        // In a zone two hours east the same record splits two hours earlier.
        let east = fixed_day(2 * HOUR);
        let shifted = db
            .daily_totals_with(T0 - DAY, T0 + 3 * DAY, now, None, &east)
            .unwrap();
        assert_eq!(shifted[0].active_ms, HOUR);
        assert_eq!(shifted[1].active_ms, 2 * HOUR);
        assert_eq!(shifted[0].user_ms, 0);
        assert_eq!(shifted[1].user_ms, 5 * HOUR + 30 * MIN);
    }

    #[test]
    fn project_totals_per_day_split_at_midnight_and_count_each_entry_in_full() {
        let (_d, db) = open();
        let utc = fixed_day(0);
        let midnight = T0 + 12 * HOUR;
        let p = db.project_create("P", None, T0).unwrap();
        entry(&db, T0, T0 + 2 * HOUR, USER, Some(p.id));
        entry(&db, T0 + HOUR, T0 + 2 * HOUR, USER, Some(p.id)); // overlap counts again
        entry(&db, T0, T0 + HOUR, USER, None);
        entry(
            &db,
            midnight - HOUR,
            midnight + 2 * HOUR,
            "codex",
            Some(p.id),
        );
        db.timer_start(
            &NewTimer {
                start_ts: Some(midnight + HOUR),
                project_id: Some(p.id),
                ..timer(USER)
            },
            midnight + HOUR,
        )
        .unwrap();
        let now = midnight + 90 * MIN;
        let row = |day: u32, project: Option<i64>, owner: &str, ms: i64| DayProjectTotal {
            day,
            project_id: project,
            owner: owner.into(),
            ms,
        };
        assert_eq!(
            db.entry_summary_by_day_with(
                T0 - DAY,
                T0 + 3 * DAY,
                &EntryFilter::owner(OwnerFilter::All),
                now,
                &utc
            )
            .unwrap(),
            vec![
                row(20260615, Some(p.id), "codex", HOUR),
                row(20260615, None, USER, HOUR),
                row(20260615, Some(p.id), USER, 3 * HOUR),
                row(20260616, Some(p.id), "codex", 2 * HOUR),
                row(20260616, Some(p.id), USER, 30 * MIN),
            ]
        );
        assert_eq!(
            db.entry_summary_by_day_with(
                midnight - 30 * MIN,
                midnight + 30 * MIN,
                &EntryFilter::owner(OwnerFilter::Agents),
                now,
                &utc
            )
            .unwrap(),
            vec![
                row(20260615, Some(p.id), "codex", 30 * MIN),
                row(20260616, Some(p.id), "codex", 30 * MIN),
            ]
        );
    }

    #[test]
    fn range_totals_add_up_the_days_and_the_owners() {
        let (_d, db) = open();
        let utc = fixed_day(0);
        let midnight = T0 + 12 * HOUR;
        span(&db, midnight - HOUR, midnight + HOUR, "code.exe", "a");
        entry(&db, midnight - HOUR, midnight + HOUR, USER, None);
        entry(&db, midnight - HOUR, midnight, USER, None); // overlaps
        entry(&db, T0, T0 + 3 * HOUR, "codex", None);
        let got = db
            .range_totals_with(T0, T0 + DAY, T0 + DAY, None, &utc)
            .unwrap();
        let owner = |owner: &str, ms: i64, count: u64| OwnerTotal {
            owner: owner.into(),
            ms,
            count,
        };
        let day = |day: u32, active_ms, user_ms, agent_ms, entered_ms| RangeDay {
            day,
            active_ms,
            break_ms: 0,
            passive_ms: 0,
            user_ms,
            agent_ms,
            entered_ms,
        };
        assert_eq!(
            got,
            RangeTotals {
                active_ms: 2 * HOUR,
                break_ms: 0,
                passive_ms: 0,
                user_ms: 2 * HOUR,
                agent_ms: 3 * HOUR,
                entered_ms: 3 * HOUR,
                owners: vec![owner("codex", 3 * HOUR, 1), owner(USER, 3 * HOUR, 2)],
                days: vec![
                    day(20260615, HOUR, HOUR, 3 * HOUR, 2 * HOUR),
                    day(20260616, HOUR, HOUR, 0, HOUR),
                ],
            }
        );
        // A tag narrows the entry figures and leaves the activity.
        let tagged = db
            .range_totals_with(T0, T0 + DAY, T0 + DAY, Some("none"), &utc)
            .unwrap();
        assert_eq!((tagged.active_ms, tagged.entered_ms), (2 * HOUR, 0));
        assert!(tagged.owners.is_empty());
    }

    #[test]
    fn site_totals_group_by_website_and_add_up_like_the_others() {
        let (_d, db) = open();
        for (start, site) in [
            (0, "a.example"),
            (10, ""),
            (30, "a.example"),
            (40, "b.example"),
        ] {
            let id = db
                .span_open(&NewSpan {
                    start_ts: T0 + start * MIN,
                    app: "firefox.exe".into(),
                    site: site.into(),
                    ..Default::default()
                })
                .unwrap();
            db.span_touch(id, T0 + (start + 10) * MIN).unwrap();
        }
        let totals = db
            .activity_summary(T0, T0 + HOUR, ActivityGroup::Site)
            .unwrap();
        assert_eq!(
            brief(&totals),
            vec![
                ("a.example", "a.example", 20 * MIN),
                ("", "", 10 * MIN),
                ("b.example", "b.example", 10 * MIN),
            ]
        );
        assert_eq!(totals[0].site, "a.example");
        let apps = db
            .activity_summary(T0, T0 + HOUR, ActivityGroup::App)
            .unwrap();
        assert_eq!(apps[0].ms, totals.iter().map(|t| t.ms).sum::<i64>());
    }

    #[test]
    fn break_time_stands_beside_the_active_time_and_passive_time_inside_it() {
        let (_d, db) = open();
        let utc = fixed_day(0);
        let pause = db.project_create("Pause", None, T0).unwrap();
        let patch = ProjectPatch {
            is_break: Some(true),
            ..Default::default()
        };
        db.project_update(pause.id, &patch).unwrap();
        rule(&db, pause.id, RuleField::App, "game", 0);
        span(&db, T0, T0 + 30 * MIN, "code.exe", "a");
        span(&db, T0 + 30 * MIN, T0 + 40 * MIN, "game.exe", "b");
        let id = db
            .span_open(&NewSpan {
                start_ts: T0 + 40 * MIN,
                app: "vlc.exe".into(),
                passive: true,
                ..Default::default()
            })
            .unwrap();
        db.span_touch(id, T0 + 45 * MIN).unwrap();

        let got = db
            .range_totals_with(T0, T0 + HOUR, T0 + HOUR, None, &utc)
            .unwrap();
        let parts = (35 * MIN, 10 * MIN, 5 * MIN);
        assert_eq!((got.active_ms, got.break_ms, got.passive_ms), parts);
        let day = &got.days[0];
        assert_eq!((day.active_ms, day.break_ms, day.passive_ms), parts);
        let projects = db
            .activity_summary(T0, T0 + HOUR, ActivityGroup::Project)
            .unwrap();
        assert_eq!(
            projects
                .iter()
                .map(|t| (t.project_id, t.is_break))
                .collect::<Vec<_>>(),
            vec![(None, false), (Some(pause.id), true)]
        );
        assert!(
            db.suggest(T0, T0 + HOUR, T0 + HOUR, &Default::default())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn the_public_reports_use_the_local_days_of_this_machine() {
        let (_d, db) = open();
        let day = end_core::storage::day_of(T0);
        let (start, end) = local_day_range(day);
        let next = end_core::storage::day_of(end);
        // Half an hour on each side of local midnight.
        span(&db, end - 30 * MIN, end + 30 * MIN, "code.exe", "a");
        entry(&db, end - 20 * MIN, end + 10 * MIN, USER, None);
        assert_eq!(
            db.daily_totals(start, end + DAY, end + DAY).unwrap(),
            vec![
                DayTotal {
                    day,
                    active_ms: 30 * MIN,
                    break_ms: 0,
                    passive_ms: 0,
                    user_ms: 20 * MIN,
                    agent_ms: 0,
                },
                DayTotal {
                    day: next,
                    active_ms: 30 * MIN,
                    break_ms: 0,
                    passive_ms: 0,
                    user_ms: 10 * MIN,
                    agent_ms: 0,
                },
            ]
        );
        let by_day = db
            .entry_summary_by_day(start, end + DAY, &OwnerFilter::User, end + DAY)
            .unwrap();
        assert_eq!(
            by_day.iter().map(|t| (t.day, t.ms)).collect::<Vec<_>>(),
            vec![(day, 20 * MIN), (next, 10 * MIN)]
        );
        // Asking for one day gives that day only.
        assert_eq!(db.daily_totals(start, end, end + DAY).unwrap().len(), 1);
    }
}
