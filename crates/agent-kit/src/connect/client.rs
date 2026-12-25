//! The MCP client and the health check.
use std::time::Duration;

use connect_reqwest as reqwest;
use connect_reqwest::header::{HeaderName, HeaderValue};
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ContentBlock};
use rmcp::service::{ClientInitializeError, RoleClient, RunningService, ServiceError};
use rmcp::transport::common::client_side_sse::FixedInterval;
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransportConfig, StreamableHttpError,
};
use rmcp::transport::{DynamicTransportError, StreamableHttpClientTransport};
use serde::Deserialize;
use serde_json::Value;

use super::server::{AGENT_HEADER, MAX_REQUEST_BYTES};
use super::{Error, Result};
use crate::{AgentName, Image, ToolDef, ToolResult};

pub(super) type Service = RunningService<RoleClient, ()>;

/// Loopback only: no proxy, and no redirect that could carry the token elsewhere.
pub(super) fn http() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| Error::Protocol(format!("Could not set up the connection: {e}")))
}

#[derive(Deserialize)]
pub(super) struct Health {
    pub name: String,
    pub started_at: String,
}

pub(super) async fn health(port: u16) -> Option<Health> {
    let response = http()
        .ok()?
        .get(format!("http://127.0.0.1:{port}/health"))
        .timeout(Duration::from_secs(1))
        .send()
        .await
        .ok()?;
    serde_json::from_slice(&response.bytes().await.ok()?).ok()
}

pub(super) async fn connect(port: u16, token: &str, agent: AgentName) -> Result<Service> {
    let mut config =
        StreamableHttpClientTransportConfig::with_uri(format!("http://127.0.0.1:{port}/mcp"))
            .auth_header(token);
    if !agent.as_str().is_empty() {
        let name = HeaderValue::from_bytes(agent.as_str().as_bytes())
            .map_err(|_| Error::Protocol("The agent's name cannot be sent.".into()))?;
        config
            .custom_headers
            .insert(HeaderName::from_static(AGENT_HEADER), name);
    }
    // Never reconnect a broken response stream: the caller is told it was lost.
    let mut retry = FixedInterval::default();
    retry.max_times = Some(0);
    config.retry_config = std::sync::Arc::new(retry);
    // Long polls must not hold up other calls.
    config.max_concurrent_requests = 64;
    let transport = StreamableHttpClientTransport::with_client(http()?, config);
    match tokio::time::timeout(Duration::from_secs(10), ().serve(transport)).await {
        Ok(Ok(service)) => Ok(service),
        Ok(Err(ClientInitializeError::TransportError { error, .. })) => {
            Err(transport_error(&error))
        }
        Ok(Err(ClientInitializeError::ConnectionClosed(_))) | Err(_) => Err(Error::Disconnected),
        Ok(Err(e)) => Err(Error::Protocol(e.to_string())),
    }
}

fn transport_error(error: &DynamicTransportError) -> Error {
    match error
        .error
        .downcast_ref::<StreamableHttpError<reqwest::Error>>()
    {
        Some(StreamableHttpError::AuthRequired(_)) => Error::Unauthorized,
        Some(e @ StreamableHttpError::ResponseBodyTooLarge { .. }) => {
            Error::Protocol(e.to_string())
        }
        _ => Error::Disconnected,
    }
}

fn service_error(error: ServiceError) -> Error {
    match error {
        ServiceError::TransportSend(e) => transport_error(&e),
        ServiceError::TransportClosed
        | ServiceError::Cancelled { .. }
        | ServiceError::Timeout { .. } => Error::Disconnected,
        ServiceError::McpError(e) => Error::Protocol(e.message.into_owned()),
        e => Error::Protocol(e.to_string()),
    }
}

pub(super) async fn tools(service: &Service) -> Result<Vec<ToolDef>> {
    let tools = service.list_all_tools().await.map_err(service_error)?;
    Ok(tools
        .into_iter()
        .map(|t| ToolDef {
            name: t.name.into_owned(),
            description: t.description.map(|d| d.into_owned()).unwrap_or_default(),
            schema: Value::Object((*t.input_schema).clone()),
        })
        .collect())
}

pub(super) async fn call(service: &Service, tool: &str, args: Value) -> Result<ToolResult> {
    let mut params = CallToolRequestParams::new(tool.to_string());
    match args {
        Value::Null => {}
        Value::Object(args) => {
            // Checked here, with room for the envelope, to give a clear message.
            let size = serde_json::to_vec(&args).map_or(0, |v| v.len());
            if size + tool.len() + 1024 > MAX_REQUEST_BYTES {
                return Err(Error::Protocol("The request is larger than 4 MB.".into()));
            }
            params = params.with_arguments(args);
        }
        _ => {
            return Err(Error::Protocol("Tool arguments must be an object.".into()));
        }
    }
    let result = service.call_tool(params).await.map_err(service_error)?;
    Ok(ToolResult {
        content: result
            .content
            .iter()
            .filter_map(ContentBlock::as_text)
            .map(|t| t.text.as_str())
            .collect(),
        is_error: result.is_error.unwrap_or(false),
        images: result
            .content
            .iter()
            .filter_map(ContentBlock::as_image)
            .map(|i| Image {
                mime_type: i.mime_type.clone(),
                data: i.data.clone(),
            })
            .collect(),
    })
}
