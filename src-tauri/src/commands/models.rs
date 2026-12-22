//! The Models page's one command. `src/models/api.ts` mirrors it.

use serde_json::Value;
use tauri::State;

use crate::engine::{Engine, Result};

/// `agent-kit`'s INTERFACES.md section 2.4.
#[tauri::command]
pub async fn models_ui(engine: State<'_, Engine>, cmd: String, args: Value) -> Result<Value> {
    engine
        .model()
        .ui(&cmd, args)
        .await
        .map_err(|e| e.to_string())
}
