//! Focus sessions and their schedules. The recorder owns the running session and takes every
//! change to it over the pipe; finished sessions and schedules are read and written here, and the
//! recorder is told to read again.

use end_core::focus::{
    DayState, FocusAction, FocusOptions, FocusStatus, GoalChange, NewSchedule, Schedule,
    SchedulePatch, Session, SessionFilter, SessionPatch, SessionReport,
};
use end_core::ipc::{self, Request, Response};
use end_core::storage::day_of;
use end_core::{now_ms, plan};
use end_time::history::Origin;
use end_time::{Error, TimeDb};
use serde::Serialize;
use serde_json::{Value, json};

use super::history::{HISTORY_CHANGED, current_acting};
use super::{Data, Engine, Result};

const NOT_RUNNING: &str = "The recorder is not running. Start it to use focus sessions.";
const OLD_RECORDER: &str =
    "The running recorder is too old for focus sessions. Exit it and start it again.";

#[derive(Serialize, Debug)]
pub struct PlannedSession {
    pub schedule: Schedule,
    /// The next start; `None` when there is none or it is turned off.
    pub next_ts: Option<i64>,
    /// The next day it would start is skipped.
    pub skipped_day: Option<u32>,
}

#[derive(Serialize, Debug)]
pub struct LastSettings {
    pub planned_ms: Option<i64>,
    pub options: FocusOptions,
}

/// Only finished sessions are corrected here.
fn finished(db: &TimeDb, id: i64) -> end_time::Result<()> {
    match db.session(id)? {
        None => Err(Error::NotFound),
        Some(s) if s.status.is_active() => Err(Error::Invalid(
            "that focus session is still running; change it with the session actions".to_string(),
        )),
        Some(_) => Ok(()),
    }
}

impl Engine {
    /// Have the recorder read schedules, lists, to-dos and time goals again. A recorder that is
    /// off reads them when it starts.
    pub(super) fn reload_recorder(&self) {
        let _ = (self.inner.pipe)(Request::Reload);
    }

    /// A write the recorder has to hear of.
    pub(super) fn focus_write<T>(
        &self,
        what: &[Data],
        f: impl FnOnce(&TimeDb) -> end_time::Result<T>,
    ) -> Result<T> {
        let value = self.time(f)?;
        self.data_changed(what);
        self.reload_recorder();
        Ok(value)
    }

    /// [`Engine::focus_write`] for a removal: says nothing when there was nothing to remove.
    pub(super) fn focus_remove(
        &self,
        what: &[Data],
        f: impl FnOnce(&TimeDb) -> end_time::Result<bool>,
    ) -> Result<bool> {
        let removed = self.time(f)?;
        if removed {
            self.data_changed(what);
            self.reload_recorder();
        }
        Ok(removed)
    }

    /// Start or change the current session. `session` guards against changing another one.
    pub fn focus_action(&self, change: FocusAction, session: Option<i64>) -> Result<FocusStatus> {
        let by = current_acting().and_then(|a| match a.actor.origin {
            Origin::User => None,
            _ => Some(a.actor.name),
        });
        let request = Request::Focus {
            session,
            by,
            change,
        };
        let status = match (self.inner.pipe)(request) {
            Ok(Response::Ok { status }) => status,
            Ok(Response::Error { message }) if message == "unknown request" => {
                return Err(OLD_RECORDER.to_string());
            }
            Ok(Response::Error { message }) => return Err(message),
            Ok(_) => return Err("The recorder gave an unexpected answer.".into()),
            Err(e) if ipc::is_not_running(&e) => return Err(NOT_RUNNING.to_string()),
            Err(e) => return Err(format!("The recorder did not answer: {e}")),
        };
        // What the recorder changed: the session, its entry, a ticked to-do, a planned day.
        self.data_changed(&[
            Data::Sessions,
            Data::Schedules,
            Data::Entries,
            Data::Tags,
            Data::Todos,
        ]);
        let none: Value = json!({ "changes": [], "notice": null });
        self.emit(HISTORY_CHANGED, none);
        Ok(status.focus)
    }

    /// Sessions with their events and summaries, in the order of the filter.
    pub fn focus_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionReport>> {
        self.time(|db| {
            let now = now_ms();
            let mut out = Vec::new();
            for session in db.sessions(filter)? {
                out.extend(db.session_report(session.id, now)?);
            }
            Ok(out)
        })
    }

    pub fn focus_session(&self, id: i64) -> Result<Option<Session>> {
        self.time(|db| db.session(id))
    }

    pub fn focus_current(&self) -> Result<Option<Session>> {
        self.time(|db| db.session_current())
    }

    pub fn focus_session_edit(&self, id: i64, patch: &SessionPatch) -> Result<Session> {
        let what = [Data::Sessions, Data::Entries];
        self.focus_write(&what, |db| {
            finished(db, id)?;
            db.session_edit(id, patch, now_ms())
        })
    }

    /// A goal made from a to-do ticks the to-do, which the running session may share.
    pub fn focus_session_goal(&self, id: i64, change: &GoalChange) -> Result<Session> {
        self.focus_write(&[Data::Sessions, Data::Todos], |db| {
            finished(db, id)?;
            db.session_goal(id, change, now_ms())
        })
    }

    /// Its entries stay.
    pub fn focus_session_delete(&self, id: i64) -> Result<bool> {
        self.focus_remove(&[Data::Sessions, Data::Entries], |db| db.session_delete(id))
    }

    pub fn focus_last_settings(&self) -> Result<Option<LastSettings>> {
        self.time(|db| {
            Ok(db
                .session_last_settings()?
                .map(|(planned_ms, options)| LastSettings {
                    planned_ms,
                    options,
                }))
        })
    }

    pub fn focus_schedules(&self) -> Result<Vec<PlannedSession>> {
        self.time(|db| {
            let now = now_ms();
            let schedules = db.schedules()?;
            let days = db.schedule_days(day_of(now), 99_991_231)?;
            Ok(schedules
                .into_iter()
                .map(|schedule| {
                    let one = std::slice::from_ref(&schedule);
                    let next_ts = plan::next_start(one, &days, now).map(|n| n.start_ts);
                    let skipped_day =
                        plan::next_start(one, &[], now)
                            .map(|n| n.day)
                            .filter(|day| {
                                days.iter().any(|d| {
                                    d.schedule_id == schedule.id
                                        && d.day == *day
                                        && d.state == DayState::Skipped
                                })
                            });
                    PlannedSession {
                        schedule,
                        next_ts,
                        skipped_day,
                    }
                })
                .collect())
        })
    }

    pub fn focus_schedule_create(&self, new: &NewSchedule) -> Result<Schedule> {
        self.focus_write(&[Data::Schedules], |db| db.schedule_create(new, now_ms()))
    }

    pub fn focus_schedule_update(&self, id: i64, patch: &SchedulePatch) -> Result<Schedule> {
        self.focus_write(&[Data::Schedules], |db| {
            db.schedule_update(id, patch, now_ms())
        })
    }

    /// Leave a day out, or with `undo` take that back.
    pub fn focus_schedule_skip(&self, id: i64, day: u32, undo: bool) -> Result<()> {
        let state = (!undo).then_some(DayState::Skipped);
        self.focus_write(&[Data::Schedules], |db| db.schedule_mark(id, day, state))
    }

    pub fn focus_schedule_delete(&self, id: i64) -> Result<bool> {
        self.focus_remove(&[Data::Schedules], |db| db.schedule_delete(id))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use end_core::focus::{ListMode, NewBlockList};

    use super::*;
    use crate::engine::Pipe;
    use crate::engine::testutil::Events;

    #[test]
    fn history_focus_writes_have_sentences_and_tell_the_recorder() {
        let dir = tempfile::tempdir().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let pipe: Pipe = Arc::new({
            let seen = seen.clone();
            move |request| {
                seen.lock().unwrap().push(request);
                Err(std::io::ErrorKind::NotFound.into())
            }
        });
        let events = Arc::new(Events::default());
        let engine = Engine::new(dir.path().to_path_buf(), events.clone(), pipe);
        let reloads = || std::mem::take(&mut *seen.lock().unwrap()).len();

        let list = engine
            .block_list_create(&NewBlockList {
                name: "Social".into(),
                mode: ListMode::Block,
                items: Vec::new(),
            })
            .unwrap();
        events.take();
        assert!(engine.block_list_delete(list.id).unwrap());
        assert_eq!(reloads(), 2, "a recorder that is off is no error");
        let told = events.take();
        assert!(told.iter().any(|(name, v)| name == HISTORY_CHANGED
            && v["notice"].as_str() == Some("Deleted the list Social")));

        let ids: Vec<i64> = engine
            .time(|db| Ok(db.journal().unwrap().list(Default::default()).unwrap()))
            .unwrap()
            .iter()
            .map(|c| c.id.0)
            .take(1)
            .collect();
        engine.history_undo(&ids).unwrap();
        assert!(
            engine
                .block_lists()
                .unwrap()
                .iter()
                .any(|l| l.id == list.id)
        );
        assert_eq!(reloads(), 1, "an undo tells it too");

        assert_eq!(
            engine.focus_action(FocusAction::Pause, None).unwrap_err(),
            NOT_RUNNING
        );
    }
}
