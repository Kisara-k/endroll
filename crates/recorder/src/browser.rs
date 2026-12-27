//! The pipe of the browser extensions' helper: one thread waits for connections, each connection
//! has a reader or a writer thread. Tabs go to the tracker, choices to the focus thread, and the
//! policy of `Shared::site_policy` to every browser when it changes.

use std::sync::Arc;

use crate::shared::Shared;

/// The accepting thread. It ends with the process.
pub fn run(_shared: Arc<Shared>) {}

/// Another policy was set: send it to every connected browser. Does not wait for them.
pub fn push_policy(_shared: &Shared) {}
