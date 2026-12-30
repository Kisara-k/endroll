//! Windows for screenshots, and screenshots as footage: keep and export.

use std::path::Path;

use end_core::Size;
use end_core::ipc::{CaptureTarget, Request, Response, WindowInfo};
use serde::{Deserialize, Serialize};

use super::{Data, Engine, Result};

const NOT_RUNNING: &str = "The recorder is not running. Start recording first.";

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Png,
    /// The stored files as they are.
    Webp,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Exported {
    pub files: u64,
    /// Entries whose image could not be read.
    pub missing: u64,
    pub folder: String,
}

impl Engine {
    fn ask_for_windows(&self, request: Request) -> Result<Response> {
        match (self.inner.pipe)(request) {
            Ok(Response::Error { message }) if message == "unknown request" => {
                Err("The running recorder is older than this window. Exit it in the tray and start it again.".into())
            }
            Ok(Response::Error { message }) => Err(message),
            Ok(reply) => Ok(reply),
            Err(e) if end_core::ipc::is_not_running(&e) => Err(NOT_RUNNING.into()),
            Err(e) => Err(format!("The recorder did not answer: {e}")),
        }
    }

    pub fn windows(&self) -> Result<Vec<WindowInfo>> {
        match self.ask_for_windows(Request::Windows)? {
            Response::Windows { windows } => Ok(windows),
            _ => Err("The recorder gave an unexpected answer.".into()),
        }
    }

    fn sized(&self, request: Request) -> Result<Size> {
        match self.ask_for_windows(request)? {
            Response::Sized { width, height } => Ok(Size { width, height }),
            _ => Err("The recorder gave an unexpected answer.".into()),
        }
    }

    pub fn size_window(&self, hwnd: i64, size: Size) -> Result<Size> {
        self.sized(Request::SizeWindow {
            hwnd,
            width: size.width,
            height: size.height,
        })
    }

    pub fn restore_window(&self, hwnd: i64) -> Result<Size> {
        self.sized(Request::RestoreWindow { hwnd })
    }

    pub fn capture_now(&self, target: CaptureTarget) -> Result<()> {
        self.ask_for_windows(Request::Capture { target })
            .map(|_| ())
    }

    pub fn keep_shots(&self, ids: &[i64], kept: bool) -> Result<u64> {
        let n = self.with_archive(|a| a.set_kept(ids, kept))?;
        self.data_changed(&[Data::Screenshots]);
        Ok(n)
    }

    pub fn export_shots(
        &self,
        _ids: &[i64],
        _folder: &Path,
        _format: ExportFormat,
    ) -> Result<Exported> {
        Err("Not built yet.".into())
    }
}
