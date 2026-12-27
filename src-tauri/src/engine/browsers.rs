//! The browsers Endroll's extension works in, and their connection to the recorder's helper.

use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use end_core::paths::sibling_exe;
use serde::Serialize;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_ANY, RegGetValueW,
};

use super::{Engine, Result};

const HELPER_EXE: &str = "endroll-browser.exe";
const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct BrowserSetup {
    pub exe: String,
    pub name: String,
    pub installed: bool,
    /// The browser may start the helper.
    pub registered: bool,
    /// The extension is connected to the running recorder.
    pub connected: bool,
}

fn name(exe: &str) -> &str {
    match exe {
        "chrome.exe" => "Google Chrome",
        "msedge.exe" => "Microsoft Edge",
        "brave.exe" => "Brave",
        other => other,
    }
}

/// Whether Windows knows where the program is.
fn installed(exe: &str) -> bool {
    let key: Vec<u16> = format!(r"{APP_PATHS}\{exe}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .any(|root| {
            let mut size = 0u32;
            // SAFETY: a size query of the key's default value, without a buffer.
            let status = unsafe {
                RegGetValueW(
                    root,
                    key.as_ptr(),
                    std::ptr::null(),
                    RRF_RT_ANY,
                    null_mut(),
                    null_mut(),
                    &mut size,
                )
            };
            status == ERROR_SUCCESS && size > 2
        })
}

/// The folder to load in the browser: beside the programs, or as `pnpm extension:build` makes it
/// while developing.
fn extension_folder() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok()?.with_file_name("extension");
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("../extension/dist");
    [beside, built]
        .into_iter()
        .find(|dir| dir.join("manifest.json").is_file())
        .and_then(|dir| std::path::absolute(dir).ok())
}

impl Engine {
    pub fn browser_setup(&self) -> Vec<BrowserSetup> {
        let connected = self
            .recorder_status()
            .map(|s| s.focus.browsers)
            .unwrap_or_default();
        end_browser::setup::state()
            .into_iter()
            .map(|(exe, registered)| BrowserSetup {
                exe: exe.to_string(),
                name: name(exe).to_string(),
                installed: installed(exe),
                registered,
                connected: connected.iter().any(|b| b == exe),
            })
            .collect()
    }

    pub fn browser_register(&self, exe: &str, on: bool) -> Result<Vec<BrowserSetup>> {
        let helper = sibling_exe(HELPER_EXE)
            .ok_or_else(|| format!("{HELPER_EXE} was not found beside the viewer."))?;
        end_browser::setup::register(&helper, exe, on)?;
        Ok(self.browser_setup())
    }

    pub fn open_extension_folder(&self) -> Result<()> {
        let dir = extension_folder().ok_or("The folder of the extension was not found.")?;
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_program_is_not_installed() {
        assert!(!installed("endroll-no-such-browser.exe"));
    }
}
