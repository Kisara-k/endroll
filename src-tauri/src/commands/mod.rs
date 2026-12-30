//! Tauri commands: one thin function per engine method, one file per area. The `api.ts` files
//! mirror these and their types; change both together.

pub mod archive;
pub mod countdowns;
pub mod focus;
pub mod footage;
pub mod history;
pub mod link;
pub mod models;
pub mod recorder;
pub mod reports;
pub mod requests;
pub mod settings;
pub mod sort;
pub mod time;
