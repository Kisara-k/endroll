//! Control pipe server: one blocking thread, one client at a time, one request per connection.

use std::ptr::{null, null_mut};
use std::sync::Arc;

use end_core::ipc::{Request, Response};
use end_core::{Settings, paths};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};

use crate::log::log;
use crate::shared::Shared;
use crate::win::wide;

const MAX_REQUEST: usize = 1024;

pub fn handle(request: Request, shared: &Shared) -> Response {
    match request {
        Request::Status => {}
        Request::Pause => shared.set_paused(true),
        Request::Resume => shared.set_paused(false),
        Request::PauseScreenshots => shared.set_screenshots_paused(true),
        Request::ResumeScreenshots => shared.set_screenshots_paused(false),
        Request::PauseTracking => shared.set_tracking_paused(true),
        Request::ResumeTracking => shared.set_tracking_paused(false),
        Request::Reload => shared.set_settings(Settings::load()),
        Request::OpenViewer => {
            if let Err(message) = crate::tray::open_viewer() {
                return Response::Error { message };
            }
        }
        Request::Exit => crate::tray::request_exit(shared),
        Request::Countdown { .. } | Request::ResolveAway { .. } => {
            return Response::Error {
                message: "Countdowns are not available in this build.".into(),
            };
        }
    }
    Response::Ok {
        status: shared.status(),
    }
}

/// Read one line (up to a size limit) from the connected client.
fn read_line(pipe: HANDLE) -> Option<String> {
    let mut line = Vec::new();
    let mut chunk = [0u8; 256];
    while line.len() < MAX_REQUEST {
        let mut read = 0u32;
        // SAFETY: the buffer is valid for its length.
        let ok = unsafe {
            ReadFile(
                pipe,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &mut read,
                null_mut(),
            )
        };
        if ok == 0 || read == 0 {
            break;
        }
        line.extend_from_slice(&chunk[..read as usize]);
        if line.contains(&b'\n') {
            break;
        }
    }
    let end = line.iter().position(|b| *b == b'\n')?;
    String::from_utf8(line[..end].to_vec()).ok()
}

/// Body of the pipe thread. Blocks in `ConnectNamedPipe` between clients; ends with the
/// process.
pub fn run(shared: Arc<Shared>) {
    let name = wide(&paths::pipe_name());
    // SAFETY: the pipe handle is used only on this thread and closed at the end.
    unsafe {
        let pipe = CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            null(),
        );
        if pipe == INVALID_HANDLE_VALUE {
            log(&format!(
                "control pipe could not be created ({})",
                GetLastError()
            ));
            return;
        }
        loop {
            if ConnectNamedPipe(pipe, null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED {
                log(&format!("control pipe failed ({})", GetLastError()));
                break;
            }
            let response = match read_line(pipe).map(|l| serde_json::from_str::<Request>(&l)) {
                Some(Ok(request)) => handle(request, &shared),
                _ => Response::Error {
                    message: "unknown request".into(),
                },
            };
            let mut reply = serde_json::to_string(&response).unwrap_or_default();
            reply.push('\n');
            let mut written = 0u32;
            WriteFile(
                pipe,
                reply.as_ptr(),
                reply.len() as u32,
                &mut written,
                null_mut(),
            );
            FlushFileBuffers(pipe);
            DisconnectNamedPipe(pipe);
        }
        CloseHandle(pipe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::testutil;

    fn status(request: Request, shared: &Shared) -> end_core::ipc::Status {
        match handle(request, shared) {
            Response::Ok { status } => status,
            Response::Error { message } => panic!("{message}"),
        }
    }

    #[test]
    fn ipc_pause_requests_act_on_screenshots_tracking_or_both() {
        let (shared, _rx, _track) = testutil::shared(Settings::default());
        shared.set_tracking_ready(true);
        let st = status(Request::Status, &shared);
        assert!(!st.paused && !st.screenshots_paused && !st.tracking_paused && st.tracking);

        let st = status(Request::PauseScreenshots, &shared);
        assert!(st.screenshots_paused && !st.tracking_paused && !st.paused && st.tracking);
        assert!(!shared.is_active() && shared.tracking_active());

        let st = status(Request::PauseTracking, &shared);
        assert!(st.screenshots_paused && st.tracking_paused && !st.tracking);
        assert!(st.paused, "both paused one by one is paused");

        let st = status(Request::ResumeScreenshots, &shared);
        assert!(!st.screenshots_paused && st.tracking_paused && !st.paused && !st.tracking);
        assert!(shared.is_active() && !shared.tracking_active());

        let st = status(Request::ResumeTracking, &shared);
        assert!(!st.screenshots_paused && !st.tracking_paused && st.tracking);

        let st = status(Request::Pause, &shared);
        assert!(st.paused && st.screenshots_paused && st.tracking_paused && !st.tracking);

        // Resume undoes whatever was paused, also a single one.
        let st = status(Request::Resume, &shared);
        assert!(!st.paused && !st.screenshots_paused && !st.tracking_paused && st.tracking);
        status(Request::PauseTracking, &shared);
        let st = status(Request::Resume, &shared);
        assert!(!st.tracking_paused && st.tracking);
    }

    #[test]
    fn ipc_status_changes_nothing() {
        let (shared, rx, track) = testutil::shared(Settings::default());
        status(Request::Status, &shared);
        assert!(rx.try_recv().is_err() && track.try_recv().is_err());
        assert!(shared.is_active() && shared.tracking_active());
    }
}
