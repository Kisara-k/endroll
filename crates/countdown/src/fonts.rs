//! System font loading for the indicator (Segoe UI from the Windows fonts folder). Without the
//! fonts the indicator draws no text.

use crate::indicator::Fonts;

pub fn load() -> Fonts {
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into())
        .join("Fonts");
    let read = |name: &str| std::fs::read(dir.join(name)).ok();
    Fonts::from_bytes(read("segoeui.ttf"), read("segoeuib.ttf"))
}
