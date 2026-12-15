//! Tauri commands over the time record (`end-time`): activity periods, projects, entries, timers,
//! rules, reports and suggestions. `src/time/api.ts` mirrors the commands and types here; change
//! both together.
//!
//! The viewer acts for the person at the computer: its entries belong to [`end_time::USER`] and
//! are created by `"viewer"`. The current time always comes from this side.

use std::path::PathBuf;
use std::sync::Mutex;

use end_core::now_ms;
use end_time::{
    ActivityGroup, ActivityTotal, DayProjectTotal, DayTotal, Entry, EntryPatch, EntryTotal, Error,
    NewEntry, NewRule, NewTimer, OwnerFilter, Project, ProjectPatch, Rule, RulePatch, Span,
    SuggestOptions, Suggestion, TimeDb, USER, match_activity,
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

/// Entries of every owner overlapping `[from, to)`, running ones included.
#[tauri::command]
pub fn time_entries(state: State<TimeState>, from: i64, to: i64) -> Result<Vec<Entry>, String> {
    state.with(|db| db.entries_between(from, to, &OwnerFilter::All))
}

/// Start the user's timer; a timer of the user that is running stops first.
#[tauri::command(rename_all = "snake_case")]
pub fn time_timer_start(
    state: State<TimeState>,
    project_id: Option<i64>,
    description: String,
) -> Result<Entry, String> {
    let timer = NewTimer {
        start_ts: None,
        project_id,
        description,
        owner: USER.to_string(),
        created_by: CREATED_BY.to_string(),
        tags: Vec::new(),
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
) -> Result<Entry, String> {
    let entry = NewEntry {
        start_ts,
        end_ts: Some(end_ts),
        project_id,
        description,
        owner: USER.to_string(),
        created_by: CREATED_BY.to_string(),
        tags: Vec::new(),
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
) -> Result<Vec<EntryTotal>, String> {
    state.with(|db| db.entry_summary(from, to, &OwnerFilter::All, now_ms()))
}

/// Entry time in `[from, to)` per local day, project and owner, for every owner.
#[tauri::command]
pub fn time_entry_summary_by_day(
    state: State<TimeState>,
    from: i64,
    to: i64,
) -> Result<Vec<DayProjectTotal>, String> {
    state.with(|db| db.entry_summary_by_day(from, to, &OwnerFilter::All, now_ms()))
}

/// Active, user and agent time per local day in `[from, to)`.
#[tauri::command]
pub fn time_daily_totals(
    state: State<TimeState>,
    from: i64,
    to: i64,
) -> Result<Vec<DayTotal>, String> {
    state.with(|db| db.daily_totals(from, to, now_ms()))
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
