//! The connection for Franziska: serves the nine functions of `agent-kit`'s `connect` on
//! 127.0.0.1 while the owner allows it, and registers Endroll so she can find and start it.
//! Only `describe` and bringing the window forward (`open`) do something yet.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_kit::connect::protocol::{self, Describe, OpenArgs};
use agent_kit::connect::{self, Apps, ServerHandle};
use agent_kit::{ToolDef, ToolHost, ToolResult};
use async_trait::async_trait;
use serde_json::{Value, json};

use crate::engine::Engine;

const TITLE: &str = "Endroll";

/// The name Endroll registers under, and the shared folder to use instead of the usual one. A
/// development or test home (`ENDROLL_HOME`) keeps both apart from the real ones.
pub fn profile(home: Option<&OsStr>, shared: Option<&OsStr>) -> (&'static str, Option<PathBuf>) {
    let set = |v: Option<&OsStr>| v.is_some_and(|v| !v.is_empty());
    match home.filter(|h| !h.is_empty()) {
        Some(home) => (
            "endroll.dev",
            (!set(shared)).then(|| PathBuf::from(home).join("shared")),
        ),
        None => ("endroll", None),
    }
}

/// Brings Endroll's window forward. A closure, so that only `lib.rs` knows the window.
pub type ShowWindow = Arc<dyn Fn() + Send + Sync>;

pub struct Link {
    engine: Engine,
    name: &'static str,
    apps: connect::Result<Apps>,
    show: ShowWindow,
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
        apps: connect::Result<Apps>,
        show: ShowWindow,
    ) -> Link {
        Link {
            engine,
            name,
            apps,
            show,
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
        let allowed = self.engine.franziska_access();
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
                allowed.map(|_| ())
            }
        };
        if let Err(message) = &outcome {
            eprintln!("The connection for Franziska did not start: {message}");
        }
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = outcome.err();
    }

    async fn serve(&self) -> Result<ServerHandle, String> {
        let apps = self.apps.as_ref().map_err(ToString::to_string)?;
        let functions = Arc::new(Functions {
            engine: self.engine.clone(),
            show: self.show.clone(),
        });
        apps.serve(self.name, TITLE, env!("CARGO_PKG_VERSION"), functions)
            .await
            .map_err(|e| e.to_string())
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
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// The nine functions.
struct Functions {
    engine: Engine,
    show: ShowWindow,
}

fn failed(kind: &str, message: impl Into<String>) -> ToolResult {
    ToolResult::error(json!({ "kind": kind, "message": message.into() }).to_string())
}

fn describe() -> Describe {
    Describe {
        app: TITLE.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        read: Vec::new(),
        workflows: Vec::new(),
        actions: Vec::new(),
        settings: Vec::new(),
    }
}

impl Functions {
    fn open(&self, args: Value) -> ToolResult {
        match serde_json::from_value::<OpenArgs>(args) {
            Ok(args)
                if ["item", "review", "setting", "history", "request"]
                    .contains(&args.what.as_str()) =>
            {
                // Showing the named thing is not built yet; the window comes forward.
                (self.show)();
                ToolResult::ok("{}")
            }
            Ok(args) => failed("invalid", format!("Endroll cannot open \"{}\".", args.what)),
            Err(e) => failed("invalid", format!("Wrong arguments: {e}")),
        }
    }
}

#[async_trait]
impl ToolHost for Functions {
    fn tools(&self) -> Vec<ToolDef> {
        protocol::app_tools()
    }

    async fn call(&self, name: &str, args: Value) -> ToolResult {
        // A running call keeps the program; its end starts the idle time again.
        let _work = self.engine.begin_work();
        match name {
            "describe" => match serde_json::to_string(&describe()) {
                Ok(text) => ToolResult::ok(text),
                Err(e) => failed("io", e.to_string()),
            },
            "open" => self.open(args),
            "read" | "workflow" | "request" | "progress" | "settings" | "history" | "action" => {
                failed(
                    "unavailable",
                    format!("The function \"{name}\" is not available yet in Endroll."),
                )
            }
            _ => failed("not_found", format!("There is no function \"{name}\".")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::{TestEngine, engine};
    use agent_kit::connect::AppClient;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn os(text: &str) -> Option<&OsStr> {
        Some(OsStr::new(text))
    }

    #[test]
    fn a_development_home_has_its_own_name_and_shared_folder() {
        assert_eq!(profile(None, None), ("endroll", None));
        assert_eq!(profile(os(""), None), ("endroll", None));
        assert_eq!(
            profile(os("home"), None),
            ("endroll.dev", Some(PathBuf::from("home").join("shared")))
        );
        assert_eq!(profile(os("home"), os("set")), ("endroll.dev", None));
    }

    fn link(t: &TestEngine, shown: Arc<AtomicU32>) -> Link {
        Link::new(
            t.engine.clone(),
            "endroll.dev",
            Ok(Apps::at(t.dir.path().join("shared"))),
            Arc::new(move || {
                shown.fetch_add(1, Ordering::Relaxed);
            }),
        )
    }

    #[test]
    fn serving_registers_and_answers_describe_and_open() {
        let t = engine();
        let shown = Arc::new(AtomicU32::new(0));
        let link = link(&t, shown.clone());
        tauri::async_runtime::block_on(async {
            link.sync().await;
            assert_eq!(link.failure(), None);
            let apps = Apps::at(t.dir.path().join("shared"));
            let registration = apps.find("endroll.dev").unwrap().unwrap();
            assert!(apps.is_running(&registration).await);
            let client = AppClient::connect(&registration).await.unwrap();
            assert_eq!(client.tools().await.unwrap().len(), 9);
            let described = client.call("describe", json!({})).await.unwrap();
            let described: Describe = serde_json::from_str(&described.content).unwrap();
            assert_eq!(described.app, "Endroll");
            let other = client
                .call("read", json!({ "what": "entries" }))
                .await
                .unwrap();
            assert!(other.is_error);
            assert!(other.content.contains("not available yet"));
            let opened = client
                .call("open", json!({ "what": "history" }))
                .await
                .unwrap();
            assert!(!opened.is_error);
            assert_eq!(shown.load(Ordering::Relaxed), 1);

            let mut stranger = registration.clone();
            stranger.token = Some("wrong".into());
            assert!(AppClient::connect(&stranger).await.is_err());

            // The owner says no: nothing is served or registered any more.
            t.engine.set_franziska_access(false).unwrap();
            link.sync().await;
            assert_eq!(apps.find("endroll.dev").unwrap().unwrap().token, None);
            t.engine.set_franziska_access(true).unwrap();
            link.sync().await;
            assert!(apps.find("endroll.dev").unwrap().unwrap().token.is_some());
            link.close().await;
            assert_eq!(apps.find("endroll.dev").unwrap().unwrap().pid, None);
            link.sync().await;
            assert_eq!(apps.find("endroll.dev").unwrap().unwrap().pid, None);
        });
    }
}
