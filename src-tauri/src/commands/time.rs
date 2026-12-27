//! The time record. `src/time/api.ts` mirrors these.

use std::path::Path;

use end_time::{
    Assignment, Entry, EntryPatch, ImportReport, NewAssignment, NewRule, Project, ProjectPatch,
    Rule, RulePatch, Tag,
};
use tauri::State;

use crate::engine::{Caller, Engine, Result, SpanView};

#[tauri::command]
pub fn time_spans(engine: State<Engine>, from: i64, to: i64) -> Result<Vec<SpanView>> {
    engine.spans(from, to)
}

#[tauri::command(rename_all = "snake_case")]
pub fn time_projects(engine: State<Engine>, include_archived: bool) -> Result<Vec<Project>> {
    engine.projects(include_archived)
}

#[tauri::command]
pub fn time_project_create(
    engine: State<Engine>,
    name: String,
    color: Option<String>,
) -> Result<Project> {
    engine.project_create(&name, color.as_deref())
}

#[tauri::command]
pub fn time_project_update(engine: State<Engine>, id: i64, patch: ProjectPatch) -> Result<Project> {
    engine.project_update(id, &patch)
}

#[tauri::command]
pub fn time_project_delete(engine: State<Engine>, id: i64) -> Result<bool> {
    engine.project_delete(id)
}

#[tauri::command]
pub fn time_entries(
    engine: State<Engine>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<Vec<Entry>> {
    engine.entries(from, to, tag)
}

#[tauri::command(rename_all = "snake_case")]
pub fn time_timer_start(
    engine: State<Engine>,
    project_id: Option<i64>,
    description: String,
    tags: Option<Vec<String>>,
) -> Result<Entry> {
    engine.timer_start(
        Caller::VIEWER,
        project_id,
        description,
        tags.unwrap_or_default(),
    )
}

#[tauri::command]
pub fn time_timer_stop(engine: State<Engine>) -> Result<Option<Entry>> {
    engine.timer_stop()
}

#[tauri::command]
pub fn time_running(engine: State<Engine>) -> Result<Vec<Entry>> {
    engine.running()
}

#[tauri::command(rename_all = "snake_case")]
pub fn time_entry_add(
    engine: State<Engine>,
    start_ts: i64,
    end_ts: i64,
    project_id: Option<i64>,
    description: String,
    tags: Option<Vec<String>>,
) -> Result<Entry> {
    engine.entry_add(
        Caller::VIEWER,
        start_ts,
        end_ts,
        project_id,
        description,
        tags.unwrap_or_default(),
    )
}

#[tauri::command]
pub fn time_entry_update(engine: State<Engine>, id: i64, patch: EntryPatch) -> Result<Entry> {
    engine.entry_update(id, &patch)
}

#[tauri::command]
pub fn time_entry_continue(engine: State<Engine>, id: i64) -> Result<Entry> {
    engine.entry_continue(Caller::VIEWER, id)
}

#[tauri::command]
pub fn time_entry_delete(engine: State<Engine>, id: i64) -> Result<bool> {
    engine.entry_delete(id)
}

#[tauri::command]
pub fn time_tags(engine: State<Engine>) -> Result<Vec<Tag>> {
    engine.tags()
}

#[tauri::command]
pub fn time_tag_rename(engine: State<Engine>, id: i64, name: String) -> Result<Tag> {
    engine.tag_rename(id, &name)
}

#[tauri::command]
pub fn time_tag_delete(engine: State<Engine>, id: i64) -> Result<bool> {
    engine.tag_delete(id)
}

#[tauri::command]
pub fn time_export_csv(
    engine: State<Engine>,
    from: i64,
    to: i64,
    tag: Option<String>,
    path: String,
) -> Result<u64> {
    engine.export_csv(from, to, tag, Path::new(&path))
}

#[tauri::command]
pub fn time_import_csv(engine: State<Engine>, path: String) -> Result<ImportReport> {
    engine.import_csv(Caller::VIEWER, Path::new(&path))
}

#[tauri::command]
pub fn time_rules(engine: State<Engine>) -> Result<Vec<Rule>> {
    engine.rules()
}

#[tauri::command]
pub fn time_rule_create(engine: State<Engine>, rule: NewRule) -> Result<Rule> {
    engine.rule_create(Caller::VIEWER, &rule, None)
}

#[tauri::command]
pub fn time_rule_update(engine: State<Engine>, id: i64, patch: RulePatch) -> Result<Rule> {
    engine.rule_update(id, &patch)
}

#[tauri::command]
pub fn time_rule_delete(engine: State<Engine>, id: i64) -> Result<bool> {
    engine.rule_delete(id)
}

#[tauri::command]
pub fn time_assignments(engine: State<Engine>) -> Result<Vec<Assignment>> {
    engine.assignments()
}

#[tauri::command(rename_all = "snake_case")]
pub fn time_assignment_create(
    engine: State<Engine>,
    start_ts: i64,
    end_ts: i64,
    app: String,
    title: Option<String>,
    project_id: i64,
) -> Result<Assignment> {
    let assignment = NewAssignment {
        start_ts,
        end_ts,
        app,
        title,
        project_id,
        source: String::new(),
        ..Default::default()
    };
    engine.assignment_create(Caller::VIEWER, assignment)
}

#[tauri::command]
pub fn time_assignment_delete(engine: State<Engine>, id: i64) -> Result<bool> {
    engine.assignment_delete(id)
}
