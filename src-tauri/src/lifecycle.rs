//! When the viewer shows a window and when it ends.
//!
//! A normal start shows a window; `--background` starts none, and no WebView with it. Closing the
//! window destroys it. The process then ends, unless it was started for a connected agent or work is
//! running; in those cases it stays without a window and ends after [`IDLE_EXIT`] without one. `--quit` closes the
//! window of a running viewer and ends it, as soon as no work is running.

use std::ffi::OsStr;
use std::time::Duration;

/// A viewer without a window, a call or a running request ends after this long.
pub const IDLE_EXIT: Duration = Duration::from_secs(10 * 60);
/// Shortens [`IDLE_EXIT`] for the check scripts; read only when `ENDROLL_HOME` is set.
const IDLE_ENV: &str = "ENDROLL_IDLE_EXIT_MS";
const BACKGROUND: &str = "--background";
const QUIT: &str = "--quit";

/// Whether a launch with these arguments shows a window.
pub fn shows_window<S: AsRef<OsStr>>(args: impl IntoIterator<Item = S>) -> bool {
    !args.into_iter().any(|a| a.as_ref() == BACKGROUND)
}

/// Whether a launch with these arguments asks the running viewer to end.
pub fn asks_to_quit<S: AsRef<OsStr>>(args: impl IntoIterator<Item = S>) -> bool {
    args.into_iter().any(|a| a.as_ref() == QUIT)
}

/// Whether the process stays when its window closes.
pub fn stays_after_close(started_in_background: bool, working: bool) -> bool {
    started_in_background || working
}

/// Whether a process without a window has waited long enough.
pub fn idle_expired(window: bool, working: bool, idle_for: Duration, limit: Duration) -> bool {
    !window && !working && idle_for >= limit
}

/// The idle limit: [`IDLE_EXIT`], or the override for a run with its own home.
pub fn idle_limit(home: Option<&OsStr>, value: Option<&OsStr>) -> Duration {
    home.filter(|h| !h.is_empty())
        .and(value)
        .and_then(|v| v.to_str()?.parse().ok())
        .map_or(IDLE_EXIT, Duration::from_millis)
}

pub fn idle_limit_from_env() -> Duration {
    idle_limit(
        std::env::var_os(end_core::paths::HOME_ENV).as_deref(),
        std::env::var_os(IDLE_ENV).as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_background_flag_starts_without_a_window() {
        assert!(shows_window(["endroll-viewer.exe"]));
        assert!(shows_window(Vec::<&str>::new()));
        assert!(!shows_window(["endroll-viewer.exe", "--background"]));
    }

    #[test]
    fn only_the_quit_flag_asks_to_quit() {
        assert!(asks_to_quit(["endroll-viewer.exe", "--quit"]));
        assert!(asks_to_quit([
            "endroll-viewer.exe",
            "--background",
            "--quit"
        ]));
        assert!(!asks_to_quit(["endroll-viewer.exe", "--background"]));
        assert!(!asks_to_quit(Vec::<&str>::new()));
    }

    #[test]
    fn closing_ends_the_process_unless_something_needs_it() {
        assert!(!stays_after_close(false, false));
        assert!(stays_after_close(true, false));
        assert!(stays_after_close(false, true));
    }

    #[test]
    fn the_process_ends_only_without_window_and_work() {
        let limit = Duration::from_secs(600);
        assert!(idle_expired(false, false, limit, limit));
        assert!(!idle_expired(false, false, limit / 2, limit));
        assert!(!idle_expired(true, false, limit, limit));
        assert!(!idle_expired(false, true, limit, limit));
    }

    #[test]
    fn the_limit_is_shortened_only_for_a_run_with_its_own_home() {
        let (home, ms) = (OsStr::new("h"), OsStr::new("250"));
        assert_eq!(idle_limit(Some(home), Some(ms)), Duration::from_millis(250));
        assert_eq!(idle_limit(None, Some(ms)), IDLE_EXIT);
        assert_eq!(idle_limit(Some(home), None), IDLE_EXIT);
        assert_eq!(idle_limit(Some(home), Some(OsStr::new("x"))), IDLE_EXIT);
        assert_eq!(IDLE_EXIT, Duration::from_secs(600));
    }
}
