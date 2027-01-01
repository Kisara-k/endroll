//! Viewer backend: the engine over `end-core` and `end-time`, the Tauri commands that call it,
//! the `shot://` image protocol, the window's lifecycle and the connection for agents.

mod ai;
mod autostart;
mod commands;
mod engine;
mod lifecycle;
mod link;
mod requests;
mod theme;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tauri::http::{Response as HttpResponse, StatusCode};
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use engine::{Engine, EventSink};
use link::Link;

const MAIN: &str = "main";

/// Sends the engine's events to the window, if there is one.
struct WindowEvents(AppHandle);

impl EventSink for WindowEvents {
    fn emit(&self, name: &str, payload: Value) {
        let _ = self.0.emit(name, payload);
    }
}

/// Held while the window is created or brought forward, so that two requests make one window.
#[derive(Default)]
struct WindowLock(Mutex<()>);

/// Set by `--quit`: the process ends once no work is running. Showing a window takes it back.
#[derive(Default)]
struct Quitting(AtomicBool);

fn is_quitting(app: &AppHandle) -> bool {
    app.state::<Quitting>().0.load(Ordering::SeqCst)
}

/// For the check scripts: the window is outside the desktop and never takes the keyboard.
fn offscreen() -> bool {
    std::env::var_os("ENDROLL_OFFSCREEN").is_some()
}

fn create_window(app: &AppHandle) -> tauri::Result<()> {
    let mut builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title("Endroll")
        .inner_size(1360.0, 860.0)
        .min_inner_size(760.0, 480.0)
        // Shown once it has its colors, or it would flash white.
        .visible(false);
    if offscreen() {
        builder = builder.position(-20_000.0, 0.0).focused(false);
    }
    let window = theme::prepare(app, builder).build()?;
    theme::dress(&window);
    window.show()
}

fn focus(window: &WebviewWindow) -> tauri::Result<()> {
    if offscreen() {
        return Ok(());
    }
    window.set_focus()
}

/// Bring the window forward, creating it when there is none. Creating a window in an event
/// handler deadlocks on Windows, so this runs on its own thread.
fn show_window(app: &AppHandle) {
    let app = app.clone();
    app.state::<Quitting>().0.store(false, Ordering::SeqCst);
    // A window is wanted: a process near its idle limit must not end now.
    if let Some(engine) = app.try_state::<Engine>() {
        engine.touch();
    }
    std::thread::spawn(move || {
        let lock = app.state::<WindowLock>();
        let _held = lock.0.lock().unwrap_or_else(|e| e.into_inner());
        let shown = match app.get_webview_window(MAIN) {
            Some(window) => {
                let _ = window.unminimize();
                window.show().and_then(|()| focus(&window))
            }
            None => create_window(&app)
                .and_then(|()| app.get_webview_window(MAIN).map_or(Ok(()), |w| focus(&w))),
        };
        if let Err(e) = shown {
            eprintln!("The window could not be shown: {e}");
        }
    });
}

/// Closes the window and ends the viewer, or leaves the end to `exit_when_idle` while work runs.
fn quit(app: &AppHandle) {
    app.state::<Quitting>().0.store(true, Ordering::SeqCst);
    let working = app.try_state::<Engine>().is_some_and(|e| e.is_working());
    match app.get_webview_window(MAIN) {
        // The last window closing ends the process, see `ExitRequested`.
        Some(window) if window.close().is_ok() => {}
        _ if working => {}
        _ => app.exit(0),
    }
}

/// Ends a viewer that has had no window and no work for `limit`, or at once when it was told to quit.
fn exit_when_idle(app: AppHandle, engine: Engine, limit: Duration) {
    let pause = (limit / 4).clamp(Duration::from_millis(100), Duration::from_secs(15));
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(pause);
            let window = app.get_webview_window(MAIN).is_some();
            if window {
                engine.touch();
            }
            let limit = if is_quitting(&app) {
                Duration::ZERO
            } else {
                limit
            };
            if lifecycle::idle_expired(window, engine.is_working(), engine.idle_for(), limit) {
                app.exit(0);
                return;
            }
        }
    });
}

/// Bytes for `shot://localhost/thumb/<id>` and `shot://localhost/image/<id>`.
fn load_shot(engine: &Engine, path: &str) -> Option<Vec<u8>> {
    let mut parts = path.trim_matches('/').split('/');
    let (kind, id) = (parts.next()?, parts.next()?.parse::<i64>().ok()?);
    engine.shot_bytes(kind, id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (name, shared) = link::profile(
        std::env::var_os(end_core::paths::HOME_ENV).as_deref(),
        std::env::var_os(agent_kit::paths::SHARED_DIR_ENV).as_deref(),
        std::env::var_os("APPDATA").as_deref(),
        cfg!(debug_assertions),
    );
    if let Some(dir) = shared {
        // SAFETY: the first thing `run` does, before the app or any thread exists, so nothing
        // reads the environment meanwhile.
        unsafe { std::env::set_var(agent_kit::paths::SHARED_DIR_ENV, dir) };
    }
    let background = !lifecycle::shows_window(std::env::args_os());

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A second start (tray "Open viewer") shows the window; one made for a connected agent
            // does not.
            if lifecycle::asks_to_quit(&args) {
                quit(app);
            } else if lifecycle::shows_window(&args) {
                show_window(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(WindowLock::default())
        .manage(Quitting::default())
        .setup(move |app| {
            let events = Arc::new(WindowEvents(app.handle().clone()));
            let engine = Engine::new(
                end_core::paths::home_dir(),
                events,
                Arc::new(end_core::ipc::send),
            );
            app.manage(engine.clone());
            // Finished days not sorted yet are put in line (R47).
            if let Err(e) = engine.sort_catch_up() {
                eprintln!("Sort activity could not be started: {e}");
            }
            tauri::async_runtime::spawn(engine.clone().run_requests());
            theme::start(app.handle())?;
            let handle = app.handle().clone();
            let link = Arc::new(Link::new(
                engine.clone(),
                name,
                agent_kit::paths::shared_dir(),
                Arc::new(move || show_window(&handle)),
            ));
            app.manage(link.clone());
            if !background {
                create_window(app.handle())?;
            }
            tauri::async_runtime::spawn(async move { link.sync().await });
            exit_when_idle(
                app.handle().clone(),
                engine,
                lifecycle::idle_limit_from_env(),
            );
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("shot", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn_blocking(move || {
                let response = match load_shot(&app.state::<Engine>(), &path) {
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
            commands::settings::get_settings,
            commands::settings::default_settings,
            commands::settings::save_settings,
            commands::settings::get_autostart,
            commands::settings::set_autostart,
            commands::recorder::recorder_status,
            commands::recorder::recorder_command,
            commands::recorder::start_recorder,
            commands::archive::list_days,
            commands::archive::list_shots,
            commands::archive::archive_info,
            commands::archive::delete_shot,
            commands::archive::report_missing,
            commands::archive::open_archive_folder,
            commands::footage::windows_list,
            commands::footage::window_size,
            commands::footage::window_restore,
            commands::footage::capture_now,
            commands::footage::video_start,
            commands::footage::video_stop,
            commands::footage::videos_list,
            commands::footage::video_open,
            commands::footage::shots_keep,
            commands::footage::shots_export,
            commands::countdowns::countdown_action,
            commands::countdowns::resolve_away,
            commands::countdowns::indicator_preview,
            commands::countdowns::indicator_themes,
            commands::focus::focus_action,
            commands::focus::focus_sessions,
            commands::focus::focus_session_edit,
            commands::focus::focus_session_goal,
            commands::focus::focus_session_delete,
            commands::focus::focus_last_settings,
            commands::focus::focus_schedules,
            commands::focus::focus_schedule_create,
            commands::focus::focus_schedule_update,
            commands::focus::focus_schedule_delete,
            commands::focus::block_lists,
            commands::focus::block_list_create,
            commands::focus::block_list_update,
            commands::focus::block_list_delete,
            commands::focus::block_app_candidates,
            commands::focus::todos,
            commands::focus::todo_add,
            commands::focus::todo_update,
            commands::focus::todo_delete,
            commands::focus::todo_timer_start,
            commands::focus::time_goals,
            commands::focus::time_goal_progress,
            commands::focus::time_goal_create,
            commands::focus::time_goal_update,
            commands::focus::time_goal_delete,
            commands::focus::day_review,
            commands::focus::day_figures,
            commands::focus::browser_setup,
            commands::focus::browser_register,
            commands::focus::browser_open_folder,
            commands::time::time_spans,
            commands::time::time_projects,
            commands::time::time_project_create,
            commands::time::time_project_update,
            commands::time::time_project_delete,
            commands::time::time_entries,
            commands::time::time_timer_start,
            commands::time::time_timer_stop,
            commands::time::time_running,
            commands::time::time_entry_add,
            commands::time::time_entry_update,
            commands::time::time_entry_delete,
            commands::time::time_entry_continue,
            commands::time::time_tags,
            commands::time::time_tag_rename,
            commands::time::time_tag_delete,
            commands::time::time_export_csv,
            commands::time::time_import_csv,
            commands::time::time_rules,
            commands::time::time_rule_create,
            commands::time::time_rule_update,
            commands::time::time_rule_delete,
            commands::time::time_assignments,
            commands::time::time_assignment_create,
            commands::time::time_assignment_delete,
            commands::reports::time_activity_summary,
            commands::reports::time_entry_summary,
            commands::reports::time_project_totals,
            commands::reports::time_entry_summary_by_day,
            commands::reports::time_daily_totals,
            commands::reports::time_range_totals,
            commands::reports::time_suggestions,
            commands::link::agent_status,
            commands::link::agent_access_set,
            link::open_pending,
            commands::models::models_ui,
            commands::history::history_list,
            commands::history::history_request,
            commands::history::history_undo,
            commands::history::history_undo_request,
            commands::history::history_redo,
            commands::history::history_resolve,
            commands::history::history_erase,
            commands::requests::requests_ready,
            commands::requests::requests_list,
            commands::requests::requests_submit,
            commands::requests::requests_answer,
            commands::requests::requests_approve,
            commands::requests::requests_review,
            commands::requests::requests_stop,
            commands::requests::requests_continue,
            commands::sort::sort_activity,
            commands::sort::sort_status,
            commands::sort::sort_decide,
            commands::sort::sort_restore,
            theme::theme,
        ])
        .build(tauri::generate_context!())
        .expect("error while running the viewer");
    // A running viewer has taken the arguments and ended this process during `build`. Here there is
    // none; the setup comes only with `run`.
    if lifecycle::asks_to_quit(std::env::args_os()) {
        return;
    }
    app.run(move |app, event| match event {
        // The last window closed; `code` is set when the program itself asks to end.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => {
            let engine = app.state::<Engine>();
            if lifecycle::stays_after_close(background && !is_quitting(app), engine.is_working()) {
                engine.touch();
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            // Clears the registration, so a connected agent knows Endroll is closed.
            if let Some(link) = app.try_state::<Arc<Link>>() {
                tauri::async_runtime::block_on(link.close());
            }
        }
        _ => {}
    });
}
