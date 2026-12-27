//! Block and allow lists, and the applications that can be put on one.

use std::collections::HashSet;

use end_core::block::always_allowed;
use end_core::focus::{BlockList, BlockListPatch, NewBlockList};
use end_core::now_ms;
use end_time::{ActivityGroup, EXCLUDED_APP};
use serde::Serialize;

use super::{Data, Engine, Result};

/// How far back a used application is offered.
const RECENT_MS: i64 = 14 * 24 * 3_600_000;

/// An application that runs now or was used in the last days.
#[derive(Serialize, Debug, PartialEq)]
pub struct AppCandidate {
    pub exe: String,
    pub name: String,
    pub running: bool,
}

/// The running ones first, each by name. `used` pairs executables with display names.
fn candidates(
    running: Vec<String>,
    used: Vec<(String, String)>,
    excluded: &[String],
) -> Vec<AppCandidate> {
    let mut seen: HashSet<String> = excluded.iter().map(|x| x.trim().to_lowercase()).collect();
    seen.insert(EXCLUDED_APP.to_lowercase());
    let named = |exe: &str| {
        used.iter()
            .find(|(used, name)| used.eq_ignore_ascii_case(exe) && !name.is_empty())
            .map_or_else(
                || exe.trim_end_matches(".exe").to_string(),
                |(_, name)| name.clone(),
            )
    };
    let all = running
        .iter()
        .map(|exe| (exe, true))
        .chain(used.iter().map(|(exe, _)| (exe, false)));
    let mut out = Vec::new();
    for (exe, running) in all {
        let exe = exe.to_lowercase();
        if !exe.is_empty() && !always_allowed(&exe) && seen.insert(exe.clone()) {
            out.push(AppCandidate {
                name: named(&exe),
                exe,
                running,
            });
        }
    }
    out.sort_by_key(|c| (!c.running, c.name.to_lowercase()));
    out
}

/// Executable names of the programs with a window on the taskbar. Only asks.
#[cfg(windows)]
fn running_programs() -> Vec<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, TRUE};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsWindowVisible, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> i32 {
        // SAFETY: plain queries; `list` is the vector of the running enumeration.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if IsWindowVisible(hwnd) != 0
                && GetWindowTextLengthW(hwnd) > 0
                && style & WS_EX_TOOLWINDOW == 0
                && (style & WS_EX_APPWINDOW != 0 || GetWindow(hwnd, GW_OWNER).is_null())
            {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                (*(list as *mut Vec<u32>)).push(pid);
            }
        }
        TRUE
    }

    let mut pids: Vec<u32> = Vec::new();
    // SAFETY: the callback only pushes to the vector, which outlives the enumeration.
    unsafe { EnumWindows(Some(collect), &mut pids as *mut Vec<u32> as LPARAM) };
    pids.sort_unstable();
    pids.dedup();
    pids.into_iter()
        .filter_map(|pid| {
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            // SAFETY: the buffer is sized as passed; the handle is closed here.
            let named = unsafe {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if process.is_null() {
                    return None;
                }
                let named = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
                CloseHandle(process);
                named != 0
            };
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let exe = path.rsplit('\\').next()?.to_lowercase();
            named.then_some(exe)
        })
        .collect()
}

#[cfg(not(windows))]
fn running_programs() -> Vec<String> {
    Vec::new()
}

impl Engine {
    pub fn block_lists(&self) -> Result<Vec<BlockList>> {
        self.time(|db| db.block_lists())
    }

    pub fn block_list_create(&self, new: &NewBlockList) -> Result<BlockList> {
        self.focus_write(&[Data::BlockLists], |db| db.block_list_create(new))
    }

    pub fn block_list_update(&self, id: i64, patch: &BlockListPatch) -> Result<BlockList> {
        self.focus_write(&[Data::BlockLists], |db| db.block_list_update(id, patch))
    }

    /// Sessions and schedules that name it have no list from then on.
    pub fn block_list_delete(&self, id: i64) -> Result<bool> {
        self.focus_remove(
            &[Data::BlockLists, Data::Schedules, Data::Sessions],
            |db| db.block_list_delete(id),
        )
    }

    pub fn block_app_candidates(&self) -> Result<Vec<AppCandidate>> {
        let excluded = self.settings()?.excluded_apps;
        let now = now_ms();
        let used = self
            .activity_summary(now - RECENT_MS, now, ActivityGroup::App)?
            .into_iter()
            .map(|t| (t.app, t.app_name))
            .collect();
        Ok(candidates(running_programs(), used, &excluded))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_candidates_leave_out_excluded_and_always_allowed_ones() {
        let used = [
            ("code.exe", "Visual Studio Code"),
            ("bank.exe", "Bank"),
            ("explorer.exe", "Explorer"),
            ("game.exe", ""),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()));
        let running = ["Code.exe", "endroll-viewer.exe", "code.exe"].map(String::from);
        let got = candidates(running.to_vec(), used.to_vec(), &["Bank.exe".into()]);
        let brief: Vec<_> = got
            .iter()
            .map(|c| (c.exe.as_str(), c.name.as_str(), c.running))
            .collect();
        assert_eq!(
            brief,
            [
                ("code.exe", "Visual Studio Code", true),
                ("game.exe", "game", false)
            ]
        );
    }
}
