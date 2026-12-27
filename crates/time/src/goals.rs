//! Time goals and limits, and how far they are.

use chrono::{Datelike, Days, NaiveDate};
use end_core::block::{always_allowed, app_name, clean_item, is_site};
use end_core::focus::{
    BlockItem, GoalDirection, GoalField, GoalPeriod, GoalProgress, ItemKind, NewTimeGoal, TimeGoal,
    TimeGoalPatch,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::EXCLUDED_APP;
use crate::changes::Kind;
use crate::days::local_day_range;
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::intervals::clip;
use crate::model::Span;
use crate::projects;
use crate::sorter::Sorter;

const COLUMNS: &str =
    "id, direction, ms, per, field, value, block, enabled, created_by, updated_ts";

const HOUR_MS: i64 = 3_600_000;

fn direction_name(direction: GoalDirection) -> &'static str {
    match direction {
        GoalDirection::AtLeast => "at_least",
        GoalDirection::AtMost => "at_most",
    }
}

fn period_name(per: GoalPeriod) -> &'static str {
    match per {
        GoalPeriod::Day => "day",
        GoalPeriod::Week => "week",
    }
}

fn field_name(field: GoalField) -> &'static str {
    match field {
        GoalField::Project => "project",
        GoalField::App => "app",
        GoalField::Site => "site",
    }
}

fn row_to_goal(r: &Row) -> rusqlite::Result<TimeGoal> {
    Ok(TimeGoal {
        id: r.get(0)?,
        direction: match r.get::<_, String>(1)?.as_str() {
            "at_most" => GoalDirection::AtMost,
            _ => GoalDirection::AtLeast,
        },
        ms: r.get(2)?,
        per: match r.get::<_, String>(3)?.as_str() {
            "week" => GoalPeriod::Week,
            _ => GoalPeriod::Day,
        },
        field: match r.get::<_, String>(4)?.as_str() {
            "project" => GoalField::Project,
            "app" => GoalField::App,
            _ => GoalField::Site,
        },
        value: r.get(5)?,
        block: r.get(6)?,
        enabled: r.get(7)?,
        created_by: r.get(8)?,
        updated_ts: r.get(9)?,
    })
}

fn get(conn: &Connection, id: i64) -> Result<Option<TimeGoal>> {
    Ok(conn
        .prepare_cached(&format!("SELECT {COLUMNS} FROM time_goals WHERE id = ?1"))?
        .query_row(params![id], row_to_goal)
        .optional()?)
}

/// The value as it is stored and compared.
fn clean_value(conn: &Connection, field: GoalField, value: &str, block: bool) -> Result<String> {
    match field {
        GoalField::Project => {
            let Ok(id) = value.trim().parse::<i64>() else {
                return invalid(format!("'{}' is not a project.", value.trim()));
            };
            projects::must_exist(conn, Some(id))?;
            Ok(id.to_string())
        }
        GoalField::App => {
            let name = app_name(value).map_err(Error::Invalid)?;
            if block && always_allowed(&name) {
                return invalid(format!("{name} is always allowed and cannot be blocked."));
            }
            Ok(name)
        }
        GoalField::Site => {
            let item = BlockItem {
                kind: ItemKind::Site,
                pattern: value.to_string(),
                action: Default::default(),
            };
            let site = clean_item(&item).map_err(Error::Invalid)?.pattern;
            if site.contains('/') {
                return invalid("A time goal is about a whole website, not a page of it.");
            }
            Ok(site)
        }
    }
}

fn check_time(ms: i64, per: GoalPeriod) -> Result<()> {
    let (most, name) = match per {
        GoalPeriod::Day => (24 * HOUR_MS, "day"),
        GoalPeriod::Week => (7 * 24 * HOUR_MS, "week"),
    };
    if ms <= 0 || ms > most {
        return invalid(format!(
            "A time goal per {name} needs a time above zero and at most one {name} long."
        ));
    }
    Ok(())
}

fn check_block(block: bool, direction: GoalDirection, field: GoalField) -> Result<()> {
    if block && direction != GoalDirection::AtMost {
        return invalid("Only a limit (at most) can block.");
    }
    if block && field == GoalField::Project {
        return invalid("A project cannot be blocked; limit an application or a website.");
    }
    Ok(())
}

/// The day or week (from Monday) around the local day, by the range of each day.
pub(crate) fn period(per: GoalPeriod, day: u32, range: &dyn Fn(u32) -> (i64, i64)) -> (i64, i64) {
    let date = NaiveDate::from_ymd_opt((day / 10_000) as i32, day / 100 % 100, day % 100);
    let (Some(date), GoalPeriod::Week) = (date, per) else {
        return range(day);
    };
    let monday = date - Days::new(u64::from(date.weekday().num_days_from_monday()));
    let number = |d: NaiveDate| d.year() as u32 * 10_000 + d.month() * 100 + d.day();
    (
        range(number(monday)).0,
        range(number(monday + Days::new(6))).1,
    )
}

/// Time of the periods in `[from, to)` that the goal is about. Excluded activity counts to nothing.
pub(crate) fn used(goal: &TimeGoal, spans: &[Span], sorter: &Sorter, from: i64, to: i64) -> i64 {
    let project = goal.value.parse::<i64>().ok();
    spans
        .iter()
        .filter(|s| s.app != EXCLUDED_APP)
        .filter(|s| match goal.field {
            GoalField::Project => project.is_some() && sorter.project_of(s) == project,
            GoalField::App => s.app.to_lowercase() == goal.value,
            GoalField::Site => !s.site.is_empty() && is_site(&s.site.to_lowercase(), &goal.value),
        })
        .filter_map(|s| clip(s.start_ts, s.end_ts, from, to))
        .map(|(a, b)| b - a)
        .sum()
}

impl TimeDb {
    pub fn time_goals(&self) -> Result<Vec<TimeGoal>> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("SELECT {COLUMNS} FROM time_goals ORDER BY id"))?;
        let rows = stmt.query_map([], row_to_goal)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn time_goal_create(&self, new: &NewTimeGoal) -> Result<TimeGoal> {
        check_time(new.ms, new.per)?;
        check_block(new.block, new.direction, new.field)?;
        self.journaled(|c, changes| {
            let value = clean_value(c, new.field, &new.value, new.block)?;
            c.execute(
                "INSERT INTO time_goals
                     (direction, ms, per, field, value, block, created_by, updated_ts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    direction_name(new.direction),
                    new.ms,
                    period_name(new.per),
                    field_name(new.field),
                    value,
                    new.block,
                    self.source(),
                    end_core::now_ms()
                ],
            )?;
            let id = c.last_insert_rowid();
            changes.created(Kind::TimeGoal, id);
            get(c, id)?.ok_or(Error::NotFound)
        })
    }

    pub fn time_goal_update(&self, id: i64, patch: &TimeGoalPatch) -> Result<TimeGoal> {
        self.journaled(|c, changes| {
            let mut g = get(c, id)?.ok_or(Error::NotFound)?;
            changes.touch(c, Kind::TimeGoal, id)?;
            g.direction = patch.direction.unwrap_or(g.direction);
            g.ms = patch.ms.unwrap_or(g.ms);
            g.per = patch.per.unwrap_or(g.per);
            g.enabled = patch.enabled.unwrap_or(g.enabled);
            // A limit turned into an "at least" stops blocking by itself.
            g.block = patch
                .block
                .unwrap_or(g.block && g.direction == GoalDirection::AtMost);
            check_time(g.ms, g.per)?;
            check_block(g.block, g.direction, g.field)?;
            if patch.block == Some(true) && g.field == GoalField::App {
                clean_value(c, g.field, &g.value, true)?;
            }
            g.updated_ts = end_core::now_ms();
            c.execute(
                "UPDATE time_goals SET direction = ?2, ms = ?3, per = ?4, block = ?5,
                     enabled = ?6, updated_ts = ?7
                 WHERE id = ?1",
                params![
                    id,
                    direction_name(g.direction),
                    g.ms,
                    period_name(g.per),
                    g.block,
                    g.enabled,
                    g.updated_ts
                ],
            )?;
            Ok(g)
        })
    }

    pub fn time_goal_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            changes.touch(c, Kind::TimeGoal, id)?;
            Ok(c.execute("DELETE FROM time_goals WHERE id = ?1", params![id])? > 0)
        })
    }

    /// Note that the user is told of this limit in the period starting at `from_ts`; false when
    /// that was noted before. Kept so that a restart does not tell it again. Not part of the
    /// history.
    pub fn limit_told(&self, id: i64, from_ts: i64) -> Result<bool> {
        self.write(|c| {
            Ok(c.execute(
                "INSERT INTO counters (name, value) VALUES (?1, ?2)
                 ON CONFLICT (name) DO UPDATE SET value = excluded.value
                     WHERE value <> excluded.value",
                params![format!("limit_told_{id}"), from_ts],
            )? > 0)
        })
    }

    /// The enabled goals with the time of the day or week that `now` is in. From recorded activity
    /// for applications and websites, and for projects from activity sorted to them.
    pub fn goal_progress(&self, now: i64) -> Result<Vec<GoalProgress>> {
        self.goal_progress_with(end_core::storage::day_of(now), &local_day_range)
    }

    fn goal_progress_with(
        &self,
        day: u32,
        range: &dyn Fn(u32) -> (i64, i64),
    ) -> Result<Vec<GoalProgress>> {
        let goals: Vec<TimeGoal> = self
            .time_goals()?
            .into_iter()
            .filter(|g| g.enabled)
            .collect();
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let (from, to) = period(GoalPeriod::Week, day, range);
        let spans = self.spans_between(from, to)?;
        let sorter = self.sorter()?;
        let projects = self.projects(true)?;
        goals
            .into_iter()
            .map(|goal| {
                let (from, to) = period(goal.per, day, range);
                let used_ms = used(&goal, &spans, &sorter, from, to);
                let name = match goal.field {
                    GoalField::Project => projects
                        .iter()
                        .find(|p| p.id.to_string() == goal.value)
                        .map_or_else(|| "A deleted project".to_string(), |p| p.name.clone()),
                    GoalField::App => self.app_display_name(&goal.value)?,
                    GoalField::Site => goal.value.clone(),
                };
                Ok(GoalProgress {
                    name,
                    used_ms,
                    from_ts: from,
                    to_ts: to,
                    reached: used_ms >= goal.ms,
                    goal,
                })
            })
            .collect()
    }

    /// The name recorded last for an executable, else the executable's.
    fn app_display_name(&self, app: &str) -> Result<String> {
        let name: Option<String> = self
            .conn
            .prepare_cached(
                "SELECT app_name FROM spans WHERE app = ?1 AND app_name <> ''
                 ORDER BY start_ts DESC LIMIT 1",
            )?
            .query_row(params![app], |r| r.get(0))
            .optional()?;
        Ok(name.unwrap_or_else(|| app.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveTime, TimeZone};
    use chrono_tz::Europe::Berlin;

    use super::*;
    use crate::db::testutil::*;
    use crate::lists::testutil::{redo, undo_last};
    use crate::spans::testutil::span;
    use crate::{NewRule, RuleField};

    #[test]
    fn goals_a_limit_is_told_once_per_period_also_after_reopening() {
        let (dir, db) = open();
        assert!(db.limit_told(1, T0).unwrap());
        assert!(!db.limit_told(1, T0).unwrap());
        assert!(db.limit_told(2, T0).unwrap(), "each limit for itself");
        drop(db);
        let db = TimeDb::open(&dir.path().join("time.db")).unwrap();
        assert!(!db.limit_told(1, T0).unwrap());
        assert!(db.limit_told(1, T0 + DAY).unwrap());
    }

    fn goal(field: GoalField, value: &str, per: GoalPeriod) -> NewTimeGoal {
        NewTimeGoal {
            direction: GoalDirection::AtMost,
            ms: HOUR,
            per,
            field,
            value: value.into(),
            block: false,
        }
    }

    fn berlin(day: u32) -> (i64, i64) {
        let date =
            NaiveDate::from_ymd_opt((day / 10_000) as i32, day / 100 % 100, day % 100).unwrap();
        let start = |d: NaiveDate| {
            Berlin
                .from_local_datetime(&d.and_time(NaiveTime::MIN))
                .unwrap()
                .timestamp_millis()
        };
        (start(date), start(date + Days::new(1)))
    }

    #[test]
    fn goals_periods_are_days_and_weeks_from_monday_also_at_clock_changes() {
        // 2026-03-29 is a Sunday with 23 hours, 2026-10-25 one with 25.
        for (day, hours, week) in [(20260329, 23, 167), (20261025, 25, 169)] {
            let (from, to) = period(GoalPeriod::Day, day, &berlin);
            assert_eq!((to - from) / HOUR, hours);
            let (monday, end) = period(GoalPeriod::Week, day, &berlin);
            assert_eq!((end - monday) / HOUR, week);
            assert_eq!(end, to);
            assert_eq!(monday, berlin(day - 6).0);
        }
        // A Monday starts its own week.
        assert_eq!(
            period(GoalPeriod::Week, 20260615, &berlin).0,
            berlin(20260615).0
        );
    }

    #[test]
    fn goals_count_their_day_or_week() {
        let (_d, db) = open();
        let project = db.project_create("Work", None, T0).unwrap().id;
        db.rule_create(&NewRule {
            project_id: project,
            field: RuleField::App,
            pattern: "code".into(),
            priority: 0,
            enabled: true,
        })
        .unwrap();
        // Monday 2026-06-15, with the Sunday before it.
        let (monday, _) = berlin(20260615);
        let tuesday = berlin(20260616).0;
        span(&db, monday - HOUR, monday + HOUR, "code.exe", "a");
        span(&db, tuesday, tuesday + 30 * MIN, "code.exe", "b");
        span(
            &db,
            tuesday + HOUR,
            tuesday + HOUR + 20 * MIN,
            "game.exe",
            "g",
        );
        span(
            &db,
            tuesday + 2 * HOUR,
            tuesday + 3 * HOUR,
            EXCLUDED_APP,
            "",
        );
        for (start, site) in [
            (3, "youtube.com"),
            (4, "music.youtube.com"),
            (5, "notyoutube.com"),
        ] {
            let (start, end) = (tuesday + start * HOUR, tuesday + start * HOUR + 10 * MIN);
            let id = span(&db, start, end, "chrome.exe", "t");
            db.conn
                .execute(
                    "UPDATE spans SET site = ?2 WHERE id = ?1",
                    params![id, site],
                )
                .unwrap();
        }
        let project_value = project.to_string();
        for new in [
            goal(GoalField::Project, &project_value, GoalPeriod::Week),
            goal(GoalField::Project, &project_value, GoalPeriod::Day),
            goal(GoalField::App, "Game", GoalPeriod::Day),
            goal(GoalField::Site, "https://www.youtube.com/", GoalPeriod::Day),
            goal(GoalField::App, EXCLUDED_APP, GoalPeriod::Day),
        ] {
            db.time_goal_create(&new).unwrap();
        }
        let got = db.goal_progress_with(20260616, &berlin).unwrap();
        let used: Vec<i64> = got.iter().map(|p| p.used_ms / MIN).collect();
        assert_eq!(used, [90, 30, 20, 20, 0]);
        let reached: Vec<bool> = got.iter().map(|p| p.reached).collect();
        assert_eq!(reached, [true, false, false, false, false]);
        assert_eq!(got[0].name, "Work");
        assert_eq!(got[2].goal.value, "game.exe");
        assert_eq!((got[1].from_ts, got[1].to_ts), berlin(20260616));
    }

    #[test]
    fn goals_are_checked() {
        let (_d, db) = open();
        let site = |value: &str| goal(GoalField::Site, value, GoalPeriod::Day);
        for bad in [
            NewTimeGoal {
                ms: 0,
                ..site("a.example")
            },
            NewTimeGoal {
                ms: 25 * HOUR,
                ..site("a.example")
            },
            site("a.example/page"),
            site("nonsense"),
            goal(GoalField::Project, "9", GoalPeriod::Day),
            NewTimeGoal {
                direction: GoalDirection::AtLeast,
                block: true,
                ..site("a.example")
            },
            NewTimeGoal {
                block: true,
                ..goal(GoalField::App, "explorer", GoalPeriod::Day)
            },
        ] {
            assert!(db.time_goal_create(&bad).is_err(), "{bad:?}");
        }
        assert!(db.time_goals().unwrap().is_empty());
    }

    #[test]
    fn goals_changes_are_undone_and_redone() {
        let (_d, db) = open();
        let state = || {
            let mut goals = db.time_goals().unwrap();
            goals.iter_mut().for_each(|g| g.updated_ts = 0);
            goals
        };
        let new = NewTimeGoal {
            block: true,
            ..goal(GoalField::App, "game", GoalPeriod::Day)
        };
        let id = std::cell::Cell::new(0);
        let patch = TimeGoalPatch {
            direction: Some(GoalDirection::AtLeast),
            enabled: Some(false),
            ..Default::default()
        };
        let steps: [(&str, &dyn Fn()); 3] = [
            ("add", &|| id.set(db.time_goal_create(&new).unwrap().id)),
            ("change", &|| {
                assert!(!db.time_goal_update(id.get(), &patch).unwrap().block);
            }),
            ("delete", &|| {
                assert!(db.time_goal_delete(id.get()).unwrap());
            }),
        ];
        for (what, step) in steps {
            let was = state();
            step();
            let is = state();
            let back = undo_last(&db);
            assert_eq!(state(), was, "{what}: undone");
            redo(&db, back);
            assert_eq!(state(), is, "{what}: redone");
        }
        assert!(!db.time_goal_delete(id.get()).unwrap());
    }
}
