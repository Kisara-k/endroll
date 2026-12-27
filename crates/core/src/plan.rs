//! When planned sessions start. Pure: local wall time in, Unix milliseconds out.

use chrono::{Datelike, Days, Local, LocalResult, NaiveDate, NaiveTime, TimeDelta, TimeZone};

use crate::focus::{DayState, MissedStart, NextStart, OPEN_OFFER_MS, Schedule, ScheduleDay};

/// When the schedule starts on `day`; `None` when it does not apply to that day. A time the clock
/// change skips is the next minute that exists; of a time that comes twice the first counts.
pub fn start_on(schedule: &Schedule, day: u32) -> Option<i64> {
    start_on_in(&Local, schedule, day)
}

/// The same minute after midnight on any `day`; `None` when `day` is no date.
pub fn time_on(day: u32, minute: u32) -> Option<i64> {
    at(&Local, date(day)?, minute)
}

/// The first start after `now` of the enabled schedules, leaving out days that are recorded.
pub fn next_start(schedules: &[Schedule], days: &[ScheduleDay], now: i64) -> Option<NextStart> {
    next_start_in(&Local, schedules, days, now)
}

/// Enabled schedules whose start of the day of `now` has passed without a recorded state, and those
/// recorded as missed on that day, earliest first. `until_ts` is the planned end, or
/// [`crate::focus::OPEN_OFFER_MS`] after the start.
pub fn missed(schedules: &[Schedule], days: &[ScheduleDay], now: i64) -> Vec<MissedStart> {
    missed_in(&Local, schedules, days, now)
}

/// What a schedule is called: its name, else the intention, else "Focus".
pub fn title(schedule: &Schedule) -> String {
    [&schedule.name, &schedule.session.intention]
        .into_iter()
        .find(|t| !t.is_empty())
        .cloned()
        .unwrap_or_else(|| "Focus".to_string())
}

fn date(day: u32) -> Option<NaiveDate> {
    let year = i32::try_from(day / 10_000).ok()?;
    NaiveDate::from_ymd_opt(year, day / 100 % 100, day % 100)
}

fn number(date: NaiveDate) -> u32 {
    date.year() as u32 * 10_000 + date.month() * 100 + date.day()
}

fn date_at<Z: TimeZone>(zone: &Z, ts: i64) -> Option<NaiveDate> {
    Some(zone.timestamp_millis_opt(ts).single()?.date_naive())
}

fn at<Z: TimeZone>(zone: &Z, date: NaiveDate, minute: u32) -> Option<i64> {
    let wall = date.and_time(NaiveTime::MIN) + TimeDelta::minutes(minute.into());
    // A clock change skips at most a day.
    (0..=24 * 60).find_map(|skipped| {
        match zone.from_local_datetime(&(wall + TimeDelta::minutes(skipped))) {
            LocalResult::Single(t) => Some(t.timestamp_millis()),
            LocalResult::Ambiguous(a, b) => Some(a.timestamp_millis().min(b.timestamp_millis())),
            LocalResult::None => None,
        }
    })
}

fn start_on_in<Z: TimeZone>(zone: &Z, schedule: &Schedule, day: u32) -> Option<i64> {
    let date = date(day)?;
    let weekday = date.weekday().num_days_from_monday();
    let applies = day >= schedule.from_day
        && (schedule.day == Some(day)
            || schedule.weekdays.is_some_and(|w| w & (1 << weekday) != 0));
    applies
        .then(|| at(zone, date, schedule.start_minute))
        .flatten()
}

fn next_start_in<Z: TimeZone>(
    zone: &Z,
    schedules: &[Schedule],
    days: &[ScheduleDay],
    now: i64,
) -> Option<NextStart> {
    let today = date_at(zone, now)?;
    schedules
        .iter()
        .filter(|s| s.enabled)
        .filter_map(|s| {
            let recorded = |day| days.iter().any(|d| d.schedule_id == s.id && d.day == day);
            let first = match s.day {
                Some(day) => date(day)?,
                None => date(s.from_day).map_or(today, |from| from.max(today)),
            };
            // Each recorded day can put the start off by up to a week.
            let weeks = days.iter().filter(|d| d.schedule_id == s.id).count() as u64 + 2;
            (0..7 * weeks).find_map(|n| {
                let day = number(first.checked_add_days(Days::new(n))?);
                let start_ts = start_on_in(zone, s, day).filter(|t| *t > now && !recorded(day))?;
                Some(NextStart {
                    schedule_id: s.id,
                    day,
                    name: title(s),
                    start_ts,
                })
            })
        })
        .min_by_key(|n| (n.start_ts, n.schedule_id))
}

fn missed_in<Z: TimeZone>(
    zone: &Z,
    schedules: &[Schedule],
    days: &[ScheduleDay],
    now: i64,
) -> Vec<MissedStart> {
    let Some(today) = date_at(zone, now) else {
        return Vec::new();
    };
    let day = number(today);
    let mut out: Vec<MissedStart> = schedules
        .iter()
        .filter(|s| s.enabled)
        .filter_map(|s| {
            let record = days.iter().find(|d| d.schedule_id == s.id && d.day == day);
            let start_ts = match record.map(|d| d.state) {
                None => start_on_in(zone, s, day).filter(|t| *t <= now)?,
                Some(DayState::Missed) => at(zone, today, s.start_minute)?,
                Some(DayState::Started | DayState::Skipped) => return None,
            };
            Some(MissedStart {
                schedule_id: s.id,
                day,
                name: title(s),
                start_ts,
                until_ts: start_ts + s.session.planned_ms.unwrap_or(OPEN_OFFER_MS),
            })
        })
        .collect();
    out.sort_by_key(|m| (m.start_ts, m.schedule_id));
    out
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, NaiveDateTime, Utc};

    use super::*;
    use crate::focus::NewSession;

    /// Central European time with the clock changes of 2026: 29 March and 25 October, 01:00 UTC.
    #[derive(Clone, Copy, Debug)]
    struct Berlin;

    impl TimeZone for Berlin {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Berlin
        }

        fn offset_from_local_date(&self, d: &NaiveDate) -> LocalResult<FixedOffset> {
            self.offset_from_local_datetime(&d.and_time(NaiveTime::MIN))
        }

        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<FixedOffset> {
            // Summer time first: of a time that comes twice it is the earlier one.
            let fits: Vec<FixedOffset> = [2, 1]
                .into_iter()
                .filter_map(|h| {
                    let utc = *local - TimeDelta::hours(h);
                    let offset = self.offset_from_utc_datetime(&utc);
                    (i64::from(offset.local_minus_utc()) == h * 3600).then_some(offset)
                })
                .collect();
            match fits[..] {
                [one] => LocalResult::Single(one),
                [a, b] => LocalResult::Ambiguous(a, b),
                _ => LocalResult::None,
            }
        }

        fn offset_from_utc_date(&self, d: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&d.and_time(NaiveTime::MIN))
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
            let change = |month: u32, day: u32| {
                date(20260000 + month * 100 + day)
                    .unwrap()
                    .and_hms_opt(1, 0, 0)
            };
            let summer = *utc >= change(3, 29).unwrap() && *utc < change(10, 25).unwrap();
            FixedOffset::east_opt(if summer { 7200 } else { 3600 }).unwrap()
        }
    }

    fn utc(day: u32, hour: u32, minute: u32) -> i64 {
        let time = date(day).unwrap().and_hms_opt(hour, minute, 0).unwrap();
        Utc.from_utc_datetime(&time).timestamp_millis()
    }

    fn weekly(id: i64, weekdays: u8, start_minute: u32) -> Schedule {
        Schedule {
            id,
            name: String::new(),
            enabled: true,
            day: None,
            weekdays: Some(weekdays),
            start_minute,
            from_day: 20260101,
            session: NewSession::default(),
            created_by: "user".into(),
            updated_ts: 0,
        }
    }

    fn record(id: i64, day: u32, state: DayState) -> ScheduleDay {
        ScheduleDay {
            schedule_id: id,
            day,
            state,
            session_id: None,
        }
    }

    #[test]
    fn schedule_applies_on_its_weekdays_or_day_from_its_first_day() {
        // Bit 0 is Monday: 1 June 2026 is one.
        let s = weekly(1, 0b100_0001, 9 * 60);
        let on = |s: &Schedule, day| start_on_in(&Berlin, s, day);
        assert_eq!(on(&s, 20260601), Some(utc(20260601, 7, 0)));
        assert_eq!(on(&s, 20260602), None);
        assert_eq!(on(&s, 20260607), Some(utc(20260607, 7, 0)));
        assert_eq!(on(&s, 20260230), None);
        let later = Schedule {
            from_day: 20260602,
            ..s.clone()
        };
        assert_eq!(on(&later, 20260601), None);
        let once = Schedule {
            day: Some(20260602),
            weekdays: None,
            ..s
        };
        assert_eq!(on(&once, 20260602), Some(utc(20260602, 7, 0)));
        assert_eq!(on(&once, 20260603), None);
    }

    #[test]
    fn schedule_times_skipped_or_doubled_by_a_clock_change_start_once() {
        // 02:30 does not exist on 29 March: 03:00 is the next minute that does.
        let s = weekly(1, 0b111_1111, 2 * 60 + 30);
        let on = |day| start_on_in(&Berlin, &s, day);
        assert_eq!(on(20260328), Some(utc(20260328, 1, 30)));
        assert_eq!(on(20260329), Some(utc(20260329, 1, 0)));
        assert_eq!(on(20260330), Some(utc(20260330, 0, 30)));
        // 02:30 comes twice on 25 October: the first counts, the second does not start again.
        assert_eq!(on(20261025), Some(utc(20261025, 0, 30)));
        let days = [record(1, 20261025, DayState::Started)];
        let all = [s];
        let next = next_start_in(&Berlin, &all, &days, utc(20261025, 1, 0)).unwrap();
        assert_eq!((next.day, next.start_ts), (20261026, utc(20261026, 1, 30)));
    }

    #[test]
    fn schedule_next_start_is_the_earliest_and_leaves_out_recorded_days() {
        // Mondays at 09:00, and once on Tuesday at 08:00.
        let mondays = weekly(1, 1, 9 * 60);
        let once = Schedule {
            day: Some(20260602),
            weekdays: None,
            name: "Once".into(),
            ..weekly(2, 0, 8 * 60)
        };
        let all = [mondays, once];
        let next = |days: &[ScheduleDay], now| next_start_in(&Berlin, &all, days, now);
        let first = next(&[], utc(20260601, 6, 59)).unwrap();
        assert_eq!((first.schedule_id, first.name.as_str()), (1, "Focus"));
        // Its own moment is not after now.
        let second = next(&[], utc(20260601, 7, 0)).unwrap();
        assert_eq!((second.schedule_id, second.day), (2, 20260602));
        let skipped = [
            record(2, 20260602, DayState::Skipped),
            record(1, 20260608, DayState::Skipped),
            record(1, 20260615, DayState::Skipped),
        ];
        assert_eq!(next(&skipped, utc(20260601, 7, 0)).unwrap().day, 20260622);
        let off = [Schedule {
            enabled: false,
            ..all[0].clone()
        }];
        assert_eq!(next_start_in(&Berlin, &off, &[], 0), None);
    }

    #[test]
    fn schedule_missed_lists_the_day_until_it_starts_or_is_skipped() {
        let mut hour = weekly(1, 1, 9 * 60);
        hour.session.planned_ms = Some(3_600_000);
        let open = weekly(2, 1, 8 * 60);
        let later = weekly(3, 1, 20 * 60);
        let all = [hour, open, later];
        let now = utc(20260601, 12, 0);
        let missed = |days: &[ScheduleDay]| missed_in(&Berlin, &all, days, now);
        let found = missed(&[]);
        assert_eq!(
            found
                .iter()
                .map(|m| (m.schedule_id, m.start_ts, m.until_ts))
                .collect::<Vec<_>>(),
            vec![
                (2, utc(20260601, 6, 0), utc(20260601, 8, 0)),
                (1, utc(20260601, 7, 0), utc(20260601, 8, 0)),
            ]
        );
        let days = [
            record(2, 20260601, DayState::Missed),
            record(1, 20260601, DayState::Started),
            // Yesterday's records say nothing about today.
            record(3, 20260531, DayState::Missed),
        ];
        let found = missed(&days);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].schedule_id, 2);
        assert!(missed(&[record(2, 20260601, DayState::Skipped), days[1].clone()]).is_empty());
    }
}
