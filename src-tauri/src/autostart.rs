//! "Start with Windows": a value under the per-user Run key that starts the recorder in the
//! background at sign-in.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "ActivityArchive";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_enabled() -> bool {
    let (key, value) = (wide(RUN_KEY), wide(VALUE));
    let mut size = 0u32;
    // SAFETY: a size query with null data pointer.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        )
    };
    status == ERROR_SUCCESS && size > 2
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let (key, value) = (wide(RUN_KEY), wide(VALUE));
    // SAFETY: strings are null-terminated; the data length is given in bytes.
    let status = unsafe {
        if enabled {
            let exe = aa_core::paths::sibling_exe(aa_core::paths::RECORDER_EXE)
                .ok_or("The recorder executable was not found beside the viewer.")?;
            let command = wide(&format!("\"{}\" --background", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr())
        }
    };
    // Deleting a value that is not there is fine.
    if status == ERROR_SUCCESS || (!enabled && status == 2) {
        Ok(())
    } else {
        Err(format!(
            "The registry could not be changed (error {status})."
        ))
    }
}
