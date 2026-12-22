//! An engine on a temporary home that records its events and never reaches a real recorder.

use std::io;
use std::sync::{Arc, Mutex};

use end_core::Settings;
use serde_json::Value;

use super::{Engine, EventSink, Pipe};

#[derive(Default)]
pub struct Events(Mutex<Vec<(String, Value)>>);

impl Events {
    pub fn take(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

impl EventSink for Events {
    fn emit(&self, name: &str, payload: Value) {
        self.0.lock().unwrap().push((name.to_string(), payload));
    }
}

pub struct TestEngine {
    pub dir: tempfile::TempDir,
    pub engine: Engine,
    pub events: Arc<Events>,
}

fn no_recorder() -> Pipe {
    Arc::new(|_| Err(io::Error::from(io::ErrorKind::NotFound)))
}

/// The settings file names an archive inside the temporary folder.
pub fn engine() -> TestEngine {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        archive_dir: dir.path().join("archive").to_string_lossy().into_owned(),
        ..Settings::default()
    };
    settings.save_to(&dir.path().join("settings.json")).unwrap();
    let events = Arc::new(Events::default());
    let engine = Engine::new(dir.path().to_path_buf(), events.clone(), no_recorder());
    TestEngine {
        dir,
        engine,
        events,
    }
}
