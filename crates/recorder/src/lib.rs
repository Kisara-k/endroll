//! Endroll recorder. The binary is a thin wrapper around [`app::run`]; the library
//! form exists so examples and tests can use the parts.

pub mod app;
pub mod browser;
pub mod capture;
pub mod countdown;
pub mod encode;
pub mod focus;
pub mod input;
pub mod ipc_server;
pub mod keys;
pub mod ledger;
pub mod log;
pub mod pipeline;
pub mod presence;
pub mod prompt;
pub mod shared;
pub mod sizing;
pub mod timer;
pub mod touchpad;
pub mod tracker;
pub mod tracking;
pub mod tray;
pub mod video;
pub mod watcher;
pub mod win;
pub mod window_capture;
pub mod windows;
