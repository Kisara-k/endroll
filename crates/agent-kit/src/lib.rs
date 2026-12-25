//! Shared AI plumbing for the Agentic apps. Interfaces: `docs/INTERFACES.md`.
mod agent;
#[cfg(feature = "connect")]
pub mod connect;
#[cfg(feature = "history")]
pub mod history;
#[cfg(feature = "models")]
pub mod models;
pub mod paths;
pub mod tools;

pub use agent::AgentName;
pub use tools::{Image, ToolDef, ToolHost, ToolResult};
