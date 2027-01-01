//! Sort activity. `src/review/api.ts` mirrors these. Only the window reaches `sort_decide` and
//! `sort_restore`.

use tauri::State;

use crate::ai::sort::{Decided, Decision, ReviewGroup, SortStatus};
use crate::engine::{Engine, Result};
use crate::requests::{RequestView, Requester};

#[tauri::command]
pub fn sort_activity(engine: State<Engine>, from: String, to: String) -> Result<RequestView> {
    engine.sort_submit(&from, &to, Requester::User)
}

#[tauri::command]
pub fn sort_status(engine: State<Engine>) -> Result<SortStatus> {
    engine.sort_status()
}

#[tauri::command]
pub fn sort_decide(
    engine: State<Engine>,
    request: i64,
    decisions: Vec<Decision>,
) -> Result<Decided> {
    engine.sort_decide(request, decisions)
}

#[tauri::command]
pub fn sort_restore(engine: State<Engine>, request: i64, group: ReviewGroup) -> Result<()> {
    engine.sort_restore(request, group)
}
