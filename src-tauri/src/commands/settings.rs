//! Settings. `src/api.ts` mirrors these.

use end_core::Settings;
use tauri::State;

use crate::engine::{Engine, Result};

#[tauri::command]
pub fn get_settings(engine: State<Engine>) -> Result<Settings> {
    engine.settings()
}

#[tauri::command]
pub fn default_settings(engine: State<Engine>) -> Settings {
    engine.default_settings()
}

#[tauri::command]
pub fn save_settings(engine: State<Engine>, settings: Settings) -> Result<Settings> {
    engine.save_settings(settings)
}

#[tauri::command]
pub fn get_autostart(engine: State<Engine>) -> bool {
    engine.autostart()
}

#[tauri::command]
pub fn set_autostart(engine: State<Engine>, enabled: bool) -> Result<()> {
    engine.set_autostart(enabled)
}
