//! The tool registry as a Model Context Protocol server over standard input and output.
//!
//! Built on the official Rust SDK, `rmcp` 3.13. The registry is dynamic data, so `ServerHandler`
//! is implemented by hand (`list_tools`, `call_tool`) instead of through the SDK's macros; each
//! tool stays defined once, in `tools.rs`. Standard output carries protocol messages only.

use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations, object,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;

use crate::tools::{self, Ctx};

const INSTRUCTIONS: &str = "Endroll is the user's local record of time: activity the recorder observed (which application was in front, for how long), time entries and timers, tags on entries, projects, rules that assign activity to projects, countdown timers, focus sessions (`focus`, `focus_start`, `focus_control`), planned sessions, block lists, to-dos, time goals and the `day_review`. Start with `status`. Log your own finished work with `entry_add` and owner \"self\"; touch the user's timer (`timer_start`, `timer_stop`, `entry_continue`) and the user's entries only when the user asks. Entries take `tags` (see `tags_list`), and `entries_list` and `report` can be narrowed with `tag`. Countdowns (`countdown_list`, `countdown_add`, `countdown_control`, `countdown_remove`) belong to the Endroll recorder and fail with a plain message when it is not running; create or change them only when the user asks, and leave a pending `away` question in `status` to the user. Start or change a focus session, a plan, a list or a limit only when the user asks. Times are accepted as RFC 3339, local time (2026-12-10T09:30), dates, or keywords like today; results give every time as *_ts (Unix milliseconds) and as local RFC 3339. Window titles are included only if the user shares them; screenshots are never available here.";

/// The server: stateless, apart from the agent name it was started with.
struct Server {
    /// `--agent` or `ENDROLL_AGENT`.
    agent: Option<String>,
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "endroll-cli",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = tools::registry()
            .iter()
            .map(|t| {
                Tool::new(t.name, t.description, Arc::new(object((t.schema)())))
                    .with_annotations(ToolAnnotations::new().read_only(t.read_only))
            })
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        // Paths, settings and the clock are taken anew for every call.
        let client = context.client_info().map(|info| info.name);
        let ctx = Ctx::from_env(self.agent.clone(), client);
        let args = Value::Object(request.arguments.unwrap_or_default());
        // A failed tool is a tool result the model can read, not a protocol error.
        let result = match tools::call(&ctx, &request.name, &args) {
            Ok(value) => CallToolResult::structured(value),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e.to_string())]),
        };
        Ok(result.into())
    }
}

/// Serve until the client closes standard input.
pub fn serve(agent: Option<String>) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("the runtime could not be started: {e}"))?;
    runtime.block_on(async {
        let service = Server { agent }
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|e| format!("the MCP session could not be opened: {e}"))?;
        service
            .waiting()
            .await
            .map_err(|e| format!("the MCP session ended badly: {e}"))?;
        Ok(())
    })
}
