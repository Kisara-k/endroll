//! Times in tool input and output.
//!
//! Input: RFC 3339, or local time as `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM` (seconds optional, a blank
//! instead of the `T` is fine), `HH:MM` (today), `now`, or Unix milliseconds. Ranges are half-open
//! `[from, to)` and also come as keywords. Output: local RFC 3339 and readable durations.

use chrono::{
    DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, NaiveTime, SecondsFormat, TimeZone,
};

/// A half-open stretch of time, Unix milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub from: i64,
    pub to: i64,
}

/// The range keywords, for schemas and messages.
pub const RANGE_KEYWORDS: [&str; 4] = ["today", "yesterday", "this_week", "last_7_days"];

const TIME_HELP: &str = "use RFC 3339 (2026-12-10T09:30:00+01:00), local time (2026-12-10T09:30), \
     a local date (2026-12-10), a time of today (09:30) or \"now\"";

/// Local RFC 3339 with the offset, to the second: `2026-12-10T09:30:00+01:00`.
pub fn local_rfc3339(ts: i64) -> String {
    match Local.timestamp_millis_opt(ts).single() {
        Some(t) => t.to_rfc3339_opts(SecondsFormat::Secs, false),
        None => String::new(),
    }
}

/// A duration for a reader: `45 s`, `12 min`, `1 h 05 min`.
pub fn duration_text(ms: i64) -> String {
    let total_s = (ms.max(0) + 500) / 1000;
    if total_s < 60 {
        return format!("{total_s} s");
    }
    let total_min = total_s / 60;
    if total_min < 60 {
        format!("{total_min} min")
    } else {
        format!("{} h {:02} min", total_min / 60, total_min % 60)
    }
}

/// The local calendar date of a time.
fn local_date(ts: i64) -> NaiveDate {
    Local
        .timestamp_millis_opt(ts)
        .single()
        .map(|t| t.date_naive())
        .unwrap_or_default()
}

/// `[start, end)` of a local date.
fn day_range(date: NaiveDate) -> Range {
    let day = date.year().max(0) as u32 * 10_000 + date.month() * 100 + date.day();
    let (from, to) = end_time::local_day_range(day);
    Range { from, to }
}

/// The local calendar day of a time as `YYYY-MM-DD`.
pub fn day_text(day: u32) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        day / 10_000,
        day / 100 % 100,
        day % 100
    )
}

/// The local day `[start, end)` that holds `now`.
pub fn today(now: i64) -> Range {
    day_range(local_date(now))
}

fn local_instant(naive: NaiveDateTime, text: &str) -> Result<i64, String> {
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|t| t.timestamp_millis())
        .ok_or_else(|| format!("the local time \"{text}\" does not exist (the clocks change then)"))
}

/// A date without a time of day, if `text` is one.
fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

/// One point in time. A date alone is the start of that local day.
pub fn parse_time(text: &str, now: i64) -> Result<i64, String> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("now") {
        return Ok(now);
    }
    if let Ok(t) = DateTime::parse_from_rfc3339(text) {
        return Ok(t.timestamp_millis());
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(text, format) {
            return local_instant(naive, text);
        }
    }
    if let Some(date) = parse_date(text) {
        return Ok(day_range(date).from);
    }
    if let Ok(time) = NaiveTime::parse_from_str(text, "%H:%M") {
        return local_instant(local_date(now).and_time(time), text);
    }
    if let Ok(ms) = text.parse::<i64>() {
        return Ok(ms);
    }
    Err(format!("cannot read the time \"{text}\"; {TIME_HELP}"))
}

/// A range from the `range`, `from` and `to` arguments of a tool. Nothing given means today.
///
/// `range` is a keyword or one local date. `from` and `to` are times as in [`parse_time`]; a
/// `to` that is a date alone includes that whole day; a missing `to` means now.
pub fn parse_range(
    range: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
    now: i64,
) -> Result<Range, String> {
    let today_date = local_date(now);
    let back = |days: u64| {
        today_date
            .checked_sub_days(Days::new(days))
            .unwrap_or(today_date)
    };
    if let Some(range) = range {
        if from.is_some() || to.is_some() {
            return Err("give either \"range\" or \"from\" and \"to\", not both".into());
        }
        let key = range.trim().to_lowercase();
        return match key.as_str() {
            "today" => Ok(day_range(today_date)),
            "yesterday" => Ok(day_range(back(1))),
            "this_week" => {
                let monday = back(today_date.weekday().num_days_from_monday() as u64);
                let sunday = monday.checked_add_days(Days::new(6)).unwrap_or(monday);
                Ok(Range {
                    from: day_range(monday).from,
                    to: day_range(sunday).to,
                })
            }
            "last_7_days" => Ok(Range {
                from: day_range(back(6)).from,
                to: day_range(today_date).to,
            }),
            _ => match parse_date(&key) {
                Some(date) => Ok(day_range(date)),
                None => Err(format!(
                    "unknown range \"{range}\"; use {} or a date like 2026-12-10, or give \"from\" and \"to\"",
                    RANGE_KEYWORDS.join(", ")
                )),
            },
        };
    }
    let Some(from) = from else {
        return match to {
            Some(_) => Err("\"to\" needs \"from\" as well".into()),
            None => Ok(day_range(today_date)),
        };
    };
    let from = parse_time(from, now)?;
    let to = match to {
        None => now,
        Some(text) => match parse_date(text.trim()) {
            Some(date) => day_range(date).to,
            None => parse_time(text, now)?,
        },
    };
    if to < from {
        return Err("the range ends before it starts".into());
    }
    Ok(Range { from, to })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;

    /// Noon of a Wednesday, local time.
    fn noon() -> i64 {
        parse_time("2026-06-17T12:00", 0).unwrap()
    }

    #[test]
    fn rfc_3339_is_read_exactly() {
        assert_eq!(parse_time("1970-01-01T00:00:01Z", 0).unwrap(), 1000);
        assert_eq!(
            parse_time("2026-12-10T09:30:00+01:00", 0).unwrap(),
            parse_time("2026-12-10T08:30:00Z", 0).unwrap()
        );
        assert_eq!(parse_time(" 1970-01-01T00:00:00.250Z ", 0).unwrap(), 250);
    }

    #[test]
    fn local_forms_are_read_in_local_time() {
        let t = parse_time("2026-06-17T09:30", 0).unwrap();
        assert!(local_rfc3339(t).starts_with("2026-06-17T09:30:00"));
        assert_eq!(parse_time("2026-06-17 09:30", 0).unwrap(), t);
        assert_eq!(parse_time("2026-06-17T09:30:00", 0).unwrap(), t);
        assert_eq!(parse_time("2026-06-17T09:30:15", 0).unwrap(), t + 15_000);
        // A date alone is the start of the day.
        let day = parse_time("2026-06-17", 0).unwrap();
        assert!(local_rfc3339(day).starts_with("2026-06-17T00:00:00"));
        // A time alone is today.
        assert_eq!(parse_time("09:30", noon()).unwrap(), t);
        assert_eq!(parse_time("now", 42).unwrap(), 42);
        assert_eq!(parse_time("1781524800000", 0).unwrap(), 1_781_524_800_000);
    }

    #[test]
    fn an_unreadable_time_says_what_is_accepted() {
        let err = parse_time("next tuesday", 0).unwrap_err();
        assert!(
            err.contains("next tuesday") && err.contains("RFC 3339"),
            "{err}"
        );
        assert!(parse_time("2026-13-40", 0).is_err());
        assert!(parse_time("", 0).is_err());
    }

    #[test]
    fn nothing_given_means_today() {
        let now = noon();
        let r = parse_range(None, None, None, now).unwrap();
        assert_eq!(r, today(now));
        assert_eq!(r, parse_range(Some("today"), None, None, now).unwrap());
        assert!(r.from <= now && now < r.to);
        assert!(local_rfc3339(r.from).starts_with("2026-06-17T00:00:00"));
        assert!(local_rfc3339(r.to).starts_with("2026-06-18T00:00:00"));
    }

    #[test]
    fn range_keywords_cover_the_named_days() {
        let now = noon();
        let today = today(now);
        let yesterday = parse_range(Some("yesterday"), None, None, now).unwrap();
        assert_eq!(yesterday.to, today.from);
        assert!(local_rfc3339(yesterday.from).starts_with("2026-06-16T00:00:00"));

        // 2026-06-17 is a Wednesday: the week runs from Monday the 15th to Sunday the 21st.
        let week = parse_range(Some("this_week"), None, None, now).unwrap();
        assert!(local_rfc3339(week.from).starts_with("2026-06-15T00:00:00"));
        assert!(local_rfc3339(week.to).starts_with("2026-06-22T00:00:00"));

        let seven = parse_range(Some("Last_7_Days"), None, None, now).unwrap();
        assert!(local_rfc3339(seven.from).starts_with("2026-06-11T00:00:00"));
        assert_eq!(seven.to, today.to);

        let one = parse_range(Some("2026-06-01"), None, None, now).unwrap();
        assert!(local_rfc3339(one.from).starts_with("2026-06-01T00:00:00"));
        assert!(local_rfc3339(one.to).starts_with("2026-06-02T00:00:00"));
    }

    #[test]
    fn from_and_to_make_a_range() {
        let now = noon();
        let r = parse_range(
            None,
            Some("2026-06-17T09:00"),
            Some("2026-06-17T10:00"),
            now,
        )
        .unwrap();
        assert_eq!(r.to - r.from, HOUR);
        // A missing end is now.
        let open = parse_range(None, Some("09:00"), None, now).unwrap();
        assert_eq!((open.from, open.to), (r.from, now));
        // An end that is a date includes that day.
        let days = parse_range(None, Some("2026-06-15"), Some("2026-06-16"), now).unwrap();
        assert!(local_rfc3339(days.to).starts_with("2026-06-17T00:00:00"));
    }

    #[test]
    fn bad_ranges_are_refused_with_a_reason() {
        let now = noon();
        let err = parse_range(Some("last_month"), None, None, now).unwrap_err();
        assert!(
            err.contains("last_month") && err.contains("this_week"),
            "{err}"
        );
        assert!(parse_range(Some("today"), Some("09:00"), None, now).is_err());
        assert!(parse_range(None, None, Some("09:00"), now).is_err());
        let err = parse_range(None, Some("10:00"), Some("09:00"), now).unwrap_err();
        assert!(err.contains("before it starts"), "{err}");
    }

    #[test]
    fn durations_read_well() {
        assert_eq!(duration_text(0), "0 s");
        assert_eq!(duration_text(-5), "0 s");
        assert_eq!(duration_text(45_000), "45 s");
        assert_eq!(duration_text(59_600), "1 min");
        assert_eq!(duration_text(12 * 60_000), "12 min");
        assert_eq!(duration_text(65 * 60_000), "1 h 05 min");
        assert_eq!(duration_text(10 * HOUR), "10 h 00 min");
        assert_eq!(duration_text(26 * HOUR + 30 * 60_000), "26 h 30 min");
    }

    #[test]
    fn days_are_written_as_dates() {
        assert_eq!(day_text(20261210), "2026-12-10");
    }
}
