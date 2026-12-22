//! The running recorder: its status and the commands it takes over the control pipe.

use end_core::ipc::{Request, Response, Status};
use end_core::paths;

use super::{Data, Engine, Result};

impl Engine {
    /// The status after the request; `None` when no recorder is running.
    pub(super) fn ask_recorder(&self, request: Request) -> Option<Status> {
        match (self.inner.pipe)(request) {
            Ok(Response::Ok { status }) => Some(status),
            _ => None,
        }
    }

    pub fn recorder_status(&self) -> Option<Status> {
        self.ask_recorder(Request::Status)
    }

    pub fn recorder_command(&self, command: &str) -> Result<Option<Status>> {
        let request = match command {
            "pause" => Request::Pause,
            "resume" => Request::Resume,
            "pause_screenshots" => Request::PauseScreenshots,
            "resume_screenshots" => Request::ResumeScreenshots,
            "pause_tracking" => Request::PauseTracking,
            "resume_tracking" => Request::ResumeTracking,
            "exit" => Request::Exit,
            other => return Err(format!("unknown command {other}")),
        };
        let status = self.ask_recorder(request);
        if status.is_some() {
            self.data_changed(&[Data::Recorder]);
        }
        Ok(status)
    }

    pub fn start_recorder(&self) -> Result<()> {
        let exe = paths::sibling_exe(paths::RECORDER_EXE)
            .ok_or("The recorder executable was not found beside the viewer.")?;
        std::process::Command::new(exe)
            .arg("--background")
            .spawn()
            .map_err(|e| format!("The recorder could not be started: {e}"))?;
        self.data_changed(&[Data::Recorder]);
        Ok(())
    }
}
