use end_core::focus::FocusOptions;

use super::*;

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;
/// Noon of a day, with midnight at whole days.
const T: i64 = 100 * DAY + 12 * HOUR;

fn midnight(ts: i64) -> i64 {
    (ts.div_euclid(DAY) + 1) * DAY
}

pub(in crate::focus) fn session(id: i64, start: i64, length: Option<i64>) -> Session {
    Session {
        id,
        status: SessionStatus::Running,
        started_ts: start,
        planned_ms: length,
        ends_ts: length.map(|l| start + l),
        resumed_ts: Some(start),
        paused_ts: None,
        pause_kind: None,
        pause_until: None,
        focused_ms: 0,
        paused_left_ms: None,
        ended_ts: None,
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
        created_by: "focus".into(),
        updated_ts: start,
    }
}

/// What the record does with a transition.
pub(in crate::focus) fn write(s: &mut Session, change: Change, now: i64) {
    match change {
        Change::Pause { kind, at, until } => {
            s.focused_ms = s.focused_at(at);
            s.paused_left_ms = s.ends_ts.map(|end| end - at);
            s.status = SessionStatus::Paused;
            (s.paused_ts, s.pause_kind, s.pause_until) = (Some(at), Some(kind), until);
            (s.ends_ts, s.resumed_ts) = (None, None);
        }
        Change::Resume => {
            s.status = SessionStatus::Running;
            s.ends_ts = s.paused_left_ms.take().map(|left| now + left);
            s.resumed_ts = Some(now);
            (s.paused_ts, s.pause_kind, s.pause_until) = (None, None, None);
        }
        Change::SetEnd(end) => {
            if s.status == SessionStatus::Running {
                s.ends_ts = end;
            } else {
                s.paused_left_ms = end.map(|t| t - now);
            }
        }
        Change::Shift(by) => {
            s.ends_ts = s.ends_ts.map(|t| t + by);
            s.resumed_ts = s.resumed_ts.map(|t| t + by);
        }
        Change::Finish { status, at } => {
            s.focused_ms = s.focused_at(at);
            s.status = status;
            s.ended_ts = Some(at);
            (s.ends_ts, s.resumed_ts, s.paused_left_ms) = (None, None, None);
        }
    }
}

struct Run {
    m: Machine,
    rec: Session,
}

impl Run {
    fn new(length: Option<i64>) -> Self {
        let rec = session(1, T, length);
        let mut m = Machine::new(midnight);
        m.adopt(rec.clone(), T);
        Self { m, rec }
    }

    fn apply(&mut self, change: Change, now: i64) -> Vec<Command> {
        write(&mut self.rec, change, now);
        self.m.applied(change, self.rec.clone(), now)
    }

    fn ask(&mut self, action: FocusAction, now: i64) -> Result<(), String> {
        let change = self.m.request(&action, now)?;
        self.apply(change, now);
        Ok(())
    }

    /// Wake and write everything that is due; the other commands are returned.
    fn wake(&mut self, now: i64, look: Look) -> Vec<Command> {
        let mut told = Vec::new();
        let mut look = look;
        loop {
            let commands = self.m.wake(now, look);
            let mut again = false;
            for c in commands {
                match c {
                    Command::Transition(change) => {
                        told.extend(self.apply(change, now));
                        again = true;
                    }
                    other => told.push(other),
                }
            }
            if !again {
                return told;
            }
            look = Look::default();
        }
    }
}

fn finished(told: &[Command]) -> Option<(SessionStatus, i64)> {
    told.iter().find_map(|c| match c {
        Command::Finished(s) => Some((s.status, s.ended_ts.unwrap())),
        _ => None,
    })
}

#[test]
fn focus_pause_keeps_the_time_left_and_completes_once_at_the_end() {
    let mut run = Run::new(Some(25 * MIN));
    assert_eq!(run.m.next_wake(T), Some(T + 25 * MIN));
    run.ask(FocusAction::Pause, T + 10 * MIN).unwrap();
    assert!(run.ask(FocusAction::Pause, T + 11 * MIN).is_err());
    assert_eq!(run.m.next_wake(T), Some(T + 10 * MIN + 4 * HOUR));
    run.ask(FocusAction::Resume, T + 30 * MIN).unwrap();
    assert!(run.ask(FocusAction::Resume, T + 30 * MIN).is_err());
    assert_eq!(run.rec.ends_ts, Some(T + 45 * MIN));
    run.ask(FocusAction::AddTime { ms: 5 * MIN }, T + 31 * MIN)
        .unwrap();
    assert_eq!(run.m.next_wake(T), Some(T + 50 * MIN));
    assert!(run.wake(T + 50 * MIN - 1, Look::default()).is_empty());

    let told = run.wake(T + 50 * MIN + 7, Look::default());
    assert_eq!(
        finished(&told),
        Some((SessionStatus::Completed, T + 50 * MIN))
    );
    assert_eq!(run.rec.focused_ms, 30 * MIN);
    assert!(run.wake(T + 51 * MIN, Look::default()).is_empty());
    assert_eq!(run.m.next_wake(T + 51 * MIN), Some(T + 65 * MIN));
    assert!(run.m.finished(T + 64 * MIN).is_some());
    run.wake(T + 65 * MIN, Look::default());
    assert_eq!(run.m.next_wake(T + 66 * MIN), None);
}

#[test]
fn focus_a_restart_or_sleep_past_the_end_completes_at_the_end() {
    let mut run = Run::new(Some(25 * MIN));
    let mut m = Machine::new(midnight);
    m.restore(Some(run.rec.clone()), None, T);
    run.m = m;
    let told = run.wake(T + 3 * HOUR, Look::default());
    assert_eq!(
        finished(&told),
        Some((SessionStatus::Completed, T + 25 * MIN))
    );
}

#[test]
fn focus_time_changes_are_bounded() {
    let mut run = Run::new(Some(25 * MIN));
    assert!(run.ask(FocusAction::AddTime { ms: -25 * MIN }, T).is_err());
    assert!(run.ask(FocusAction::AddTime { ms: i64::MAX }, T).is_err());
    let past = FocusAction::SetEnd { ends_ts: Some(T) };
    assert!(run.ask(past, T + MIN).is_err());
    run.ask(FocusAction::Pause, T + 5 * MIN).unwrap();
    run.ask(FocusAction::AddTime { ms: -5 * MIN }, T + 6 * MIN)
        .unwrap();
    assert_eq!(run.rec.paused_left_ms, Some(15 * MIN));
    run.ask(FocusAction::SetEnd { ends_ts: None }, T + 6 * MIN)
        .unwrap();
    assert!(run.ask(FocusAction::AddTime { ms: MIN }, T).is_err());

    // A paused session takes a new end too.
    let at = FocusAction::SetEnd {
        ends_ts: Some(T + 30 * MIN),
    };
    run.ask(at, T + 6 * MIN).unwrap();
    assert_eq!(run.rec.paused_left_ms, Some(24 * MIN));

    // Without an end, ending is completing.
    run.ask(FocusAction::SetEnd { ends_ts: None }, T + 6 * MIN)
        .unwrap();
    run.ask(FocusAction::End, T + 7 * MIN).unwrap();
    assert_eq!(run.rec.status, SessionStatus::Completed);
    assert_eq!(run.rec.ended_ts, Some(T + 5 * MIN), "ended at the pause");
    assert!(run.ask(FocusAction::End, T + 8 * MIN).is_err());

    let mut run = Run::new(Some(25 * MIN));
    run.ask(FocusAction::End, T + 7 * MIN).unwrap();
    assert_eq!(run.rec.status, SessionStatus::EndedEarly);
}

#[test]
fn focus_an_open_session_pauses_at_the_last_input_after_15_minutes_away() {
    let mut run = Run::new(None);
    assert_eq!(run.m.next_wake(T), Some(T + 15 * MIN));
    assert!(!run.m.needs_look(T + 14 * MIN) && run.m.needs_look(T + 15 * MIN));
    let at = |last_input| Look {
        last_input,
        there: false,
    };
    assert!(run.wake(T + 15 * MIN, at(T + 12 * MIN)).is_empty());
    assert_eq!(run.m.next_wake(T), Some(T + 27 * MIN));
    assert!(run.wake(T + 27 * MIN, at(T + 12 * MIN)).is_empty());
    assert_eq!(run.rec.pause_kind, Some(PauseKind::Away));
    assert_eq!(run.rec.paused_ts, Some(T + 12 * MIN));
    assert!(run.m.waiting_return());
    assert_eq!(run.m.input(), [Command::PausedAway]);
    assert!(run.m.input().is_empty(), "told once");

    // A session with a length stays.
    let mut run = Run::new(Some(HOUR));
    assert!(run.wake(T + 40 * MIN, at(T)).is_empty());
    assert_eq!(run.rec.status, SessionStatus::Running);
}

#[test]
fn focus_presence_without_input_is_asked_about_once_a_minute() {
    let mut run = Run::new(None);
    let there = Look {
        last_input: T,
        there: true,
    };
    run.wake(T + 15 * MIN, there);
    assert_eq!(run.m.next_wake(T), Some(T + 16 * MIN));
    let gone = Look {
        last_input: T,
        there: false,
    };
    run.wake(T + 16 * MIN, gone);
    assert_eq!(run.m.next_wake(T), Some(T + 30 * MIN));
    run.wake(T + 30 * MIN, gone);
    assert_eq!(run.rec.paused_ts, Some(T + 15 * MIN));
}

#[test]
fn focus_an_open_session_over_a_night_and_a_restart_counts_nothing_after_the_last_input() {
    let mut run = Run::new(None);
    let mut m = Machine::new(midnight);
    m.restore(Some(run.rec.clone()), None, T + 5 * MIN);
    run.m = m;
    let told = run.wake(T + DAY, Look::default());
    assert_eq!(
        finished(&told),
        Some((SessionStatus::Completed, T + 5 * MIN))
    );
    assert_eq!(run.rec.focused_ms, 5 * MIN);
}

#[test]
fn focus_a_pause_ends_after_four_hours_or_at_midnight() {
    let mut run = Run::new(Some(HOUR));
    run.ask(FocusAction::Pause, T + MIN).unwrap();
    assert!(run.wake(T + 4 * HOUR, Look::default()).is_empty());
    let told = run.wake(T + 4 * HOUR + MIN, Look::default());
    assert_eq!(finished(&told), Some((SessionStatus::EndedEarly, T + MIN)));

    let mut run = Run::new(Some(HOUR));
    let late = midnight(T) - HOUR;
    run.rec = session(2, late, Some(2 * HOUR));
    run.m.adopt(run.rec.clone(), late);
    run.ask(FocusAction::Pause, late + MIN).unwrap();
    assert_eq!(run.m.next_wake(late), Some(midnight(T)));
    let told = run.wake(midnight(T), Look::default());
    assert_eq!(
        finished(&told),
        Some((SessionStatus::EndedEarly, late + MIN))
    );
}

#[test]
fn focus_a_break_pauses_and_says_once_that_it_is_over() {
    let mut run = Run::new(Some(HOUR));
    run.ask(FocusAction::TakeBreak { ms: None }, T + MIN)
        .unwrap();
    assert_eq!(run.m.next_wake(T), Some(T + 11 * MIN));
    assert_eq!(
        run.wake(T + 11 * MIN, Look::default()),
        [Command::BreakOver]
    );
    assert!(run.wake(T + 12 * MIN, Look::default()).is_empty());
    assert_eq!(run.rec.status, SessionStatus::Paused, "never by itself");
}

#[test]
fn focus_a_clock_change_moves_the_end_by_its_size() {
    let mut run = Run::new(Some(25 * MIN));
    run.m.shift(HOUR);
    assert_eq!(run.m.next_wake(T), Some(T));
    // Nothing completes against the old end.
    assert!(run.wake(T + HOUR, Look::default()).is_empty());
    assert_eq!(run.rec.ends_ts, Some(T + HOUR + 25 * MIN));
    assert_eq!(run.m.next_wake(T), Some(T + HOUR + 25 * MIN));
    run.m.shift(-2 * HOUR);
    run.wake(T - HOUR, Look::default());
    assert_eq!(run.rec.ends_ts, Some(T - HOUR + 25 * MIN));
}

#[test]
fn focus_a_completion_that_cannot_be_written_is_kept_and_tried_again() {
    let mut run = Run::new(Some(MIN));
    let due = vec![Command::Transition(Change::Finish {
        status: SessionStatus::Completed,
        at: T + MIN,
    })];
    assert_eq!(run.m.wake(T + MIN, Look::default()), due);
    run.m.failed(T + MIN);
    assert_eq!(run.m.next_wake(T + MIN), Some(T + MIN + RETRY_MS));
    assert!(run.m.wake(T + MIN + 1, Look::default()).is_empty());
    assert!(run.ask(FocusAction::Pause, T + MIN + 1).is_err());
    assert_eq!(run.m.wake(T + HOUR, Look::default()), due, "the same end");
}

#[test]
fn focus_a_break_after_the_end_says_it_is_over_and_keeps_the_session_continuable() {
    let mut run = Run::new(Some(MIN));
    run.wake(T + MIN, Look::default());
    let until = T + 14 * MIN + 20 * MIN;
    run.m.rest(until);
    assert_eq!(run.m.next_wake(T + 14 * MIN), Some(until));
    assert!(run.m.finished(T + 30 * MIN).is_some(), "past 15 minutes");
    assert_eq!(run.wake(until, Look::default()), [Command::BreakOver]);
    assert!(run.wake(until + MIN, Look::default()).is_empty());
    assert!(run.m.rested() && run.m.finished(until + 14 * MIN).is_some());
    run.wake(until + 15 * MIN, Look::default());
    assert!(run.m.finished(until + 15 * MIN).is_none() && !run.m.rested());
}
