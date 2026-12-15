//! Viewer backend: Tauri commands over `end-core` and the `shot://` image protocol.
//! `src/api.ts` mirrors the commands and types here; change both together.

mod autostart;
mod countdown_commands;
mod time_commands;

use std::path::PathBuf;
use std::sync::Mutex;

use end_core::ipc::{self, Request, Response, Status};
use end_core::{Archive, DaySummary, Settings, Shot, Stats, paths};
use serde::Serialize;
use tauri::http::{Response as HttpResponse, StatusCode};
use tauri::{Manager, State};

#[derive(Default)]
struct AppState {
    settings: Mutex<Option<Settings>>,
    archive: Mutex<Option<(PathBuf, Archive)>>,
}

impl AppState {
    fn settings(&self) -> Settings {
        self.settings
            .lock()
            .unwrap()
            .get_or_insert_with(Settings::load)
            .clone()
    }

    /// Run `f` on the archive of the current settings, opening it when needed.
    fn with_archive<T>(
        &self,
        f: impl FnOnce(&Archive) -> end_core::storage::Result<T>,
    ) -> Result<T, String> {
        let dir = self.settings().archive_path();
        let mut slot = self.archive.lock().unwrap();
        if slot.as_ref().is_none_or(|(open, _)| *open != dir) {
            let archive = Archive::open(&dir).map_err(|e| {
                format!("The archive in {} could not be opened: {e}", dir.display())
            })?;
            *slot = Some((dir, archive));
        }
        f(&slot.as_ref().unwrap().1).map_err(|e| e.to_string())
    }
}

fn recorder(request: Request) -> Option<Status> {
    match ipc::send(request) {
        Ok(Response::Ok { status }) => Some(status),
        _ => None,
    }
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings()
}

#[tauri::command]
fn default_settings() -> Settings {
    Settings::default()
}

/// Save settings and tell a running recorder to apply them. Returns the stored values.
#[tauri::command]
fn save_settings(state: State<AppState>, settings: Settings) -> Result<Settings, String> {
    let settings = settings.normalized();
    std::fs::create_dir_all(settings.archive_path())
        .map_err(|e| format!("The archive folder cannot be used: {e}"))?;
    settings
        .save()
        .map_err(|e| format!("The settings could not be saved: {e}"))?;
    *state.settings.lock().unwrap() = Some(settings.clone());
    recorder(Request::Reload);
    Ok(settings)
}

/// `None` when no recorder is running.
#[tauri::command]
fn recorder_status() -> Option<Status> {
    recorder(Request::Status)
}

#[tauri::command]
fn recorder_command(command: String) -> Result<Option<Status>, String> {
    let request = match command.as_str() {
        "pause" => Request::Pause,
        "resume" => Request::Resume,
        "pause_screenshots" => Request::PauseScreenshots,
        "resume_screenshots" => Request::ResumeScreenshots,
        "pause_tracking" => Request::PauseTracking,
        "resume_tracking" => Request::ResumeTracking,
        "exit" => Request::Exit,
        other => return Err(format!("unknown command {other}")),
    };
    Ok(recorder(request))
}

#[tauri::command]
fn start_recorder() -> Result<(), String> {
    let exe = paths::sibling_exe(paths::RECORDER_EXE)
        .ok_or("The recorder executable was not found beside the viewer.")?;
    std::process::Command::new(exe)
        .arg("--background")
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("The recorder could not be started: {e}"))
}

#[tauri::command]
fn list_days(state: State<AppState>) -> Result<Vec<DaySummary>, String> {
    state.with_archive(|a| a.days())
}

#[tauri::command]
fn list_shots(state: State<AppState>, day: u32) -> Result<Vec<Shot>, String> {
    state.with_archive(|a| a.shots_for_day(day))
}

#[derive(Serialize)]
struct ArchiveInfo {
    stats: Stats,
    archive_dir: String,
    default_archive_dir: String,
    log_path: String,
    version: &'static str,
}

#[tauri::command]
fn archive_info(state: State<AppState>) -> Result<ArchiveInfo, String> {
    Ok(ArchiveInfo {
        stats: state.with_archive(|a| a.stats())?,
        archive_dir: state
            .settings()
            .archive_path()
            .to_string_lossy()
            .into_owned(),
        default_archive_dir: paths::default_archive_dir().to_string_lossy().into_owned(),
        log_path: paths::log_path().to_string_lossy().into_owned(),
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[tauri::command]
fn delete_shot(state: State<AppState>, id: i64) -> Result<bool, String> {
    state.with_archive(|a| a.delete(id))
}

/// The frontend could not load an image: drop the entry if its file is really gone.
#[tauri::command]
fn report_missing(state: State<AppState>, id: i64) -> Result<bool, String> {
    state.with_archive(|a| a.remove_if_missing(id))
}

#[tauri::command]
fn get_autostart() -> bool {
    autostart::is_enabled()
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<(), String> {
    autostart::set_enabled(enabled)
}

#[tauri::command]
fn open_archive_folder(state: State<AppState>) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(state.settings().archive_path())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Bytes for `shot://localhost/thumb/<id>` and `shot://localhost/image/<id>`.
fn load_shot(state: &AppState, path: &str) -> Option<Vec<u8>> {
    let mut parts = path.trim_matches('/').split('/');
    let (kind, id) = (parts.next()?, parts.next()?.parse::<i64>().ok()?);
    match kind {
        "thumb" => state.with_archive(|a| a.thumb(id)).ok()?,
        "image" => {
            // Resolve the path under the lock, read the file outside it.
            let file = state
                .with_archive(|a| Ok(a.get(id)?.map(|s| a.abs(&s.path))))
                .ok()??;
            std::fs::read(file).ok()
        }
        _ => None,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // A second start (tray "Open viewer") only brings the window forward.
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .manage(time_commands::TimeState::default())
        .register_asynchronous_uri_scheme_protocol("shot", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn_blocking(move || {
                let response = match load_shot(&app.state::<AppState>(), &path) {
                    // Entries never change; the URL carries the capture time as cache key.
                    Some(bytes) => HttpResponse::builder()
                        .header("Content-Type", "image/webp")
                        .header("Cache-Control", "max-age=31536000, immutable")
                        .body(bytes),
                    None => HttpResponse::builder()
                        .status(StatusCode::NOT_FOUND)
                        .body(Vec::new()),
                };
                if let Ok(response) = response {
                    responder.respond(response);
                }
            });
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            default_settings,
            save_settings,
            recorder_status,
            recorder_command,
            start_recorder,
            list_days,
            list_shots,
            archive_info,
            delete_shot,
            report_missing,
            get_autostart,
            set_autostart,
            open_archive_folder,
            countdown_commands::countdown_action,
            countdown_commands::resolve_away,
            countdown_commands::indicator_preview,
            countdown_commands::indicator_themes,
            time_commands::time_spans,
            time_commands::time_projects,
            time_commands::time_project_create,
            time_commands::time_project_update,
            time_commands::time_project_delete,
            time_commands::time_entries,
            time_commands::time_timer_start,
            time_commands::time_timer_stop,
            time_commands::time_running,
            time_commands::time_entry_add,
            time_commands::time_entry_update,
            time_commands::time_entry_delete,
            time_commands::time_entry_continue,
            time_commands::time_tags,
            time_commands::time_tag_rename,
            time_commands::time_tag_delete,
            time_commands::time_export_csv,
            time_commands::time_import_csv,
            time_commands::time_rules,
            time_commands::time_rule_create,
            time_commands::time_rule_update,
            time_commands::time_rule_delete,
            time_commands::time_activity_summary,
            time_commands::time_entry_summary,
            time_commands::time_entry_summary_by_day,
            time_commands::time_daily_totals,
            time_commands::time_suggestions,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the viewer");
}
