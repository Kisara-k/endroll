//! The folder all apps share while running. Frozen: see `docs/INTERFACES.md` section 0.
use std::path::PathBuf;

pub const SHARED_DIR_ENV: &str = "AGENTIC_SHARED_DIR";

/// `AGENTIC_SHARED_DIR` when set (tests, dev profiles), otherwise `%APPDATA%\Agentic`.
pub fn shared_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(SHARED_DIR_ENV).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(|a| PathBuf::from(a).join("Agentic"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn falls_back_to_appdata() {
        // Reads the environment only; never creates the folder.
        assert!(super::shared_dir().is_some());
    }
}
