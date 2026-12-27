//! Focus sessions: the record of each session with its goals and events, and the entries that
//! belong to it. Every transition is one transaction with everything it changes. Only the recorder
//! writes to a session that runs; finished ones are corrected and deleted by anyone, recorded in
//! the history.

use std::collections::HashSet;

use end_core::focus::{
    DayState, FocusOptions, Goal, GoalChange, MAX_GOALS, MAX_LINE_CHARS, MAX_SESSION_MS,
    MIN_SESSION_MS, NewGoal, NewSession, PauseKind, Reference, Session, SessionEvent,
    SessionEventKind, SessionFilter, SessionPatch, SessionReport, SessionStatus, SessionSummary,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::changes::{Changes, Kind, next_number};
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::intervals::{Interval, clip, union};
use crate::model::Entry;
use crate::{USER, entries, projects, tags};

/// Where a started session comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StartedBy {
    /// Written as started for this day in the same transaction; refused when the day already has
    /// a started session.
    pub schedule: Option<(i64, u32)>,
    /// The finished session this one goes on from. Its settings and open goals are copied by the
    /// caller. The entry begins at the later of that session's end and the end of the user's last
    /// entry, or at `now` when `after_break`.
    pub continues: Option<i64>,
    pub after_break: bool,
}

/// An event to write.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvent {
    pub ts: i64,
    pub kind: SessionEventKind,
    pub subject: String,
    pub note: String,
    pub until_ts: Option<i64>,
}

// ----- columns ----------------------------------------------------------------------------------

/// A unit variant as it is stored: its name in JSON.
pub(crate) fn name<T: Serialize>(value: &T) -> Result<String> {
    let json = to_json(value)?;
    Ok(json.trim_matches('"').to_string())
}

pub(crate) fn to_json<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).or_else(|e| invalid(format!("this could not be saved: {e}")))
}

pub(crate) fn from_json<T: DeserializeOwned>(column: usize, text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub(crate) fn from_name<T: DeserializeOwned>(column: usize, name: String) -> rusqlite::Result<T> {
    from_json(column, &format!("\"{name}\""))
}

// ----- what is asked for ------------------------------------------------------------------------

/// One line of at most [`MAX_LINE_CHARS`] characters, trimmed; may be empty.
pub(crate) fn line(text: &str, what: &str) -> Result<String> {
    let text = text.trim();
    if text.chars().any(char::is_control) {
        return invalid(format!("{what} must be one line"));
    }
    if text.chars().count() > MAX_LINE_CHARS {
        return invalid(format!(
            "{what} can have at most {MAX_LINE_CHARS} characters"
        ));
    }
    Ok(text.to_string())
}

fn todo_must_exist(conn: &Connection, id: Option<i64>) -> Result<()> {
    let Some(id) = id else {
        return Ok(());
    };
    let found: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM todos WHERE id = ?1)",
        params![id],
        |r| r.get(0),
    )?;
    if !found {
        return invalid(format!("to-do {id} does not exist"));
    }
    Ok(())
}

/// A goal made from a to-do may have no text of its own: it shows the to-do's title.
fn clean_goal(conn: &Connection, goal: &NewGoal) -> Result<NewGoal> {
    let text = line(&goal.text, "a goal")?;
    if text.is_empty() && goal.todo_id.is_none() {
        return invalid("a goal needs a text");
    }
    todo_must_exist(conn, goal.todo_id)?;
    Ok(NewGoal {
        text,
        todo_id: goal.todo_id,
    })
}

fn too_many_goals<T>() -> Result<T> {
    invalid(format!("a session can have at most {MAX_GOALS} goals"))
}

fn clean_options(options: &FocusOptions) -> Result<FocusOptions> {
    let times = [
        options.break_every_ms,
        options.break_ms,
        options.checkin_every_ms,
    ];
    if times.into_iter().flatten().any(|ms| ms <= 0) {
        return invalid("times for breaks and check-ins must be longer than nothing");
    }
    Ok(options.clone())
}

fn clean_reference(reference: Option<&Reference>) -> Result<Option<Reference>> {
    let Some(r) = reference else { return Ok(None) };
    let source = line(&r.source, "the source of a reference")?;
    let id = line(&r.id, "the id of a reference")?;
    if source.is_empty() || id.is_empty() {
        return invalid("a reference needs a source and an id");
    }
    Ok(Some(Reference { source, id }))
}

/// What is asked for, as it is stored; also what a schedule holds.
pub(crate) fn clean_new(conn: &Connection, new: &NewSession) -> Result<NewSession> {
    if new
        .planned_ms
        .is_some_and(|ms| !(MIN_SESSION_MS..=MAX_SESSION_MS).contains(&ms))
    {
        return invalid("a session lasts from 1 minute to 10 hours, or has no end");
    }
    if new.goals.len() > MAX_GOALS {
        return too_many_goals();
    }
    projects::must_exist(conn, new.project_id)?;
    todo_must_exist(conn, new.todo_id)?;
    Ok(NewSession {
        planned_ms: new.planned_ms,
        intention: line(&new.intention, "the intention")?,
        goals: new
            .goals
            .iter()
            .map(|g| clean_goal(conn, g))
            .collect::<Result<_>>()?,
        project_id: new.project_id,
        todo_id: new.todo_id,
        options: clean_options(&new.options)?,
        reference: clean_reference(new.reference.as_ref())?,
    })
}

// ----- rows -------------------------------------------------------------------------------------

const COLUMNS: &str = "id, status, started_ts, planned_ms, ends_ts, resumed_ts, paused_ts,
     pause_kind, pause_until, paused_left_ms, focused_ms, ended_ts, finish_no, intention,
     project_id, todo_id, continues_id, schedule_id, schedule_day, options, ref_source, ref_id,
     created_by, updated_ts";

fn row_to_session(r: &rusqlite::Row) -> rusqlite::Result<Session> {
    let pause_kind: Option<String> = r.get(7)?;
    let options: String = r.get(19)?;
    let reference: (Option<String>, Option<String>) = (r.get(20)?, r.get(21)?);
    Ok(Session {
        id: r.get(0)?,
        status: from_name(1, r.get(1)?)?,
        started_ts: r.get(2)?,
        planned_ms: r.get(3)?,
        ends_ts: r.get(4)?,
        resumed_ts: r.get(5)?,
        paused_ts: r.get(6)?,
        pause_kind: pause_kind.map(|k| from_name(7, k)).transpose()?,
        pause_until: r.get(8)?,
        paused_left_ms: r.get(9)?,
        focused_ms: r.get(10)?,
        ended_ts: r.get(11)?,
        finish_no: r.get(12)?,
        intention: r.get(13)?,
        goals: Vec::new(),
        project_id: r.get(14)?,
        todo_id: r.get(15)?,
        continues_id: r.get(16)?,
        schedule_id: r.get(17)?,
        schedule_day: r.get(18)?,
        options: from_json(19, &options)?,
        reference: match reference {
            (Some(source), Some(id)) => Some(Reference { source, id }),
            _ => None,
        },
        created_by: r.get(22)?,
        updated_ts: r.get(23)?,
    })
}

fn goals_of(conn: &Connection, session: i64) -> Result<Vec<Goal>> {
    let mut stmt = conn.prepare_cached(
        "SELECT g.id, COALESCE(NULLIF(g.text, ''), t.title, ''),
                CASE WHEN g.todo_id IS NULL THEN g.done_ts ELSE t.done_ts END, g.todo_id
         FROM focus_goals g LEFT JOIN todos t ON t.id = g.todo_id
         WHERE g.session_id = ?1 ORDER BY g.position, g.id",
    )?;
    let rows = stmt.query_map(params![session], |r| {
        Ok(Goal {
            id: r.get(0)?,
            text: r.get(1)?,
            done_ts: r.get(2)?,
            todo_id: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn get(conn: &Connection, id: i64) -> Result<Option<Session>> {
    let found = conn
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM focus_sessions WHERE id = ?1"
        ))?
        .query_row(params![id], row_to_session)
        .optional()?;
    let Some(mut session) = found else {
        return Ok(None);
    };
    session.goals = goals_of(conn, id)?;
    Ok(Some(session))
}

fn must_get(conn: &Connection, id: i64) -> Result<Session> {
    get(conn, id)?.ok_or(Error::NotFound)
}

fn active(conn: &Connection, id: i64) -> Result<Session> {
    let s = must_get(conn, id)?;
    if !s.status.is_active() {
        return invalid("that focus session has ended");
    }
    Ok(s)
}

fn current_id(conn: &Connection) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT id FROM focus_sessions WHERE status IN ('running', 'paused')")?
        .query_row([], |r| r.get(0))
        .optional()?)
}

/// What became of a schedule on a day.
pub(crate) fn day_state(conn: &Connection, schedule: i64, day: u32) -> Result<Option<DayState>> {
    Ok(conn
        .prepare_cached(
            "SELECT state FROM focus_schedule_days WHERE schedule_id = ?1 AND day = ?2",
        )?
        .query_row(params![schedule, day], |r| from_name(0, r.get(0)?))
        .optional()?)
}

fn add_event(conn: &Connection, session: i64, e: &NewEvent) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO focus_events (session_id, ts, kind, subject, note, until_ts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?
    .execute(params![
        session,
        e.ts,
        name(&e.kind)?,
        e.subject,
        e.note,
        e.until_ts
    ])?;
    Ok(())
}

fn event(ts: i64, kind: SessionEventKind, note: String, until_ts: Option<i64>) -> NewEvent {
    NewEvent {
        ts,
        kind,
        subject: String::new(),
        note,
        until_ts,
    }
}

fn add_goal(conn: &Connection, session: i64, goal: &NewGoal) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO focus_goals (session_id, position, text, todo_id)
         SELECT ?1, COALESCE(MAX(position), -1) + 1, ?2, ?3
         FROM focus_goals WHERE session_id = ?1",
    )?
    .execute(params![session, goal.text, goal.todo_id])?;
    Ok(())
}

/// Start the user's timer for the session, ending the one that runs.
fn start_entry(
    conn: &Connection,
    changes: &mut Changes,
    s: &Session,
    creator: &str,
    (start_ts, now): (i64, i64),
    tags: Vec<String>,
) -> Result<()> {
    entries::stop_running(conn, changes, USER, now)?;
    entries::insert(
        conn,
        changes,
        &Entry {
            start_ts,
            project_id: s.project_id,
            description: s.intention.clone(),
            owner: USER.to_string(),
            created_by: creator.to_string(),
            created_ts: now,
            updated_ts: now,
            session_id: Some(s.id),
            todo_id: s.todo_id,
            tags,
            ..Entry::default()
        },
    )?;
    Ok(())
}

/// Where the entry of a session that goes on from `old` begins: at the later of that session's end
/// and the end of the user's last entry, at `now` while a timer runs.
fn continued_from(conn: &Connection, old: i64, now: i64) -> Result<i64> {
    let old = must_get(conn, old)?;
    let Some(ended) = old.ended_ts else {
        return invalid("that focus session has not ended");
    };
    if entries::running_id(conn, USER)?.is_some() {
        return Ok(now);
    }
    let last: Option<i64> = conn.query_row(
        "SELECT MAX(end_ts) FROM entries WHERE owner = ?1",
        params![USER],
        |r| r.get(0),
    )?;
    Ok(ended.max(last.unwrap_or(ended)).min(now))
}

/// The stretches of a session without a pause, up to `end`.
fn stretches(s: &Session, events: &[SessionEvent], end: i64) -> Vec<Interval> {
    let mut out = Vec::new();
    let mut from = Some(s.started_ts);
    for e in events {
        match e.kind {
            SessionEventKind::Paused => out.extend(from.take().map(|f| (f, e.ts))),
            SessionEventKind::Resumed => from = from.or(Some(e.ts)),
            _ => {}
        }
    }
    out.extend(from.map(|f| (f, end)));
    out.retain(|(a, b)| b > a);
    out
}

impl TimeDb {
    /// Who writes entries of a session: the agent, or "focus" for the user.
    fn entry_creator(&self) -> String {
        self.agent_name().unwrap_or_else(|| "focus".to_string())
    }

    /// The running or paused session.
    pub fn session_current(&self) -> Result<Option<Session>> {
        // One transaction, so that the goals belong to the row that was read.
        let tx = self.conn.unchecked_transaction()?;
        match current_id(&tx)? {
            Some(id) => get(&tx, id),
            None => Ok(None),
        }
    }

    pub fn session(&self, id: i64) -> Result<Option<Session>> {
        get(&self.conn, id)
    }

    pub fn sessions(&self, filter: &SessionFilter) -> Result<Vec<Session>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM focus_sessions
             WHERE (?1 IS NULL OR started_ts >= ?1) AND (?2 IS NULL OR started_ts < ?2)
               AND (?3 IS NULL OR finish_no > ?3)
             ORDER BY CASE WHEN ?3 IS NULL THEN 0 ELSE finish_no END, started_ts DESC, id DESC
             LIMIT ?4"
        ))?;
        let limit = filter.limit.map_or(-1, i64::from);
        let mut sessions = stmt
            .query_map(
                params![filter.from, filter.to, filter.after_no, limit],
                row_to_session,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for s in &mut sessions {
            s.goals = goals_of(&self.conn, s.id)?;
        }
        Ok(sessions)
    }

    pub fn session_events(&self, id: i64) -> Result<Vec<SessionEvent>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, ts, kind, subject, note, until_ts FROM focus_events
             WHERE session_id = ?1 ORDER BY ts, id",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok(SessionEvent {
                id: r.get(0)?,
                session_id: id,
                ts: r.get(1)?,
                kind: from_name(2, r.get(2)?)?,
                subject: r.get(3)?,
                note: r.get(4)?,
                until_ts: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A session with its events and summary at `now`.
    pub fn session_report(&self, id: i64, now: i64) -> Result<Option<SessionReport>> {
        let Some(session) = self.session(id)? else {
            return Ok(None);
        };
        let events = self.session_events(id)?;
        let summary = self.summary(&session, &events, now)?;
        Ok(Some(SessionReport {
            session,
            events,
            summary,
        }))
    }

    fn summary(&self, s: &Session, events: &[SessionEvent], now: i64) -> Result<SessionSummary> {
        let end = s
            .ended_ts
            .unwrap_or_else(|| s.ends_ts.map_or(now, |end| now.min(end)));
        let mut out = SessionSummary {
            planned_ms: s.planned_ms,
            elapsed_ms: (end - s.started_ts).max(0),
            focused_ms: s.focused_at(now),
            goals_done: s.goals.iter().filter(|g| g.done_ts.is_some()).count() as u32,
            goals_total: s.goals.len() as u32,
            ..Default::default()
        };
        let mut pause = None;
        for e in events {
            match (e.kind, e.note.as_str()) {
                (SessionEventKind::Blocked, _) => out.blocked += 1,
                (SessionEventKind::Allowed, _) => out.allowed += 1,
                (SessionEventKind::Checkin, "on_track") => out.on_track += 1,
                (SessionEventKind::Checkin, "sidetracked") => out.sidetracked += 1,
                (SessionEventKind::Paused, "break") => {
                    out.breaks += 1;
                    pause = Some(e.ts);
                }
                (SessionEventKind::Resumed, _) => {
                    out.break_ms += pause.take().map_or(0, |from| (e.ts - from).max(0));
                }
                _ => {}
            }
        }
        out.break_ms += pause.map_or(0, |from| (end - from).max(0));

        let spans = self.spans_between(s.started_ts, end)?;
        let sorter = self.sorter()?;
        let mut app: Option<&str> = None;
        for (from, to) in stretches(s, events, end) {
            let mut covered = Vec::new();
            for span in &spans {
                let Some((a, b)) = clip(span.start_ts, span.end_ts, from, to) else {
                    continue;
                };
                covered.push((a, b));
                if s.project_id.is_some() && sorter.project_of(span) == s.project_id {
                    out.in_project_ms += b - a;
                } else {
                    out.elsewhere_ms += b - a;
                }
                if app.replace(&span.app).is_some_and(|last| last != span.app) {
                    out.switches += 1;
                }
            }
            let recorded: i64 = union(covered).iter().map(|(a, b)| b - a).sum();
            out.away_ms += to - from - recorded;
        }
        Ok(out)
    }

    /// Start a session made by this record's actor, and the user's timer with it (a running one
    /// ends at `now`). Refused while another is running or paused.
    pub fn session_start(&self, new: &NewSession, from: StartedBy, now: i64) -> Result<Session> {
        let creator = self.entry_creator();
        let created_by = self.agent_name().unwrap_or_else(|| USER.to_string());
        self.journaled(|c, changes| {
            if current_id(c)?.is_some() {
                return invalid("a focus session is already running; end it first");
            }
            let new = clean_new(c, new)?;
            if let Some((schedule, day)) = from.schedule
                && day_state(c, schedule, day)? == Some(DayState::Started)
            {
                return invalid("that planned session has already started");
            }
            let begin = match from.continues {
                Some(old) => {
                    let begin = continued_from(c, old, now)?;
                    if from.after_break { now } else { begin }
                }
                None => now,
            };
            c.prepare_cached(
                "INSERT INTO focus_sessions
                     (status, started_ts, planned_ms, ends_ts, resumed_ts, intention, project_id,
                      todo_id, continues_id, schedule_id, schedule_day, last_seen_ts, options,
                      ref_source, ref_id, created_by, updated_ts)
                 VALUES ('running', ?1, ?2, ?3, ?1, ?4, ?5, ?6, ?7, ?8, ?9, ?1, ?10, ?11, ?12,
                         ?13, ?1)",
            )?
            .execute(params![
                now,
                new.planned_ms,
                new.planned_ms.map(|ms| now + ms),
                new.intention,
                new.project_id,
                new.todo_id,
                from.continues,
                from.schedule.map(|s| s.0),
                from.schedule.map(|s| s.1),
                to_json(&new.options)?,
                new.reference.as_ref().map(|r| &r.source),
                new.reference.as_ref().map(|r| &r.id),
                created_by,
            ])?;
            let id = c.last_insert_rowid();
            for goal in &new.goals {
                add_goal(c, id, goal)?;
            }
            if let Some((schedule, day)) = from.schedule {
                c.execute(
                    "INSERT INTO focus_schedule_days (schedule_id, day, state, session_id)
                     VALUES (?1, ?2, 'started', ?3)
                     ON CONFLICT (schedule_id, day) DO UPDATE SET state = 'started',
                         session_id = ?3",
                    params![schedule, day, id],
                )?;
            }
            let session = must_get(c, id)?;
            changes.title("Started a focus session");
            start_entry(c, changes, &session, &creator, (begin, now), Vec::new())?;
            Ok(session)
        })
    }

    /// Pause at `at` (not later than now): its running entry ends there. `until`: end of a break.
    pub fn session_pause(
        &self,
        id: i64,
        kind: PauseKind,
        at: i64,
        until: Option<i64>,
    ) -> Result<Session> {
        self.journaled(|c, changes| {
            let s = active(c, id)?;
            if s.status == SessionStatus::Paused {
                return invalid("the focus session is already paused");
            }
            let resumed = s.resumed_ts.unwrap_or(s.started_ts);
            let at = s.ends_ts.map_or(at, |end| at.min(end)).max(resumed);
            c.prepare_cached(
                "UPDATE focus_sessions SET status = 'paused', focused_ms = ?2, paused_ts = ?3,
                     pause_kind = ?4, pause_until = ?5, paused_left_ms = ?6, ends_ts = NULL,
                     resumed_ts = NULL, last_seen_ts = ?3, updated_ts = ?3
                 WHERE id = ?1",
            )?
            .execute(params![
                id,
                s.focused_ms + (at - resumed),
                at,
                name(&kind)?,
                until,
                s.ends_ts.map(|end| end - at),
            ])?;
            add_event(
                c,
                id,
                &event(at, SessionEventKind::Paused, name(&kind)?, until),
            )?;
            changes.title("Paused the focus session");
            entries::stop_of_session(c, changes, id, at)?;
            must_get(c, id)
        })
    }

    /// Go on: the end moves by the pause and a like entry starts.
    pub fn session_resume(&self, id: i64, now: i64) -> Result<Session> {
        let creator = self.entry_creator();
        self.journaled(|c, changes| {
            let s = active(c, id)?;
            if s.status == SessionStatus::Running {
                return invalid("the focus session is not paused");
            }
            c.prepare_cached(
                "UPDATE focus_sessions SET status = 'running', resumed_ts = ?2, ends_ts = ?3,
                     paused_ts = NULL, pause_kind = NULL, pause_until = NULL,
                     paused_left_ms = NULL, last_seen_ts = ?2, updated_ts = ?2
                 WHERE id = ?1",
            )?
            .execute(params![id, now, s.paused_left_ms.map(|left| now + left)])?;
            add_event(
                c,
                id,
                &event(now, SessionEventKind::Resumed, String::new(), None),
            )?;
            // Tags the user gave the session's timer go on with it.
            let last: Option<i64> = c
                .query_row(
                    "SELECT id FROM entries WHERE session_id = ?1 ORDER BY start_ts DESC, id DESC",
                    params![id],
                    |r| r.get(0),
                )
                .optional()?;
            let tags = last.map(|e| tags::of_entry(c, e)).transpose()?;
            changes.title("Resumed the focus session");
            let s = must_get(c, id)?;
            start_entry(
                c,
                changes,
                &s,
                &creator,
                (now, now),
                tags.unwrap_or_default(),
            )?;
            Ok(s)
        })
    }

    /// Give the session another end (`None`: no end), running or paused; writes the event. While
    /// paused, the time from `now` to `ends_ts` is what is left.
    pub fn session_set_end(&self, id: i64, ends_ts: Option<i64>, now: i64) -> Result<Session> {
        self.write(|c| {
            let s = active(c, id)?;
            let left = ends_ts.map(|end| end - now);
            if left.is_some_and(|left| left <= 0) {
                return invalid("the end must be later than now");
            }
            let planned = left.map(|left| s.focused_at(now) + left);
            if planned.is_some_and(|ms| ms > MAX_SESSION_MS) {
                return invalid("a session can last at most 10 hours");
            }
            let paused = s.status == SessionStatus::Paused;
            c.prepare_cached(
                "UPDATE focus_sessions SET planned_ms = ?2, ends_ts = ?3, paused_left_ms = ?4,
                     updated_ts = ?5
                 WHERE id = ?1",
            )?
            .execute(params![
                id,
                planned,
                ends_ts.filter(|_| !paused),
                left.filter(|_| paused),
                now
            ])?;
            add_event(
                c,
                id,
                &event(now, SessionEventKind::TimeChanged, String::new(), ends_ts),
            )?;
            must_get(c, id)
        })
    }

    /// The clock was set by this much: the end and the start of the present stretch move with it.
    pub fn session_shift(&self, id: i64, by_ms: i64) -> Result<Session> {
        self.write(|c| {
            active(c, id)?;
            c.execute(
                "UPDATE focus_sessions SET ends_ts = ends_ts + ?2, resumed_ts = resumed_ts + ?2,
                     pause_until = pause_until + ?2
                 WHERE id = ?1",
                params![id, by_ms],
            )?;
            must_get(c, id)
        })
    }

    /// Finish at `at` with the next finish number; its running entry ends there. Finishing what is
    /// finished changes nothing.
    pub fn session_finish(&self, id: i64, status: SessionStatus, at: i64) -> Result<Session> {
        if status.is_active() {
            return invalid("a session is finished as completed or ended early");
        }
        self.journaled(|c, changes| {
            let s = must_get(c, id)?;
            if !s.status.is_active() {
                return Ok(s);
            }
            // A paused session ended when it was paused; one with a length not after its end.
            let (ended, focused) = match s.resumed_ts {
                Some(resumed) => {
                    let ended = s.ends_ts.map_or(at, |end| at.min(end)).max(resumed);
                    (ended, s.focused_ms + (ended - resumed))
                }
                None => (s.paused_ts.unwrap_or(at), s.focused_ms),
            };
            let number = next_number(c, "finish_no")?;
            c.prepare_cached(
                "UPDATE focus_sessions SET status = ?2, ended_ts = ?3, focused_ms = ?4,
                     finish_no = ?5, ends_ts = NULL, resumed_ts = NULL, paused_ts = NULL,
                     pause_kind = NULL, pause_until = NULL, paused_left_ms = NULL, updated_ts = ?3
                 WHERE id = ?1",
            )?
            .execute(params![id, name(&status)?, ended, focused, number])?;
            changes.title("Finished the focus session");
            entries::stop_of_session(c, changes, id, ended)?;
            must_get(c, id)
        })
    }

    /// Change intention, project, options or reference. The running entry follows the intention and
    /// the project. In the history when the session is finished.
    pub fn session_edit(&self, id: i64, patch: &SessionPatch, now: i64) -> Result<Session> {
        self.journaled(|c, changes| {
            let mut s = must_get(c, id)?;
            // A running session counts as absent, so this records nothing for one.
            changes.touch(c, Kind::Session, id)?;
            if let Some(intention) = &patch.intention {
                s.intention = line(intention, "the intention")?;
            }
            if let Some(project) = patch.project_id {
                projects::must_exist(c, project)?;
                s.project_id = project;
            }
            if let Some(options) = &patch.options {
                s.options = clean_options(options)?;
            }
            if let Some(reference) = &patch.reference {
                s.reference = clean_reference(reference.as_ref())?;
            }
            c.prepare_cached(
                "UPDATE focus_sessions SET intention = ?2, project_id = ?3, options = ?4,
                     ref_source = ?5, ref_id = ?6, updated_ts = ?7
                 WHERE id = ?1",
            )?
            .execute(params![
                id,
                s.intention,
                s.project_id,
                to_json(&s.options)?,
                s.reference.as_ref().map(|r| &r.source),
                s.reference.as_ref().map(|r| &r.id),
                now
            ])?;
            let followed = patch.intention.is_some() || patch.project_id.is_some();
            if followed && let Some(entry) = entries::running_of_session(c, id)? {
                changes.touch(c, Kind::Entry, entry)?;
                c.execute(
                    "UPDATE entries SET description = ?2, project_id = ?3, updated_ts = ?4
                     WHERE id = ?1",
                    params![entry, s.intention, s.project_id, now],
                )?;
            }
            must_get(c, id)
        })
    }

    /// Change goals. A goal made from a to-do ticks the to-do.
    pub fn session_goal(&self, id: i64, change: &GoalChange, now: i64) -> Result<Session> {
        self.journaled(|c, changes| {
            let s = must_get(c, id)?;
            changes.touch(c, Kind::Session, id)?;
            let goal = |goal: i64| {
                s.goals
                    .iter()
                    .find(|g| g.id == goal)
                    .ok_or_else(|| Error::Invalid("that goal is not there any more".into()))
            };
            match change {
                GoalChange::Add { new } => {
                    if s.goals.len() >= MAX_GOALS {
                        return too_many_goals();
                    }
                    add_goal(c, id, &clean_goal(c, new)?)?;
                }
                GoalChange::Edit { id: target, text } => {
                    let todo_id = goal(*target)?.todo_id;
                    let text = line(text, "a goal")?;
                    let new = clean_goal(c, &NewGoal { text, todo_id })?;
                    c.execute(
                        "UPDATE focus_goals SET text = ?2 WHERE id = ?1",
                        params![target, new.text],
                    )?;
                }
                GoalChange::Done { id: target, done } => {
                    let g = goal(*target)?;
                    let done_ts = done.then_some(now);
                    match g.todo_id {
                        _ if g.done_ts.is_some() == *done => {}
                        Some(todo) => {
                            changes.touch(c, Kind::Todo, todo)?;
                            c.execute(
                                "UPDATE todos SET done_ts = ?2, updated_ts = ?3, change_no = ?4
                                 WHERE id = ?1",
                                params![todo, done_ts, now, next_number(c, "change_no")?],
                            )?;
                        }
                        None => {
                            c.execute(
                                "UPDATE focus_goals SET done_ts = ?2 WHERE id = ?1",
                                params![target, done_ts],
                            )?;
                        }
                    }
                }
                GoalChange::Remove { id: target } => {
                    goal(*target)?;
                    c.execute("DELETE FROM focus_goals WHERE id = ?1", params![target])?;
                }
            }
            c.execute(
                "UPDATE focus_sessions SET updated_ts = ?2 WHERE id = ?1",
                params![id, now],
            )?;
            must_get(c, id)
        })
    }

    pub fn session_events_add(&self, id: i64, events: &[NewEvent]) -> Result<()> {
        self.write(|c| {
            must_get(c, id)?;
            events.iter().try_for_each(|e| add_event(c, id, e))
        })
    }

    /// Note that the user was there at `ts`; what an open session falls back to after a crash.
    pub fn session_seen(&self, id: i64, ts: i64) -> Result<()> {
        self.conn
            .prepare_cached(
                "UPDATE focus_sessions SET last_seen_ts = ?2
                 WHERE id = ?1 AND status IN ('running', 'paused')",
            )?
            .execute(params![id, ts])?;
        Ok(())
    }

    /// The last noted presence.
    pub fn session_last_seen(&self, id: i64) -> Result<Option<i64>> {
        let seen: Option<Option<i64>> = self
            .conn
            .prepare_cached("SELECT last_seen_ts FROM focus_sessions WHERE id = ?1")?
            .query_row(params![id], |r| r.get(0))
            .optional()?;
        Ok(seen.flatten())
    }

    /// Delete a finished session with its goals and events; its entries stay. False when unknown,
    /// an error while it runs.
    pub fn session_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            let Some(s) = get(c, id)? else {
                return Ok(false);
            };
            if s.status.is_active() {
                return invalid("end the focus session before deleting it");
            }
            // The entries are named first and changed here, so that undo links them again.
            let linked: HashSet<i64> = c
                .prepare("SELECT id FROM entries WHERE session_id = ?1")?
                .query_map(params![id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for entry in linked {
                changes.touch(c, Kind::Entry, entry)?;
            }
            changes.touch(c, Kind::Session, id)?;
            c.execute(
                "UPDATE entries SET session_id = NULL WHERE session_id = ?1",
                params![id],
            )?;
            // Goals and events go with the row.
            c.execute("DELETE FROM focus_sessions WHERE id = ?1", params![id])?;
            Ok(true)
        })
    }

    /// Length and options of the session started last, for "start with the last settings".
    pub fn session_last_settings(&self) -> Result<Option<(Option<i64>, FocusOptions)>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT planned_ms, options FROM focus_sessions
                 ORDER BY started_ts DESC, id DESC LIMIT 1",
            )?
            .query_row([], |r| {
                let options: String = r.get(1)?;
                Ok((r.get(0)?, from_json(1, &options)?))
            })
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testutil::*;
    use crate::entries::testutil::timer;
    use crate::history::Origin;
    use crate::spans::testutil::span;
    use crate::{ActivityGroup, Actor, NewRule, NewTimer, OwnerFilter, RuleField, TimeApplier};

    fn new(planned: Option<i64>, intention: &str) -> NewSession {
        NewSession {
            planned_ms: planned,
            intention: intention.into(),
            ..Default::default()
        }
    }

    fn goal(text: &str) -> NewGoal {
        NewGoal {
            text: text.into(),
            todo_id: None,
        }
    }

    fn start(db: &TimeDb, new: &NewSession, now: i64) -> Session {
        db.session_start(new, StartedBy::default(), now).unwrap()
    }

    fn entries(db: &TimeDb) -> Vec<Entry> {
        db.entries_between(T0 - DAY, T0 + DAY, &OwnerFilter::All)
            .unwrap()
    }

    fn times(db: &TimeDb) -> Vec<(i64, Option<i64>, Option<i64>)> {
        entries(db)
            .iter()
            .map(|e| (e.start_ts - T0, e.end_ts.map(|t| t - T0), e.session_id))
            .collect()
    }

    fn todo(db: &TimeDb) -> i64 {
        db.conn
            .execute(
                "INSERT INTO todos (title, position, created_ts, updated_ts, change_no, created_by)
                 VALUES ('Send it', 0, 0, 0, 0, 'user')",
                [],
            )
            .unwrap();
        db.conn.last_insert_rowid()
    }

    fn undo(db: &TimeDb) {
        let journal = db.journal().unwrap();
        let request = journal.requests(1).unwrap()[0].id;
        let done = journal
            .undo_request(request, Origin::User, &TimeApplier::new(db))
            .unwrap();
        assert!(done.conflicts.is_empty(), "{done:?}");
    }

    #[test]
    fn focus_entries_name_their_session_and_a_pause_splits_them() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        let before = db.timer_start(&timer(USER), T0 - MIN).unwrap();
        let mut asked = new(Some(HOUR), " Write ");
        asked.project_id = Some(p.id);
        let s = start(&db, &asked, T0);
        assert_eq!(db.entry(before.id).unwrap().unwrap().end_ts, Some(T0));
        assert_eq!(s.ends_ts, Some(T0 + HOUR));
        assert_eq!(s.intention, "Write");
        assert_eq!(db.session_current().unwrap(), Some(s.clone()));
        assert!(db.session_start(&asked, StartedBy::default(), T0).is_err());
        let first = &entries(&db)[1];
        assert_eq!(
            (
                first.description.as_str(),
                first.project_id,
                first.created_by.as_str()
            ),
            ("Write", Some(p.id), "focus")
        );

        let paused = db
            .session_pause(s.id, PauseKind::User, T0 + 10 * MIN, None)
            .unwrap();
        assert_eq!(paused.left_at(T0 + 20 * MIN), Some(50 * MIN));
        assert_eq!(paused.focused_ms, 10 * MIN);
        assert!(db.running().unwrap().is_empty());
        let back = db.session_resume(s.id, T0 + 20 * MIN).unwrap();
        assert_eq!(back.ends_ts, Some(T0 + 70 * MIN));
        let done = db
            .session_finish(s.id, SessionStatus::Completed, T0 + 3 * HOUR)
            .unwrap();
        // Dated to its end, whenever it is noticed.
        assert_eq!(done.ended_ts, Some(T0 + 70 * MIN));
        assert_eq!((done.focused_ms, done.finish_no), (HOUR, Some(1)));
        assert_eq!(
            db.session_finish(s.id, SessionStatus::EndedEarly, T0 + 4 * HOUR)
                .unwrap(),
            done
        );
        assert_eq!(
            times(&db)[1..],
            [
                (0, Some(10 * MIN), Some(s.id)),
                (20 * MIN, Some(70 * MIN), Some(s.id))
            ]
        );
        assert_eq!(db.session_current().unwrap(), None);
    }

    #[test]
    fn focus_leaves_a_timer_the_user_started_meanwhile_alone() {
        let (_d, db) = open();
        let s = start(&db, &new(None, ""), T0);
        let own = db.timer_start(&timer(USER), T0 + MIN).unwrap();
        db.session_pause(s.id, PauseKind::User, T0 + 2 * MIN, None)
            .unwrap();
        assert_eq!(db.running().unwrap(), vec![own.clone()]);
        // Resuming replaces it, as starting does.
        db.session_resume(s.id, T0 + 3 * MIN).unwrap();
        assert_eq!(
            db.entry(own.id).unwrap().unwrap().end_ts,
            Some(T0 + 3 * MIN)
        );
        let own = db
            .timer_start(
                &NewTimer {
                    description: "other".into(),
                    ..timer(USER)
                },
                T0 + 4 * MIN,
            )
            .unwrap();
        db.session_finish(s.id, SessionStatus::Completed, T0 + 5 * MIN)
            .unwrap();
        assert_eq!(db.running().unwrap(), vec![own]);
    }

    #[test]
    fn focus_paused_session_ends_at_its_pause() {
        let (_d, db) = open();
        let s = start(&db, &new(Some(HOUR), ""), T0);
        db.session_pause(s.id, PauseKind::Away, T0 + 10 * MIN, None)
            .unwrap();
        let done = db
            .session_finish(s.id, SessionStatus::EndedEarly, T0 + HOUR)
            .unwrap();
        assert_eq!(done.ended_ts, Some(T0 + 10 * MIN));
        assert_eq!(done.status, SessionStatus::EndedEarly);
    }

    #[test]
    fn focus_time_is_given_taken_and_moved_with_the_clock() {
        let (_d, db) = open();
        let s = start(&db, &new(Some(HOUR), ""), T0);
        let longer = db
            .session_set_end(s.id, Some(T0 + 90 * MIN), T0 + MIN)
            .unwrap();
        assert_eq!(longer.planned_ms, Some(90 * MIN));
        for bad in [T0, T0 + 11 * HOUR] {
            assert!(db.session_set_end(s.id, Some(bad), T0 + MIN).is_err());
        }
        let shifted = db.session_shift(s.id, HOUR).unwrap();
        assert_eq!(
            (shifted.ends_ts, shifted.resumed_ts),
            (Some(T0 + 150 * MIN), Some(T0 + HOUR))
        );
        db.session_pause(s.id, PauseKind::User, T0 + 70 * MIN, None)
            .unwrap();
        let paused = db
            .session_set_end(s.id, Some(T0 + 100 * MIN), T0 + 80 * MIN)
            .unwrap();
        assert_eq!(
            (paused.ends_ts, paused.paused_left_ms),
            (None, Some(20 * MIN))
        );
        assert_eq!(paused.planned_ms, Some(30 * MIN));
        let open_ended = db.session_set_end(s.id, None, T0 + 80 * MIN).unwrap();
        assert_eq!(
            (open_ended.planned_ms, open_ended.paused_left_ms),
            (None, None)
        );
        let kinds: Vec<_> = db
            .session_events(s.id)
            .unwrap()
            .iter()
            .map(|e| e.kind)
            .collect();
        assert_eq!(kinds.len(), 4);
        db.session_seen(s.id, T0 + 5 * MIN).unwrap();
        assert_eq!(db.session_last_seen(s.id).unwrap(), Some(T0 + 5 * MIN));
        assert_eq!(db.session_last_settings().unwrap().unwrap().0, None);
    }

    #[test]
    fn focus_continuing_begins_where_the_last_ended_and_overlaps_nothing() {
        let (_d, db) = open();
        let first = start(&db, &new(Some(HOUR), "a"), T0);
        let go_on = |old: &Session, after_break, now| {
            let from = StartedBy {
                continues: Some(old.id),
                after_break,
                ..Default::default()
            };
            db.session_start(&new(Some(HOUR), "a"), from, now).unwrap()
        };
        let end = |s: &Session, at| {
            db.session_finish(s.id, SessionStatus::Completed, at)
                .unwrap()
        };
        end(&first, T0 + HOUR);
        let second = go_on(&first, false, T0 + HOUR + 5 * MIN);
        assert_eq!(second.continues_id, Some(first.id));
        // The length counts from the click, the entry from the old end.
        assert_eq!(second.ends_ts, Some(T0 + 2 * HOUR + 5 * MIN));
        assert_eq!(times(&db)[1], (HOUR, None, Some(second.id)));
        end(&second, T0 + 2 * HOUR);

        // A timer used since then moves the begin to where it ended.
        db.timer_start(&timer(USER), T0 + 2 * HOUR + MIN).unwrap();
        db.timer_stop(USER, T0 + 2 * HOUR + 3 * MIN).unwrap();
        let third = go_on(&second, false, T0 + 2 * HOUR + 5 * MIN);
        assert_eq!(times(&db)[3].0, 2 * HOUR + 3 * MIN);
        end(&third, T0 + 3 * HOUR);
        let fourth = go_on(&third, true, T0 + 3 * HOUR + 10 * MIN);
        assert_eq!(times(&db)[4].0, 3 * HOUR + 10 * MIN);
        end(&fourth, T0 + 4 * HOUR);

        let all = entries(&db);
        assert!(
            all.windows(2)
                .all(|w| w[0].end_ts.unwrap() <= w[1].start_ts)
        );
    }

    #[test]
    fn focus_goals_follow_their_to_do_and_are_limited() {
        let (_d, db) = open();
        let todo = todo(&db);
        let mut asked = new(None, "");
        asked.goals = vec![
            goal(" Intro "),
            NewGoal {
                text: String::new(),
                todo_id: Some(todo),
            },
        ];
        let s = start(&db, &asked, T0);
        assert_eq!(
            s.goals.iter().map(|g| g.text.as_str()).collect::<Vec<_>>(),
            ["Intro", "Send it"]
        );
        let change = |c: GoalChange| db.session_goal(s.id, &c, T0 + MIN);
        let done = change(GoalChange::Done {
            id: s.goals[1].id,
            done: true,
        })
        .unwrap();
        assert_eq!(done.goals[1].done_ts, Some(T0 + MIN));
        let row: (Option<i64>, i64, i64) = db
            .conn
            .query_row(
                "SELECT done_ts, updated_ts, change_no FROM todos WHERE id = ?1",
                [todo],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, (Some(T0 + MIN), T0 + MIN, 1));
        let edited = change(GoalChange::Edit {
            id: s.goals[0].id,
            text: "Outline".into(),
        })
        .unwrap();
        assert_eq!(edited.goals[0].text, "Outline");
        let removed = change(GoalChange::Remove { id: s.goals[0].id }).unwrap();
        assert_eq!(removed.goals.len(), 1);
        for n in 1..MAX_GOALS {
            change(GoalChange::Add {
                new: goal(&n.to_string()),
            })
            .unwrap();
        }
        for bad in [
            GoalChange::Add { new: goal("more") },
            GoalChange::Edit {
                id: s.goals[0].id,
                text: "gone".into(),
            },
        ] {
            assert!(matches!(change(bad), Err(Error::Invalid(_))));
        }
        for bad in [
            new(Some(MIN - 1), ""),
            new(Some(MAX_SESSION_MS + 1), ""),
            new(None, &"x".repeat(MAX_LINE_CHARS + 1)),
            new(None, "two\nlines"),
        ] {
            assert!(clean_new(&db.conn, &bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn focus_edits_reach_the_running_entry() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        let s = start(&db, &new(None, "a"), T0);
        let patch = SessionPatch {
            intention: Some("b".into()),
            project_id: Some(Some(p.id)),
            ..Default::default()
        };
        db.session_edit(s.id, &patch, T0 + MIN).unwrap();
        let running = db.running().unwrap().remove(0);
        assert_eq!(
            (running.description.as_str(), running.project_id),
            ("b", Some(p.id))
        );
    }

    #[test]
    fn focus_numbers_stay_unique_and_history_brings_back_edits_and_deletion() {
        let (_d, db) = open();
        let mut asked = new(Some(HOUR), "a");
        asked.goals = vec![goal("one")];
        let s = start(&db, &asked, T0);
        let done = db
            .session_finish(s.id, SessionStatus::Completed, T0 + HOUR)
            .unwrap();
        let events = db.session_events(s.id).unwrap();
        let without_time = |s: Option<Session>| s.map(|s| Session { updated_ts: 0, ..s });
        let same = |db: &TimeDb| {
            assert_eq!(
                without_time(db.session(s.id).unwrap()),
                without_time(Some(done.clone()))
            );
        };

        let patch = SessionPatch {
            intention: Some("b".into()),
            ..Default::default()
        };
        db.session_edit(s.id, &patch, T0 + 2 * HOUR).unwrap();
        undo(&db);
        same(&db);
        let tick = GoalChange::Done {
            id: done.goals[0].id,
            done: true,
        };
        db.session_goal(s.id, &tick, T0 + 2 * HOUR).unwrap();
        undo(&db);
        same(&db);

        assert!(db.session_delete(s.id).unwrap());
        assert!(!db.session_delete(s.id).unwrap());
        assert_eq!(entries(&db)[0].session_id, None);
        let next = start(&db, &new(None, ""), T0 + 3 * HOUR);
        assert!(db.session_delete(next.id).is_err());
        let next = db
            .session_finish(next.id, SessionStatus::Completed, T0 + 4 * HOUR)
            .unwrap();
        assert_eq!(next.finish_no, Some(2));
        // The deletion is two requests back from the newest.
        let journal = db.journal().unwrap();
        let request = journal
            .requests(10)
            .unwrap()
            .into_iter()
            .find(|r| r.text.starts_with("Deleted"))
            .unwrap()
            .id;
        journal
            .undo_request(request, Origin::User, &TimeApplier::new(&db))
            .unwrap();
        same(&db);
        assert_eq!(db.session_events(s.id).unwrap(), events);
        assert_eq!(entries(&db)[0].session_id, Some(s.id));
        let after = SessionFilter {
            after_no: Some(0),
            ..Default::default()
        };
        assert_eq!(
            db.sessions(&after)
                .unwrap()
                .iter()
                .map(|s| s.finish_no)
                .collect::<Vec<_>>(),
            [Some(1), Some(2)]
        );
        assert_eq!(
            db.sessions(&SessionFilter::default()).unwrap()[0].id,
            next.id
        );
    }

    #[test]
    fn focus_summary_equals_the_reports_for_the_same_time() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        db.rule_create(&NewRule {
            project_id: p.id,
            field: RuleField::App,
            pattern: "code".into(),
            priority: 0,
            enabled: true,
        })
        .unwrap();
        span(&db, T0 - 5 * MIN, T0 + 10 * MIN, "code.exe", "a");
        span(&db, T0 + 10 * MIN, T0 + 25 * MIN, "chat.exe", "b");
        span(&db, T0 + 30 * MIN, T0 + 80 * MIN, "code.exe", "c");
        let mut asked = new(Some(HOUR), "");
        asked.project_id = Some(p.id);
        let s = start(&db, &asked, T0);
        db.session_pause(s.id, PauseKind::Break, T0 + 20 * MIN, None)
            .unwrap();
        db.session_resume(s.id, T0 + 40 * MIN).unwrap();
        db.session_events_add(
            s.id,
            &[event(
                T0 + 50 * MIN,
                SessionEventKind::Blocked,
                String::new(),
                None,
            )],
        )
        .unwrap();
        let report = db.session_report(s.id, T0 + 3 * HOUR).unwrap().unwrap();
        let sum = report.summary;
        let of = |from, to| -> (i64, i64) {
            let totals = db
                .activity_summary(T0 + from, T0 + to, ActivityGroup::Project)
                .unwrap();
            let ms = |project| {
                totals
                    .iter()
                    .filter(|t| t.project_id == project)
                    .map(|t| t.ms)
                    .sum::<i64>()
            };
            (ms(Some(p.id)), ms(None))
        };
        // The unpaused stretches: to 20 minutes, and from 40 to the end at 80.
        let (a, b) = (of(0, 20 * MIN), of(40 * MIN, 80 * MIN));
        assert_eq!(
            (sum.in_project_ms, sum.elsewhere_ms),
            (a.0 + b.0, a.1 + b.1)
        );
        assert_eq!(
            (sum.in_project_ms, sum.elsewhere_ms, sum.away_ms),
            (50 * MIN, 10 * MIN, 0)
        );
        assert_eq!((sum.switches, sum.blocked), (2, 1));
        assert_eq!((sum.breaks, sum.break_ms), (1, 20 * MIN));
        assert_eq!((sum.focused_ms, sum.elapsed_ms), (HOUR, 80 * MIN));
    }

    #[test]
    fn focus_agent_is_named_on_what_it_starts() {
        let (_d, db) = open();
        db.set_actor(Actor::agent("Helper"));
        let s = start(&db, &new(None, ""), T0);
        assert_eq!(s.created_by, "Helper");
        assert_eq!(entries(&db)[0].created_by, "Helper");
    }

    #[test]
    fn focus_busy_or_refused_leaves_nothing_half_done() {
        let (dir, db) = open();
        db.set_busy_timeout(std::time::Duration::from_millis(20))
            .unwrap();
        let s = start(&db, &new(Some(HOUR), ""), T0);
        let other = Connection::open(dir.path().join("time.db")).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        assert!(
            db.session_pause(s.id, PauseKind::User, T0 + MIN, None)
                .is_err()
        );
        assert!(
            db.session_finish(s.id, SessionStatus::Completed, T0 + MIN)
                .is_err()
        );
        other.execute_batch("ROLLBACK").unwrap();
        assert_eq!(db.session_current().unwrap(), Some(s.clone()));
        assert!(db.session_events(s.id).unwrap().is_empty());
        assert_eq!(db.running().unwrap().len(), 1);

        // The entry is the last step: when it fails, the session stays as it was.
        db.conn
            .execute_batch(
                "CREATE TRIGGER no_entry BEFORE UPDATE ON entries
                 BEGIN SELECT RAISE(ABORT, 'no'); END",
            )
            .unwrap();
        assert!(
            db.session_finish(s.id, SessionStatus::Completed, T0 + MIN)
                .is_err()
        );
        assert_eq!(db.session_current().unwrap(), Some(s));
        db.conn.execute_batch("DROP TRIGGER no_entry").unwrap();
        let s = db.session_current().unwrap().unwrap();
        let done = db
            .session_finish(s.id, SessionStatus::Completed, T0 + HOUR)
            .unwrap();
        // The number of the failed attempt was rolled back with it.
        assert_eq!(done.finish_no, Some(1));
    }
}
