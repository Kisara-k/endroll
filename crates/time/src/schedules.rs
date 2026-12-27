//! Planned sessions and what became of them on each day. When one starts is in `end_core::plan`.

use chrono::NaiveDate;
use end_core::focus::{DayState, NewSchedule, NewSession, Schedule, ScheduleDay, SchedulePatch};
use end_core::plan::time_on;
use end_core::storage::day_of;
use rusqlite::{Connection, OptionalExtension, params};

use crate::changes::{Changes, Kind};
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::{USER, focus};

const COLUMNS: &str = "id, name, enabled, day, weekdays, start_minute, from_day, session,
     project_id, created_by, updated_ts";

fn row_to_schedule(r: &rusqlite::Row) -> rusqlite::Result<Schedule> {
    let text: String = r.get(7)?;
    let mut session: NewSession = focus::from_json(7, &text)?;
    // The column is what deleting a project clears.
    session.project_id = r.get(8)?;
    Ok(Schedule {
        id: r.get(0)?,
        name: r.get(1)?,
        enabled: r.get(2)?,
        day: r.get(3)?,
        weekdays: r.get(4)?,
        start_minute: r.get(5)?,
        from_day: r.get(6)?,
        session,
        created_by: r.get(9)?,
        updated_ts: r.get(10)?,
    })
}

fn get(conn: &Connection, id: i64) -> Result<Option<Schedule>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM focus_schedules WHERE id = ?1"
        ))?
        .query_row(params![id], row_to_schedule)
        .optional()?)
}

fn check_time(day: Option<u32>, weekdays: Option<u8>, start_minute: u32) -> Result<()> {
    match (day, weekdays) {
        (Some(day), None) if time_on(day, 0).is_none() => invalid(format!("{day} is not a date")),
        (None, Some(w)) if w == 0 || w > 0b111_1111 => {
            invalid("a planned session needs at least one weekday")
        }
        (Some(_), None) | (None, Some(_)) if start_minute < 24 * 60 => Ok(()),
        (Some(_), None) | (None, Some(_)) => invalid("the start must be a time of day"),
        _ => invalid("a planned session is for one day or for weekdays"),
    }
}

/// The first day a time set at `now` applies to: today, or tomorrow when it has passed.
fn first_day(start_minute: u32, now: i64) -> u32 {
    let today = day_of(now);
    if time_on(today, start_minute).is_some_and(|t| t > now) {
        return today;
    }
    NaiveDate::parse_from_str(&today.to_string(), "%Y%m%d")
        .ok()
        .and_then(|d| d.succ_opt())
        .and_then(|d| d.format("%Y%m%d").to_string().parse().ok())
        .unwrap_or(today + 1)
}

fn not_passed(s: &Schedule, now: i64) -> Result<()> {
    let passed = s
        .day
        .and_then(|day| time_on(day, s.start_minute))
        .is_some_and(|t| t <= now);
    if passed {
        return invalid("that time has already passed");
    }
    Ok(())
}

/// Write every column of the schedule; a new one has the id 0. Returns its id.
fn save(conn: &Connection, s: &Schedule) -> Result<i64> {
    let id = (s.id != 0).then_some(s.id);
    conn.prepare_cached(&format!(
        "INSERT INTO focus_schedules ({COLUMNS})
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (id) DO UPDATE SET name = ?2, enabled = ?3, day = ?4, weekdays = ?5,
             start_minute = ?6, from_day = ?7, session = ?8, project_id = ?9, updated_ts = ?11"
    ))?
    .execute(params![
        id,
        s.name,
        s.enabled,
        s.day,
        s.weekdays,
        s.start_minute,
        s.from_day,
        focus::to_json(&s.session)?,
        s.session.project_id,
        s.created_by,
        s.updated_ts
    ])?;
    Ok(id.unwrap_or_else(|| conn.last_insert_rowid()))
}

fn record(conn: &Connection, changes: &mut Changes, s: &Schedule) -> Result<Schedule> {
    if s.id != 0 {
        changes.touch(conn, Kind::Schedule, s.id)?;
    }
    let id = save(conn, s)?;
    changes.created(Kind::Schedule, id);
    get(conn, id)?.ok_or(Error::NotFound)
}

impl TimeDb {
    /// All, by start time of the day and then id.
    pub fn schedules(&self) -> Result<Vec<Schedule>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM focus_schedules ORDER BY start_minute, id"
        ))?;
        let rows = stmt.query_map([], row_to_schedule)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn schedule(&self, id: i64) -> Result<Option<Schedule>> {
        get(&self.conn, id)
    }

    /// Exactly one of `day` and `weekdays`. Applies from today, or from tomorrow when its time has
    /// passed at `now`; a one-off time that has passed is refused.
    pub fn schedule_create(&self, new: &NewSchedule, now: i64) -> Result<Schedule> {
        check_time(new.day, new.weekdays, new.start_minute)?;
        let name = focus::line(&new.name, "the name")?;
        let created_by = self.agent_name().unwrap_or_else(|| USER.to_string());
        self.journaled(|c, changes| {
            let s = Schedule {
                id: 0,
                name,
                enabled: true,
                day: new.day,
                weekdays: new.weekdays,
                start_minute: new.start_minute,
                from_day: first_day(new.start_minute, now),
                session: focus::clean_new(c, &new.session)?,
                created_by,
                updated_ts: now,
            };
            not_passed(&s, now)?;
            record(c, changes, &s)
        })
    }

    /// Turning on and changing the time set `from_day` again.
    pub fn schedule_update(&self, id: i64, patch: &SchedulePatch, now: i64) -> Result<Schedule> {
        if patch.day.is_some() && patch.weekdays.is_some() {
            return invalid("a planned session is for one day or for weekdays");
        }
        self.journaled(|c, changes| {
            let old = get(c, id)?.ok_or(Error::NotFound)?;
            let mut s = old.clone();
            if let Some(name) = &patch.name {
                s.name = focus::line(name, "the name")?;
            }
            if let Some(enabled) = patch.enabled {
                s.enabled = enabled;
            }
            if let Some(day) = patch.day {
                (s.day, s.weekdays) = (Some(day), None);
            }
            if let Some(weekdays) = patch.weekdays {
                (s.day, s.weekdays) = (None, Some(weekdays));
            }
            if let Some(start_minute) = patch.start_minute {
                s.start_minute = start_minute;
            }
            if let Some(session) = &patch.session {
                s.session = focus::clean_new(c, session)?;
            }
            check_time(s.day, s.weekdays, s.start_minute)?;
            let moved =
                (s.day, s.weekdays, s.start_minute) != (old.day, old.weekdays, old.start_minute);
            if moved || (s.enabled && !old.enabled) {
                not_passed(&s, now)?;
                s.from_day = first_day(s.start_minute, now);
            }
            s.updated_ts = now;
            record(c, changes, &s)
        })
    }

    /// Its recorded days stay, so that a day does not start again after an undo.
    pub fn schedule_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            changes.touch(c, Kind::Schedule, id)?;
            let removed = c.execute("DELETE FROM focus_schedules WHERE id = ?1", params![id])?;
            Ok(removed > 0)
        })
    }

    /// Recorded days in `[from_day, to_day]`, both YYYYMMDD.
    pub fn schedule_days(&self, from_day: u32, to_day: u32) -> Result<Vec<ScheduleDay>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT schedule_id, day, state, session_id FROM focus_schedule_days
             WHERE day BETWEEN ?1 AND ?2 ORDER BY day, schedule_id",
        )?;
        let rows = stmt.query_map(params![from_day, to_day], |r| {
            Ok(ScheduleDay {
                schedule_id: r.get(0)?,
                day: r.get(1)?,
                state: focus::from_name(2, r.get(2)?)?,
                session_id: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Record a day as missed or skipped, or (`None`) take a skip back. A day that has started is
    /// refused.
    pub fn schedule_mark(&self, id: i64, day: u32, state: Option<DayState>) -> Result<()> {
        if state == Some(DayState::Started) {
            return invalid("a day is started by starting its session");
        }
        self.write(|c| {
            get(c, id)?.ok_or(Error::NotFound)?;
            if focus::day_state(c, id, day)? == Some(DayState::Started) {
                return invalid("that planned session has already started");
            }
            match state {
                // A skipped day stays skipped when its time passes.
                Some(state) => c.execute(
                    "INSERT INTO focus_schedule_days (schedule_id, day, state) VALUES (?1, ?2, ?3)
                     ON CONFLICT (schedule_id, day) DO UPDATE SET state = ?3
                     WHERE state <> 'skipped'",
                    params![id, day, focus::name(&state)?],
                )?,
                None => c.execute(
                    "DELETE FROM focus_schedule_days
                     WHERE schedule_id = ?1 AND day = ?2 AND state = 'skipped'",
                    params![id, day],
                )?,
            };
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use end_core::focus::{NewGoal, Reference};
    use end_core::storage::day_of;

    use super::*;
    use crate::TimeApplier;
    use crate::db::testutil::*;
    use crate::focus::StartedBy;
    use crate::history::Origin;

    fn weekly(start_minute: u32) -> NewSchedule {
        NewSchedule {
            name: " Writing ".into(),
            day: None,
            weekdays: Some(0b111_1111),
            start_minute,
            session: NewSession {
                planned_ms: Some(HOUR),
                intention: "Draft".into(),
                goals: vec![NewGoal {
                    text: "Intro".into(),
                    todo_id: None,
                }],
                reference: Some(Reference {
                    source: "franziska".into(),
                    id: "7".into(),
                }),
                ..Default::default()
            },
        }
    }

    /// Minutes after local midnight of a time.
    fn minute_of(ts: i64) -> u32 {
        ((ts - time_on(day_of(ts), 0).unwrap()) / MIN) as u32
    }

    #[test]
    fn schedule_applies_from_today_or_from_tomorrow_when_its_time_has_passed() {
        let (_d, db) = open();
        let minute = minute_of(T0);
        let later = db.schedule_create(&weekly(minute + 30), T0).unwrap();
        let passed = db.schedule_create(&weekly(minute - 30), T0).unwrap();
        assert_eq!(later.from_day, day_of(T0));
        assert_eq!(passed.from_day, day_of(T0 + DAY));
        assert_eq!(later.name, "Writing");
        assert_eq!(later.created_by, USER);
        assert_eq!(db.schedules().unwrap(), vec![passed.clone(), later.clone()]);

        // Another name leaves the first day, turning on again sets it.
        let patch = |p: SchedulePatch, now| db.schedule_update(later.id, &p, now).unwrap();
        let renamed = patch(
            SchedulePatch {
                name: Some("Reading".into()),
                start_minute: Some(minute + 30),
                ..Default::default()
            },
            T0 + 3 * DAY,
        );
        assert_eq!(renamed.from_day, later.from_day);
        let off = SchedulePatch {
            enabled: Some(false),
            ..Default::default()
        };
        patch(off, T0);
        let on = SchedulePatch {
            enabled: Some(true),
            ..Default::default()
        };
        assert_eq!(patch(on, T0 + HOUR).from_day, day_of(T0 + DAY));
        let once = patch(
            SchedulePatch {
                day: Some(day_of(T0 + DAY)),
                ..Default::default()
            },
            T0,
        );
        assert_eq!((once.day, once.weekdays), (Some(day_of(T0 + DAY)), None));
    }

    #[test]
    fn schedule_refuses_what_cannot_start() {
        let (_d, db) = open();
        let minute = minute_of(T0);
        let past = NewSchedule {
            weekdays: None,
            day: Some(day_of(T0)),
            ..weekly(minute - 1)
        };
        for bad in [
            past,
            NewSchedule {
                day: Some(day_of(T0 + DAY)),
                ..weekly(60)
            },
            NewSchedule {
                weekdays: None,
                ..weekly(60)
            },
            NewSchedule {
                weekdays: Some(0),
                ..weekly(60)
            },
            NewSchedule {
                weekdays: None,
                day: Some(20260231),
                ..weekly(60)
            },
            weekly(24 * 60),
            NewSchedule {
                session: NewSession {
                    planned_ms: Some(MIN - 1),
                    ..Default::default()
                },
                ..weekly(60)
            },
            NewSchedule {
                session: NewSession {
                    project_id: Some(9),
                    ..Default::default()
                },
                ..weekly(60)
            },
        ] {
            assert!(
                matches!(db.schedule_create(&bad, T0), Err(Error::Invalid(_))),
                "{bad:?}"
            );
        }
        assert!(db.schedules().unwrap().is_empty());
        assert!(matches!(
            db.schedule_update(9, &SchedulePatch::default(), T0),
            Err(Error::NotFound)
        ));
        assert!(!db.schedule_delete(9).unwrap());
    }

    #[test]
    fn schedule_days_are_marked_and_a_day_starts_once() {
        let (_d, db) = open();
        let s = db.schedule_create(&weekly(60), T0).unwrap();
        let day = day_of(T0);
        let states = || -> Vec<DayState> {
            db.schedule_days(day, day)
                .unwrap()
                .iter()
                .map(|d| d.state)
                .collect()
        };
        db.schedule_mark(s.id, day, Some(DayState::Missed)).unwrap();
        // Taking a skip back leaves a missed day.
        db.schedule_mark(s.id, day, None).unwrap();
        assert_eq!(states(), vec![DayState::Missed]);
        db.schedule_mark(s.id, day, Some(DayState::Skipped))
            .unwrap();
        db.schedule_mark(s.id, day, Some(DayState::Missed)).unwrap();
        assert_eq!(states(), vec![DayState::Skipped]);
        db.schedule_mark(s.id, day, None).unwrap();
        assert!(states().is_empty());

        let from = StartedBy {
            schedule: Some((s.id, day)),
            ..Default::default()
        };
        let session = db.session_start(&s.session, from, T0).unwrap();
        assert_eq!(
            (session.schedule_id, session.schedule_day),
            (Some(s.id), Some(day))
        );
        assert_eq!(
            db.schedule_days(day, day).unwrap()[0].session_id,
            Some(session.id)
        );
        assert!(db.schedule_mark(s.id, day, None).is_err());
        db.session_finish(
            session.id,
            end_core::focus::SessionStatus::EndedEarly,
            T0 + MIN,
        )
        .unwrap();
        // Refused as a whole: neither a session nor an entry is made.
        assert!(db.session_start(&s.session, from, T0 + HOUR).is_err());
        assert_eq!(db.sessions(&Default::default()).unwrap().len(), 1);
        assert!(db.running().unwrap().is_empty());
    }

    #[test]
    fn schedule_history_brings_back_what_was_changed_and_deleted() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        let mut new = weekly(60);
        new.session.project_id = Some(p.id);
        let made = db.schedule_create(&new, T0).unwrap();
        let undo = |db: &TimeDb| {
            let journal = db.journal().unwrap();
            let request = journal.requests(1).unwrap()[0].id;
            let done = journal
                .undo_request(request, Origin::User, &TimeApplier::new(db))
                .unwrap();
            assert!(done.conflicts.is_empty(), "{done:?}");
        };
        let without_time = |s: Option<Schedule>| s.map(|s| Schedule { updated_ts: 0, ..s });

        assert!(db.schedule_delete(made.id).unwrap());
        undo(&db);
        assert_eq!(
            without_time(db.schedule(made.id).unwrap()),
            without_time(Some(made.clone()))
        );
        // Deleting the project clears it, undo brings it back.
        db.project_delete(p.id).unwrap();
        let cleared = db.schedule(made.id).unwrap().unwrap();
        assert_eq!(cleared.session.project_id, None);
        undo(&db);
        assert_eq!(
            db.schedule(made.id).unwrap().unwrap().session.project_id,
            Some(p.id)
        );
    }
}
