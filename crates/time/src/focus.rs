//! Focus sessions: the record of each session with its goals and events, and the entries that
//! belong to it. Every transition is one transaction with everything it changes. Only the recorder
//! writes to a session that runs; finished ones are corrected and deleted by anyone, recorded in
//! the history.

use end_core::focus::{
    FocusOptions, GoalChange, NewSession, PauseKind, Session, SessionEvent, SessionEventKind,
    SessionFilter, SessionPatch, SessionReport, SessionStatus,
};

use crate::db::TimeDb;
use crate::error::{Result, invalid};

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

impl TimeDb {
    /// The running or paused session.
    pub fn session_current(&self) -> Result<Option<Session>> {
        Ok(None)
    }

    pub fn session(&self, _id: i64) -> Result<Option<Session>> {
        Ok(None)
    }

    pub fn sessions(&self, _filter: &SessionFilter) -> Result<Vec<Session>> {
        Ok(Vec::new())
    }

    pub fn session_events(&self, _id: i64) -> Result<Vec<SessionEvent>> {
        Ok(Vec::new())
    }

    /// A session with its events and summary at `now`.
    pub fn session_report(&self, _id: i64, _now: i64) -> Result<Option<SessionReport>> {
        Ok(None)
    }

    /// Start a session made by this record's actor, and the user's timer with it (a running one
    /// ends at `now`). Refused while another is running or paused.
    pub fn session_start(&self, _new: &NewSession, _from: StartedBy, _now: i64) -> Result<Session> {
        invalid("not available yet")
    }

    /// Pause at `at` (not later than now): its running entry ends there. `until`: end of a break.
    pub fn session_pause(
        &self,
        _id: i64,
        _kind: PauseKind,
        _at: i64,
        _until: Option<i64>,
    ) -> Result<Session> {
        invalid("not available yet")
    }

    /// Go on: the end moves by the pause and a like entry starts.
    pub fn session_resume(&self, _id: i64, _now: i64) -> Result<Session> {
        invalid("not available yet")
    }

    /// Give the session another end (`None`: no end), running or paused; writes the event.
    pub fn session_set_end(&self, _id: i64, _ends_ts: Option<i64>, _now: i64) -> Result<Session> {
        invalid("not available yet")
    }

    /// The clock was set by this much: the end and the start of the present stretch move with it.
    pub fn session_shift(&self, _id: i64, _by_ms: i64) -> Result<Session> {
        invalid("not available yet")
    }

    /// Finish at `at` with the next finish number; its running entry ends there. Finishing what is
    /// finished changes nothing.
    pub fn session_finish(&self, _id: i64, _status: SessionStatus, _at: i64) -> Result<Session> {
        invalid("not available yet")
    }

    /// Change intention, project, options or reference. The running entry follows the intention and
    /// the project. In the history when the session is finished.
    pub fn session_edit(&self, _id: i64, _patch: &SessionPatch, _now: i64) -> Result<Session> {
        invalid("not available yet")
    }

    /// Change goals. A goal made from a to-do ticks the to-do.
    pub fn session_goal(&self, _id: i64, _change: &GoalChange, _now: i64) -> Result<Session> {
        invalid("not available yet")
    }

    pub fn session_events_add(&self, _id: i64, _events: &[NewEvent]) -> Result<()> {
        invalid("not available yet")
    }

    /// Note that the user was there at `ts`; what an open session falls back to after a crash.
    pub fn session_seen(&self, _id: i64, _ts: i64) -> Result<()> {
        invalid("not available yet")
    }

    /// The last noted presence.
    pub fn session_last_seen(&self, _id: i64) -> Result<Option<i64>> {
        Ok(None)
    }

    /// Delete a finished session with its goals and events; its entries stay. False when unknown,
    /// an error while it runs.
    pub fn session_delete(&self, _id: i64) -> Result<bool> {
        invalid("not available yet")
    }

    /// Length and options of the session started last, for "start with the last settings".
    pub fn session_last_settings(&self) -> Result<Option<(Option<i64>, FocusOptions)>> {
        Ok(None)
    }
}
