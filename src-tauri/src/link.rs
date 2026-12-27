//! The connection for agents: serves the nine functions of `agent-kit`'s `connect` on
//! 127.0.0.1 while the owner allows it, and registers Endroll so an agent can find and start it.
//! What it reads and does goes through the engine; what it cannot do alone waits for the
//! owner's yes in Endroll's window (`approval`).

mod actions;
mod approval;
pub(crate) mod focus;
mod functions;
mod read;
mod settings;
#[cfg(test)]
mod tests;

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use agent_kit::connect::{self, Apps, ServerHandle};
use serde::Serialize;
use tauri::State;

use crate::engine::Engine;
use functions::Functions;

const TITLE: &str = "Endroll";
/// Tells the window that [`open_pending`] has something to show.
const OPEN_VIEW: &str = "open-view";

/// The name Endroll registers under, and the shared folder to use instead of the usual one. A
/// development or test home (`ENDROLL_HOME`) keeps both apart from the real ones. A debug build
/// started without one still never registers as the real Endroll or writes the real shared folder:
/// it uses the development one (`%APPDATA%\Agentic.dev`), as the other apps' debug builds do.
pub fn profile(
    home: Option<&OsStr>,
    shared: Option<&OsStr>,
    appdata: Option<&OsStr>,
    debug: bool,
) -> (&'static str, Option<PathBuf>) {
    let set = |v: Option<&OsStr>| v.is_some_and(|v| !v.is_empty());
    match home.filter(|h| !h.is_empty()) {
        Some(home) => (
            "endroll.dev",
            (!set(shared)).then(|| PathBuf::from(home).join("shared")),
        ),
        None if debug => (
            "endroll.dev",
            (!set(shared))
                .then(|| {
                    appdata
                        .filter(|a| !a.is_empty())
                        .map(|a| PathBuf::from(a).join("Agentic.dev"))
                })
                .flatten(),
        ),
        None => ("endroll", None),
    }
}

/// Brings Endroll's window forward. A closure, so that only `lib.rs` knows the window.
pub type ShowWindow = Arc<dyn Fn() + Send + Sync>;

/// What `open` asked the window to show.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct OpenTarget {
    /// A view of the window, or `settings` for its settings dialog.
    pub view: &'static str,
    /// The time to show, for the screenshots.
    pub ts: Option<i64>,
}

/// Kept until the window takes it: a window that is only being created hears no event.
type Pending = Arc<Mutex<Option<OpenTarget>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Link {
    engine: Engine,
    name: &'static str,
    /// The folder shared between the owner's applications, when there is one.
    shared: Option<PathBuf>,
    show: ShowWindow,
    pending: Pending,
    server: tokio::sync::Mutex<Server>,
    failure: Mutex<Option<String>>,
}

#[derive(Default)]
struct Server {
    handle: Option<ServerHandle>,
    /// Set when the program exits, so that nothing starts again.
    closed: bool,
}

impl Link {
    pub fn new(
        engine: Engine,
        name: &'static str,
        shared: Option<PathBuf>,
        show: ShowWindow,
    ) -> Link {
        Link {
            engine,
            name,
            shared,
            show,
            pending: Pending::default(),
            server: tokio::sync::Mutex::default(),
            failure: Mutex::default(),
        }
    }

    /// Starts or stops serving so that it matches the setting. A failure is kept and tried again
    /// at the next call; the program works without the connection.
    pub async fn sync(&self) {
        let mut server = self.server.lock().await;
        if server.closed {
            return;
        }
        let allowed = self.engine.agent_access();
        let outcome = match allowed {
            Ok(true) if server.handle.is_none() => {
                self.serve().await.map(|h| server.handle = Some(h))
            }
            Ok(true) => Ok(()),
            // An unreadable file may hold a "no".
            Ok(false) | Err(_) => {
                if let Some(handle) = server.handle.take() {
                    handle.stop().await;
                }
                self.unregister();
                allowed.map(|_| ())
            }
        };
        if let Err(message) = &outcome {
            eprintln!("The connection for agents did not start: {message}");
        }
        *lock(&self.failure) = outcome.err();
    }

    async fn serve(&self) -> Result<ServerHandle, String> {
        let apps = self
            .shared
            .clone()
            .map(Apps::at)
            .ok_or_else(|| connect::Error::NotFound("The shared folder".into()).to_string())?;
        let functions = Arc::new(Functions {
            engine: self.engine.clone(),
            show: self.show.clone(),
            pending: self.pending.clone(),
        });
        apps.serve(self.name, TITLE, env!("CARGO_PKG_VERSION"), functions)
            .await
            .map_err(|e| e.to_string())
    }

    /// Removes the registration (`<shared>/apps/<name>.json`, as the library documents it). A
    /// stopped server leaves it behind so that a closed Endroll can be started; with the switch
    /// off a connected agent must find nothing, or it would start an Endroll that will not answer it.
    fn unregister(&self) {
        if let Some(shared) = &self.shared {
            let _ = std::fs::remove_file(shared.join("apps").join(format!("{}.json", self.name)));
        }
    }

    /// Stops serving for good, clearing the registration.
    pub async fn close(&self) {
        let mut server = self.server.lock().await;
        server.closed = true;
        if let Some(handle) = server.handle.take() {
            handle.stop().await;
        }
    }

    pub fn failure(&self) -> Option<String> {
        lock(&self.failure).clone()
    }
}

/// What `open` asked for since the window last took it.
#[tauri::command]
pub fn open_pending(link: State<'_, Arc<Link>>) -> Option<OpenTarget> {
    lock(&link.pending).take()
}
