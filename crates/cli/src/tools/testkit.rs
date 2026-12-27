//! A temporary home for unit tests: its own time record and settings file, a fixed clock, and a
//! pipe name nobody listens on. Nothing here reads `ENDROLL_HOME` or the real home.

use end_core::settings::Settings;
use end_time::{NewEntry, NewSpan, TimeDb};
use serde_json::Value;

use super::{Ctx, ToolResult};
use crate::timefmt;

pub(crate) const MIN: i64 = 60_000;
pub(crate) const HOUR: i64 = 60 * MIN;

pub(crate) struct Home {
    dir: tempfile::TempDir,
    /// Noon of Wednesday 2026-06-17, local time.
    pub now: i64,
}

impl Home {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            now: timefmt::parse_time("2026-06-17T12:00", 0).unwrap(),
        }
    }

    /// A call without an agent name and without an MCP client.
    pub fn ctx(&self) -> Ctx {
        Ctx {
            db_path: self.dir.path().join("time.db"),
            settings_path: self.dir.path().join("settings.json"),
            pipe: r"\\.\pipe\Endroll.test.cli-nobody-listens".to_string(),
            agent: None,
            client: None,
            now: self.now,
        }
    }

    /// A call by an agent started with `--agent <name>`.
    pub fn ctx_as(&self, agent: &str) -> Ctx {
        Ctx {
            agent: Some(agent.to_string()),
            ..self.ctx()
        }
    }

    pub fn call(&self, tool: &str, args: Value) -> ToolResult {
        super::call(&self.ctx(), tool, &args)
    }

    pub fn db(&self) -> TimeDb {
        TimeDb::open(&self.ctx().db_path).unwrap()
    }

    /// Change the settings file, as the viewer would.
    pub fn settings(&self, change: impl FnOnce(&mut Settings)) {
        let path = self.ctx().settings_path;
        let mut settings = Settings::load_from(&path);
        change(&mut settings);
        settings.save_to(&path).unwrap();
    }

    /// An activity period; times are relative to `now`.
    pub fn span(&self, start: i64, end: i64, app: &str, app_name: &str, title: &str) {
        let db = self.db();
        let id = db
            .span_open(&NewSpan {
                start_ts: self.now + start,
                app: app.into(),
                app_name: app_name.into(),
                title: title.into(),
                ..Default::default()
            })
            .unwrap();
        db.span_touch(id, self.now + end).unwrap();
    }

    /// A finished entry; times are relative to `now`. Returns its id.
    pub fn entry(&self, start: i64, end: i64, owner: &str, project_id: Option<i64>) -> i64 {
        self.db()
            .entry_add(
                &NewEntry {
                    start_ts: self.now + start,
                    end_ts: Some(self.now + end),
                    project_id,
                    description: String::new(),
                    owner: owner.into(),
                    created_by: owner.into(),
                    tags: Vec::new(),
                },
                self.now,
            )
            .unwrap()
            .id
    }
}

/// A recorder stand-in on a real named pipe. It answers exactly `requests` requests, one
/// connection each, with what `answer` returns, and records what it was asked.
pub(crate) struct FakeRecorder {
    pub pipe: String,
    seen: std::sync::Arc<std::sync::Mutex<Vec<end_core::ipc::Request>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct PipeHandle(windows_sys::Win32::Foundation::HANDLE);

// SAFETY: the handle is created on one thread and then used by the server thread only.
unsafe impl Send for PipeHandle {}

impl FakeRecorder {
    pub fn start(
        requests: usize,
        mut answer: impl FnMut(&end_core::ipc::Request) -> end_core::ipc::Response + Send + 'static,
    ) -> Self {
        use std::ptr::{null, null_mut};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use windows_sys::Win32::Foundation::{
            CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
        };
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
            PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let pipe = format!(
            r"\\.\pipe\Endroll.test.cli-fake-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let wide: Vec<u16> = pipe.encode_utf16().chain(std::iter::once(0)).collect();
        // Created before the thread starts, so a client never finds the pipe missing.
        // SAFETY: `wide` is a valid, NUL-terminated wide string.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                65536,
                65536,
                0,
                null(),
            )
        };
        assert_ne!(
            handle, INVALID_HANDLE_VALUE,
            "the fake pipe could not be created"
        );
        let handle = PipeHandle(handle);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        let thread = std::thread::spawn(move || {
            let handle = handle;
            let pipe = handle.0;
            for _ in 0..requests {
                // SAFETY: plain Win32 calls on the pipe this thread owns; the buffers outlive them.
                unsafe {
                    if ConnectNamedPipe(pipe, null_mut()) == 0
                        && GetLastError() != ERROR_PIPE_CONNECTED
                    {
                        break;
                    }
                    let mut line = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while !line.contains(&b'\n') {
                        let mut read = 0u32;
                        let ok = ReadFile(
                            pipe,
                            chunk.as_mut_ptr(),
                            chunk.len() as u32,
                            &mut read,
                            null_mut(),
                        );
                        if ok == 0 || read == 0 {
                            break;
                        }
                        line.extend_from_slice(&chunk[..read as usize]);
                    }
                    let response = match serde_json::from_slice::<end_core::ipc::Request>(&line) {
                        Ok(request) => {
                            let response = answer(&request);
                            log.lock().unwrap().push(request);
                            response
                        }
                        Err(_) => end_core::ipc::Response::Error {
                            message: "unknown request".into(),
                        },
                    };
                    let mut reply = serde_json::to_string(&response).unwrap();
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
            }
            // SAFETY: the handle is closed once, here.
            unsafe { CloseHandle(pipe) };
        });
        Self {
            pipe,
            seen,
            thread: Some(thread),
        }
    }

    /// Wait until the server has answered everything it was started for; what it was asked.
    pub fn finish(mut self) -> Vec<end_core::ipc::Request> {
        if let Some(t) = self.thread.take() {
            t.join().unwrap();
        }
        self.seen.lock().unwrap().clone()
    }
}

/// A status with the given countdowns, as a running recorder would send it.
pub(crate) fn status_with(
    countdowns: Vec<end_core::ipc::CountdownView>,
    away: Option<end_core::ipc::Away>,
) -> end_core::ipc::Response {
    end_core::ipc::Response::Ok {
        status: end_core::ipc::Status {
            pid: 1,
            version: "0.1.0".into(),
            paused: false,
            screenshots_paused: false,
            tracking_paused: false,
            tracking: true,
            suspended: false,
            started_ts: 1_781_000_000_000,
            archive_dir: r"D:\Secret\ShotArchive".into(),
            counters: end_core::ipc::Counters::default(),
            now_ts: 1_781_700_000_000,
            countdowns,
            away,
            focus: Default::default(),
        },
    }
}

pub(crate) fn view(
    id: u64,
    name: &str,
    duration_ms: u64,
    phase: end_core::ipc::CountdownPhase,
    remaining_ms: i64,
    ends_ts: Option<i64>,
) -> end_core::ipc::CountdownView {
    end_core::ipc::CountdownView {
        id,
        name: name.into(),
        duration_ms,
        repeat: false,
        overtime: false,
        phase,
        remaining_ms,
        ends_ts,
        shown: false,
    }
}
