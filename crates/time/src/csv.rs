//! Exchange of the user's entries as a CSV file in the layout of Toggl Track.
//!
//! Sources, read 2026-12-15:
//! - Import: <https://support.toggl.com/en/articles/2216070-editing-and-uploading-a-csv-file>
//!   names the columns `User, Email, Client, Client External Reference, Project, Project External
//!   Reference, Task, Description, Billable, Start date, Start time, Duration, Tags`; `Email`,
//!   `Start date`, `Start time` and `Duration` are required there.
//! - <https://support.toggl.com/en-us/article/toggl-track-csv-import-guide-yx49tl/> says files
//!   are comma separated and UTF-8, that "the end date and end time are ignored" (the end is
//!   calculated from the start and the duration), that entries identical in every column,
//!   start included, are merged, and that a Detailed report export can be uploaded again.
//! - The page of the Detailed report export, <https://support.toggl.com/detailed-report>, does
//!   not list the export's columns, nor the formats of dates, times, durations and tags.
//!
//! The formats below are therefore the commonly documented ones and are NOT verified against a
//! current Toggl export: the header of the Detailed report, `User, Email, Client, Project, Task,
//! Description, Billable, Start date, End date, Start time, End time, Duration, Tags`; dates as
//! `YYYY-MM-DD`, times as `HH:MM:SS`, the duration as `HH:MM:SS`, tags in one cell separated by
//! a comma and a space. Toggl needs an `Email` that belongs to a workspace member, so the export
//! writes the placeholder [`EXPORT_EMAIL`] (and [`EXPORT_USER`]) in every row; change it before
//! uploading. Client, Task and Billable are written empty and `No`.
//!
//! The import reads columns by header name (case and surrounding spaces do not matter), ignores
//! columns it does not know and accepts the layout of either page. Rules:
//! - Times are local and whole seconds. The end is the start plus the duration (without a
//!   `Duration` column, the end date and time are used). A local time that happens twice (autumn)
//!   takes the earlier offset; one that does not exist (spring) moves forward by the gap.
//! - A row whose duration is negative or whose end is before its start is reported and skipped.
//! - A row is a duplicate, and skipped, when the user already has a finished entry with the same
//!   start and end (truncated to the second), the same trimmed description and the same project
//!   name without case; rows repeated inside the file count as duplicates too.
//! - Exporting writes the start and the end truncated to the second, so an export imported again
//!   into the record it came from adds nothing even though the record keeps milliseconds. (The
//!   one exception is an entry inside the repeated hour of autumn: the file cannot tell the two
//!   passes of that hour apart, so the second pass comes back an hour early.)

use std::collections::HashSet;
use std::io::{Read, Write};

use chrono::{LocalResult, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeDelta, TimeZone};
use rusqlite::params;

use crate::USER;
use crate::changes::Kind;
use crate::db::TimeDb;
use crate::entries;
use crate::error::{Error, Result, invalid};
use crate::model::{Entry, EntryFilter, ImportReport, OwnerFilter};
use crate::{projects, tags};

/// Written in the `Email` column of every exported row; Toggl wants the address of a workspace
/// member there, so replace it before uploading.
pub const EXPORT_EMAIL: &str = "user@endroll.local";
/// Written in the `User` column of every exported row.
pub const EXPORT_USER: &str = "Endroll";

const HEADER: [&str; 13] = [
    "User",
    "Email",
    "Client",
    "Project",
    "Task",
    "Description",
    "Billable",
    "Start date",
    "End date",
    "Start time",
    "End time",
    "Duration",
    "Tags",
];

fn csv_error(e: csv::Error) -> Error {
    Error::Io(e.into())
}

/// The instant of a local date and time, in Unix milliseconds.
pub(crate) fn local_to_ts<Tz: TimeZone>(tz: &Tz, naive: NaiveDateTime) -> i64 {
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(t) => t.timestamp_millis(),
        LocalResult::Ambiguous(first, second) => {
            first.timestamp_millis().min(second.timestamp_millis())
        }
        LocalResult::None => {
            // Inside the gap of spring: read the time with the offset that was in force before
            // the gap, which lands the same distance after it.
            let before = tz
                .from_local_datetime(&(naive - TimeDelta::hours(3)))
                .earliest()
                .map_or(0, |t| i64::from(t.offset().fix().local_minus_utc()));
            naive.and_utc().timestamp_millis() - before * 1000
        }
    }
}

fn local_naive<Tz: TimeZone>(tz: &Tz, ts_secs: i64) -> NaiveDateTime {
    tz.timestamp_opt(ts_secs, 0).single().map_or_else(
        || {
            chrono::DateTime::from_timestamp(ts_secs, 0)
                .unwrap_or_default()
                .naive_utc()
        },
        |t| t.naive_local(),
    )
}

fn duration_text(secs: i64) -> String {
    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

pub(crate) fn export_in<Tz: TimeZone>(
    db: &TimeDb,
    tz: &Tz,
    from: i64,
    to: i64,
    tag: Option<&str>,
    out: &mut dyn Write,
) -> Result<u64> {
    let filter = EntryFilter {
        owner: OwnerFilter::User,
        tag: tag.map(str::to_string),
    };
    let entries = db.entries_filtered(from, to, &filter)?;
    let names: std::collections::HashMap<i64, String> = db
        .projects(true)?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();
    let mut writer = csv::Writer::from_writer(out);
    writer.write_record(HEADER).map_err(csv_error)?;
    let mut count = 0;
    for e in entries {
        let Some(end) = e.end_ts else { continue };
        let start_s = e.start_ts.div_euclid(1000);
        let end_s = end.div_euclid(1000);
        let (start, end_local) = (local_naive(tz, start_s), local_naive(tz, end_s));
        let project = e
            .project_id
            .and_then(|id| names.get(&id))
            .map_or("", String::as_str);
        writer
            .write_record([
                EXPORT_USER,
                EXPORT_EMAIL,
                "",
                project,
                "",
                &e.description,
                "No",
                &start.format("%Y-%m-%d").to_string(),
                &end_local.format("%Y-%m-%d").to_string(),
                &start.format("%H:%M:%S").to_string(),
                &end_local.format("%H:%M:%S").to_string(),
                &duration_text(end_s - start_s),
                &e.tags.join(", "),
            ])
            .map_err(csv_error)?;
        count += 1;
    }
    writer.flush()?;
    Ok(count)
}

// ---------------------------------------------------------------------------------------------
// Import

/// Positions of the columns the import uses.
struct Columns {
    start_date: usize,
    start_time: usize,
    duration: Option<usize>,
    end_date: Option<usize>,
    end_time: Option<usize>,
    description: Option<usize>,
    project: Option<usize>,
    tags: Option<usize>,
}

impl Columns {
    fn find(header: &csv::StringRecord) -> Result<Self> {
        let names: Vec<String> = header
            .iter()
            .map(|h| h.trim().trim_start_matches('\u{feff}').to_lowercase())
            .collect();
        let at = |name: &str| names.iter().position(|n| n == name);
        let (Some(start_date), Some(start_time)) = (at("start date"), at("start time")) else {
            return invalid(
                "the file has no \"Start date\" and \"Start time\" columns; is it a Toggl Track CSV file?",
            );
        };
        let cols = Self {
            start_date,
            start_time,
            duration: at("duration"),
            end_date: at("end date"),
            end_time: at("end time"),
            description: at("description"),
            project: at("project"),
            tags: at("tags"),
        };
        if cols.duration.is_none() && (cols.end_date.is_none() || cols.end_time.is_none()) {
            return invalid(
                "the file has no \"Duration\" column (or \"End date\" and \"End time\"), so the length of the entries is unknown",
            );
        }
        Ok(cols)
    }
}

fn parse_date(text: &str) -> Option<NaiveDate> {
    ["%Y-%m-%d", "%Y/%m/%d"]
        .iter()
        .find_map(|f| NaiveDate::parse_from_str(text, f).ok())
}

fn parse_time(text: &str) -> Option<NaiveTime> {
    ["%H:%M:%S", "%H:%M", "%I:%M:%S %p", "%I:%M %p"]
        .iter()
        .find_map(|f| NaiveTime::parse_from_str(text, f).ok())
}

/// `H:MM:SS` or `H:MM`; hours may be any number. `Err` carries a reason.
fn parse_duration(text: &str) -> std::result::Result<i64, &'static str> {
    if text.starts_with('-') {
        return Err("the duration is negative");
    }
    let parts: Vec<&str> = text.split(':').collect();
    let number = |s: &str| s.trim().parse::<i64>().ok().filter(|n| *n >= 0);
    let (h, m, s) = match parts.as_slice() {
        [h, m, s] => (number(h), number(m), number(s)),
        [h, m] => (number(h), number(m), Some(0)),
        _ => return Err("the duration is not like 01:30:00"),
    };
    match (h, m, s) {
        (Some(h), Some(m), Some(s)) if m < 60 && s < 60 && h < 100_000 => Ok(h * 3600 + m * 60 + s),
        _ => Err("the duration is not like 01:30:00"),
    }
}

/// One row, read and checked, waiting to be added.
struct Row {
    start_s: i64,
    end_s: i64,
    description: String,
    project: Option<String>,
    tags: Vec<String>,
}

fn read_row<Tz: TimeZone>(
    tz: &Tz,
    cols: &Columns,
    rec: &csv::StringRecord,
) -> std::result::Result<Row, String> {
    let cell = |i: Option<usize>| i.and_then(|i| rec.get(i)).unwrap_or("").trim();
    let start_date = cell(Some(cols.start_date));
    let start_time = cell(Some(cols.start_time));
    let date = parse_date(start_date)
        .ok_or_else(|| format!("the start date \"{start_date}\" is not like 2026-12-10"))?;
    let time = parse_time(start_time)
        .ok_or_else(|| format!("the start time \"{start_time}\" is not like 09:30:00"))?;
    let start_ts = local_to_ts(tz, date.and_time(time));
    let start_s = start_ts.div_euclid(1000);

    let duration = cell(cols.duration);
    let end_s = if !duration.is_empty() {
        start_s + parse_duration(duration).map_err(|why| format!("{why} (\"{duration}\")"))?
    } else if cols.end_date.is_some() && cols.end_time.is_some() {
        let (end_date, end_time) = (cell(cols.end_date), cell(cols.end_time));
        let d = parse_date(end_date)
            .ok_or_else(|| format!("the end date \"{end_date}\" is not like 2026-12-10"))?;
        let t = parse_time(end_time)
            .ok_or_else(|| format!("the end time \"{end_time}\" is not like 17:30:00"))?;
        let end = local_to_ts(tz, d.and_time(t)).div_euclid(1000);
        if end < start_s {
            return Err("the entry ends before it starts".to_string());
        }
        end
    } else {
        return Err("the row has no duration".to_string());
    };

    let project = cell(cols.project);
    let project = if project.is_empty() {
        None
    } else {
        Some(projects::clean_name(project).map_err(|e| e.to_string())?)
    };
    let tag_names: Vec<String> = cell(cols.tags)
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    let tag_names = tags::clean_tags(&tag_names).map_err(|e| e.to_string())?;
    Ok(Row {
        start_s,
        end_s,
        description: cell(cols.description).to_string(),
        project,
        tags: tag_names,
    })
}

/// Whether the user already has a finished entry that is `row`.
fn exists(conn: &rusqlite::Connection, row: &Row) -> Result<bool> {
    let mut stmt = conn.prepare_cached(
        "SELECT e.end_ts, e.description, p.name_key
         FROM entries e LEFT JOIN projects p ON p.id = e.project_id
         WHERE e.owner = ?1 AND e.end_ts IS NOT NULL AND e.start_ts >= ?2 AND e.start_ts < ?3",
    )?;
    let wanted = row.project.as_deref().map(str::to_lowercase);
    let mut rows = stmt.query(params![USER, row.start_s * 1000, row.start_s * 1000 + 1000])?;
    while let Some(r) = rows.next()? {
        let end: i64 = r.get(0)?;
        let description: String = r.get(1)?;
        let project: Option<String> = r.get(2)?;
        if end.div_euclid(1000) == row.end_s && description == row.description && project == wanted
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn import_in<Tz: TimeZone>(
    db: &TimeDb,
    tz: &Tz,
    input: &mut dyn Read,
    created_by: &str,
    now: i64,
) -> Result<ImportReport> {
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
    let header = reader.headers().map_err(csv_error)?.clone();
    let cols = Columns::find(&header)?;

    let mut report = ImportReport::default();
    let mut rows = Vec::new();
    for record in reader.records() {
        match record {
            Ok(rec) => {
                if rec.iter().all(|f| f.trim().is_empty()) {
                    continue;
                }
                match read_row(tz, &cols, &rec) {
                    Ok(row) => rows.push(row),
                    Err(why) => {
                        let line = rec.position().map_or(0, |p| p.line());
                        report.errors.push(format!("line {line}: {why}"));
                    }
                }
            }
            Err(e) if matches!(e.kind(), csv::ErrorKind::Io(_)) => return Err(csv_error(e)),
            Err(e) => {
                let line = e.position().map_or(0, |p| p.line());
                report
                    .errors
                    .push(format!("line {line}: the row could not be read ({e})"));
            }
        }
    }

    let created_by = entries::clean_name(created_by, "creator")?;
    let added = db.journaled(|c, changes| {
        changes.title("Imported entries from CSV");
        let mut seen: HashSet<(i64, i64, String, Option<String>)> = HashSet::new();
        let mut out = ImportReport::default();
        for row in &rows {
            let key = (
                row.start_s,
                row.end_s,
                row.description.clone(),
                row.project.as_deref().map(str::to_lowercase),
            );
            if !seen.insert(key) || exists(c, row)? {
                out.skipped += 1;
                continue;
            }
            let project_id = match &row.project {
                Some(name) => {
                    let (id, created) = projects::find_or_create(c, name, now)?;
                    if created {
                        changes.created(Kind::Project, id);
                        out.projects_created += 1;
                    }
                    Some(id)
                }
                None => None,
            };
            let entry = Entry {
                id: 0,
                start_ts: row.start_s * 1000,
                end_ts: Some(row.end_s * 1000),
                project_id,
                description: row.description.clone(),
                owner: USER.to_string(),
                created_by: created_by.clone(),
                created_ts: now,
                updated_ts: now,
                tags: row.tags.clone(),
                ..Entry::default()
            };
            let (_, new_tags) = entries::insert_counting(c, changes, &entry)?;
            out.tags_created += new_tags;
            out.added += 1;
        }
        Ok(out)
    })?;
    report.added = added.added;
    report.skipped = added.skipped;
    report.projects_created = added.projects_created;
    report.tags_created = added.tags_created;
    Ok(report)
}

impl TimeDb {
    /// Write the user's finished entries that overlap `[from, to)`, with `tag` only those that
    /// carry it, as a Toggl Track style CSV file, oldest first, in local time; returns how many.
    /// See the module comment for the layout.
    pub fn export_csv(
        &self,
        from: i64,
        to: i64,
        tag: Option<&str>,
        out: &mut dyn Write,
    ) -> Result<u64> {
        export_in(self, &chrono::Local, from, to, tag, out)
    }

    /// Add the entries of a Toggl Track style CSV file as the user's own, created by
    /// `created_by`. Missing projects and tags are created, entries the user already has are
    /// skipped, and rows that cannot be read are listed in the report and skipped; the rest is
    /// added in one step. Fails only when the file has no usable header.
    pub fn import_csv(
        &self,
        input: &mut dyn Read,
        created_by: &str,
        now: i64,
    ) -> Result<ImportReport> {
        import_in(self, &chrono::Local, input, created_by, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testutil::open;
    use crate::model::NewEntry;
    use chrono::Utc;
    use chrono_tz::Europe::Berlin;

    const HEADER_LINE: &str = "User,Email,Client,Project,Task,Description,Billable,Start date,End date,Start time,End time,Duration,Tags\n";

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> i64 {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, s)
            .unwrap()
            .timestamp_millis()
    }

    fn add(db: &TimeDb, start: i64, end: i64, desc: &str, project: Option<&str>, tags: &[&str]) {
        let project_id = project.map(|n| {
            match db
                .projects(true)
                .unwrap()
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(n))
            {
                Some(p) => p.id,
                None => db.project_create(n, None, 0).unwrap().id,
            }
        });
        db.entry_add(
            &NewEntry {
                start_ts: start,
                end_ts: Some(end),
                project_id,
                description: desc.into(),
                owner: crate::USER.into(),
                created_by: crate::USER.into(),
                tags: tags.iter().map(|t| t.to_string()).collect(),
            },
            end,
        )
        .unwrap();
    }

    fn export(db: &TimeDb) -> String {
        let mut out = Vec::new();
        export_in(db, &Berlin, i64::MIN / 2, i64::MAX / 2, None, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    fn import(db: &TimeDb, text: &str) -> ImportReport {
        import_in(db, &Berlin, &mut text.as_bytes(), "importer", 5).unwrap()
    }

    /// The comparable part of every entry: seconds, text, project name, tags.
    #[allow(clippy::type_complexity)]
    fn shape(db: &TimeDb) -> Vec<(i64, i64, String, Option<String>, Vec<String>)> {
        let names: std::collections::HashMap<i64, String> = db
            .projects(true)
            .unwrap()
            .into_iter()
            .map(|p| (p.id, p.name))
            .collect();
        db.entries_between(i64::MIN / 2, i64::MAX / 2, &OwnerFilter::All)
            .unwrap()
            .into_iter()
            .map(|e| {
                (
                    e.start_ts.div_euclid(1000),
                    e.end_ts.unwrap().div_euclid(1000),
                    e.description,
                    e.project_id.map(|id| names[&id].clone()),
                    e.tags,
                )
            })
            .collect()
    }

    #[test]
    fn the_export_writes_the_detailed_report_layout_in_local_time() {
        let (_d, db) = open();
        // 12:00:30.700 UTC in June is 14:00:30 in Berlin.
        add(
            &db,
            utc(2026, 6, 15, 12, 0, 30) + 700,
            utc(2026, 6, 15, 13, 30, 31) + 100,
            "Write, \"quote\"",
            Some("End roll"),
            &["b", "A"],
        );
        add(
            &db,
            utc(2026, 6, 15, 14, 0, 0),
            utc(2026, 6, 15, 14, 0, 0),
            "",
            None,
            &[],
        );
        // Entries of an agent and a running timer are not exported.
        db.entry_add(
            &NewEntry {
                start_ts: utc(2026, 6, 15, 9, 0, 0),
                end_ts: Some(utc(2026, 6, 15, 10, 0, 0)),
                owner: "codex".into(),
                created_by: "codex".into(),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        db.timer_start(
            &crate::NewTimer {
                start_ts: Some(utc(2026, 6, 15, 15, 0, 0)),
                owner: crate::USER.into(),
                created_by: crate::USER.into(),
                ..Default::default()
            },
            utc(2026, 6, 15, 15, 0, 0),
        )
        .unwrap();

        let mut out = Vec::new();
        let n = export_in(
            &db,
            &Berlin,
            utc(2026, 6, 15, 0, 0, 0),
            utc(2026, 6, 16, 0, 0, 0),
            None,
            &mut out,
        )
        .unwrap();
        assert_eq!(n, 2);
        let text = String::from_utf8(out).unwrap();
        assert_eq!(
            text,
            format!(
                "{HEADER_LINE}\
                 Endroll,user@endroll.local,,End roll,,\"Write, \"\"quote\"\"\",No,2026-06-15,2026-06-15,14:00:30,15:30:31,01:30:01,\"A, b\"\n\
                 Endroll,user@endroll.local,,,,,No,2026-06-15,2026-06-15,16:00:00,16:00:00,00:00:00,\n"
            )
        );
        // The range limits what is written.
        let mut none = Vec::new();
        let n = export_in(
            &db,
            &Berlin,
            utc(2026, 6, 20, 0, 0, 0),
            utc(2026, 6, 21, 0, 0, 0),
            None,
            &mut none,
        )
        .unwrap();
        assert_eq!(n, 0);
        assert_eq!(String::from_utf8(none).unwrap(), HEADER_LINE);
    }

    #[test]
    fn an_export_imported_into_an_empty_record_gives_the_same_entries_and_again_adds_nothing() {
        let (_d, source) = open();
        add(
            &source,
            utc(2026, 6, 15, 7, 0, 0) + 123,
            utc(2026, 6, 15, 8, 30, 0) + 999,
            "one",
            Some("Alpha"),
            &["x", "Y"],
        );
        add(
            &source,
            utc(2026, 6, 15, 9, 0, 0),
            utc(2026, 6, 16, 9, 0, 0),
            "across days, \"quoted\"\nsecond line",
            Some("beta"),
            &[],
        );
        add(
            &source,
            utc(2026, 6, 17, 9, 0, 0),
            utc(2026, 6, 17, 9, 0, 0),
            "",
            None,
            &[],
        );
        add(
            &source,
            utc(2026, 6, 18, 9, 0, 0),
            utc(2026, 6, 18, 10, 0, 0),
            "one",
            Some("ALPHA"),
            &["x"],
        );
        let text = export(&source);

        // Back into its own source, which keeps milliseconds: nothing is added.
        let again = import(&source, &text);
        assert_eq!((again.added, again.skipped), (0, 4), "{again:?}");
        assert!(again.errors.is_empty());

        let (_d2, empty) = open();
        let report = import(&empty, &text);
        assert_eq!(
            report,
            ImportReport {
                added: 4,
                skipped: 0,
                projects_created: 2,
                tags_created: 2,
                errors: vec![]
            }
        );
        assert_eq!(shape(&empty), shape(&source));
        let imported = empty
            .entries_between(0, i64::MAX / 2, &OwnerFilter::All)
            .unwrap();
        assert!(
            imported
                .iter()
                .all(|e| e.owner == "user" && e.created_by == "importer")
        );
        assert!(
            imported
                .iter()
                .all(|e| e.start_ts % 1000 == 0 && e.created_ts == 5)
        );

        let second = import(&empty, &text);
        assert_eq!((second.added, second.skipped), (0, 4));
        assert_eq!((second.projects_created, second.tags_created), (0, 0));
        assert_eq!(
            empty
                .entries_between(0, i64::MAX / 2, &OwnerFilter::All)
                .unwrap()
                .len(),
            4
        );
        // Exporting what was imported gives the same file.
        assert_eq!(export(&empty), text);
    }

    #[test]
    fn local_times_follow_the_dst_rules() {
        // Spring: 02:30 on 2026-03-29 does not exist in Berlin and moves to 03:30 (01:30 UTC).
        let naive = |d: &str| NaiveDateTime::parse_from_str(d, "%Y-%m-%d %H:%M:%S").unwrap();
        assert_eq!(
            local_to_ts(&Berlin, naive("2026-03-29 02:30:00")),
            utc(2026, 3, 29, 1, 30, 0)
        );
        assert_eq!(
            local_to_ts(&Berlin, naive("2026-03-29 01:59:59")),
            utc(2026, 3, 29, 0, 59, 59)
        );
        assert_eq!(
            local_to_ts(&Berlin, naive("2026-03-29 03:00:00")),
            utc(2026, 3, 29, 1, 0, 0)
        );
        // Autumn: 02:30 on 2026-10-25 happens twice; the earlier one (+02:00) is taken.
        assert_eq!(
            local_to_ts(&Berlin, naive("2026-10-25 02:30:00")),
            utc(2026, 10, 25, 0, 30, 0)
        );

        // The end is the start plus the duration, in absolute time, across the changes.
        let (_d, db) = open();
        let text = format!(
            "{HEADER_LINE}\
             u,e,,P,,spring,No,2026-03-29,2026-03-29,01:30:00,03:30:00,01:00:00,\n\
             u,e,,P,,autumn,No,2026-10-25,2026-10-25,01:30:00,02:30:00,02:00:00,\n"
        );
        let report = import(&db, &text);
        assert_eq!(report.added, 2, "{report:?}");
        let rows = shape(&db);
        // 01:30 CET is 00:30 UTC; one hour later is 03:30 CEST.
        assert_eq!(rows[0].0, utc(2026, 3, 29, 0, 30, 0).div_euclid(1000));
        assert_eq!(rows[0].1, utc(2026, 3, 29, 1, 30, 0).div_euclid(1000));
        // 01:30 CEST is 23:30 UTC the day before; two hours later is 01:30 UTC.
        assert_eq!(rows[1].0, utc(2026, 10, 24, 23, 30, 0).div_euclid(1000));
        assert_eq!(rows[1].1, utc(2026, 10, 25, 1, 30, 0).div_euclid(1000));
        // An entry across the spring change exports as local times and comes back the same.
        let text = export(&db);
        assert!(
            text.contains("2026-03-29,2026-03-29,01:30:00,03:30:00,01:00:00"),
            "{text}"
        );
        let (_d2, other) = open();
        import(&other, &text);
        assert_eq!(shape(&other), shape(&db));
    }

    #[test]
    fn bad_rows_are_reported_with_their_line_and_skipped() {
        let (_d, db) = open();
        let text = format!(
            "{HEADER_LINE}\
             u,e,,P,,fine,No,2026-06-15,,09:00:00,,01:00:00,\n\
             u,e,,P,,bad date,No,15.06.2026,,09:00:00,,01:00:00,\n\
             u,e,,P,,bad time,No,2026-06-15,,9 o'clock,,01:00:00,\n\
             u,e,,P,,negative,No,2026-06-15,,09:00:00,,-01:00:00,\n\
             u,e,,P,,bad duration,No,2026-06-15,,09:00:00,,soon,\n\
             u,e,,P,,bad tag,No,2026-06-15,,09:00:00,,01:00:00,\"ok, {}\"\n\
             ,,,,,,,,,,,,\n\
             u,e,,P,,no duration,No,2026-06-15,,09:00:00,,,\n\
             short,row\n\
             u,e,,P,,fine too,No,2026-06-15,,11:00:00,,00:30:00,\n",
            "t".repeat(41)
        );
        let report = import(&db, &text);
        assert_eq!((report.added, report.skipped), (2, 0), "{report:?}");
        assert_eq!(report.errors.len(), 7, "{:#?}", report.errors);
        for (i, line) in [3, 4, 5, 6, 7, 9, 10].iter().enumerate() {
            assert!(
                report.errors[i].starts_with(&format!("line {line}:")),
                "{:?}",
                report.errors
            );
        }
        assert!(report.errors[0].contains("15.06.2026"));
        assert!(report.errors[2].contains("negative"));
        assert!(report.errors[4].contains("too long"));
        // Nothing of a bad row is created, not even its tags.
        assert_eq!(db.tags().unwrap().len(), 0);
        assert_eq!(db.projects(true).unwrap().len(), 1);
    }

    #[test]
    fn a_file_without_the_needed_columns_is_refused() {
        let (_d, db) = open();
        for text in [
            "",
            "a,b\n1,2\n",
            "Start date,Start time\n2026-06-15,09:00:00\n",
        ] {
            match import_in(&db, &Berlin, &mut text.as_bytes(), "i", 0) {
                Err(Error::Invalid(msg)) => assert!(msg.contains("column"), "{msg}"),
                other => panic!("expected Invalid for {text:?}, got {other:?}"),
            }
        }
        assert!(matches!(
            import_in(&db, &Berlin, &mut "x".as_bytes(), " ", 0),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn the_import_reads_either_layout_by_header_name_and_ignores_the_rest() {
        let (_d, db) = open();
        // The import page's layout: no end columns, another order, an unknown column, a BOM.
        let text = "\u{feff}tags , DESCRIPTION,Duration,Start time,Start date,Mystery,Project\n\
                    \"a, b\", work ,1:30,9:15,2026-06-15,?,Site\n\
                    ,more,0:10:00,10:00 AM,2026/06/15,?,\n";
        let report = import(&db, text);
        assert_eq!((report.added, report.errors.len()), (2, 0), "{report:?}");
        let rows = shape(&db);
        assert_eq!(rows[0].2, "work");
        assert_eq!(rows[0].3.as_deref(), Some("Site"));
        assert_eq!(rows[0].4, vec!["a", "b"]);
        assert_eq!(rows[0].1 - rows[0].0, 5400);
        assert_eq!(rows[1].0, utc(2026, 6, 15, 8, 0, 0).div_euclid(1000));

        // Without a Duration column the end columns give the length.
        let text = "Start date,Start time,End date,End time\n\
                    2026-06-16,09:00:00,2026-06-16,10:30:00\n\
                    2026-06-16,09:00:00,2026-06-16,08:00:00\n";
        let report = import(&db, text);
        assert_eq!((report.added, report.errors.len()), (1, 1), "{report:?}");
        assert!(report.errors[0].contains("ends before"));
    }

    #[test]
    fn duplicates_are_found_in_the_record_and_inside_the_file() {
        let (_d, db) = open();
        add(
            &db,
            utc(2026, 6, 15, 7, 0, 0),
            utc(2026, 6, 15, 8, 0, 0),
            "work",
            Some("Alpha"),
            &[],
        );
        // An agent's entry, an entry of another project and a running timer are not duplicates.
        db.entry_add(
            &NewEntry {
                start_ts: utc(2026, 6, 15, 9, 0, 0),
                end_ts: Some(utc(2026, 6, 15, 10, 0, 0)),
                description: "agent".into(),
                owner: "codex".into(),
                created_by: "codex".into(),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        let text = format!(
            "{HEADER_LINE}\
             u,e,,alpha,,  work ,No,2026-06-15,,09:00:00,,01:00:00,\n\
             u,e,,Beta,,work,No,2026-06-15,,09:00:00,,01:00:00,\n\
             u,e,,Beta,,work,No,2026-06-15,,09:00:00,,01:00:00,x\n\
             u,e,,Beta,,work,No,2026-06-15,,09:00:00,,01:00:01,\n\
             u,e,,,,agent,No,2026-06-15,,11:00:00,,01:00:00,\n\
             u,e,,,,agent,No,2026-06-15,,11:00:00,,01:00:00,\n"
        );
        let report = import(&db, &text);
        // Row 1 exists; row 3 repeats row 2 (tags do not make a difference) and row 6 row 5.
        assert_eq!((report.added, report.skipped), (3, 3), "{report:?}");
        assert_eq!(report.projects_created, 1);
        assert_eq!(report.tags_created, 0);
        assert_eq!(
            db.entries_between(0, i64::MAX / 2, &OwnerFilter::All)
                .unwrap()
                .len(),
            5
        );
    }

    #[test]
    fn the_machines_own_zone_round_trips_too() {
        let (_d, db) = open();
        add(
            &db,
            utc(2026, 6, 15, 7, 0, 0) + 5,
            utc(2026, 6, 15, 8, 0, 0) + 9,
            "local",
            Some("P"),
            &["t"],
        );
        let mut out = Vec::new();
        assert_eq!(db.export_csv(0, i64::MAX / 2, None, &mut out).unwrap(), 1);
        let report = db.import_csv(&mut out.as_slice(), "me", 1).unwrap();
        assert_eq!((report.added, report.skipped), (0, 1));
        let (_d2, empty) = open();
        let report = empty.import_csv(&mut out.as_slice(), "me", 1).unwrap();
        assert_eq!(report.added, 1);
        assert_eq!(shape(&empty), shape(&db));
    }

    #[test]
    fn a_large_import_is_one_request_that_undo_takes_back() {
        let (_d, db) = open();
        let mut text = HEADER_LINE.to_string();
        for i in 0..3000u32 {
            let (day, minute) = (1 + i / 1000, i % 1000);
            text.push_str(&format!(
                ",,,,,Row {i},No,2026-06-{day:02},,{:02}:{:02}:00,,00:00:30,\n",
                minute / 60,
                minute % 60
            ));
        }

        let started = std::time::Instant::now();
        assert_eq!(import(&db, &text).added, 3000);
        eprintln!("imported 3000 rows in {:?}", started.elapsed());

        let journal = db.journal().unwrap();
        let requests = journal.requests(10).unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].changes, 3000);
        assert_eq!(journal.list(Default::default()).unwrap().len(), 3000);
        assert_eq!(db.last_changes().len(), 3000);

        let started = std::time::Instant::now();
        // Every step of an undo is a journal write of its own. Among thousands, Windows now and
        // then refuses one ("disk I/O error"); undoing again, as the user would, does the rest.
        let undo = || {
            journal.undo_request(
                requests[0].id,
                crate::history::Origin::User,
                &crate::TimeApplier::new(&db),
            )
        };
        let mut result = undo();
        for _ in 0..2 {
            if !matches!(&result, Err(e) if e.to_string().contains("disk I/O error")) {
                break;
            }
            eprintln!("undo stopped once: {result:?}");
            result = undo();
        }
        result.unwrap();
        eprintln!("undone in {:?}", started.elapsed());
        assert!(shape(&db).is_empty());
    }
}
