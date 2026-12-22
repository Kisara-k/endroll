//! Reports and suggestions. `src/time/api.ts` mirrors these.

use end_time::{
    ActivityGroup, ActivityTotal, DayProjectTotal, DayTotal, EntryTotal, RangeTotals, Suggestion,
};
use tauri::State;

use crate::engine::{Engine, ProjectTime, Result};

#[tauri::command]
pub fn time_activity_summary(
    engine: State<Engine>,
    from: i64,
    to: i64,
    by: ActivityGroup,
) -> Result<Vec<ActivityTotal>> {
    engine.activity_summary(from, to, by)
}

#[tauri::command]
pub fn time_entry_summary(
    engine: State<Engine>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<Vec<EntryTotal>> {
    engine.entry_summary(from, to, tag)
}

#[tauri::command]
pub fn time_project_totals(engine: State<Engine>, from: i64, to: i64) -> Result<Vec<ProjectTime>> {
    engine.project_totals(from, to)
}

#[tauri::command]
pub fn time_entry_summary_by_day(
    engine: State<Engine>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<Vec<DayProjectTotal>> {
    engine.entry_summary_by_day(from, to, tag)
}

#[tauri::command]
pub fn time_daily_totals(
    engine: State<Engine>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<Vec<DayTotal>> {
    engine.daily_totals(from, to, tag)
}

#[tauri::command]
pub fn time_range_totals(
    engine: State<Engine>,
    from: i64,
    to: i64,
    tag: Option<String>,
) -> Result<RangeTotals> {
    engine.range_totals(from, to, tag)
}

#[tauri::command]
pub fn time_suggestions(engine: State<Engine>, from: i64, to: i64) -> Result<Vec<Suggestion>> {
    engine.suggestions(from, to)
}
