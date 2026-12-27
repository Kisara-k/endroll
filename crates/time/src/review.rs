//! Figures and the page of one day, computed from periods, entries and sessions when asked.

use std::collections::{BTreeMap, HashMap};

use chrono::{Local, TimeZone, Timelike};
use end_core::focus::{
    DayReview, Figures, ProjectShare, Session, SessionEvent, SessionEventKind, SessionFilter,
    SessionStatus, Stretch, TodoFilter,
};
use end_core::plan;

use crate::days::local_day_range;
use crate::db::TimeDb;
use crate::error::{Result, invalid};
use crate::intervals::{Interval, clip};
use crate::model::{EntryFilter, OwnerFilter, Span};
use crate::reports::NO_PROJECT_LABEL;
use crate::sorter::Sorter;

const HOUR_MS: i64 = 3_600_000;
/// Other activity of up to this long is part of a stretch on one project.
const INTERRUPTION_MS: i64 = 60_000;
/// How long before the range a session that reaches into it can have started.
const SESSION_REACH_MS: i64 = 2 * 24 * HOUR_MS;

/// The longest time on one project in periods ordered by start. A longer interruption, by other
/// activity or by time away, ends it.
fn longest(spans: &[Span], sorter: &Sorter, from: i64, to: i64) -> Option<Stretch> {
    let mut open: HashMap<i64, Interval> = HashMap::new();
    let mut best: Option<Stretch> = None;
    for span in spans {
        let Some((start, end)) = clip(span.start_ts, span.end_ts, from, to) else {
            continue;
        };
        let Some(project_id) = sorter.project_of(span) else {
            continue;
        };
        let stretch = open.entry(project_id).or_insert((start, end));
        if start - stretch.1 > INTERRUPTION_MS {
            *stretch = (start, end);
        }
        stretch.1 = stretch.1.max(end);
        let ms = stretch.1 - stretch.0;
        if best.as_ref().is_none_or(|b| ms > b.ms) {
            best = Some(Stretch {
                from_ts: stretch.0,
                to_ts: stretch.1,
                ms,
                project_id,
            });
        }
    }
    best
}

/// Changes from one application to another per hour of active time.
fn switches_per_hour(spans: &[Span], from: i64, to: i64) -> Option<f64> {
    let (mut switches, mut active, mut last) = (0u32, 0i64, None::<&str>);
    for span in spans {
        let Some((start, end)) = clip(span.start_ts, span.end_ts, from, to) else {
            continue;
        };
        active += end - start;
        switches += u32::from(last.is_some_and(|app| app != span.app));
        last = Some(&span.app);
    }
    (active > 0).then(|| f64::from(switches) * HOUR_MS as f64 / active as f64)
}

/// The times of a session without its pauses, up to `now`.
fn focused(session: &Session, events: &[SessionEvent], now: i64) -> Vec<Interval> {
    let end = session.ended_ts.unwrap_or_else(|| match session.status {
        SessionStatus::Paused => session.paused_ts.unwrap_or(now),
        _ => session.ends_ts.map_or(now, |end| end.min(now)),
    });
    let mut out = Vec::new();
    let mut since = Some(session.started_ts);
    for event in events {
        match event.kind {
            SessionEventKind::Paused => {
                if let Some(from) = since.take() {
                    out.push((from, event.ts.min(end)));
                }
            }
            SessionEventKind::Resumed => since = since.or(Some(event.ts)),
            _ => {}
        }
    }
    if let Some(from) = since {
        out.push((from, end));
    }
    out.retain(|(from, to)| to > from);
    out
}

/// The local hour of a time, and where that hour ends.
fn local_hour(ts: i64) -> (usize, i64) {
    let Some(time) = Local.timestamp_millis_opt(ts).single() else {
        return (0, ts + HOUR_MS);
    };
    let into =
        i64::from(time.minute()) * 60_000 + i64::from(time.second()) * 1000 + ts.rem_euclid(1000);
    (time.hour() as usize, ts - into + HOUR_MS)
}

/// The session side of the figures of `[from, to)`: finished sessions that started in it, and
/// the focused time inside it of every session.
fn session_figures(
    figures: &mut Figures,
    sessions: &[(Session, Vec<SessionEvent>)],
    (from, to): Interval,
    now: i64,
    hour_of: &dyn Fn(i64) -> (usize, i64),
) {
    figures.focus_by_hour = vec![0; 24];
    for (session, events) in sessions {
        if (from..to).contains(&session.started_ts) && !session.status.is_active() {
            match session.status {
                SessionStatus::Completed => figures.sessions_completed += 1,
                _ => figures.sessions_ended_early += 1,
            }
            if let Some(planned) = session.planned_ms {
                figures.planned_ms += planned;
                figures.planned_focused_ms += session.focused_ms;
            }
        }
        for (start, end) in focused(session, events, now) {
            let Some((mut at, end)) = clip(start, end, from, to.min(now)) else {
                continue;
            };
            while at < end {
                let (hour, next) = hour_of(at);
                let next = next.min(end);
                figures.focus_by_hour[hour.min(23)] += next - at;
                at = next;
            }
        }
    }
}

impl TimeDb {
    /// Figures of `[from, to)`; what is still going on counts up to `now`.
    pub fn figures(&self, from: i64, to: i64, now: i64) -> Result<Figures> {
        let until = to.min(now);
        let spans = self.spans_between(from, until)?;
        let mut figures = Figures {
            longest: longest(&spans, &self.sorter()?, from, until),
            switches_per_hour: switches_per_hour(&spans, from, until),
            ..Figures::default()
        };
        let filter = SessionFilter {
            from: Some(from.saturating_sub(SESSION_REACH_MS)),
            to: Some(to),
            ..SessionFilter::default()
        };
        let mut sessions = Vec::new();
        for session in self.sessions(&filter)? {
            let events = self.session_events(session.id)?;
            sessions.push((session, events));
        }
        session_figures(&mut figures, &sessions, (from, to), now, &local_hour);
        Ok(figures)
    }

    /// Everything the page of the local day YYYYMMDD shows.
    pub fn day_review(&self, day: u32, now: i64) -> Result<DayReview> {
        let (from, to) = local_day_range(day);
        if from >= to {
            return invalid(format!("{day} is not a date."));
        }
        let mut out = DayReview {
            day,
            from_ts: from,
            to_ts: to,
            ..DayReview::default()
        };

        let projects: HashMap<i64, (String, bool)> = self
            .projects(true)?
            .into_iter()
            .map(|p| (p.id, (p.name, p.is_break)))
            .collect();
        let mut shares: BTreeMap<Option<i64>, (i64, i64)> = BTreeMap::new();
        let sorter = self.sorter()?;
        for span in self.spans_between(from, to)? {
            let Some((start, end)) = clip(span.start_ts, span.end_ts, from, to) else {
                continue;
            };
            let ms = end - start;
            let project = sorter.project_of(&span);
            shares.entry(project).or_default().0 += ms;
            if project.is_some_and(|id| projects.get(&id).is_some_and(|p| p.1)) {
                out.break_ms += ms;
                continue;
            }
            out.active_ms += ms;
            if span.passive {
                out.passive_ms += ms;
            }
            if project.is_none() {
                out.unsorted_ms += ms;
            }
        }
        let user = EntryFilter::owner(OwnerFilter::User);
        for total in self.entry_summary_filtered(from, to, &user, now)? {
            shares.entry(total.project_id).or_default().1 += total.ms;
            out.entries_ms += total.ms;
        }
        out.projects = shares
            .into_iter()
            .map(|(project_id, (activity_ms, entries_ms))| {
                let (name, is_break) = project_id
                    .and_then(|id| projects.get(&id).cloned())
                    .unwrap_or_else(|| (NO_PROJECT_LABEL.to_string(), false));
                ProjectShare {
                    project_id,
                    name,
                    activity_ms,
                    entries_ms,
                    is_break,
                }
            })
            .collect();
        out.projects
            .sort_by_key(|p| std::cmp::Reverse((p.activity_ms, p.entries_ms)));

        let filter = SessionFilter {
            from: Some(from),
            to: Some(to),
            ..SessionFilter::default()
        };
        let mut sessions = self.sessions(&filter)?;
        sessions.sort_by_key(|s| (s.started_ts, s.id));
        for session in sessions {
            out.sessions.extend(self.session_report(session.id, now)?);
        }
        // The day as it stands now, or as it stood at its end.
        if now >= from {
            let at = now.min(to - 1);
            out.missed = plan::missed(&self.schedules()?, &self.schedule_days(day, day)?, at);
            out.goals = self.goal_progress(at)?;
        }
        out.todos_done = self.todos(&TodoFilter::default())?;
        out.todos_done
            .retain(|t| t.done_ts.is_some_and(|done| (from..to).contains(&done)));
        out.todos_done.sort_by_key(|t| (t.done_ts, t.id));
        out.figures = self.figures(from, to, now)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use end_core::focus::{FocusOptions, NewTimeGoal, NewTodo, TodoPatch};
    use end_core::focus::{GoalDirection, GoalField, GoalPeriod};

    use super::*;
    use crate::db::testutil::*;
    use crate::spans::testutil::span;
    use crate::{NewEntry, NewRule, ProjectPatch, RuleField, USER};

    fn utc_hour(ts: i64) -> (usize, i64) {
        let hour = ts.div_euclid(HOUR_MS);
        (hour.rem_euclid(24) as usize, (hour + 1) * HOUR_MS)
    }

    fn project(db: &TimeDb, name: &str, app: &str) -> i64 {
        let id = db.project_create(name, None, T0).unwrap().id;
        db.rule_create(&NewRule {
            project_id: id,
            field: RuleField::App,
            pattern: app.into(),
            priority: 0,
            enabled: true,
        })
        .unwrap();
        id
    }

    fn session(status: SessionStatus, start: i64, end: Option<i64>) -> Session {
        Session {
            id: 1,
            status,
            started_ts: start,
            planned_ms: Some(HOUR),
            ends_ts: None,
            resumed_ts: None,
            paused_ts: None,
            pause_kind: None,
            pause_until: None,
            focused_ms: 40 * MIN,
            paused_left_ms: None,
            ended_ts: end,
            finish_no: None,
            intention: String::new(),
            goals: Vec::new(),
            project_id: None,
            todo_id: None,
            continues_id: None,
            schedule_id: None,
            schedule_day: None,
            options: FocusOptions::default(),
            reference: None,
            created_by: USER.into(),
            updated_ts: 0,
        }
    }

    fn event(ts: i64, kind: SessionEventKind) -> SessionEvent {
        SessionEvent {
            id: 0,
            session_id: 1,
            ts,
            kind,
            subject: String::new(),
            note: String::new(),
            until_ts: None,
        }
    }

    #[test]
    fn figures_longest_stretch_allows_a_minute_of_something_else() {
        let (_d, db) = open();
        let work = project(&db, "Work", "code");
        let play = project(&db, "Play", "game");
        span(&db, T0, T0 + 10 * MIN, "code.exe", "a");
        span(&db, T0 + 10 * MIN, T0 + 11 * MIN, "game.exe", "g");
        span(&db, T0 + 11 * MIN, T0 + 20 * MIN, "code.exe", "b");
        // Away for two minutes.
        span(&db, T0 + 22 * MIN, T0 + 30 * MIN, "code.exe", "c");
        span(&db, T0 + 30 * MIN, T0 + 45 * MIN, "game.exe", "h");
        let longest = db.figures(T0, T0 + HOUR, T0 + HOUR).unwrap().longest;
        let longest = longest.unwrap();
        assert_eq!(
            (longest.project_id, longest.from_ts, longest.ms),
            (work, T0, 20 * MIN)
        );
        // What is still going on counts up to now; the range clips.
        let later = db.figures(T0 + 30 * MIN, T0 + HOUR, T0 + 40 * MIN).unwrap();
        let later = later.longest.unwrap();
        assert_eq!((later.project_id, later.ms), (play, 10 * MIN));
    }

    #[test]
    fn figures_switches_are_per_hour_of_active_time() {
        let (_d, db) = open();
        let empty = db.figures(T0, T0 + HOUR, T0 + HOUR).unwrap();
        assert_eq!((empty.switches_per_hour, empty.longest), (None, None));
        assert_eq!(empty.focus_by_hour, vec![0; 24]);
        span(&db, T0, T0 + 10 * MIN, "a.exe", "1");
        span(&db, T0 + 10 * MIN, T0 + 15 * MIN, "a.exe", "2");
        span(&db, T0 + 15 * MIN, T0 + 20 * MIN, "b.exe", "3");
        span(&db, T0 + 30 * MIN, T0 + 40 * MIN, "a.exe", "4");
        let figures = db.figures(T0, T0 + HOUR, T0 + HOUR).unwrap();
        assert_eq!(figures.switches_per_hour, Some(4.0));
    }

    #[test]
    fn figures_sessions_count_without_pauses_by_hour() {
        // T0 is 12:00 UTC.
        let done = session(SessionStatus::Completed, T0 + 30 * MIN, Some(T0 + 90 * MIN));
        let events = vec![
            event(T0 + 50 * MIN, SessionEventKind::Paused),
            event(T0 + 70 * MIN, SessionEventKind::Resumed),
        ];
        let early = Session {
            planned_ms: None,
            ..session(
                SessionStatus::EndedEarly,
                T0 + 2 * HOUR,
                Some(T0 + 3 * HOUR),
            )
        };
        let paused = Session {
            paused_ts: Some(T0 + 4 * HOUR + 10 * MIN),
            ..session(SessionStatus::Paused, T0 + 4 * HOUR, None)
        };
        let before = session(SessionStatus::Completed, T0 - 10 * MIN, Some(T0 + 10 * MIN));
        let mut figures = Figures::default();
        session_figures(
            &mut figures,
            &[
                (done, events),
                (early, vec![]),
                (paused, vec![]),
                (before, vec![]),
            ],
            (T0, T0 + DAY),
            T0 + 5 * HOUR,
            &utc_hour,
        );
        assert_eq!(
            (figures.sessions_completed, figures.sessions_ended_early),
            (1, 1)
        );
        assert_eq!(
            (figures.planned_ms, figures.planned_focused_ms),
            (HOUR, 40 * MIN)
        );
        let hours = &figures.focus_by_hour[12..17];
        assert_eq!(hours, [30 * MIN, 20 * MIN, HOUR, 0, 10 * MIN]);
    }

    #[test]
    fn review_of_a_day_agrees_with_its_parts() {
        let (_d, db) = open();
        let day = 20260615;
        let (from, _) = local_day_range(day);
        let at = from + 9 * HOUR;
        let work = project(&db, "Work", "code");
        let rest = project(&db, "Rest", "video");
        let patch = ProjectPatch {
            is_break: Some(true),
            ..Default::default()
        };
        db.project_update(rest, &patch).unwrap();
        span(&db, at, at + 30 * MIN, "code.exe", "a");
        span(&db, at + 30 * MIN, at + 40 * MIN, "video.exe", "v");
        span(&db, at + 40 * MIN, at + 45 * MIN, "other.exe", "o");
        let entry = |owner: &str| NewEntry {
            start_ts: at,
            end_ts: Some(at + HOUR),
            project_id: Some(work),
            description: String::new(),
            owner: owner.into(),
            created_by: owner.into(),
            tags: Vec::new(),
        };
        db.entry_add(&entry(USER), at).unwrap();
        db.entry_add(&entry("franziska"), at).unwrap();
        let todo = db
            .todo_add(
                &NewTodo {
                    title: "t".into(),
                    ..Default::default()
                },
                at,
            )
            .unwrap();
        let done = TodoPatch {
            done: Some(true),
            ..Default::default()
        };
        db.todo_update(todo.id, &done, at + MIN).unwrap();
        db.time_goal_create(&NewTimeGoal {
            direction: GoalDirection::AtLeast,
            ms: HOUR,
            per: GoalPeriod::Day,
            field: GoalField::Project,
            value: work.to_string(),
            block: false,
        })
        .unwrap();

        let r = db.day_review(day, from + DAY * 2).unwrap();
        assert_eq!(
            (r.active_ms, r.break_ms, r.unsorted_ms, r.entries_ms),
            (35 * MIN, 10 * MIN, 5 * MIN, HOUR)
        );
        let shares: Vec<_> = r
            .projects
            .iter()
            .map(|p| (p.name.as_str(), p.activity_ms, p.entries_ms, p.is_break))
            .collect();
        assert_eq!(
            shares,
            [
                ("Work", 30 * MIN, HOUR, false),
                ("Rest", 10 * MIN, 0, true),
                (NO_PROJECT_LABEL, 5 * MIN, 0, false)
            ]
        );
        assert_eq!(r.todos_done.len(), 1);
        assert_eq!(r.goals[0].used_ms, 30 * MIN);
        assert_eq!(r.figures.longest.unwrap().ms, 30 * MIN);
        assert!(db.day_review(20261341, from).is_err());
    }

    #[test]
    #[ignore = "needs T1"]
    fn review_lists_the_sessions_of_the_day() {
        let (_d, db) = open();
        let (from, _) = local_day_range(20260615);
        db.conn
            .execute(
                "INSERT INTO focus_sessions
                     (status, started_ts, planned_ms, focused_ms, ended_ts, finish_no,
                      created_by, updated_ts)
                 VALUES ('completed', ?1, ?2, ?2, ?1 + ?2, 1, 'user', ?1)",
                rusqlite::params![from + 9 * HOUR, HOUR],
            )
            .unwrap();
        let r = db.day_review(20260615, from + DAY).unwrap();
        assert_eq!(r.sessions.len(), 1);
        assert_eq!(r.figures.sessions_completed, 1);
        assert_eq!(r.figures.focus_by_hour.iter().sum::<i64>(), HOUR);
    }
}
