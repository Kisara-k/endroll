//! Appearance settings and presets, contrast-checked resolver and stylesheet rendering.
//!
//! The Rust port of `python/theme_kit`, which is the specification; `vectors/*.json` hold both to
//! the same output. An app opens its [`Store`] from its `theme-kit.json`, passes the settings page's
//! requests to [`service::handle`] and tells its pages about changes from [`watch::start`].

pub mod app;
pub mod color;
mod document;
pub mod model;
pub mod render;
pub mod resolve;
pub mod service;
pub mod store;
pub mod system;
pub mod watch;

#[cfg(test)]
mod tests;

pub use store::{Error, State, Store};
