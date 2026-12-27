//! The registration that lets a browser start the helper: a manifest file, and a registry value
//! per browser that points to it, both for the current user only.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use end_core::browser::{EXTENSION_ID, HOST_NAME};
use end_core::paths;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyW, RegGetValueW, RegSetKeyValueW,
};

/// The key of each supported browser below `HKEY_CURRENT_USER\Software`. Edge also looks at
/// Chrome's; Brave has a report of reading only its own and one of reading Chrome's, so both are
/// written.
const BROWSERS: [(&str, &str); 3] = [
    ("chrome.exe", r"Google\Chrome"),
    ("msedge.exe", r"Microsoft\Edge"),
    ("brave.exe", r"BraveSoftware\Brave-Browser"),
];

/// Where the registration is written. Tests use a place of their own.
struct Place {
    root: String,
    dir: PathBuf,
}

impl Place {
    fn user() -> Self {
        Self {
            root: "Software".into(),
            dir: paths::home_dir(),
        }
    }

    fn manifest(&self) -> PathBuf {
        self.dir.join(format!("{HOST_NAME}.json"))
    }

    fn key(&self, browser: &str) -> String {
        format!(r"{}\{browser}\NativeMessagingHosts\{HOST_NAME}", self.root)
    }
}

/// Write (`on`) or remove the registration of the helper `exe` for a browser, given by its
/// executable name.
pub fn register(exe: &Path, browser: &str, on: bool) -> Result<(), String> {
    register_in(&Place::user(), exe, browser, on)
}

/// The executable name of each browser, and whether it is pointed to a helper that is there.
pub fn state() -> Vec<(&'static str, bool)> {
    state_in(&Place::user())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn register_in(place: &Place, exe: &Path, browser: &str, on: bool) -> Result<(), String> {
    let Some((_, name)) = BROWSERS.iter().find(|(b, _)| *b == browser) else {
        return Err(format!(
            "{browser} is not a browser the extension works in."
        ));
    };
    let manifest = place.manifest();
    if on {
        if !exe.is_file() {
            return Err(format!("{} is missing.", exe.display()));
        }
        let text = serde_json::json!({
            "name": HOST_NAME,
            "description": "Endroll",
            "path": exe,
            "type": "stdio",
            "allowed_origins": [format!("chrome-extension://{EXTENSION_ID}/")],
        });
        std::fs::create_dir_all(&place.dir)
            .and_then(|()| std::fs::write(&manifest, format!("{text:#}\n")))
            .map_err(|e| format!("{} could not be written: {e}", manifest.display()))?;
    }
    let value = wide(&manifest.to_string_lossy());
    let key = wide(&place.key(name));
    // SAFETY: nul-terminated strings; the size is that of the value in bytes.
    let code = unsafe {
        if on {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                null(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyW(HKEY_CURRENT_USER, key.as_ptr())
        }
    };
    if code != ERROR_SUCCESS && !(code == ERROR_FILE_NOT_FOUND && !on) {
        return Err(format!("The registry could not be changed (error {code})."));
    }
    // The last browser takes the manifest with it.
    if !on
        && !BROWSERS.iter().any(|(_, name)| points(place, name))
        && let Err(e) = std::fs::remove_file(&manifest)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(format!("{} could not be removed: {e}", manifest.display()));
    }
    Ok(())
}

fn registry_text(key: &str) -> Option<String> {
    let key = wide(key);
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: the buffer is valid for the size given.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            null(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = (size as usize / 2).saturating_sub(1);
    (code == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buffer[..length]))
}

/// Whether the browser's registry value names the manifest.
fn points(place: &Place, name: &str) -> bool {
    registry_text(&place.key(name)).is_some_and(|value| Path::new(&value) == place.manifest())
}

fn state_in(place: &Place) -> Vec<(&'static str, bool)> {
    let manifest = place.manifest();
    let helper_there = std::fs::read(&manifest)
        .ok()
        .and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok())
        .is_some_and(|m| m["path"].as_str().is_some_and(|p| Path::new(p).is_file()));
    BROWSERS
        .iter()
        .map(|(exe, name)| (*exe, helper_there && points(place, name)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_registration_is_written_read_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let root = format!(r"Software\Endroll.test.{}", std::process::id());
        let place = Place {
            root: root.clone(),
            dir: dir.path().join("home"),
        };
        let exe = dir.path().join("endroll-browser.exe");
        let on = || -> Vec<&str> {
            let state = state_in(&place);
            state
                .into_iter()
                .filter(|(_, on)| *on)
                .map(|(b, _)| b)
                .collect()
        };
        assert!(
            register_in(&place, &exe, "chrome.exe", true).is_err(),
            "no helper"
        );
        std::fs::write(&exe, "").unwrap();

        assert!(register_in(&place, &exe, "firefox.exe", true).is_err());
        assert!(on().is_empty());
        register_in(&place, &exe, "chrome.exe", true).unwrap();
        register_in(&place, &exe, "brave.exe", true).unwrap();
        assert_eq!(on(), ["chrome.exe", "brave.exe"]);
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(place.manifest()).unwrap()).unwrap();
        assert_eq!(manifest["name"], HOST_NAME);
        register_in(&place, &exe, "chrome.exe", false).unwrap();
        assert_eq!(on(), ["brave.exe"], "the manifest stays for the other one");
        std::fs::remove_file(&exe).unwrap();
        assert!(on().is_empty(), "the helper is gone");

        register_in(&place, &exe, "brave.exe", false).unwrap();
        register_in(&place, &exe, "brave.exe", false).unwrap();
        assert!(!place.manifest().exists());

        // Remove the keys above the removed ones, inner first.
        let mut keys = Vec::new();
        for (_, browser) in BROWSERS {
            let mut key = format!(r"{root}\{browser}\NativeMessagingHosts");
            while key.len() >= root.len() {
                keys.push(key.clone());
                key.truncate(key.rfind('\\').unwrap());
            }
        }
        keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
        for key in keys {
            // SAFETY: a nul-terminated string.
            unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
        }
    }
}
