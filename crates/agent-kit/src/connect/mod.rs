//! Connect: the MCP server an app offers and the client another program uses to call it.
//! Contract: `docs/INTERFACES.md` section 4. Public items here are frozen; bodies are the connect worker's.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AgentName, ToolDef, ToolHost, ToolResult};

mod client;
pub mod protocol;
mod registry;
mod server;
#[cfg(test)]
mod tests;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} was not found on this computer.")]
    NotFound(String),
    #[error("{0} did not start in time.")]
    StartTimeout(String),
    #[error("The connection was lost.")]
    Disconnected,
    #[error("The application refused the connection.")]
    Unauthorized,
    #[error("{0}")]
    Protocol(String),
}

impl Error {
    pub fn kind(&self) -> &'static str {
        match self {
            Error::NotFound(_) => "not_found",
            Error::StartTimeout(_) => "start_timeout",
            Error::Disconnected => "disconnected",
            Error::Unauthorized => "unauthorized",
            Error::Protocol(_) => "protocol",
        }
    }
}

/// `<shared>/apps/<name>.json`. `pid`, `port` and `token` are `None` after a clean exit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Registration {
    /// Carries the profile: `engram`, `engram.dev`.
    pub name: String,
    pub title: String,
    pub exe: PathBuf,
    pub version: String,
    pub pid: Option<u32>,
    pub port: Option<u16>,
    pub token: Option<String>,
    pub started_at: Option<String>,
}

pub struct Apps {
    dir: PathBuf,
}

impl Apps {
    /// The shared folder.
    pub fn open() -> Result<Self> {
        crate::paths::shared_dir()
            .map(Self::at)
            .ok_or_else(|| Error::NotFound("The shared folder".into()))
    }
    /// A given folder (`<dir>/apps/<name>.json`). Tests use this.
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }
    /// Where the app is, found by the program.
    pub fn find(&self, name: &str) -> Result<Option<Registration>> {
        registry::read(&self.dir, name)
    }
    pub async fn is_running(&self, r: &Registration) -> bool {
        let (Some(_), Some(port), Some(started_at)) = (r.pid, r.port, r.started_at.as_deref())
        else {
            return false;
        };
        client::health(port)
            .await
            .is_some_and(|h| h.name == r.name && h.started_at == started_at)
    }
    /// Starts `<exe> --background` when the app is not running and waits for its registration.
    pub async fn ensure_running(
        &self,
        name: &str,
        exe_override: Option<&Path>,
        wait: Duration,
    ) -> Result<Registration> {
        self.ensure_running_with(name, exe_override, wait, spawn_background)
            .await
    }
    /// `ensure_running` with the way of starting the program passed in, for tests.
    async fn ensure_running_with(
        &self,
        name: &str,
        exe_override: Option<&Path>,
        wait: Duration,
        spawn: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<Registration> {
        let known = self.find(name)?;
        if let Some(r) = &known
            && self.is_running(r).await
        {
            return Ok(r.clone());
        }
        let exe = exe_override
            .map(Path::to_path_buf)
            .or_else(|| known.map(|r| r.exe))
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| Error::NotFound(name.into()))?;
        spawn(&exe).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(name.into()),
            _ => Error::Protocol(format!("Could not start {name}: {e}")),
        })?;
        let deadline = Instant::now() + wait;
        loop {
            // A read that fails while the app is writing is tried again.
            if let Ok(Some(r)) = self.find(name)
                && tokio::time::timeout_at(deadline, self.is_running(&r))
                    .await
                    .unwrap_or(false)
            {
                return Ok(r);
            }
            if Instant::now() >= deadline {
                return Err(Error::StartTimeout(name.into()));
            }
            tokio::time::sleep_until(deadline.min(Instant::now() + Duration::from_millis(100)))
                .await;
        }
    }
    /// Serves `handler` on 127.0.0.1 and registers the app.
    pub async fn serve(
        &self,
        name: &str,
        title: &str,
        version: &str,
        handler: Arc<dyn ToolHost>,
    ) -> Result<ServerHandle> {
        registry::check_name(name)?;
        let exe = std::env::current_exe()
            .map_err(|e| Error::Protocol(format!("The program path is unknown: {e}")))?;
        let server = server::start(name, handler).await?;
        let registration = Registration {
            name: name.into(),
            title: title.into(),
            exe,
            version: version.into(),
            pid: Some(std::process::id()),
            port: Some(server.port),
            token: Some(server.token.clone()),
            started_at: Some(server.started_at.clone()),
        };
        registry::register(&self.dir, &registration)?;
        Ok(ServerHandle {
            registered: Some((self.dir.clone(), name.into())),
            server,
        })
    }
}

fn spawn_background(exe: &Path) -> std::io::Result<()> {
    let mut command = std::process::Command::new(exe);
    command
        .arg("--background")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }
    command.spawn().map(drop)
}

/// Private and unregistered: lets the Claude provider reach an app's tools.
pub async fn serve_tools(handler: Arc<dyn ToolHost>) -> Result<ServerHandle> {
    Ok(ServerHandle {
        registered: None,
        server: server::start("", handler).await?,
    })
}

tokio::task_local! {
    static CALLER: AgentName;
}

/// Which program made the call a `ToolHost` is answering, by the name it connected with. Known in
/// the task that runs `ToolHost::call`; work it hands to another task or thread is given the name.
pub fn caller() -> AgentName {
    CALLER.try_with(|name| *name).unwrap_or_default()
}

/// Serving ends with `stop` or when the handle is dropped. Only `stop` clears the registration.
pub struct ServerHandle {
    server: server::Running,
    registered: Option<(PathBuf, String)>,
}

impl ServerHandle {
    pub fn port(&self) -> u16 {
        self.server.port
    }
    pub fn token(&self) -> &str {
        &self.server.token
    }
    /// The JSON for Claude Code's `--mcp-config`, with this server named `server_name`.
    pub fn mcp_config_json(&self, server_name: &str) -> String {
        serde_json::json!({ "mcpServers": { server_name: {
            "type": "http",
            "url": format!("http://127.0.0.1:{}/mcp", self.port()),
            "headers": { "Authorization": format!("Bearer {}", self.token()) }
        } } })
        .to_string()
    }
    pub async fn stop(self) {
        if let Some((dir, name)) = &self.registered {
            // Nothing to report to: a registration left behind reads as not running.
            let _ = registry::clear(dir, name, &self.server.started_at);
        }
        self.server.stop().await;
    }
}

pub struct AppClient {
    service: client::Service,
}

impl AppClient {
    /// `agent` is the name of the program that calls, as the app's history shows it.
    pub async fn connect(r: &Registration, agent: &str) -> Result<Self> {
        let (Some(port), Some(token)) = (r.port, r.token.as_deref()) else {
            return Err(Error::Disconnected);
        };
        Ok(Self {
            service: client::connect(port, token, AgentName::new(agent)).await?,
        })
    }
    pub async fn tools(&self) -> Result<Vec<ToolDef>> {
        client::tools(&self.service).await
    }
    pub async fn call(&self, tool: &str, args: Value) -> Result<ToolResult> {
        client::call(&self.service, tool, args).await
    }
}
