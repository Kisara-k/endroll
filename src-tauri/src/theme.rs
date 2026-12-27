//! The window's appearance: settings and presets from the shared library `theme-kit`, given to the
//! page as a stylesheet and to the window as its title bar and background.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, State, Theme, WebviewWindow, WebviewWindowBuilder};
use theme_kit::{Store, model, service, watch};

/// The app's name for the library and its first look.
const MANIFEST: &str = include_str!("../../theme-kit.json");
/// Tells the page that the stylesheet or the settings changed.
const CHANGED_EVENT: &str = "theme-version";
const PRESETS_ENV: &str = "AGENTIC_PRESETS_DIR";

/// The folders of `appearance.toml` and of the presets. The settings lie beside the other data,
/// except that a debug build without a home of its own keeps out of the real one. The presets are
/// in the shared folder that `link::profile` chose, unless the environment names another.
fn folders(
    home: PathBuf,
    own_home: bool,
    shared: Option<&Path>,
    presets: Option<PathBuf>,
    debug: bool,
) -> (PathBuf, PathBuf) {
    let app = if debug && !own_home {
        home.with_file_name("Endroll.dev")
    } else {
        home
    };
    let presets = presets.unwrap_or_else(|| {
        shared
            .map_or_else(|| app.clone(), Path::to_path_buf)
            .join("presets")
    });
    (app, presets)
}

/// Opens the settings and follows every change to them, also one made by hand or by another app.
pub fn start(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let (own, presets) = folders(
        end_core::paths::home_dir(),
        set(end_core::paths::HOME_ENV).is_some(),
        agent_kit::paths::shared_dir().as_deref(),
        set(PRESETS_ENV).map(PathBuf::from),
        cfg!(debug_assertions),
    );
    let store = Arc::new(Store::with_dirs(MANIFEST, own, presets)?);
    app.manage(store.clone());
    let handle = app.clone();
    let watching = watch::start(vec![store], move |_, version| {
        if let Some(window) = handle.get_webview_window(crate::MAIN) {
            dress(&window);
        }
        let _ = handle.emit(CHANGED_EVENT, version);
    });
    match watching {
        // Watches for as long as the viewer runs.
        Ok(watcher) => _ = app.manage(watcher),
        // Changes made in the window still apply; those made elsewhere wait for the next focus.
        Err(e) => eprintln!("Changes to the appearance made elsewhere are not followed: {e}"),
    }
    Ok(())
}

/// The mode set for the window; `None` follows Windows.
fn mode(store: &Store) -> Option<Theme> {
    match model::text(&store.state().values, "mode") {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

/// Puts the stylesheet on the page before anything of it is drawn.
fn first_paint(css: &service::Css) -> String {
    let (css, version) = (
        Value::from(css.css.as_str()),
        Value::from(css.version.as_str()),
    );
    format!(
        r#"(() => {{
  const style = document.createElement("style");
  style.id = "theme-kit-css";
  style.dataset.version = {version};
  style.textContent = {css};
  const put = () => {{
    const root = document.documentElement;
    if (!root) return false;
    root.prepend(style);
    const mode = getComputedStyle(root).getPropertyValue("--t-mode").trim();
    root.dataset.theme = mode === "light" ? "light" : "dark";
    return true;
  }};
  if (!put()) new MutationObserver((_, seen) => put() && seen.disconnect()).observe(document, {{ childList: true }});
}})()"#
    )
}

/// Gives a window that is about to be created its mode and its stylesheet.
pub fn prepare<'a>(
    app: &AppHandle,
    builder: WebviewWindowBuilder<'a, tauri::Wry, AppHandle>,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let store = app.state::<Arc<Store>>();
    builder
        .theme(mode(&store))
        .initialization_script(first_paint(&service::css(&store)))
}

/// Matches the title bar, the color behind the page and the zoom to the settings.
pub fn dress(window: &WebviewWindow) {
    let store = window.state::<Arc<Store>>();
    let _ = window.set_theme(mode(&store));
    let system_dark = window.theme().is_ok_and(|theme| theme == Theme::Dark);
    if let Some(color) = color(&service::background(&store, system_dark)) {
        let _ = window.set_background_color(Some(color));
    }
    let _ = window.set_zoom(service::zoom(&store));
}

/// `#rrggbb` as a window color.
fn color(hex: &str) -> Option<Color> {
    let value = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some(Color(r, g, b, 255))
}

/// One operation of the Appearance settings; the answer is the new state.
#[tauri::command]
pub async fn theme(store: State<'_, Arc<Store>>, op: String, args: Value) -> Result<Value, String> {
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        service::handle(&store, &op, &args).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_homes_and_debug_builds_keep_out_of_the_real_folders() {
        let roaming = Path::new("roaming");
        let real = || roaming.join("Endroll");
        let shared = roaming.join("Agentic");
        assert_eq!(
            folders(real(), false, Some(&shared), None, false),
            (real(), shared.join("presets"))
        );
        let (app, _) = folders(real(), false, Some(&shared), None, true);
        assert_eq!(app, roaming.join("Endroll.dev"));
        let home = PathBuf::from("home");
        assert_eq!(
            folders(home.clone(), true, Some(&home.join("shared")), None, true),
            (home.clone(), home.join("shared").join("presets"))
        );
        let (_, presets) = folders(home, true, None, Some("elsewhere".into()), false);
        assert_eq!(presets, PathBuf::from("elsewhere"));
    }

    #[test]
    fn the_mode_and_background_follow_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        let store =
            Store::with_dirs(MANIFEST, dir.path().join("app"), dir.path().join("presets")).unwrap();
        assert_eq!(mode(&store), Some(Theme::Dark));
        let dark = color(&service::background(&store, false)).unwrap();
        store
            .patch(&serde_json::json!({ "settings": { "mode": "system" } }))
            .unwrap();
        assert_eq!(mode(&store), None);
        assert_eq!(color(&service::background(&store, true)), Some(dark));
        assert_ne!(color(&service::background(&store, false)), Some(dark));
    }

    /// The page on sample data (`pnpm dev`) has no library behind it, so its stylesheet is a file.
    #[test]
    fn the_sample_stylesheet_is_the_first_look() {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest: Value = serde_json::from_str(MANIFEST).unwrap();
        manifest["defaults"]["mode"] = "system".into();
        let store = Store::with_dirs(
            &manifest.to_string(),
            dir.path().join("app"),
            dir.path().join("presets"),
        )
        .unwrap();
        let css = store.render(true).0.css;
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/dev-theme.css");
        if std::env::var_os("ENDROLL_WRITE_SAMPLE").is_some() {
            std::fs::write(file, &css).unwrap();
        }
        let kept = std::fs::read_to_string(file)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            kept == css,
            "src/dev-theme.css is not current: run `cargo test -p endroll-viewer sample` with ENDROLL_WRITE_SAMPLE=1"
        );
    }
}
