//! Shared AI plumbing for the Agentic apps. Interfaces: `docs/INTERFACES.md`.
#[cfg(feature = "connect")]
pub mod connect;
#[cfg(feature = "history")]
pub mod history;
#[cfg(feature = "models")]
pub mod models;
pub mod paths;
pub mod tools;

pub use tools::{ToolDef, ToolHost, ToolResult};
