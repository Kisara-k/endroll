//! The session as a pure state machine: events in, commands out, and when to look again. No
//! Win32, no database; `now` is given. The table of states is in the M6 plan.

use end_core::focus::{
    AWAY_PAUSE_MS, CONTINUE_WITHIN_MS, FocusAction, MAX_SESSION_MS, PAUSE_LIMIT_MS, PauseKind,
    Session, SessionStatus,
};

/// A break without a length of its own.
pub const DEFAULT_BREAK_MS: i64 = 10 * 60_000;
/// While presence without input lasts it is asked about this often.
pub const PRESENCE_EVERY_MS: i64 = 60_000;
/// A write that failed is tried again after this.
pub const RETRY_MS: i64 = 2_000;

/// A transition to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Pause {
        kind: PauseKind,
        at: i64,
        until: Option<i64>,
    },
    Resume,
    SetEnd(Option<i64>),
    /// The clock was set by this much.
    Shift(i64),
    Finish {
        status: SessionStatus,
        at: i64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Transition(Change),
    /// The session is over and written.
    Finished(Box<Session>),
    /// The user is back to a session paused through absence.
    PausedAway,
    BreakOver,
}

/// What is known about the user at a look. The default knows nothing, as after a start or a
/// resume, when the last input is the one that woke the computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub last_input: i64,
    /// Present without input: the display is kept on or the microphone is in use.
    pub there: bool,
}

#[derive(Debug)]
pub struct Machine {
    /// The running or paused session.
    session: Option<Session>,
    /// The one that finished last, while it can be continued.
    finished: Option<Session>,
    /// End of the break chosen at its end.
    rest_until: Option<i64>,
    rest_told: bool,
    /// The last time the user is known to have been there.
    seen: i64,
    /// Next presence question while something holds the user there.
    recheck: Option<i64>,
    break_told: bool,
    waiting_return: bool,
    /// A clock change not written yet.
    owed_shift: i64,
    failed_at: Option<i64>,
    midnight_after: fn(i64) -> i64,
}

impl Machine {
    pub fn new(midnight_after: fn(i64) -> i64) -> Self {
        Self {
            session: None,
            finished: None,
            rest_until: None,
            rest_told: false,
            seen: 0,
            recheck: None,
            break_told: false,
            waiting_return: false,
            owed_shift: 0,
            failed_at: None,
            midnight_after,
        }
    }

    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    /// The session that can be continued at `now`.
    pub fn finished(&self, now: i64) -> Option<&Session> {
        self.finished
            .as_ref()
            .filter(|_| self.continue_until().is_some_and(|t| now < t))
    }

    pub fn seen(&self) -> i64 {
        self.seen
    }

    /// The break chosen at the end of the last session, if one was.
    pub fn rested(&self) -> bool {
        self.rest_until.is_some()
    }

    /// A pause through absence is still to be told.
    pub fn waiting_return(&self) -> bool {
        self.waiting_return
    }

    fn continue_until(&self) -> Option<i64> {
        let ended = self.finished.as_ref()?.ended_ts?;
        Some(ended.max(self.rest_until.unwrap_or(ended)) + CONTINUE_WITHIN_MS)
    }

    /// The record as it was at the start: `seen` is the last recorded presence.
    pub fn restore(&mut self, active: Option<Session>, finished: Option<Session>, seen: i64) {
        self.waiting_return = active
            .as_ref()
            .is_some_and(|s| s.pause_kind == Some(PauseKind::Away));
        self.session = active;
        self.finished = finished;
        self.seen = seen;
    }

    /// A session started or was changed by something that is no transition.
    pub fn adopt(&mut self, session: Session, now: i64) {
        if !session.status.is_active() {
            if self.finished.as_ref().is_some_and(|f| f.id == session.id) {
                self.finished = Some(session);
            }
            return;
        }
        if self.session.as_ref().is_none_or(|s| s.id != session.id) {
            self.finished = None;
            self.rest_until = None;
            self.seen = now;
            self.recheck = None;
            self.break_told = false;
            self.waiting_return = false;
            self.owed_shift = 0;
        }
        self.session = Some(session);
    }

    /// A break of this length was chosen after the end.
    pub fn rest(&mut self, until: i64) {
        self.rest_until = Some(until);
        self.rest_told = false;
    }

    /// The change for a request about the current session.
    pub fn request(&self, action: &FocusAction, now: i64) -> Result<Change, String> {
        let no = |text: &str| Err(text.to_string());
        let Some(s) = &self.session else {
            return no("No session is running.");
        };
        let running = s.status == SessionStatus::Running;
        if running && s.ends_ts.is_some_and(|end| end <= now) {
            return no("The session has just completed.");
        }
        let open = if running {
            s.ends_ts.is_none()
        } else {
            s.paused_left_ms.is_none()
        };
        let end_in = |left: i64| {
            if left <= 0 {
                no("That time has passed.")
            } else if left > MAX_SESSION_MS {
                no("A session has 10 hours left at most.")
            } else {
                Ok(Change::SetEnd(Some(now + left)))
            }
        };
        let pause = |kind, until| {
            if running {
                Ok(Change::Pause {
                    kind,
                    at: now,
                    until,
                })
            } else {
                no("The session is paused already.")
            }
        };
        match action {
            FocusAction::Pause => pause(PauseKind::User, None),
            FocusAction::TakeBreak { ms } => {
                let ms = ms.or(s.options.break_ms).unwrap_or(DEFAULT_BREAK_MS);
                if ms <= 0 {
                    return no("A break needs a length.");
                }
                pause(PauseKind::Break, Some(now + ms))
            }
            FocusAction::Resume if running => no("The session is running already."),
            FocusAction::Resume => Ok(Change::Resume),
            FocusAction::AddTime { ms } => {
                let left = if running {
                    s.ends_ts.map(|end| end - now)
                } else {
                    s.paused_left_ms
                };
                match left {
                    Some(left) => end_in(left.saturating_add(*ms)),
                    None => no("This session has no end."),
                }
            }
            FocusAction::SetEnd { ends_ts: None } => Ok(Change::SetEnd(None)),
            FocusAction::SetEnd { ends_ts: Some(t) } => end_in(t.saturating_sub(now)),
            FocusAction::End => Ok(Change::Finish {
                status: end_status(open),
                at: if running {
                    now
                } else {
                    s.paused_ts.unwrap_or(now)
                },
            }),
            _ => no("That is no change of the session's time."),
        }
    }

    /// Whether [`Machine::wake`] wants to know about the user now.
    pub fn needs_look(&self, now: i64) -> bool {
        self.open_running()
            && (self.recheck.is_some_and(|t| t <= now) || self.seen + AWAY_PAUSE_MS <= now)
    }

    fn open_running(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.status == SessionStatus::Running && s.ends_ts.is_none())
    }

    fn pause_limit(&self, paused_ts: i64) -> i64 {
        (paused_ts + PAUSE_LIMIT_MS).min((self.midnight_after)(paused_ts))
    }

    /// What is due at `now`. A transition that is not reported by [`Machine::applied`] is asked
    /// for again after [`Machine::failed`].
    pub fn wake(&mut self, now: i64, look: Look) -> Vec<Command> {
        if self.failed_at.is_some_and(|t| now < t + RETRY_MS) {
            return Vec::new();
        }
        let Some(s) = &self.session else {
            if self.continue_until().is_some_and(|t| t <= now) {
                self.finished = None;
                self.rest_until = None;
            } else if !self.rest_told && self.rest_until.is_some_and(|t| t <= now) {
                self.rest_told = true;
                return vec![Command::BreakOver];
            }
            return Vec::new();
        };
        if self.owed_shift != 0 {
            return vec![Command::Transition(Change::Shift(self.owed_shift))];
        }
        let change = |c| vec![Command::Transition(c)];
        match s.status {
            SessionStatus::Running => {
                if let Some(end) = s.ends_ts {
                    if now < end {
                        return Vec::new();
                    }
                    return change(Change::Finish {
                        status: SessionStatus::Completed,
                        at: end,
                    });
                }
                let resumed = s.resumed_ts.unwrap_or(s.started_ts);
                if look == Look::default() {
                    self.recheck = self.recheck.filter(|t| *t > now);
                } else {
                    self.seen = self.seen.max(look.last_input.min(now));
                    self.recheck = None;
                    if look.there {
                        self.seen = now;
                        self.recheck = Some(now + PRESENCE_EVERY_MS);
                    }
                }
                if now - self.seen < AWAY_PAUSE_MS {
                    return Vec::new();
                }
                change(Change::Pause {
                    kind: PauseKind::Away,
                    at: self.seen.max(resumed),
                    until: None,
                })
            }
            SessionStatus::Paused => {
                let paused = s.paused_ts.unwrap_or(now);
                if now >= self.pause_limit(paused) {
                    return change(Change::Finish {
                        status: end_status(s.paused_left_ms.is_none()),
                        at: paused,
                    });
                }
                if !self.break_told && s.pause_until.is_some_and(|t| t <= now) {
                    self.break_told = true;
                    return vec![Command::BreakOver];
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The transition is written and this is the session after it.
    pub fn applied(&mut self, change: Change, session: Session, now: i64) -> Vec<Command> {
        self.failed_at = None;
        match change {
            Change::Shift(_) => self.owed_shift = 0,
            Change::Pause { kind, .. } => {
                self.waiting_return = kind == PauseKind::Away;
                self.break_told = false;
                self.recheck = None;
            }
            Change::Resume | Change::SetEnd(_) => {
                if change == Change::Resume {
                    self.waiting_return = false;
                    self.break_told = false;
                }
                self.seen = now;
                self.recheck = None;
            }
            Change::Finish { .. } => {
                self.session = None;
                self.waiting_return = false;
                self.owed_shift = 0;
                self.rest_until = None;
                self.finished = Some(session.clone());
                return vec![Command::Finished(Box::new(session))];
            }
        }
        self.session = Some(session);
        Vec::new()
    }

    /// The last transition could not be written.
    pub fn failed(&mut self, now: i64) {
        self.failed_at = Some(now);
    }

    /// Input, or the tracker's word that the user is back.
    pub fn input(&mut self) -> Vec<Command> {
        if std::mem::take(&mut self.waiting_return) {
            vec![Command::PausedAway]
        } else {
            Vec::new()
        }
    }

    /// The user was last there at `last_input`: before lock and sleep, and at shutdown.
    pub fn left(&mut self, last_input: i64) {
        self.seen = self.seen.max(last_input);
        self.recheck = None;
    }

    /// The clock was set by `by`: what is measured against it moves along.
    pub fn shift(&mut self, by: i64) {
        self.seen += by;
        self.recheck = self.recheck.map(|t| t + by);
        self.failed_at = self.failed_at.map(|t| t + by);
        self.rest_until = self.rest_until.map(|t| t + by);
        let Some(s) = &mut self.session else {
            return;
        };
        s.pause_until = s.pause_until.map(|t| t + by);
        s.ends_ts = s.ends_ts.map(|t| t + by);
        s.resumed_ts = s.resumed_ts.map(|t| t + by);
        // The record holds these moments too.
        if s.status == SessionStatus::Running || s.pause_until.is_some() {
            self.owed_shift += by;
        }
    }

    /// The next moment something is due; `None`: nothing until another event.
    pub fn next_wake(&self, now: i64) -> Option<i64> {
        let due = match &self.session {
            None => {
                let over = self.rest_until.filter(|_| !self.rest_told);
                [over, self.continue_until()].into_iter().flatten().min()
            }
            Some(_) if self.owed_shift != 0 => Some(now),
            Some(s) => match s.status {
                SessionStatus::Running => s
                    .ends_ts
                    .or(self.recheck)
                    .or(Some(self.seen + AWAY_PAUSE_MS)),
                SessionStatus::Paused => {
                    let limit = self.pause_limit(s.paused_ts.unwrap_or(now));
                    let over = s.pause_until.filter(|_| !self.break_told);
                    Some(over.map_or(limit, |t| t.min(limit)))
                }
                _ => None,
            },
        };
        match self.failed_at {
            Some(t) if self.session.is_some() => due.map(|d| d.max(t + RETRY_MS)),
            _ => due,
        }
    }
}

/// Ended before its time counts as ended early; without an end there is no time to be early for.
fn end_status(open: bool) -> SessionStatus {
    if open {
        SessionStatus::Completed
    } else {
        SessionStatus::EndedEarly
    }
}

#[cfg(test)]
#[path = "machine_tests.rs"]
mod tests;
