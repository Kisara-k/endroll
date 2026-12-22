//! Countdown timers. `src/countdown/api.ts` mirrors these.

use end_core::ipc::{CountdownAction, Status};
use end_countdown::settings::IndicatorStyle;
use tauri::State;

use crate::engine::{Engine, Preview, PreviewVisual, Result, Theme};

#[tauri::command]
pub fn countdown_action(engine: State<Engine>, action: CountdownAction) -> Result<Status> {
    engine.countdown_action(action)
}

#[tauri::command]
pub fn resolve_away(engine: State<Engine>, from_ts: i64, discard: bool) -> Result<Status> {
    engine.resolve_away(from_ts, discard)
}

#[tauri::command]
pub fn indicator_preview(
    engine: State<Engine>,
    style: IndicatorStyle,
    visual: PreviewVisual,
    fraction: f64,
    sizes: Vec<u32>,
) -> Vec<Preview> {
    engine.indicator_preview(&style, visual, fraction, &sizes)
}

#[tauri::command]
pub fn indicator_themes(engine: State<Engine>) -> Vec<Theme> {
    engine.indicator_themes()
}
