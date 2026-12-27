//! Planned sessions: which start now, which are missed and offered later, and when to look
//! again. Pure; the times themselves come from `end_core::plan`.

use std::collections::HashSet;

use end_core::focus::{DayState, MissedStart, NextStart, Schedule, ScheduleDay};
use end_core::plan;

/// A start found this late is still on time; a later one is missed.
pub const ON_TIME_MS: i64 = 60_000;

/// The questions asked of `end_core::plan`; tests answer them themselves.
#[derive(Clone, Copy)]
pub struct Planner {
    pub next_start: fn(&[Schedule], &[ScheduleDay], i64) -> Option<NextStart>,
    pub missed: fn(&[Schedule], &[ScheduleDay], i64) -> Vec<MissedStart>,
}

impl Default for Planner {
    fn default() -> Self {
        Self {
            next_start: plan::next_start,
            missed: plan::missed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Start { schedule_id: i64, day: u32 },
    Miss { schedule_id: i64, day: u32 },
}

#[derive(Default)]
pub struct Planned {
    planner: Planner,
    pub schedules: Vec<Schedule>,
    /// The recorded days of today.
    pub days: Vec<ScheduleDay>,
    offered: HashSet<(i64, u32)>,
    noticed: Option<(i64, u32)>,
}

impl Planned {
    pub fn new(planner: Planner) -> Self {
        Self {
            planner,
            ..Self::default()
        }
    }

    pub fn missed(&self, now: i64) -> Vec<MissedStart> {
        (self.planner.missed)(&self.schedules, &self.days, now)
    }

    pub fn next(&self, now: i64) -> Option<NextStart> {
        (self.planner.next_start)(&self.schedules, &self.days, now)
    }

    /// What to record of the starts that passed. `free`: no session, and the user is there.
    pub fn due(&self, now: i64, mut free: bool) -> Vec<Due> {
        let recorded = |m: &MissedStart| {
            self.days
                .iter()
                .any(|d| d.schedule_id == m.schedule_id && d.day == m.day)
        };
        self.missed(now)
            .into_iter()
            .filter(|m| !recorded(m))
            .map(|m| {
                let (schedule_id, day) = (m.schedule_id, m.day);
                if free && now - m.start_ts < ON_TIME_MS {
                    free = false;
                    Due::Start { schedule_id, day }
                } else {
                    Due::Miss { schedule_id, day }
                }
            })
            .collect()
    }

    /// A missed session to offer now, each once until [`Planned::offer_again`].
    pub fn offer(&mut self, now: i64) -> Option<MissedStart> {
        let found = self.waiting(now)?;
        self.offered.insert((found.schedule_id, found.day));
        Some(found)
    }

    /// Whether [`Planned::offer`] has something for a user who comes back.
    pub fn waiting(&self, now: i64) -> Option<MissedStart> {
        self.missed(now).into_iter().find(|m| {
            m.until_ts > now
                && !self.offered.contains(&(m.schedule_id, m.day))
                && self.days.iter().any(|d| {
                    d.schedule_id == m.schedule_id && d.day == m.day && d.state == DayState::Missed
                })
        })
    }

    /// Another session ended: what is still missed is offered once more.
    pub fn offer_again(&mut self) {
        self.offered.clear();
    }

    /// True once when the notice before the next start is due.
    pub fn notice(&mut self, now: i64, before_ms: i64) -> bool {
        let Some(next) = self.next(now).filter(|_| before_ms > 0) else {
            return false;
        };
        let key = Some((next.schedule_id, next.day));
        if now < next.start_ts - before_ms || self.noticed == key {
            return false;
        }
        self.noticed = key;
        true
    }

    /// `midnight`: the next one, when the list of missed starts is cleared.
    pub fn next_wake(&self, now: i64, before_ms: i64, midnight: i64) -> Option<i64> {
        let next = self.next(now);
        let notice = next
            .as_ref()
            .map(|n| n.start_ts - before_ms)
            .filter(|t| before_ms > 0 && *t > now);
        // Just after, so that the start has passed when it is looked at.
        let start = next.map(|n| n.start_ts + 1);
        let over = (!self.missed(now).is_empty()).then_some(midnight);
        [notice, start, over].into_iter().flatten().min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;
    const DAY: u32 = 20261228;

    /// Schedule n starts at n * 100 minutes and is offered for 60.
    fn missed(schedules: &[Schedule], days: &[ScheduleDay], now: i64) -> Vec<MissedStart> {
        schedules
            .iter()
            .map(|s| (s.id, s.id * 100 * MIN))
            .filter(|(id, start)| {
                *start < now
                    && days
                        .iter()
                        .all(|d| d.schedule_id != *id || d.state == DayState::Missed)
            })
            .map(|(id, start_ts)| MissedStart {
                schedule_id: id,
                day: DAY,
                name: String::new(),
                start_ts,
                until_ts: start_ts + 60 * MIN,
            })
            .collect()
    }

    fn next_start(schedules: &[Schedule], _: &[ScheduleDay], now: i64) -> Option<NextStart> {
        schedules
            .iter()
            .map(|s| (s.id, s.id * 100 * MIN))
            .find(|(_, start)| *start > now)
            .map(|(id, start_ts)| NextStart {
                schedule_id: id,
                day: DAY,
                name: String::new(),
                start_ts,
            })
    }

    fn planned(ids: &[i64]) -> Planned {
        let mut p = Planned::new(Planner { next_start, missed });
        p.schedules = ids
            .iter()
            .map(|&id| Schedule {
                id,
                name: String::new(),
                enabled: true,
                day: Some(DAY),
                weekdays: None,
                start_minute: 0,
                from_day: DAY,
                session: Default::default(),
                created_by: "viewer".into(),
                updated_ts: 0,
            })
            .collect();
        p
    }

    fn record(p: &mut Planned, id: i64, state: DayState) {
        p.days.push(ScheduleDay {
            schedule_id: id,
            day: DAY,
            state,
            session_id: None,
        });
    }

    #[test]
    fn schedule_wakes_for_the_notice_and_the_start() {
        let mut p = planned(&[1]);
        let midnight = 1_440 * MIN;
        assert_eq!(p.next_wake(0, 5 * MIN, midnight), Some(95 * MIN));
        assert!(!p.notice(94 * MIN, 5 * MIN));
        assert!(p.notice(95 * MIN, 5 * MIN));
        assert!(!p.notice(96 * MIN, 5 * MIN), "once");
        assert_eq!(
            p.next_wake(95 * MIN, 5 * MIN, midnight),
            Some(100 * MIN + 1)
        );
        assert_eq!(p.next_wake(0, 0, midnight), Some(100 * MIN + 1));
        assert_eq!(planned(&[]).next_wake(0, 5 * MIN, midnight), None);
    }

    #[test]
    fn schedule_starts_on_time_and_is_missed_when_late_or_not_free() {
        let p = planned(&[1]);
        let start = Due::Start {
            schedule_id: 1,
            day: DAY,
        };
        let miss = Due::Miss {
            schedule_id: 1,
            day: DAY,
        };
        assert!(p.due(99 * MIN, true).is_empty());
        assert_eq!(p.due(100 * MIN + 1, true), [start]);
        assert_eq!(p.due(100 * MIN + 1, false), [miss]);
        assert_eq!(p.due(102 * MIN, true), [miss]);
    }

    #[test]
    fn schedule_missed_is_offered_until_its_end_and_again_after_a_session() {
        let mut p = planned(&[1]);
        assert!(p.offer(110 * MIN).is_none(), "not recorded yet");
        record(&mut p, 1, DayState::Missed);
        assert!(p.due(110 * MIN, true).is_empty());
        assert_eq!(p.offer(110 * MIN).unwrap().schedule_id, 1);
        assert!(p.offer(111 * MIN).is_none());
        p.offer_again();
        assert!(p.offer(161 * MIN).is_none(), "past its end");
        assert!(p.offer(159 * MIN).is_some());
    }
}
