//! Local calendar days. Reports split time at local midnight; the splitting itself takes the day
//! boundaries as a function, so it is tested without depending on the machine's time zone.

use chrono::{Local, NaiveDate, NaiveTime, TimeDelta, TimeZone};

const DAY_MS: i64 = 86_400_000;

/// Gives, for a time, its calendar day (YYYYMMDD) and the end of that day (exclusive).
pub(crate) type DayOf<'a> = &'a dyn Fn(i64) -> (u32, i64);

/// The `[start, end)` of a local calendar day given as YYYYMMDD, in Unix milliseconds.
///
/// A day is 23 or 25 hours long where daylight saving time changes. A number that is not a date
/// gives the empty range `(0, 0)`.
pub fn local_day_range(day: u32) -> (i64, i64) {
    let date = i32::try_from(day / 10_000)
        .ok()
        .and_then(|year| NaiveDate::from_ymd_opt(year, day / 100 % 100, day % 100));
    let Some(date) = date else {
        return (0, 0);
    };
    let start = local_midnight(date);
    let end = date
        .succ_opt()
        .map(local_midnight)
        .unwrap_or(start + DAY_MS);
    (start, end)
}

/// First instant of a local date. Where midnight does not exist (clocks set forward at 00:00),
/// the first time that does.
fn local_midnight(date: NaiveDate) -> i64 {
    let naive = date.and_time(NaiveTime::MIN);
    (0..=3)
        .find_map(|h| {
            Local
                .from_local_datetime(&(naive + TimeDelta::hours(h)))
                .earliest()
        })
        .map(|t| t.timestamp_millis())
        .unwrap_or_else(|| naive.and_utc().timestamp_millis())
}

/// Day and end of day in the machine's time zone.
pub(crate) fn local_day(ts: i64) -> (u32, i64) {
    let day = end_core::storage::day_of(ts);
    (day, local_day_range(day).1)
}

/// Call `f(day, start, end)` for each calendar day's part of `[start, end)`.
pub(crate) fn split_days(start: i64, end: i64, day_of: DayOf, mut f: impl FnMut(u32, i64, i64)) {
    let mut cur = start;
    while cur < end {
        let (day, day_end) = day_of(cur);
        // A boundary that does not move forward would loop for ever; fall back to 24 hours.
        let day_end = if day_end > cur { day_end } else { cur + DAY_MS };
        let part_end = end.min(day_end);
        f(day, cur, part_end);
        cur = part_end;
    }
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::DAY_MS;
    use chrono::{Datelike, TimeZone, Utc};

    /// Days of a zone at a fixed offset from UTC.
    pub fn fixed_day(offset_ms: i64) -> impl Fn(i64) -> (u32, i64) {
        move |ts| {
            let shifted = ts + offset_ms;
            let d = Utc.timestamp_millis_opt(shifted).unwrap();
            let day = d.year() as u32 * 10_000 + d.month() * 100 + d.day();
            let end = (shifted.div_euclid(DAY_MS) + 1) * DAY_MS - offset_ms;
            (day, end)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::fixed_day;
    use super::*;

    // 2026-06-15 12:00:00 UTC.
    const T0: i64 = 1_781_524_800_000;
    const HOUR: i64 = 3_600_000;

    fn parts(start: i64, end: i64, day_of: DayOf) -> Vec<(u32, i64, i64)> {
        let mut out = Vec::new();
        split_days(start, end, day_of, |d, s, e| out.push((d, s, e)));
        out
    }

    #[test]
    fn time_is_split_at_midnight_of_the_given_zone() {
        let utc = fixed_day(0);
        let midnight = T0 + 12 * HOUR;
        assert_eq!(
            parts(T0, T0 + 40 * HOUR, &utc),
            vec![
                (20260615, T0, midnight),
                (20260616, midnight, midnight + 24 * HOUR),
                (20260617, midnight + 24 * HOUR, T0 + 40 * HOUR),
            ]
        );
        // Two hours east of UTC the day ends two hours earlier.
        let east = fixed_day(2 * HOUR);
        assert_eq!(
            parts(T0, T0 + 11 * HOUR, &east),
            vec![
                (20260615, T0, T0 + 10 * HOUR),
                (20260616, T0 + 10 * HOUR, T0 + 11 * HOUR),
            ]
        );
        assert_eq!(parts(T0, T0 + HOUR, &utc), vec![(20260615, T0, T0 + HOUR)]);
        assert!(parts(T0, T0, &utc).is_empty());
        assert!(parts(T0, T0 - 1, &utc).is_empty());
    }

    #[test]
    fn a_boundary_that_does_not_advance_cannot_loop_for_ever() {
        let stuck = |_ts: i64| (1u32, 0i64);
        assert_eq!(parts(T0, T0 + 30 * HOUR, &stuck).len(), 2);
    }

    #[test]
    fn local_day_range_contains_exactly_the_times_of_that_day() {
        let day = end_core::storage::day_of(T0);
        let (start, end) = local_day_range(day);
        assert!(start <= T0 && T0 < end);
        let hours = (end - start) / HOUR;
        assert!((23..=25).contains(&hours), "{hours}");
        assert_eq!(end_core::storage::day_of(start), day);
        assert_eq!(end_core::storage::day_of(end - 1), day);
        assert_ne!(end_core::storage::day_of(end), day);
        assert_ne!(end_core::storage::day_of(start - 1), day);
        assert_eq!(local_day(T0), (day, end));
        // The next day starts where this one ends.
        assert_eq!(local_day_range(end_core::storage::day_of(end)).0, end);
    }

    #[test]
    fn a_number_that_is_not_a_date_gives_an_empty_range() {
        assert_eq!(local_day_range(20261341), (0, 0));
        assert_eq!(local_day_range(0), (0, 0));
    }
}
