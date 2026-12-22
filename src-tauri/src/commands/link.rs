//! The connection for Franziska. `src/api.ts` mirrors these.

use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::engine::{Engine, Result};
use crate::link::Link;

#[derive(Serialize)]
pub struct FranziskaStatus {
    allowed: bool,
    /// Why she cannot reach Endroll although she is allowed to.
    failure: Option<String>,
}

#[tauri::command]
pub async fn franziska_status(
    engine: State<'_, Engine>,
    link: State<'_, Arc<Link>>,
) -> Result<FranziskaStatus> {
    link.sync().await;
    Ok(FranziskaStatus {
        allowed: engine.franziska_access()?,
        failure: link.failure(),
    })
}

/// Only the window can change this: no other caller reaches the commands.
#[tauri::command]
pub async fn franziska_access_set(
    engine: State<'_, Engine>,
    link: State<'_, Arc<Link>>,
    allowed: bool,
) -> Result<()> {
    engine.set_franziska_access(allowed)?;
    link.sync().await;
    Ok(())
}
