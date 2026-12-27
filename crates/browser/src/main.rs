//! Native messages from the browser extension to pipe lines of the recorder, and back. The
//! browser starts it and ends it by closing its standard input.

use std::mem::{size_of, zeroed};

use end_browser::relay;
use end_core::paths;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

fn main() {
    relay::run(
        &paths::browser_pipe_name(),
        &browser(),
        std::io::stdin().lock(),
        std::io::stdout(),
    );
}

/// The executable that started this helper, lower case. On Windows a browser starts it through
/// `cmd.exe`.
fn browser() -> String {
    let mut all: Vec<(u32, u32, String)> = Vec::new();
    // SAFETY: a zeroed entry with its size set, as the functions want it; the handle is closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot != INVALID_HANDLE_VALUE {
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot, &mut entry);
            while more != 0 {
                let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                all.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
                more = Process32NextW(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
        }
    }
    let find = |id: u32| all.iter().find(|p| p.0 == id);
    let mut parent = find(std::process::id()).and_then(|me| find(me.1));
    // Bounded: process ids are reused, so the chain could close on itself.
    for _ in 0..4 {
        match parent {
            Some(p) if p.2 == "cmd.exe" => parent = find(p.1),
            _ => break,
        }
    }
    parent.map_or_else(|| "unknown".into(), |p| p.2.clone())
}
