//! OS appearance signals the browser may not pass on (DESIGN D14).

/// False only when the OS says transparency effects are off (Windows Settings > Personalization >
/// Colors, read from the registry). `AGENTIC_THEME_TRANSPARENCY=0|1` overrides it.
pub fn transparency_enabled() -> bool {
    match std::env::var("AGENTIC_THEME_TRANSPARENCY").as_deref() {
        Ok("0") => false,
        Ok("1") => true,
        _ => from_os(),
    }
}

#[cfg(windows)]
fn from_os() -> bool {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.get_value::<u32, _>("EnableTransparency"))
        .map_or(true, |value| value != 0)
}

#[cfg(not(windows))]
fn from_os() -> bool {
    true
}
