//! The application below its callers: the settings, the two stores and the pipe to the recorder,
//! with every operation as a plain method. The window's commands, the Assistant's tools and the
//! connection for agents all call these. Knows nothing of Tauri; events leave through
//! [`EventSink`]. No lock is held across an await.

mod activity;
mod archive;
mod browsers;
mod countdowns;
mod focus;
pub mod footage;
mod goals;
mod guard;
mod history;
mod lists;
mod recorder;
mod reports;
mod settings;
#[cfg(test)]
pub(crate) mod testutil;
mod time;
mod todos;

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use end_core::ipc::{Request, Response};
use end_core::{Archive, Settings};
use end_time::TimeDb;
use serde::Serialize;
use serde_json::Value;

use crate::ai::model::{Model, default_model};
use crate::requests::Queue;
use activity::Activity;
pub use archive::ArchiveInfo;
pub use browsers::BrowserSetup;
pub use countdowns::{Preview, PreviewVisual, Theme};
pub use focus::{LastSettings, PlannedSession};
pub use guard::{DELETE_LIMIT, Guard, Target, Verdict, mentions};
pub use history::{ChangeView, HistoryPage, Side, UndoResult};
pub use lists::AppCandidate;
pub use reports::{Period, ProjectTime, UnsortedGroup, unsorted_groups};
pub(crate) use settings::owner_only;
pub use time::{Caller, SpanView};

/// A readable sentence on failure.
pub type Result<T> = std::result::Result<T, String>;

/// Where events go. `emit` must not call back into the engine.
pub trait EventSink: Send + Sync {
    fn emit(&self, name: &str, payload: Value);
}

/// The control pipe to the recorder; tests stand in for it.
pub type Pipe = Arc<dyn Fn(Request) -> io::Result<Response> + Send + Sync>;

/// What a `data-changed` event says has changed.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Data {
    Entries,
    Projects,
    Tags,
    Rules,
    Assignments,
    Screenshots,
    Countdowns,
    Recorder,
    Sessions,
    Schedules,
    BlockLists,
    Todos,
    TimeGoals,
}

pub const DATA_CHANGED: &str = "data-changed";

/// A handle; clones share one state.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    /// The application home: `settings.json`, `time.db` and the viewer's own file.
    home: PathBuf,
    events: Arc<dyn EventSink>,
    pipe: Pipe,
    /// The seam to models; opening it registers Endroll's tasks.
    model: Arc<dyn Model>,
    /// None until the file has been read without error.
    settings: Mutex<Option<Settings>>,
    archive: Mutex<Option<(PathBuf, Archive)>>,
    time: Mutex<Option<TimeDb>>,
    activity: Activity,
    requests: Queue,
}

/// A lock that a panic elsewhere does not poison: every guarded value stays usable.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn new(home: PathBuf, events: Arc<dyn EventSink>, pipe: Pipe) -> Engine {
        Engine::with_model(home, events, pipe, default_model())
    }

    pub fn with_model(
        home: PathBuf,
        events: Arc<dyn EventSink>,
        pipe: Pipe,
        model: Arc<dyn Model>,
    ) -> Engine {
        Engine {
            inner: Arc::new(Inner {
                home,
                events,
                pipe,
                model,
                settings: Mutex::default(),
                archive: Mutex::default(),
                time: Mutex::default(),
                activity: Activity::default(),
                requests: Queue::default(),
            }),
        }
    }

    pub fn model(&self) -> Arc<dyn Model> {
        self.inner.model.clone()
    }

    /// The queue of requests to the Assistant; `requests` runs it.
    pub(crate) fn queue(&self) -> &Queue {
        &self.inner.requests
    }

    pub(crate) fn home(&self) -> &std::path::Path {
        &self.inner.home
    }

    pub(crate) fn emit(&self, name: &str, payload: impl Serialize) {
        if let Ok(value) = serde_json::to_value(payload) {
            self.inner.events.emit(name, value);
        }
    }

    fn data_changed(&self, what: &[Data]) {
        self.emit(DATA_CHANGED, serde_json::json!({ "what": what }));
    }
}
