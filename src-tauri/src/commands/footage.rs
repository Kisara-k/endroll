//! Windows for screenshots, keep and export. `src/api.ts` mirrors these.

use std::path::PathBuf;

use end_core::Size;
use end_core::ipc::{CaptureTarget, WindowInfo};
use tauri::State;

use crate::engine::footage::{ExportFormat, Exported};
use crate::engine::{Engine, Result};

#[tauri::command(async)]
pub fn windows_list(engine: State<Engine>) -> Result<Vec<WindowInfo>> {
    engine.windows()
}

#[tauri::command(async)]
pub fn window_size(engine: State<Engine>, hwnd: i64, width: u32, height: u32) -> Result<Size> {
    engine.size_window(hwnd, Size { width, height })
}

#[tauri::command(async)]
pub fn window_restore(engine: State<Engine>, hwnd: i64) -> Result<Size> {
    engine.restore_window(hwnd)
}

#[tauri::command(async)]
pub fn capture_now(engine: State<Engine>, target: CaptureTarget) -> Result<()> {
    engine.capture_now(target)
}

#[tauri::command(async)]
pub fn shots_keep(engine: State<Engine>, ids: Vec<i64>, kept: bool) -> Result<u64> {
    engine.keep_shots(&ids, kept)
}

#[tauri::command(async)]
pub fn shots_export(
    engine: State<Engine>,
    ids: Vec<i64>,
    folder: PathBuf,
    format: ExportFormat,
) -> Result<Exported> {
    engine.export_shots(&ids, &folder, format)
}
