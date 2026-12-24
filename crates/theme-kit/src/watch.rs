//! Change notification (DESIGN D11): when a watched file changes, tell the app about each store whose
//! version is now different. An edit that changes nothing the app shows (a comment) sends nothing.

use crate::store::{Error, Store};
use crate::system;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _, event::RemoveKind};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

const DEBOUNCE: Duration = Duration::from_millis(150);
/// Wait between attempts to watch folders that could not be watched.
const RETRY: Duration = Duration::from_secs(1);
/// How often to look for a folder that was moved away, which Windows does not report.
const CHECK_FOLDERS: Duration = Duration::from_secs(30);

enum Message {
    Changed(notify::Result<notify::Event>),
    Stop,
}

/// Watches until it is dropped. A callback already running at that moment still finishes.
#[must_use = "watching stops when this is dropped"]
pub struct Watcher {
    stopped: Arc<AtomicBool>,
    messages: Sender<Message>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // Not joined: the callback may be waiting for the thread that drops this.
        self.stopped.store(true, Ordering::Release);
        _ = self.messages.send(Message::Stop);
    }
}

/// Watch the stores' folders on a background thread. `on_change` gets the index in `stores` and the
/// new version, on that thread. A synced preset's settings are first copied into the app's own file.
pub fn start(stores: Vec<Arc<Store>>, on_change: impl Fn(usize, &str) + Send + 'static) -> Result<Watcher, Error> {
    let (messages, inbox) = channel();
    // Watch before reading, so that no change falls between the two.
    let system_watcher = watch_folders(&stores, &messages)?;
    let last = stores.iter().map(|store| version(store)).collect();
    let stopped = Arc::new(AtomicBool::new(false));
    let worker = Worker { stores, last, stopped: stopped.clone(), messages: messages.clone(), inbox, on_change };
    thread::Builder::new().name("theme-kit-watch".into()).spawn(move || worker.run(system_watcher))?;
    Ok(Watcher { stopped, messages })
}

fn version(store: &Store) -> String {
    store.render(system::transparency_enabled()).1
}

fn watch_folders(stores: &[Arc<Store>], messages: &Sender<Message>) -> Result<RecommendedWatcher, Error> {
    let messages = messages.clone();
    let failed = |e: notify::Error| Error::Io(io::Error::other(e));
    let mut watcher =
        notify::recommended_watcher(move |event| _ = messages.send(Message::Changed(event))).map_err(failed)?;
    for store in stores {
        store.ensure_dirs()?;
    }
    for folder in folders(stores) {
        watcher.watch(&folder, RecursiveMode::NonRecursive).map_err(failed)?;
    }
    Ok(watcher)
}

/// Every folder once, however many stores share it.
fn folders(stores: &[Arc<Store>]) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = stores.iter().flat_map(|s| s.watch_paths()).collect();
    all.sort();
    all.dedup();
    all
}

struct Worker<F> {
    stores: Vec<Arc<Store>>,
    last: Vec<String>,
    stopped: Arc<AtomicBool>,
    messages: Sender<Message>,
    inbox: Receiver<Message>,
    on_change: F,
}

impl<F: Fn(usize, &str)> Worker<F> {
    fn run(mut self, watcher: RecommendedWatcher) {
        let folders = folders(&self.stores);
        let mut watcher = Some(watcher);
        self.check(&(0..self.stores.len()).collect::<Vec<_>>());
        while !self.stopped.load(Ordering::Acquire) {
            let Some(events) = self.next_events(if watcher.is_some() { CHECK_FOLDERS } else { RETRY }) else {
                return;
            };
            let lost = events.iter().any(|e| is_loss(e, &folders)) || !folders.iter().all(|f| f.is_dir());
            if watcher.is_none() || lost {
                drop(watcher.take()); // releases the old folders, which may be waiting to be deleted
                watcher = watch_folders(&self.stores, &self.messages).ok();
                if watcher.is_some() {
                    self.check(&(0..self.stores.len()).collect::<Vec<_>>());
                }
            } else if !events.is_empty() {
                self.check(&self.touched(&events));
            }
        }
    }

    /// The events of the next change and of the moment after it; none after `idle`. None to stop.
    fn next_events(&self, idle: Duration) -> Option<Vec<notify::Result<notify::Event>>> {
        let mut events = Vec::new();
        let mut until = Instant::now() + idle;
        loop {
            match self.inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Message::Changed(event)) => {
                    if events.is_empty() {
                        until = Instant::now() + DEBOUNCE;
                    }
                    events.push(event);
                }
                Err(RecvTimeoutError::Timeout) => return Some(events),
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    /// The stores with a changed `.toml` file in one of their folders (an app may keep a database there); all of them when that is not clear.
    fn touched(&self, events: &[notify::Result<notify::Event>]) -> Vec<usize> {
        let paths = events.iter().flatten().flat_map(|e| &e.paths);
        let paths: Vec<_> =
            paths.filter(|p| p.extension().is_some_and(|e| e == "toml")).filter_map(|p| p.parent()).collect();
        let all = 0..self.stores.len();
        if events.iter().any(|e| !e.as_ref().is_ok_and(|e| !e.need_rescan() && !e.paths.is_empty())) {
            return all.collect();
        }
        all.filter(|&i| self.stores[i].watch_paths().iter().any(|f| paths.contains(&f.as_path()))).collect()
    }

    fn check(&mut self, stores: &[usize]) {
        for &i in stores {
            let store = &self.stores[i];
            // A file that cannot be patched must not stop notifications; the page shows its warning.
            _ = store.absorb();
            let version = version(store);
            if version != self.last[i] && !self.stopped.load(Ordering::Acquire) {
                (self.on_change)(i, &version);
                self.last[i] = version;
            }
        }
    }
}

/// The watch on a folder ended: the folder was deleted, or the system reported an error.
fn is_loss(event: &notify::Result<notify::Event>, folders: &[PathBuf]) -> bool {
    match event {
        Err(_) => true,
        Ok(e) => e.kind == EventKind::Remove(RemoveKind::Folder) && e.paths.iter().any(|p| folders.contains(p)),
    }
}
