//! The connection for agents. `src/api.ts` mirrors these.

use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::engine::{Engine, Result};
use crate::link::Link;

#[derive(Serialize)]
pub struct AgentStatus {
    allowed: bool,
    /// Why agents cannot reach Endroll although they are allowed to.
    failure: Option<String>,
}

#[tauri::command]
pub async fn agent_status(
    engine: State<'_, Engine>,
    link: State<'_, Arc<Link>>,
) -> Result<AgentStatus> {
    link.sync().await;
    Ok(AgentStatus {
        allowed: engine.agent_access()?,
        failure: link.failure(),
    })
}

/// Only the window can change this: no other caller reaches the commands.
#[tauri::command]
pub async fn agent_access_set(
    engine: State<'_, Engine>,
    link: State<'_, Arc<Link>>,
    allowed: bool,
) -> Result<()> {
    engine.set_agent_access(allowed)?;
    link.sync().await;
    Ok(())
}
