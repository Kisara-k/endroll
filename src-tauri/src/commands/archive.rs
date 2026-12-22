//! The screenshot archive. `src/api.ts` mirrors these.

use end_core::{DaySummary, Shot};
use tauri::State;

use crate::engine::{ArchiveInfo, Engine, Result};

#[tauri::command]
pub fn list_days(engine: State<Engine>) -> Result<Vec<DaySummary>> {
    engine.list_days()
}

#[tauri::command]
pub fn list_shots(engine: State<Engine>, day: u32) -> Result<Vec<Shot>> {
    engine.list_shots(day)
}

#[tauri::command]
pub fn archive_info(engine: State<Engine>) -> Result<ArchiveInfo> {
    engine.archive_info()
}

#[tauri::command]
pub fn delete_shot(engine: State<Engine>, id: i64) -> Result<bool> {
    engine.delete_shot(id)
}

#[tauri::command]
pub fn report_missing(engine: State<Engine>, id: i64) -> Result<bool> {
    engine.report_missing(id)
}

#[tauri::command]
pub fn open_archive_folder(engine: State<Engine>) -> Result<()> {
    engine.open_archive_folder()
}
