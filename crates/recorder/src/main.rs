// No console window.
#![windows_subsystem = "windows"]

use aa_core::ipc::{self, Request};

/// `activity-archive.exe` starts the recorder (and opens the viewer).
/// `--background` starts it without the viewer (used by "Start with Windows").
/// `--pause`, `--resume` and `--exit` control a recorder that is already running.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let command = [
        ("--exit", Request::Exit),
        ("--pause", Request::Pause),
        ("--resume", Request::Resume),
    ]
    .into_iter()
    .find(|(flag, _)| has(flag));
    if let Some((_, request)) = command {
        std::process::exit(if ipc::send(request).is_ok() { 0 } else { 1 });
    }
    aa_recorder::app::run(has("--background"));
}
