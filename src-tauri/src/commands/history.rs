//! The history of changes. `src/history/api.ts` mirrors these.

use std::sync::Arc;

use end_time::history::Conflict;
use tauri::State;

use crate::engine::{ChangeView, Engine, HistoryPage, Result, Side, UndoResult};
use crate::link::Link;

#[tauri::command]
pub fn history_list(engine: State<Engine>, limit: usize) -> Result<HistoryPage> {
    engine.history(limit)
}

#[tauri::command]
pub fn history_request(engine: State<Engine>, id: i64) -> Result<Vec<ChangeView>> {
    engine.history_request(id)
}

// An undo may put back whether a connected agent may use Endroll, so the connection follows it.

#[tauri::command]
pub async fn history_undo(
    engine: State<'_, Engine>,
    link: State<'_, Arc<Link>>,
    ids: Vec<i64>,
) -> Result<UndoResult> {
    let result = engine.history_undo(&ids);
    link.sync().await;
    result
}

#[tauri::command]
pub async fn history_undo_request(
    engine: State<'_, Engine>,
    link: State<'_, Arc<Link>>,
    id: i64,
) -> Result<UndoResult> {
    let result = engine.history_undo_request(id);
    link.sync().await;
    result
}

#[tauri::command]
pub async fn history_redo(
    engine: State<'_, Engine>,
    link: State<'_, Arc<Link>>,
    ids: Vec<i64>,
) -> Result<UndoResult> {
    let result = engine.history_redo(&ids);
    link.sync().await;
    result
}

#[tauri::command]
pub async fn history_resolve(
    engine: State<'_, Engine>,
    link: State<'_, Arc<Link>>,
    conflict: Conflict,
    keep: Side,
) -> Result<()> {
    let result = engine.history_resolve(&conflict, keep);
    link.sync().await;
    result
}

#[tauri::command]
pub fn history_erase(engine: State<Engine>, id: i64, confirmed: bool) -> Result<()> {
    engine.history_erase(id, confirmed)
}
