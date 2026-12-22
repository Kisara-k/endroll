//! Requests to the Assistant. `src/assistant/api.ts` mirrors these. Only the window reaches the
//! commands, so approvals and reviews are the user's own.

use tauri::State;

use crate::engine::{Engine, Result};
use crate::requests::{NewRequest, Ready, RequestView};

#[tauri::command]
pub fn requests_ready(engine: State<Engine>) -> Ready {
    engine.requests_ready()
}

#[tauri::command]
pub fn requests_list(engine: State<Engine>, limit: usize) -> Result<Vec<RequestView>> {
    engine.requests(limit)
}

#[tauri::command]
pub fn requests_submit(engine: State<Engine>, request: NewRequest) -> Result<RequestView> {
    engine.request_submit(request)
}

#[tauri::command]
pub fn requests_answer(
    engine: State<Engine>,
    id: i64,
    question: String,
    answer: String,
) -> Result<RequestView> {
    engine.request_answer(id, &question, &answer)
}

#[tauri::command]
pub fn requests_approve(
    engine: State<Engine>,
    id: i64,
    question: String,
    yes: bool,
) -> Result<RequestView> {
    engine.request_approve(id, &question, yes)
}

#[tauri::command]
pub fn requests_review(engine: State<Engine>, id: i64, apply: bool) -> Result<RequestView> {
    engine.request_review(id, apply)
}

#[tauri::command]
pub fn requests_stop(engine: State<Engine>, id: i64) -> Result<RequestView> {
    engine.request_stop(id)
}

#[tauri::command]
pub fn requests_continue(engine: State<Engine>, id: i64) -> Result<RequestView> {
    engine.request_continue(id)
}
