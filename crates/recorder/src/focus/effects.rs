//! What the focus thread works with, as two small traits: the time record and everything of
//! Windows and the other threads. Tests stand in for both.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use end_core::Settings;
use end_core::browser::SitePolicy;
use end_core::focus::{
    BlockList, DayState, FocusStatus, GoalChange, GoalProgress, NewSession, Schedule, ScheduleDay,
    Session, SessionEvent, SessionFilter, SessionPatch, TimeGoal,
};
use end_time::history::Origin;
use end_time::{Actor, NewEvent, Project, Sorter, StartedBy, TimeDb};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

use super::machine::Change;
use crate::prompt::Ask;
use crate::shared::Shared;
use crate::windows::{self, AppWindow, Closing};

/// Longest wait for another program's write.
const BUSY_TIMEOUT: Duration = Duration::from_millis(250);

type Result<T> = std::result::Result<T, String>;

pub trait Record {
    /// Who writes from now on: the agent of this name, or the user.
    fn actor(&mut self, by: Option<&str>);
    fn seed_break_project(&mut self, now: i64) -> Result<()>;
    fn current(&mut self) -> Result<Option<Session>>;
    /// The session started last, when it is finished.
    fn newest_finished(&mut self) -> Result<Option<Session>>;
    fn events(&mut self, id: i64) -> Result<Vec<SessionEvent>>;
    /// The last recorded presence during the session: noted by it, or activity.
    fn last_presence(&mut self, session: &Session, now: i64) -> Result<Option<i64>>;
    fn start(&mut self, new: &NewSession, from: StartedBy, now: i64) -> Result<Session>;
    fn apply(&mut self, id: i64, change: Change, now: i64) -> Result<Session>;
    fn edit(&mut self, id: i64, patch: &SessionPatch, now: i64) -> Result<Session>;
    fn goal(&mut self, id: i64, change: &GoalChange, now: i64) -> Result<Session>;
    fn add_event(&mut self, id: i64, event: &NewEvent) -> Result<()>;
    fn seen(&mut self, id: i64, ts: i64) -> Result<()>;
    /// The schedules and what is recorded of `today`.
    fn plans(&mut self, today: u32) -> Result<(Vec<Schedule>, Vec<ScheduleDay>)>;
    fn mark(&mut self, id: i64, day: u32, state: Option<DayState>) -> Result<()>;
    fn list(&mut self, id: i64) -> Result<Option<BlockList>>;
    fn projects(&mut self) -> Result<Vec<Project>>;
    fn sorter(&mut self) -> Result<Sorter>;
    fn time_goals(&mut self) -> Result<Vec<TimeGoal>>;
    fn progress(&mut self, now: i64) -> Result<Vec<GoalProgress>>;
    /// Note that a limit is told in the period from `from_ts`; false when it was before.
    fn limit_told(&mut self, id: i64, from_ts: i64) -> Result<bool>;
}

/// `time.db`, opened by the focus thread for itself.
pub struct DbRecord {
    path: PathBuf,
    db: Option<TimeDb>,
    actor: Actor,
}

fn user() -> Actor {
    Actor::new(Origin::User, "focus")
}

fn text(e: end_time::Error) -> String {
    let busy = e.is_busy();
    let text = e.to_string();
    // Another program held the record for longer than the focus thread waits. The history file
    // beside it says so only in words.
    if busy || text.ends_with("database is locked") {
        super::BUSY.to_string()
    } else {
        text
    }
}

impl DbRecord {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            db: None,
            actor: user(),
        }
    }

    /// Opened at the first use, and again after a failure to open.
    fn db(&mut self) -> Result<&TimeDb> {
        let db = match self.db.take() {
            Some(db) => db,
            None => {
                let db = TimeDb::open(&self.path)
                    .map_err(|e| format!("The time record could not be opened: {e}"))?;
                db.set_busy_timeout(BUSY_TIMEOUT).map_err(text)?;
                db.set_actor(self.actor.clone());
                db
            }
        };
        Ok(self.db.insert(db))
    }
}

impl Record for DbRecord {
    fn actor(&mut self, by: Option<&str>) {
        self.actor = by.map_or_else(user, Actor::agent);
        if let Some(db) = &self.db {
            db.set_actor(self.actor.clone());
        }
    }

    fn seed_break_project(&mut self, now: i64) -> Result<()> {
        self.db()?.seed_break_project(now).map_err(text)
    }

    fn current(&mut self) -> Result<Option<Session>> {
        self.db()?.session_current().map_err(text)
    }

    fn newest_finished(&mut self) -> Result<Option<Session>> {
        let newest = SessionFilter {
            limit: Some(1),
            ..SessionFilter::default()
        };
        let found = self.db()?.sessions(&newest).map_err(text)?;
        Ok(found.into_iter().find(|s| !s.status.is_active()))
    }

    fn events(&mut self, id: i64) -> Result<Vec<SessionEvent>> {
        self.db()?.session_events(id).map_err(text)
    }

    fn last_presence(&mut self, session: &Session, now: i64) -> Result<Option<i64>> {
        let db = self.db()?;
        let noted = db.session_last_seen(session.id).map_err(text)?;
        let active = db
            .spans_between(session.started_ts, now)
            .map_err(text)?
            .iter()
            .map(|s| s.end_ts)
            .max();
        Ok(noted.max(active))
    }

    fn start(&mut self, new: &NewSession, from: StartedBy, now: i64) -> Result<Session> {
        self.db()?.session_start(new, from, now).map_err(text)
    }

    fn apply(&mut self, id: i64, change: Change, now: i64) -> Result<Session> {
        let db = self.db()?;
        match change {
            Change::Pause { kind, at, until } => db.session_pause(id, kind, at, until),
            Change::Resume => db.session_resume(id, now),
            Change::SetEnd(end) => db.session_set_end(id, end, now),
            Change::Shift(by) => db.session_shift(id, by),
            Change::Finish { status, at } => db.session_finish(id, status, at),
        }
        .map_err(text)
    }

    fn edit(&mut self, id: i64, patch: &SessionPatch, now: i64) -> Result<Session> {
        self.db()?.session_edit(id, patch, now).map_err(text)
    }

    fn goal(&mut self, id: i64, change: &GoalChange, now: i64) -> Result<Session> {
        self.db()?.session_goal(id, change, now).map_err(text)
    }

    fn add_event(&mut self, id: i64, event: &NewEvent) -> Result<()> {
        self.db()?
            .session_events_add(id, std::slice::from_ref(event))
            .map_err(text)
    }

    fn seen(&mut self, id: i64, ts: i64) -> Result<()> {
        self.db()?.session_seen(id, ts).map_err(text)
    }

    fn plans(&mut self, today: u32) -> Result<(Vec<Schedule>, Vec<ScheduleDay>)> {
        let db = self.db()?;
        Ok((
            db.schedules().map_err(text)?,
            db.schedule_days(today, today).map_err(text)?,
        ))
    }

    fn mark(&mut self, id: i64, day: u32, state: Option<DayState>) -> Result<()> {
        self.db()?.schedule_mark(id, day, state).map_err(text)
    }

    fn list(&mut self, id: i64) -> Result<Option<BlockList>> {
        self.db()?.block_list(id).map_err(text)
    }

    fn projects(&mut self) -> Result<Vec<Project>> {
        self.db()?.projects(true).map_err(text)
    }

    fn sorter(&mut self) -> Result<Sorter> {
        self.db()?.sorter().map_err(text)
    }

    fn time_goals(&mut self) -> Result<Vec<TimeGoal>> {
        self.db()?.time_goals().map_err(text)
    }

    fn progress(&mut self, now: i64) -> Result<Vec<GoalProgress>> {
        self.db()?.goal_progress(now).map_err(text)
    }

    fn limit_told(&mut self, id: i64, from_ts: i64) -> Result<bool> {
        self.db()?.limit_told(id, from_ts).map_err(text)
    }
}

pub trait World {
    /// Wall-clock milliseconds.
    fn now(&self) -> i64;
    /// Milliseconds that go on during sleep and do not move when the clock is set.
    fn ticks(&self) -> i64;
    fn settings(&self) -> Settings;
    fn last_input(&self) -> i64;
    /// The display is kept on or the microphone is in use.
    fn held_present(&self) -> bool;
    fn open_windows(&self) -> Vec<AppWindow>;
    fn describe(&self, hwnd: isize) -> Option<AppWindow>;
    fn close(&mut self, hwnd: isize);
    fn minimize(&mut self, hwnd: isize);
    fn closing(&self, hwnd: isize) -> Closing;
    fn show_window(&mut self, hwnd: isize);
    fn prompt(&mut self, ask: Ask);
    fn status(&mut self, status: FocusStatus);
    fn want_windows(&mut self, on: bool);
    fn want_input(&mut self, on: bool);
    fn site_policy(&mut self, policy: SitePolicy);
    /// Executable names of the browsers whose extension is connected.
    fn browsers(&self) -> Vec<String>;
    /// A countdown "Break" of this length, for a break outside a session.
    fn break_countdown(&mut self, ms: i64) -> Result<()>;
}

pub struct System(pub Arc<Shared>);

impl World for System {
    fn now(&self) -> i64 {
        end_core::now_ms()
    }

    fn ticks(&self) -> i64 {
        // SAFETY: no arguments; it includes sleep and hibernation.
        unsafe { GetTickCount64() as i64 }
    }

    fn settings(&self) -> Settings {
        self.0.settings()
    }

    fn last_input(&self) -> i64 {
        crate::presence::last_input_ts()
    }

    fn held_present(&self) -> bool {
        crate::presence::read().there()
    }

    fn open_windows(&self) -> Vec<AppWindow> {
        windows::open_windows()
    }

    fn describe(&self, hwnd: isize) -> Option<AppWindow> {
        windows::describe(hwnd)
    }

    fn close(&mut self, hwnd: isize) {
        windows::close(hwnd);
    }

    fn minimize(&mut self, hwnd: isize) {
        windows::minimize(hwnd);
    }

    fn closing(&self, hwnd: isize) -> Closing {
        windows::closing(hwnd)
    }

    fn show_window(&mut self, hwnd: isize) {
        windows::show(hwnd);
    }

    fn prompt(&mut self, ask: Ask) {
        self.0.prompt(ask);
    }

    fn status(&mut self, status: FocusStatus) {
        self.0.set_focus_status(status);
    }

    fn want_windows(&mut self, on: bool) {
        self.0.set_windows_wanted(on);
    }

    fn want_input(&mut self, on: bool) {
        self.0.set_focus_input_wanted(on);
    }

    fn site_policy(&mut self, policy: SitePolicy) {
        self.0.set_site_policy(policy);
    }

    fn browsers(&self) -> Vec<String> {
        crate::browser::connected(&self.0)
    }

    fn break_countdown(&mut self, ms: i64) -> Result<()> {
        let added = self.0.host().quick_start("Break", ms.max(0) as u64);
        if let Some(added) = added {
            self.0.record_added_countdown(&added, || {
                let db = crate::timer::open()?;
                db.set_actor(user());
                Ok(db)
            })?;
        }
        self.0.save_countdowns();
        self.0.notify();
        Ok(())
    }
}
