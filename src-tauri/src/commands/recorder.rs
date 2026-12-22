//! The running recorder. `src/api.ts` mirrors these.

use end_core::ipc::Status;
use tauri::State;

use crate::engine::{Engine, Result};

/// `None` when no recorder is running.
#[tauri::command]
pub fn recorder_status(engine: State<Engine>) -> Option<Status> {
    engine.recorder_status()
}

#[tauri::command]
pub fn recorder_command(engine: State<Engine>, command: String) -> Result<Option<Status>> {
    engine.recorder_command(&command)
}

#[tauri::command]
pub fn start_recorder(engine: State<Engine>) -> Result<()> {
    engine.start_recorder()
}
