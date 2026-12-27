//! The time record: activity periods, projects, entries, timers, tags, rules, assignments and CSV
//! files.
//!
//! The viewer acts for the person at the computer: its entries belong to [`end_time::USER`] and
//! the [`Caller`] says who made them. The current time always comes from this side.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

use end_core::now_ms;
use end_time::{
    Assignment, Entry, EntryFilter, EntryPatch, Error, ImportReport, NewAssignment, NewEntry,
    NewRule, NewTimer, OwnerFilter, Project, ProjectPatch, Rule, RulePatch, Sorter, Span, Tag,
    TimeDb, USER,
};
use serde::Serialize;

use super::{Data, Engine, Result, lock};

const DB_FILE: &str = "time.db";

/// Who asks for something to be made, as the time record stores it.
#[derive(Clone, Copy, Debug)]
pub struct Caller {
    /// `created_by` of new entries.
    pub created_by: &'static str,
    /// `source` of new rules and assignments.
    pub source: &'static str,
}

impl Caller {
    pub const VIEWER: Caller = Caller {
        created_by: "viewer",
        source: USER,
    };
}

/// An error as a sentence for the interface.
fn readable(e: Error) -> String {
    match e {
        Error::NotFound => "This item no longer exists.".to_string(),
        Error::Invalid(msg) => {
            let mut chars = msg.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => "The request is not valid.".to_string(),
            }
        }
        other => format!("The time record could not be used: {other}"),
    }
}

/// An activity period with the project an assignment or rule gives it, if any.
#[derive(Serialize, Debug, PartialEq)]
pub struct SpanView {
    #[serde(flatten)]
    span: Span,
    project_id: Option<i64>,
}

fn with_projects(spans: Vec<Span>, sorter: &Sorter) -> Vec<SpanView> {
    spans
        .into_iter()
        .map(|span| {
            let project_id = sorter.project_of(&span);
            SpanView { span, project_id }
        })
        .collect()
}

/// The tag to narrow to: none when absent or blank.
pub(super) fn clean_filter(tag: Option<String>) -> Option<String> {
    tag.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// Every owner, narrowed to `tag` when one is given.
pub(super) fn all_owners(tag: Option<String>) -> EntryFilter {
    EntryFilter {
        owner: OwnerFilter::All,
        tag: clean_filter(tag),
    }
}

fn continue_entry(db: &TimeDb, by: Caller, id: i64, now: i64) -> end_time::Result<Entry> {
    match db.entry(id)? {
        Some(e) if e.owner == USER => db.entry_continue(id, by.created_by, now),
        Some(_) => Err(Error::Invalid(
            "only your own entries can be continued".to_string(),
        )),
        None => Err(Error::NotFound),
    }
}

fn file_error(what: &str, path: &Path, e: std::io::Error) -> Error {
    Error::Invalid(format!("{what} {}: {e}", path.display()))
}

fn export_to(
    db: &TimeDb,
    from: i64,
    to: i64,
    tag: Option<&str>,
    path: &Path,
) -> end_time::Result<u64> {
    let file =
        File::create(path).map_err(|e| file_error("the file could not be created:", path, e))?;
    let mut out = BufWriter::new(file);
    let rows = db.export_csv(from, to, tag, &mut out);
    let flushed = out.flush();
    match (rows, flushed) {
        (Ok(rows), Ok(())) => Ok(rows),
        (Err(e), _) => {
            // Do not leave half a file behind.
            drop(out);
            let _ = std::fs::remove_file(path);
            Err(e)
        }
        (Ok(_), Err(e)) => Err(file_error("the file could not be written:", path, e)),
    }
}

fn import_from(db: &TimeDb, by: Caller, path: &Path, now: i64) -> end_time::Result<ImportReport> {
    let file =
        File::open(path).map_err(|e| file_error("the file could not be opened:", path, e))?;
    db.import_csv(&mut BufReader::new(file), by.created_by, now)
}

impl Engine {
    /// Run `f` on the time record, opened at the first use. A database or file error drops the
    /// connection, so the next call opens a new one.
    pub(super) fn time<T>(&self, f: impl FnOnce(&TimeDb) -> end_time::Result<T>) -> Result<T> {
        let mut slot = lock(&self.inner.time);
        if slot.is_none() {
            let opened = TimeDb::open(&self.inner.home.join(DB_FILE));
            *slot = Some(opened.map_err(|e| format!("The time record could not be opened: {e}"))?);
        }
        let (result, noted) = self.recorded(slot.as_ref().expect("opened above"), f);
        if matches!(result, Err(Error::Db(_) | Error::Io(_))) {
            *slot = None;
        }
        drop(slot);
        self.history_noted(noted);
        result.map_err(readable)
    }

    /// [`Engine::time`] for a change: says what changed once it has.
    fn change<T>(
        &self,
        what: &[Data],
        f: impl FnOnce(&TimeDb) -> end_time::Result<T>,
    ) -> Result<T> {
        let value = self.time(f)?;
        self.data_changed(what);
        Ok(value)
    }

    /// A removal: says nothing when there was nothing to remove.
    fn remove(
        &self,
        what: &[Data],
        f: impl FnOnce(&TimeDb) -> end_time::Result<bool>,
    ) -> Result<bool> {
        let removed = self.time(f)?;
        if removed {
            self.data_changed(what);
        }
        Ok(removed)
    }

    /// Activity periods overlapping `[from, to)`, by start, each with its project.
    pub fn spans(&self, from: i64, to: i64) -> Result<Vec<SpanView>> {
        self.time(|db| Ok(with_projects(db.spans_between(from, to)?, &db.sorter()?)))
    }

    pub fn projects(&self, include_archived: bool) -> Result<Vec<Project>> {
        self.time(|db| db.projects(include_archived))
    }

    pub fn project_create(&self, name: &str, color: Option<&str>) -> Result<Project> {
        self.change(&[Data::Projects], |db| {
            db.project_create(name, color, now_ms())
        })
    }

    pub fn project_update(&self, id: i64, patch: &ProjectPatch) -> Result<Project> {
        self.change(&[Data::Projects], |db| db.project_update(id, patch))
    }

    /// Entries of the project stay, without a project; its rules and assignments are removed.
    pub fn project_delete(&self, id: i64) -> Result<bool> {
        self.remove(
            &[
                Data::Projects,
                Data::Entries,
                Data::Rules,
                Data::Assignments,
            ],
            |db| db.project_delete(id),
        )
    }

    /// Entries of every owner overlapping `[from, to)`, running ones included; only those with
    /// `tag` when it is given.
    pub fn entries(&self, from: i64, to: i64, tag: Option<String>) -> Result<Vec<Entry>> {
        self.time(|db| db.entries_filtered(from, to, &all_owners(tag)))
    }

    /// Running entries of every owner.
    pub fn running(&self) -> Result<Vec<Entry>> {
        self.time(|db| db.running())
    }

    /// Start the user's timer; a timer of the user that is running stops first.
    pub fn timer_start(
        &self,
        by: Caller,
        project_id: Option<i64>,
        description: String,
        tags: Vec<String>,
    ) -> Result<Entry> {
        let timer = NewTimer {
            start_ts: None,
            project_id,
            description,
            owner: USER.to_string(),
            created_by: by.created_by.to_string(),
            tags,
            ..Default::default()
        };
        self.change(&[Data::Entries, Data::Tags], |db| {
            db.timer_start(&timer, now_ms())
        })
    }

    /// Stop the user's timer. `None` when none was running.
    pub fn timer_stop(&self) -> Result<Option<Entry>> {
        let stopped = self.time(|db| db.timer_stop(USER, now_ms()))?;
        if stopped.is_some() {
            self.data_changed(&[Data::Entries]);
        }
        Ok(stopped)
    }

    /// Add a finished entry of the user. Accepting a suggestion is this call with its values.
    pub fn entry_add(
        &self,
        by: Caller,
        start_ts: i64,
        end_ts: i64,
        project_id: Option<i64>,
        description: String,
        tags: Vec<String>,
    ) -> Result<Entry> {
        let entry = NewEntry {
            start_ts,
            end_ts: Some(end_ts),
            project_id,
            description,
            owner: USER.to_string(),
            created_by: by.created_by.to_string(),
            tags,
        };
        self.change(&[Data::Entries, Data::Tags], |db| {
            db.entry_add(&entry, now_ms())
        })
    }

    pub fn entry_update(&self, id: i64, patch: &EntryPatch) -> Result<Entry> {
        self.change(&[Data::Entries, Data::Tags], |db| {
            db.entry_update(id, patch, now_ms())
        })
    }

    /// Start a timer like the finished entry `id` of the user (project, description, tags); a
    /// timer that is running stops first, as with Start.
    pub fn entry_continue(&self, by: Caller, id: i64) -> Result<Entry> {
        self.change(&[Data::Entries, Data::Tags], |db| {
            continue_entry(db, by, id, now_ms())
        })
    }

    pub fn entry_delete(&self, id: i64) -> Result<bool> {
        self.remove(&[Data::Entries, Data::Tags], |db| db.entry_delete(id))
    }

    /// Every tag by name, with the number of entries that carry it.
    pub fn tags(&self) -> Result<Vec<Tag>> {
        self.time(|db| db.tags())
    }

    /// Rename a tag; onto an existing name the two merge.
    pub fn tag_rename(&self, id: i64, name: &str) -> Result<Tag> {
        self.change(&[Data::Tags, Data::Entries], |db| db.tag_rename(id, name))
    }

    /// Remove a tag from every entry and forget it. The entries stay.
    pub fn tag_delete(&self, id: i64) -> Result<bool> {
        self.remove(&[Data::Tags, Data::Entries], |db| db.tag_delete(id))
    }

    /// Write the user's finished entries overlapping `[from, to)`, with `tag` only those that
    /// carry it, to `path` as a Toggl Track style CSV file; returns how many rows were written.
    pub fn export_csv(&self, from: i64, to: i64, tag: Option<String>, path: &Path) -> Result<u64> {
        let tag = clean_filter(tag);
        self.time(|db| export_to(db, from, to, tag.as_deref(), path))
    }

    /// Add the entries of a CSV file to the user's time record.
    pub fn import_csv(&self, by: Caller, path: &Path) -> Result<ImportReport> {
        self.change(&[Data::Entries, Data::Projects, Data::Tags], |db| {
            import_from(db, by, path, now_ms())
        })
    }

    /// Rules of every project in matching order.
    pub fn rules(&self) -> Result<Vec<Rule>> {
        self.time(|db| db.rules())
    }

    /// A rule for activity from `from_ts` on; `None` means all activity.
    pub fn rule_create(&self, by: Caller, rule: &NewRule, from_ts: Option<i64>) -> Result<Rule> {
        self.change(&[Data::Rules], |db| {
            db.rule_create_from(rule, from_ts, by.source)
        })
    }

    pub fn rule_update(&self, id: i64, patch: &RulePatch) -> Result<Rule> {
        self.change(&[Data::Rules], |db| db.rule_update(id, patch))
    }

    pub fn rule_delete(&self, id: i64) -> Result<bool> {
        self.remove(&[Data::Rules], |db| db.rule_delete(id))
    }

    /// All assignments, oldest first.
    pub fn assignments(&self) -> Result<Vec<Assignment>> {
        self.time(|db| db.assignments())
    }

    /// `assignment.source` is replaced by the caller's.
    pub fn assignment_create(
        &self,
        by: Caller,
        mut assignment: NewAssignment,
    ) -> Result<Assignment> {
        assignment.source = by.source.to_string();
        self.change(&[Data::Assignments], |db| {
            db.assignment_create(&assignment, now_ms())
        })
    }

    pub fn assignment_delete(&self, id: i64) -> Result<bool> {
        self.remove(&[Data::Assignments], |db| db.assignment_delete(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::DATA_CHANGED;
    use crate::engine::testutil::{TestEngine, engine};
    use end_time::{NewSpan, RuleField};

    fn changed(t: &TestEngine) -> Vec<Vec<String>> {
        t.events
            .take()
            .into_iter()
            .filter(|(name, _)| name != "history-changed")
            .map(|(name, payload)| {
                assert_eq!(name, DATA_CHANGED);
                serde_json::from_value(payload["what"].clone()).unwrap()
            })
            .collect()
    }

    fn tagged(db: &TimeDb, start: i64, end: i64, owner: &str, tags: &[&str]) -> Entry {
        db.entry_add(
            &NewEntry {
                start_ts: start,
                end_ts: Some(end),
                description: "Work".into(),
                owner: owner.into(),
                created_by: "test".into(),
                tags: tags.iter().map(|t| t.to_string()).collect(),
                ..Default::default()
            },
            end,
        )
        .unwrap()
    }

    #[test]
    fn the_connection_opens_at_first_use_and_keeps_the_record() {
        let t = engine();
        assert!(lock(&t.engine.inner.time).is_none());
        let project = t.engine.project_create("Writing", None).unwrap();
        assert!(lock(&t.engine.inner.time).is_some());
        assert_eq!(t.engine.projects(false).unwrap(), vec![project]);
    }

    #[test]
    fn every_change_says_what_changed_and_failures_say_nothing() {
        let t = engine();
        let project = t.engine.project_create("Code", None).unwrap();
        assert_eq!(changed(&t), [vec!["projects"]]);
        t.engine
            .timer_start(Caller::VIEWER, Some(project.id), String::new(), vec![])
            .unwrap();
        assert!(t.engine.timer_stop().unwrap().is_some());
        assert!(t.engine.timer_stop().unwrap().is_none());
        assert_eq!(changed(&t), [vec!["entries", "tags"], vec!["entries"]]);
        assert!(t.engine.entry_delete(999).is_ok_and(|removed| !removed));
        assert!(t.engine.project_create(" ", None).is_err());
        assert!(t.engine.projects(true).is_ok());
        assert!(changed(&t).is_empty());
        assert!(t.engine.project_delete(project.id).unwrap());
        assert_eq!(
            changed(&t),
            [vec!["projects", "entries", "rules", "assignments"]]
        );
    }

    #[test]
    fn rules_and_assignments_carry_the_caller() {
        let t = engine();
        let project = t.engine.project_create("Code", None).unwrap();
        let rule = t
            .engine
            .rule_create(
                Caller::VIEWER,
                &NewRule {
                    project_id: project.id,
                    field: RuleField::App,
                    pattern: "editor".into(),
                    priority: 0,
                    enabled: true,
                },
                Some(5),
            )
            .unwrap();
        assert_eq!((rule.source.as_str(), rule.from_ts), (USER, Some(5)));
        let assignment = t
            .engine
            .assignment_create(
                Caller::VIEWER,
                NewAssignment {
                    start_ts: 0,
                    end_ts: 10,
                    app: "editor.exe".into(),
                    title: None,
                    project_id: project.id,
                    source: "someone".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(assignment.source, USER);
        assert!(t.engine.assignment_delete(assignment.id).unwrap());
        assert_eq!(t.engine.assignments().unwrap(), vec![]);
    }

    #[test]
    fn broken_rules_come_back_as_sentences_and_keep_the_connection() {
        let t = engine();
        let missing = t
            .engine
            .project_update(99, &ProjectPatch::default())
            .unwrap_err();
        assert_eq!(missing, "This item no longer exists.");
        let invalid = t.engine.project_create("  ", None).unwrap_err();
        assert!(invalid.chars().next().unwrap().is_uppercase(), "{invalid}");
        assert!(lock(&t.engine.inner.time).is_some());
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_reported_and_tried_again() {
        let t = engine();
        // A directory where the database file should be.
        std::fs::create_dir(t.dir.path().join(DB_FILE)).unwrap();
        let error = t.engine.projects(true).unwrap_err();
        assert!(
            error.starts_with("The time record could not be opened"),
            "{error}"
        );
        assert!(lock(&t.engine.inner.time).is_none());
    }

    #[test]
    fn a_blank_tag_filter_means_no_filter() {
        assert_eq!(clean_filter(None), None);
        assert_eq!(clean_filter(Some("  ".into())), None);
        assert_eq!(clean_filter(Some(" Client ".into())), Some("Client".into()));
        let filter = all_owners(Some("x".into()));
        assert_eq!(filter.owner, OwnerFilter::All);
        assert_eq!(filter.tag.as_deref(), Some("x"));
    }

    #[test]
    fn the_tag_filter_narrows_entries_and_totals() {
        let t = engine();
        t.engine
            .time(|db| {
                tagged(db, 0, 60_000, USER, &["Client"]);
                tagged(db, 100_000, 220_000, USER, &[]);
                Ok(())
            })
            .unwrap();
        let tag = Some("client".to_string());
        let e = &t.engine;
        assert_eq!(e.entries(0, 1_000_000, None).unwrap().len(), 2);
        assert_eq!(e.entries(0, 1_000_000, tag.clone()).unwrap().len(), 1);
        let totals = e.entry_summary(0, 1_000_000, tag.clone()).unwrap();
        assert_eq!(totals.iter().map(|t| t.ms).sum::<i64>(), 60_000);
        let days = e.daily_totals(0, 1_000_000, tag).unwrap();
        assert_eq!(days.iter().map(|d| d.user_ms).sum::<i64>(), 60_000);
    }

    #[test]
    fn continuing_copies_the_entry_and_refuses_an_agents() {
        let t = engine();
        let (mine, theirs) = t
            .engine
            .time(|db| {
                Ok((
                    tagged(db, 0, 60_000, USER, &["Client", "Deep"]),
                    tagged(db, 0, 60_000, "claude", &[]),
                ))
            })
            .unwrap();
        let copy = t.engine.entry_continue(Caller::VIEWER, mine.id).unwrap();
        assert_eq!(copy.tags, vec!["Client", "Deep"]);
        assert_eq!(copy.end_ts, None);
        assert_eq!(copy.created_by, "viewer");
        let refused = t
            .engine
            .entry_continue(Caller::VIEWER, theirs.id)
            .unwrap_err();
        assert_eq!(refused, "Only your own entries can be continued");
        assert_eq!(
            t.engine.entry_continue(Caller::VIEWER, 999).unwrap_err(),
            "This item no longer exists."
        );
    }

    #[test]
    fn a_file_written_by_export_is_read_back_by_import_without_duplicates() {
        let t = engine();
        let path = t.dir.path().join("out.csv");
        t.engine
            .time(|db| {
                tagged(db, 1_700_000_000_000, 1_700_000_600_000, USER, &["Client"]);
                tagged(db, 1_700_001_000_000, 1_700_001_300_000, "claude", &[]);
                Ok(())
            })
            .unwrap();
        let rows = t
            .engine
            .export_csv(0, 2_000_000_000_000, None, &path)
            .unwrap();
        assert_eq!(rows, 1, "agent entries are not exported");
        let report = t.engine.import_csv(Caller::VIEWER, &path).unwrap();
        assert_eq!((report.added, report.skipped), (0, 1));
        assert!(report.errors.is_empty());
    }

    #[test]
    fn export_with_a_tag_writes_the_entries_the_report_counts() {
        let t = engine();
        t.engine
            .time(|db| {
                tagged(db, 0, 60_000, USER, &["Client"]);
                tagged(db, 100_000, 220_000, USER, &["Other"]);
                Ok(())
            })
            .unwrap();
        let path = t.dir.path().join("client.csv");
        for (tag, rows) in [("client", 1), (" ", 2)] {
            let tag = Some(tag.to_string());
            let written = t
                .engine
                .export_csv(0, 1_000_000, tag.clone(), &path)
                .unwrap();
            let counted = t.engine.entry_summary(0, 1_000_000, tag).unwrap();
            assert_eq!(written, rows);
            assert_eq!(counted.iter().map(|c| c.count).sum::<u64>(), rows);
            let text = std::fs::read_to_string(&path).unwrap();
            assert_eq!(text.lines().count() as u64, rows + 1);
            assert!(text.contains("Client"));
        }
    }

    #[test]
    fn file_problems_come_back_as_sentences() {
        let t = engine();
        let missing = t.dir.path().join("nothing.csv");
        let error = t.engine.import_csv(Caller::VIEWER, &missing).unwrap_err();
        assert!(
            error.starts_with("The file could not be opened:"),
            "{error}"
        );
        // A directory cannot be written as a file.
        let error = t.engine.export_csv(0, 1, None, t.dir.path()).unwrap_err();
        assert!(
            error.starts_with("The file could not be created:"),
            "{error}"
        );
        assert!(lock(&t.engine.inner.time).is_some());
    }

    #[test]
    fn periods_carry_the_project_of_the_first_matching_rule() {
        let t = engine();
        let code = t.engine.project_create("Code", None).unwrap().id;
        t.engine
            .rule_create(
                Caller::VIEWER,
                &NewRule {
                    project_id: code,
                    field: RuleField::App,
                    pattern: "editor".into(),
                    priority: 0,
                    enabled: true,
                },
                None,
            )
            .unwrap();
        t.engine
            .time(|db| {
                for (start, app) in [(1_000, "editor.exe"), (10_000, "browser.exe")] {
                    let id = db.span_open(&NewSpan {
                        start_ts: start,
                        app: app.into(),
                        app_name: String::new(),
                        title: "A window".into(),
                        ..Default::default()
                    })?;
                    db.span_touch(id, start + 5_000)?;
                }
                Ok(())
            })
            .unwrap();
        let views = t.engine.spans(0, 60_000).unwrap();
        let projects: Vec<_> = views.iter().map(|v| v.project_id).collect();
        assert_eq!(projects, vec![Some(code), None]);
        let json = serde_json::to_value(&views[0]).unwrap();
        assert_eq!(json["app"], "editor.exe");
        assert_eq!(json["project_id"], code);
    }
}
