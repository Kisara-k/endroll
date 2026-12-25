//! The HTTP server: MCP at `/mcp` behind a bearer token, and `/health`.
//!
//! The server is stateless: it issues no MCP session, so a client that was idle for hours has
//! nothing that could have expired and no call ever has to be sent twice.
//! Built and checked against rmcp 3.16.0 and Claude Code 2.1.330.
use std::borrow::Cow;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio_util::sync::{CancellationToken, DropGuard};

use super::{CALLER, Error, Result};
use crate::{AgentName, ToolHost};

/// Requests up to 4 MB; larger ones get 413.
pub(super) const MAX_REQUEST_BYTES: usize = 4 * 1024 * 1024;

/// The name the calling program gives itself, on every request.
pub(super) const AGENT_HEADER: &str = "x-agent-name";

pub(super) struct Running {
    pub port: u16,
    pub token: String,
    pub started_at: String,
    shutdown: CancellationToken,
    /// Ends the server when the handle is dropped.
    _guard: DropGuard,
    task: JoinHandle<()>,
}

impl Running {
    pub async fn stop(mut self) {
        self.shutdown.cancel();
        if tokio::time::timeout(Duration::from_secs(2), &mut self.task)
            .await
            .is_err()
        {
            self.task.abort();
        }
    }
}

fn new_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| Error::Protocol(format!("No random numbers from the system: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub(super) async fn start(name: &str, handler: Arc<dyn ToolHost>) -> Result<Running> {
    let failed = |e: std::io::Error| Error::Protocol(format!("Could not start the server: {e}"));
    let token = new_token()?;
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let started_at = format!("{}.{:09}", since.as_secs(), since.subsec_nanos());
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(failed)?;
    let port = listener.local_addr().map_err(failed)?.port();

    let shutdown = CancellationToken::new();
    let mut config = StreamableHttpServerConfig::default();
    config.legacy_session_mode = false;
    config.json_response = true;
    config.max_request_body_bytes = MAX_REQUEST_BYTES;
    config.cancellation_token = shutdown.clone();
    let tools = Tools(handler);
    let mcp = StreamableHttpService::new(
        move || Ok(tools.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let health = Json(json!({ "name": name, "started_at": started_at }));
    let router = Router::new()
        .route_service("/mcp", mcp)
        .layer(middleware::from_fn_with_state(
            Arc::<str>::from(format!("Bearer {token}")),
            authorize,
        ))
        .route("/health", get(move || std::future::ready(health.clone())));
    let ended = shutdown.clone().cancelled_owned();
    let task = tokio::spawn(async move {
        // An accept error is retried inside axum; this returns only on shutdown.
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(ended)
            .await;
    });
    Ok(Running {
        port,
        token,
        started_at,
        _guard: shutdown.clone().drop_guard(),
        shutdown,
        task,
    })
}

async fn authorize(State(expected): State<Arc<str>>, request: Request, next: Next) -> Response {
    let given = request
        .headers()
        .get(header::AUTHORIZATION)
        .map(|v| v.as_bytes())
        .unwrap_or_default();
    // Compares every byte, so the time taken does not tell how much of a guess was right.
    let wrong = given.len() != expected.len()
        || given
            .iter()
            .zip(expected.as_bytes())
            .fold(0, |d, (a, b)| d | (a ^ b))
            != 0;
    if wrong {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response();
    }
    next.run(request).await
}

#[derive(Clone)]
struct Tools(Arc<dyn ToolHost>);

impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        let tools = self
            .0
            .tools()
            .into_iter()
            .map(|t| {
                let schema = match t.schema {
                    Value::Object(schema) => schema,
                    _ => [("type".to_string(), json!("object"))]
                        .into_iter()
                        .collect(),
                };
                Tool::new_with_raw(t.name, Some(Cow::Owned(t.description)), Arc::new(schema))
            })
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let host = self.0.clone();
        let args = Value::Object(request.arguments.unwrap_or_default());
        let agent = context
            .extensions
            .get::<axum::http::request::Parts>()
            .and_then(|parts| parts.headers.get(AGENT_HEADER))
            .map(|name| AgentName::new(&String::from_utf8_lossy(name.as_bytes())))
            .unwrap_or_default();
        // Its own task: a client that goes away never stops a tool halfway.
        let call =
            tokio::spawn(CALLER.scope(agent, async move { host.call(&request.name, args).await }));
        let result = call
            .await
            .map_err(|_| ErrorData::internal_error("The tool stopped unexpectedly.", None))?;
        let mut content = vec![ContentBlock::text(result.content)];
        content.extend(
            result
                .images
                .into_iter()
                .map(|i| ContentBlock::image(i.data, i.mime_type)),
        );
        Ok(if result.is_error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        }
        .into())
    }
}
