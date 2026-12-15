//! Tauri commands over the time record (`end-time`): activity periods, projects, entries, timers,
//! rules, reports and suggestions. `src/time/api.ts` mirrors the commands and types here; change
//! both together.
//!
//! The viewer acts for the person at the computer: its entries belong to [`end_time::USER`] and
//! are created by `"viewer"`. The current time always comes from this side.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use end_core::now_ms;
use end_time::{
    ActivityGroup, ActivityTotal, DayProjectTotal, DayTotal, Entry, EntryFilter, EntryPatch,
    EntryTotal, Error, ImportReport, NewEntry, NewRule, NewTimer, OwnerFilter, Project,
    ProjectPatch, Rule, RulePatch, Span, SuggestOptions, Suggestion, Tag, TimeDb, USER,
    match_activity,
};
use serde::Serialize;
use tauri::State;

/// Recorded as `created_by` on everything the viewer creates.
const CREATED_BY: &str = "viewer";

/// The viewer's connection to the time record, opened at the first use.
#[derive(Default)]
pub struct TimeState {
    /// Database file; `None` is the default location.
    path: Option<PathBuf>,
    db: Mutex<Option<TimeDb>>,
}

impl TimeState {
    #[cfg(test)]
    fn at(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            db: Mutex::new(None),
        }
    }

    /// Run `f` on the time record. A database or file error drops the connection, so the next
    /// call opens a new one.
    fn with<T>(&self, f: impl FnOnce(&TimeDb) -> end_time::Result<T>) -> Result<T, String> {
        let mut slot = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            let opened = match &self.path {
                Some(path) => TimeDb::open(path),
                None => TimeDb::open_default(),
            };
            *slot = Some(opened.map_err(|e| format!("The time record could not be opened: {e}"))?);
        }
        let result = f(slot.as_ref().expect("opened above"));
        if matches!(result, Err(Error::Db(_) | Error::Io(_))) {
            *slot = None;
        }
        result.map_err(readable)
    }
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

/// An activity period with the project its rule assigns, if any.
#[derive(Serialize, Debug, PartialEq)]
pub struct SpanView {
    #[serde(flatten)]
    span: Span,
    project_id: Option<i64>,
}

fn with_projects(spans: Vec<Span>, rules: &[Rule]) -> Vec<SpanView> {
    spans
        .into_iter()
        .map(|span| {
            let project_id = match_activity(rules, &span.app, &span.app_name, &span.title)
                .map(|rule| rule.project_id);
            SpanView { span, project_id }
        })
        .collect()
}

/// Activity periods overlapping `[from, to)`, by start, each with its rule project.
#[tauri::command]
pub fn time_spans(state: State<TimeState>, from: i64, to: i64) -> Result<Vec<SpanView>, String> {
    state.with(|db| Ok(with_projects(db.spans_between(from, to)?, &db.rules()?)))
}

#[tauri::command(rename_all = "snake_case")]
pub fn time_projects(
    state: State<TimeState>,
    include_archived: bool,
) -> Result<Vec<Project>, String> {
    state.with(|db| db.projects(include_archived))
}

#[tauri::command]
pub fn time_project_create(
    state: State<TimeState>,
    name: String,
    color: Option<String>,
) -> Result<Project, String> {
    state.with(|db| db.project_create(&name, color.as_deref(), now_ms()))
}

#[tauri::command]
pub fn time_project_update(
    state: State<TimeState>,
    id: i64,
    patch: ProjectPatch,
) -> Result<Project, String> {
    state.with(|db| db.project_update(id, &patch))
}

/// Entries of the project stay, without a project; its rules are removed.
#[tauri::command]
pub fn time_project_delete(state: State<TimeState>, id: i64) -> Result<bool, String> {
    state.with(|db| db.project_delete(id))
}

/// The tag to narrow to: none when absent or blank.
fn clean_filter(tag: Option<String>) -> Option<String> {
    tag.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// Every owner, narrowed to `tag` when one is given.
fn all_owners(tag: Option<String>) -> EntryFilter {
    EntryFilter {
        owner: OwnerFilter::All,
        tag: clean_filter(tag),
    }
}

/// Entries of every owner overlapping `[from, to)`, running ones included; only those with
/// `tag` when it is given.
#[tauri::command]
pub fn time_entries(
    state: State<TimeState>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<Vec<Entry>, String> {
    state.with(|db| db.entries_filtered(from, to, &all_owners(tag)))
}

/// Start the user's timer; a timer of the user that is running stops first.
#[tauri::command(rename_all = "snake_case")]
pub fn time_timer_start(
    state: State<TimeState>,
    project_id: Option<i64>,
    description: String,
    tags: Option<Vec<String>>,
) -> Result<Entry, String> {
    let timer = NewTimer {
        start_ts: None,
        project_id,
        description,
        owner: USER.to_string(),
        created_by: CREATED_BY.to_string(),
        tags: tags.unwrap_or_default(),
    };
    state.with(|db| db.timer_start(&timer, now_ms()))
}

/// Stop the user's timer. `None` when none was running.
#[tauri::command]
pub fn time_timer_stop(state: State<TimeState>) -> Result<Option<Entry>, String> {
    state.with(|db| db.timer_stop(USER, now_ms()))
}

/// Running entries of every owner.
#[tauri::command]
pub fn time_running(state: State<TimeState>) -> Result<Vec<Entry>, String> {
    state.with(|db| db.running())
}

/// Add a finished entry of the user. Accepting a suggestion is this call with its values.
#[tauri::command(rename_all = "snake_case")]
pub fn time_entry_add(
    state: State<TimeState>,
    start_ts: i64,
    end_ts: i64,
    project_id: Option<i64>,
    description: String,
    tags: Option<Vec<String>>,
) -> Result<Entry, String> {
    let entry = NewEntry {
        start_ts,
        end_ts: Some(end_ts),
        project_id,
        description,
        owner: USER.to_string(),
        created_by: CREATED_BY.to_string(),
        tags: tags.unwrap_or_default(),
    };
    state.with(|db| db.entry_add(&entry, now_ms()))
}

#[tauri::command]
pub fn time_entry_update(
    state: State<TimeState>,
    id: i64,
    patch: EntryPatch,
) -> Result<Entry, String> {
    state.with(|db| db.entry_update(id, &patch, now_ms()))
}

/// Start a timer like the finished entry `id` of the user (project, description, tags); a timer
/// that is running stops first, as with Start.
#[tauri::command]
pub fn time_entry_continue(state: State<TimeState>, id: i64) -> Result<Entry, String> {
    state.with(|db| continue_entry(db, id, now_ms()))
}

fn continue_entry(db: &TimeDb, id: i64, now: i64) -> end_time::Result<Entry> {
    match db.entry(id)? {
        Some(e) if e.owner == USER => db.entry_continue(id, CREATED_BY, now),
        Some(_) => Err(Error::Invalid(
            "only your own entries can be continued".to_string(),
        )),
        None => Err(Error::NotFound),
    }
}

/// Every tag by name, with the number of entries that carry it.
#[tauri::command]
pub fn time_tags(state: State<TimeState>) -> Result<Vec<Tag>, String> {
    state.with(|db| db.tags())
}

/// Rename a tag; onto an existing name the two merge.
#[tauri::command]
pub fn time_tag_rename(state: State<TimeState>, id: i64, name: String) -> Result<Tag, String> {
    state.with(|db| db.tag_rename(id, &name))
}

/// Remove a tag from every entry and forget it. The entries stay.
#[tauri::command]
pub fn time_tag_delete(state: State<TimeState>, id: i64) -> Result<bool, String> {
    state.with(|db| db.tag_delete(id))
}

/// Write the user's finished entries overlapping `[from, to)` to `path` as a Toggl Track style
/// CSV file; returns how many rows were written.
#[tauri::command]
pub fn time_export_csv(
    state: State<TimeState>,
    from: i64,
    to: i64,
    path: String,
) -> Result<u64, String> {
    state.with(|db| export_to(db, from, to, Path::new(&path)))
}

/// Add the entries of a CSV file to the user's time record.
#[tauri::command]
pub fn time_import_csv(state: State<TimeState>, path: String) -> Result<ImportReport, String> {
    state.with(|db| import_from(db, Path::new(&path), now_ms()))
}

fn file_error(what: &str, path: &Path, e: std::io::Error) -> Error {
    Error::Invalid(format!("{what} {}: {e}", path.display()))
}

fn export_to(db: &TimeDb, from: i64, to: i64, path: &Path) -> end_time::Result<u64> {
    let file =
        File::create(path).map_err(|e| file_error("the file could not be created:", path, e))?;
    let mut out = BufWriter::new(file);
    let rows = db.export_csv(from, to, &mut out);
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

fn import_from(db: &TimeDb, path: &Path, now: i64) -> end_time::Result<ImportReport> {
    let file =
        File::open(path).map_err(|e| file_error("the file could not be opened:", path, e))?;
    db.import_csv(&mut BufReader::new(file), CREATED_BY, now)
}

#[tauri::command]
pub fn time_entry_delete(state: State<TimeState>, id: i64) -> Result<bool, String> {
    state.with(|db| db.entry_delete(id))
}

/// Rules of every project in matching order.
#[tauri::command]
pub fn time_rules(state: State<TimeState>) -> Result<Vec<Rule>, String> {
    state.with(|db| db.rules())
}

#[tauri::command]
pub fn time_rule_create(state: State<TimeState>, rule: NewRule) -> Result<Rule, String> {
    state.with(|db| db.rule_create(&rule))
}

#[tauri::command]
pub fn time_rule_update(
    state: State<TimeState>,
    id: i64,
    patch: RulePatch,
) -> Result<Rule, String> {
    state.with(|db| db.rule_update(id, &patch))
}

#[tauri::command]
pub fn time_rule_delete(state: State<TimeState>, id: i64) -> Result<bool, String> {
    state.with(|db| db.rule_delete(id))
}

/// Time of activity periods in `[from, to)` per application, window or rule project.
#[tauri::command]
pub fn time_activity_summary(
    state: State<TimeState>,
    from: i64,
    to: i64,
    by: ActivityGroup,
) -> Result<Vec<ActivityTotal>, String> {
    state.with(|db| db.activity_summary(from, to, by))
}

/// Entry time in `[from, to)` per project and owner, for every owner.
#[tauri::command]
pub fn time_entry_summary(
    state: State<TimeState>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<Vec<EntryTotal>, String> {
    state.with(|db| db.entry_summary_filtered(from, to, &all_owners(tag), now_ms()))
}

/// Entry time in `[from, to)` per local day, project and owner, for every owner.
#[tauri::command]
pub fn time_entry_summary_by_day(
    state: State<TimeState>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<Vec<DayProjectTotal>, String> {
    state.with(|db| db.entry_summary_by_day_filtered(from, to, &all_owners(tag), now_ms()))
}

/// Active, user and agent time per local day in `[from, to)`.
#[tauri::command]
pub fn time_daily_totals(
    state: State<TimeState>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<Vec<DayTotal>, String> {
    let tag = clean_filter(tag);
    state.with(|db| db.daily_totals_filtered(from, to, now_ms(), tag.as_deref()))
}

/// Entries the activity in `[from, to)` suggests for the user.
#[tauri::command]
pub fn time_suggestions(
    state: State<TimeState>,
    from: i64,
    to: i64,
) -> Result<Vec<Suggestion>, String> {
    state.with(|db| db.suggest(from, to, now_ms(), &SuggestOptions::default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use end_time::{NewSpan, RuleField};

    fn state() -> (tempfile::TempDir, TimeState) {
        let dir = tempfile::tempdir().unwrap();
        let state = TimeState::at(dir.path().join("time.db"));
        (dir, state)
    }

    #[test]
    fn the_connection_opens_at_first_use_and_keeps_the_record() {
        let (_dir, state) = state();
        assert!(state.db.lock().unwrap().is_none());
        let project = state
            .with(|db| db.project_create("Writing", None, 1_000))
            .unwrap();
        assert!(state.db.lock().unwrap().is_some());
        let listed = state.with(|db| db.projects(false)).unwrap();
        assert_eq!(listed, vec![project]);
    }

    #[test]
    fn broken_rules_come_back_as_sentences_and_keep_the_connection() {
        let (_dir, state) = state();
        let missing = state
            .with(|db| db.project_update(99, &ProjectPatch::default()))
            .unwrap_err();
        assert_eq!(missing, "This item no longer exists.");
        let invalid = state
            .with(|db| db.project_create("  ", None, 1_000))
            .unwrap_err();
        assert!(invalid.chars().next().unwrap().is_uppercase(), "{invalid}");
        assert!(state.db.lock().unwrap().is_some());
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_reported_and_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        // A directory where the database file should be.
        let state = TimeState::at(dir.path().to_path_buf());
        let error = state.with(|db| db.projects(true)).unwrap_err();
        assert!(
            error.starts_with("The time record could not be opened"),
            "{error}"
        );
        assert!(state.db.lock().unwrap().is_none());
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
        let (_dir, state) = state();
        let (all, only, totals, days) = state
            .with(|db| {
                tagged(db, 0, 60_000, USER, &["Client"]);
                tagged(db, 100_000, 220_000, USER, &[]);
                let filter = all_owners(Some("client".into()));
                Ok((
                    db.entries_filtered(0, 1_000_000, &all_owners(None))?.len(),
                    db.entries_filtered(0, 1_000_000, &filter)?.len(),
                    db.entry_summary_filtered(0, 1_000_000, &filter, 1_000_000)?,
                    db.daily_totals_filtered(0, 1_000_000, 1_000_000, Some("client"))?,
                ))
            })
            .unwrap();
        assert_eq!((all, only), (2, 1));
        assert_eq!(totals.iter().map(|t| t.ms).sum::<i64>(), 60_000);
        assert_eq!(days.iter().map(|d| d.user_ms).sum::<i64>(), 60_000);
    }

    #[test]
    fn continuing_copies_the_entry_and_refuses_an_agents() {
        let (_dir, state) = state();
        let copy = state
            .with(|db| {
                let mine = tagged(db, 0, 60_000, USER, &["Client", "Deep"]);
                continue_entry(db, mine.id, 100_000)
            })
            .unwrap();
        assert_eq!(copy.tags, vec!["Client", "Deep"]);
        assert_eq!(copy.end_ts, None);
        assert_eq!(copy.created_by, "viewer");
        let refused = state
            .with(|db| {
                let theirs = tagged(db, 0, 60_000, "claude", &[]);
                continue_entry(db, theirs.id, 100_000)
            })
            .unwrap_err();
        assert_eq!(refused, "Only your own entries can be continued");
        assert_eq!(
            state.with(|db| continue_entry(db, 999, 1)).unwrap_err(),
            "This item no longer exists."
        );
    }

    #[test]
    fn a_file_written_by_export_is_read_back_by_import_without_duplicates() {
        let (dir, state) = state();
        let path = dir.path().join("out.csv");
        let rows = state
            .with(|db| {
                tagged(db, 1_700_000_000_000, 1_700_000_600_000, USER, &["Client"]);
                tagged(db, 1_700_001_000_000, 1_700_001_300_000, "claude", &[]);
                export_to(db, 0, 2_000_000_000_000, &path)
            })
            .unwrap();
        assert_eq!(rows, 1, "agent entries are not exported");
        let report = state
            .with(|db| import_from(db, &path, 2_000_000_000_000))
            .unwrap();
        assert_eq!((report.added, report.skipped), (0, 1));
        assert!(report.errors.is_empty());
    }

    #[test]
    fn file_problems_come_back_as_sentences() {
        let (dir, state) = state();
        let missing = dir.path().join("nothing.csv");
        let error = state.with(|db| import_from(db, &missing, 1)).unwrap_err();
        assert!(
            error.starts_with("The file could not be opened:"),
            "{error}"
        );
        // A directory cannot be written as a file.
        let error = state
            .with(|db| export_to(db, 0, 1, dir.path()))
            .unwrap_err();
        assert!(
            error.starts_with("The file could not be created:"),
            "{error}"
        );
        assert!(state.db.lock().unwrap().is_some());
    }

    #[test]
    fn periods_carry_the_project_of_the_first_matching_rule() {
        let (_dir, state) = state();
        let views = state
            .with(|db| {
                let code = db.project_create("Code", None, 0)?;
                db.rule_create(&NewRule {
                    project_id: code.id,
                    field: RuleField::App,
                    pattern: "editor".into(),
                    priority: 0,
                    enabled: true,
                })?;
                for (start, app) in [(1_000, "editor.exe"), (10_000, "browser.exe")] {
                    let id = db.span_open(&NewSpan {
                        start_ts: start,
                        app: app.into(),
                        app_name: String::new(),
                        title: "A window".into(),
                    })?;
                    db.span_touch(id, start + 5_000)?;
                }
                Ok((
                    code.id,
                    with_projects(db.spans_between(0, 60_000)?, &db.rules()?),
                ))
            })
            .unwrap();
        let (code, views) = views;
        let projects: Vec<_> = views.iter().map(|v| v.project_id).collect();
        assert_eq!(projects, vec![Some(code), None]);
        let json = serde_json::to_value(&views[0]).unwrap();
        assert_eq!(json["app"], "editor.exe");
        assert_eq!(json["project_id"], code);
    }
}
