//! Countdown timers: control requests to the recorder (which owns the timers), the answer to the
//! time-away prompt, and the tray indicator preview.

use std::collections::BTreeMap;
use std::io;
use std::sync::OnceLock;

use end_core::ipc::{self, CountdownAction, CountdownView, Request, Response, Status};
use end_core::storage::write_atomic;
use end_countdown::indicator::{self, Fonts, IndicatorInput, Visual};
use end_countdown::settings::IndicatorStyle;
use end_time::history::{ChangeRow, Filter, Origin};
use end_time::{Error, TimeDb};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::history::{Noted, current_acting, history_error};
use super::{Data, Engine, Result};

const NOT_RUNNING: &str = "The recorder is not running. Start it to use countdowns.";
const OLD_RECORDER: &str =
    "The running recorder is too old for countdowns. Exit it and start it again.";
/// In the application home: the ids under which removed countdowns were brought back.
const ID_FILE: &str = "countdown-ids.json";

/// The id the history has for a countdown, and the one the recorder gave it when an undo brought
/// it back. The recorder never reuses an id, and the journal's targets cannot be renamed.
type Ids = BTreeMap<u64, u64>;

/// The countdown of `list` that the history's `id` means.
fn current_id(ids: &Ids, list: &[CountdownView], mut id: u64) -> u64 {
    while !list.iter().any(|c| c.id == id) {
        match ids.get(&id) {
            // A newer id is always higher, so a damaged file cannot make this go round.
            Some(&next) if next > id => id = next,
            _ => break,
        }
    }
    id
}

fn target_id(id: &str) -> Result<u64> {
    id.parse()
        .map_err(|_| format!("There is no countdown \"{id}\"."))
}

fn newest_changes(db: &TimeDb, limit: usize) -> end_time::Result<Vec<ChangeRow>> {
    db.journal()?
        .list(Filter {
            limit: Some(limit),
            ..Filter::default()
        })
        .map_err(history_error)
}

/// The recorder's answer as a status, or a sentence for the interface.
fn reply(result: io::Result<Response>) -> Result<Status> {
    match result {
        Ok(Response::Ok { status }) => Ok(status),
        Ok(Response::Error { message }) if message == "unknown request" => Err(OLD_RECORDER.into()),
        Ok(Response::Error { message }) => Err(message),
        Ok(_) => Err("The recorder gave an unexpected answer.".into()),
        Err(e) if ipc::is_not_running(&e) => Err(NOT_RUNNING.into()),
        Err(e) => Err(format!("The recorder did not answer: {e}")),
    }
}

/// State of the indicator to draw. Mirrors [`Visual`], which is not serializable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewVisual {
    Idle,
    Running,
    Paused,
    Finished,
}

impl From<PreviewVisual> for Visual {
    fn from(v: PreviewVisual) -> Self {
        match v {
            PreviewVisual::Idle => Visual::Idle,
            PreviewVisual::Running => Visual::Running,
            PreviewVisual::Paused => Visual::Paused,
            PreviewVisual::Finished => Visual::Finished,
        }
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Preview {
    pub size: u32,
    /// Straight-alpha RGBA, `size` x `size` pixels, row by row.
    pub rgba: Vec<u8>,
}

#[derive(Serialize)]
pub struct Theme {
    pub name: &'static str,
    pub style: IndicatorStyle,
}

/// Length of the sample countdown the preview draws, so that times and percentages are real.
const SAMPLE_MS: u64 = 25 * 60_000;
/// Most images one request may ask for.
const MAX_SIZES: usize = 8;

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(end_countdown::fonts::load)
}

/// The indicator input for a sample countdown with `fraction` of its time left.
fn sample_input(visual: PreviewVisual, fraction: f64) -> IndicatorInput {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let remaining_ms = match visual {
        PreviewVisual::Idle => SAMPLE_MS as i64,
        PreviewVisual::Finished => 0,
        _ => (SAMPLE_MS as f64 * fraction).round() as i64,
    };
    IndicatorInput {
        visual: visual.into(),
        remaining_ms,
        total_ms: SAMPLE_MS,
        blink_on: true,
    }
}

impl Engine {
    /// Add, change, remove or control a countdown. The status carries the new list. Adding,
    /// changing and removing are recorded in the history.
    pub fn countdown_action(&self, action: CountdownAction) -> Result<Status> {
        let named = match &action {
            CountdownAction::Update { id, .. } | CountdownAction::Remove { id } => Some(*id),
            CountdownAction::Add { .. } => None,
            CountdownAction::Command { .. } | CountdownAction::Show { .. } => {
                let status = self.send_countdown(&action)?;
                self.data_changed(&[Data::Countdowns]);
                return Ok(status);
            }
        };
        let before = match named {
            Some(id) => self.countdown_list()?.into_iter().find(|c| c.id == id),
            None => None,
        };
        let mut status = None;
        self.time(|db| {
            db.countdown_change(&action, before.as_ref(), |action| {
                let sent = self.send_countdown(action).map_err(Error::Invalid)?;
                let list = sent.countdowns.clone();
                status = Some(sent);
                Ok(list)
            })
        })?;
        self.data_changed(&[Data::Countdowns]);
        status.ok_or_else(|| "The recorder did not answer.".to_string())
    }

    /// Hand one change to the recorder without recording it.
    fn send_countdown(&self, action: &CountdownAction) -> Result<Status> {
        reply((self.inner.pipe)(Request::Countdown {
            action: action.clone(),
        }))
    }

    fn countdown_list(&self) -> Result<Vec<CountdownView>> {
        Ok(reply((self.inner.pipe)(Request::Status))?.countdowns)
    }

    fn countdown_ids(&self) -> Ids {
        std::fs::read(self.inner.home.join(ID_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// The history's side of undo for `countdown/<id>`: what the recorder holds of it now.
    pub(super) fn countdown_content(&self, id: &str) -> Result<Option<String>> {
        let list = self.countdown_list()?;
        let id = current_id(&self.countdown_ids(), &list, target_id(id)?);
        list.iter()
            .find(|c| c.id == id)
            .map(TimeDb::countdown_content)
            .transpose()
            .map_err(|e| e.to_string())
    }

    /// Put a recorded definition back through the pipe, without recording. A countdown that was
    /// removed comes back idle under a new id, which is remembered for its history.
    pub(super) fn put_countdown(&self, id: &str, content: Option<&str>) -> Result<()> {
        let wanted = target_id(id)?;
        let list = self.countdown_list()?;
        let mut ids = self.countdown_ids();
        let now = current_id(&ids, &list, wanted);
        let there = list.iter().any(|c| c.id == now);
        let Some(content) = content else {
            if there {
                self.send_countdown(&CountdownAction::Remove { id: now })?;
            }
            return Ok(());
        };
        let value: Value = serde_json::from_str(content)
            .map_err(|e| format!("The recorded countdown could not be read: {e}"))?;
        let (Some(name), Some(duration_ms)) =
            (value["name"].as_str(), value["duration_ms"].as_u64())
        else {
            return Err("The recorded countdown could not be read.".to_string());
        };
        let repeat = value["repeat"] == true;
        let overtime = value["overtime"] == true;
        let update = |id| CountdownAction::Update {
            id,
            name: name.to_string(),
            duration_ms,
            repeat,
            overtime,
        };
        if there {
            self.send_countdown(&update(now))?;
            return Ok(());
        }
        let added = self.send_countdown(&CountdownAction::Add {
            name: name.to_string(),
            duration_ms,
            start: false,
        })?;
        let new = added
            .countdowns
            .iter()
            .map(|c| c.id)
            .max()
            .ok_or("The recorder did not report the new countdown.")?;
        // Adding takes neither of the two options.
        if repeat || overtime {
            self.send_countdown(&update(new))?;
        }
        ids.insert(now, new);
        let saved = serde_json::to_vec(&ids)
            .map_err(io::Error::from)
            .and_then(|bytes| write_atomic(&self.inner.home.join(ID_FILE), &bytes));
        if let Err(e) = saved {
            self.send_countdown(&CountdownAction::Remove { id: new })?;
            return Err(format!("The countdown could not be brought back: {e}"));
        }
        Ok(())
    }

    /// Answer the pending time away: keep it, or discard it (`discard`).
    pub fn resolve_away(&self, from_ts: i64, discard: bool) -> Result<Status> {
        let last = self.time(|db| Ok(newest_changes(db, 1)?.first().map_or(0, |r| r.id.0)))?;
        let status = reply((self.inner.pipe)(Request::ResolveAway { from_ts, discard }))?;
        self.data_changed(&[Data::Entries]);
        if discard && current_acting().is_none() {
            // The recorder wrote it, so what it changed is read from the history.
            let rows = self.time(|db| newest_changes(db, 16)).unwrap_or_default();
            let new = |r: &&ChangeRow| r.id.0 > last && r.origin == Origin::User;
            let request = rows.iter().find(new).and_then(|r| r.request);
            let ids: Vec<_> = rows
                .iter()
                .filter(new)
                .filter(|r| r.request == request)
                .map(|r| r.id)
                .collect();
            self.history_noted((!ids.is_empty()).then(|| Noted {
                ids,
                notice: Some("Discarded the time away".to_string()),
            }));
        }
        Ok(status)
    }

    /// Draw the indicator for the settings preview. `fraction` is the share of time left (0 to 1).
    pub fn indicator_preview(
        &self,
        style: &IndicatorStyle,
        visual: PreviewVisual,
        fraction: f64,
        sizes: &[u32],
    ) -> Vec<Preview> {
        let mut style = style.clone();
        style.validate();
        let input = sample_input(visual, fraction);
        sizes
            .iter()
            .take(MAX_SIZES)
            .map(|&size| {
                let size = size.clamp(8, 512);
                Preview {
                    size,
                    rgba: indicator::render(&style, &input, size, fonts()),
                }
            })
            .collect()
    }

    /// The built-in indicator themes.
    pub fn indicator_themes(&self) -> Vec<Theme> {
        IndicatorStyle::themes()
            .into_iter()
            .map(|(name, style)| Theme { name, style })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::{Events, engine};
    use crate::engine::{Engine, Pipe};
    use end_core::ipc::CountdownPhase;
    use end_time::{Actor, NewTimer, OwnerFilter, USER};
    use std::sync::{Arc, Mutex};

    /// A recorder stand-in that keeps countdowns as the real one does: ids are never reused,
    /// and a new one is idle without options. `running` off answers as a missing recorder.
    #[derive(Default)]
    struct Recorder {
        list: Vec<CountdownView>,
        last_id: u64,
        stopped: bool,
    }

    impl Recorder {
        fn handle(&mut self, request: Request) -> io::Result<Response> {
            if self.stopped {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            if let Request::Countdown { action } = request {
                match action {
                    CountdownAction::Add {
                        name, duration_ms, ..
                    } => {
                        self.last_id += 1;
                        self.list.push(CountdownView {
                            id: self.last_id,
                            name,
                            duration_ms,
                            repeat: false,
                            overtime: false,
                            phase: CountdownPhase::Idle,
                            remaining_ms: duration_ms as i64,
                            ends_ts: None,
                            shown: false,
                        });
                    }
                    CountdownAction::Update {
                        id,
                        name,
                        duration_ms,
                        repeat,
                        overtime,
                    } => {
                        let c = self.list.iter_mut().find(|c| c.id == id).unwrap();
                        (c.name, c.duration_ms) = (name, duration_ms);
                        (c.repeat, c.overtime) = (repeat, overtime);
                    }
                    CountdownAction::Remove { id } => self.list.retain(|c| c.id != id),
                    CountdownAction::Command { .. } | CountdownAction::Show { .. } => {}
                }
            }
            let mut status = status();
            status.countdowns = self.list.clone();
            Ok(Response::Ok { status })
        }
    }

    struct Fake {
        _dir: tempfile::TempDir,
        engine: Engine,
        recorder: Arc<Mutex<Recorder>>,
    }

    impl Fake {
        fn new() -> Fake {
            let dir = tempfile::tempdir().unwrap();
            let recorder = Arc::new(Mutex::new(Recorder::default()));
            let pipe: Pipe = Arc::new({
                let recorder = recorder.clone();
                move |request| recorder.lock().unwrap().handle(request)
            });
            let engine = Engine::new(dir.path().to_path_buf(), Arc::new(Events::default()), pipe);
            Fake {
                _dir: dir,
                engine,
                recorder,
            }
        }

        /// Name, duration and repeat of every countdown.
        fn countdowns(&self) -> Vec<(String, u64, bool)> {
            let list = &self.recorder.lock().unwrap().list;
            list.iter()
                .map(|c| (c.name.clone(), c.duration_ms, c.repeat))
                .collect()
        }

        fn newest_change(&self) -> i64 {
            self.engine
                .time(|db| Ok(db.journal().unwrap().list(Default::default()).unwrap()))
                .unwrap()[0]
                .id
                .0
        }

        fn changes(&self) -> usize {
            self.engine
                .time(|db| Ok(db.journal().unwrap().list(Default::default()).unwrap()))
                .unwrap()
                .len()
        }

        fn act(&self, action: CountdownAction) {
            self.engine.countdown_action(action).unwrap();
        }
    }

    fn add(name: &str, duration_ms: u64) -> CountdownAction {
        CountdownAction::Add {
            name: name.into(),
            duration_ms,
            start: false,
        }
    }

    fn update(id: u64, name: &str, repeat: bool) -> CountdownAction {
        CountdownAction::Update {
            id,
            name: name.into(),
            duration_ms: 60_000,
            repeat,
            overtime: false,
        }
    }

    fn one(name: &str, repeat: bool) -> Vec<(String, u64, bool)> {
        vec![(name.to_string(), 60_000, repeat)]
    }

    #[test]
    fn history_countdown_definitions_are_recorded_and_undone_through_the_recorder() {
        let t = Fake::new();
        t.act(add("Tea", 60_000));
        let added = t.newest_change();
        t.act(update(1, "Green tea", true));
        let changed = t.newest_change();
        t.act(CountdownAction::Command {
            id: 1,
            command: end_countdown::timer::TimerCommand::Start,
        });
        t.act(CountdownAction::Show { id: 1 });
        t.act(update(1, "Green tea", true));
        assert_eq!(t.changes(), 2, "running and unchanged are not recorded");

        t.act(CountdownAction::Remove { id: 1 });
        let removed = t.newest_change();
        t.engine.history_undo(&[removed]).unwrap();
        assert_eq!(t.countdowns(), one("Green tea", true), "with its options");

        // Under its new id, older changes of it can still be undone and redone.
        let result = t.engine.history_undo(&[changed]).unwrap();
        assert!(result.conflicts.is_empty());
        assert_eq!(t.countdowns(), one("Tea", false));
        t.engine.history_redo(&[changed]).unwrap();
        assert_eq!(t.countdowns(), one("Green tea", true));
        t.engine.history_redo(&[removed]).unwrap();
        assert!(t.countdowns().is_empty());
        t.engine.history_undo(&[added]).unwrap();
        assert!(t.countdowns().is_empty(), "it is gone already");
    }

    #[test]
    fn history_countdown_says_who_and_needs_the_recorder_to_undo() {
        let t = Fake::new();
        let actor = Actor::agent("Helper");
        t.engine
            .acting(actor, None, |e| e.countdown_action(add("Tea", 60_000)))
            .unwrap();
        let change = t.newest_change();
        let row = t
            .engine
            .time(|db| Ok(db.journal().unwrap().list(Default::default()).unwrap()))
            .unwrap()
            .remove(0);
        assert_eq!(row.origin, Actor::agent("Helper").origin);
        assert_eq!(row.label, "Helper: Added the countdown Tea");

        t.recorder.lock().unwrap().stopped = true;
        let refused = t.engine.history_undo(&[change]).unwrap_err();
        assert!(refused.contains(NOT_RUNNING), "{refused}");
        assert_eq!(
            t.engine.countdown_action(add("No", 1_000)).unwrap_err(),
            NOT_RUNNING
        );
        t.recorder.lock().unwrap().stopped = false;
        assert_eq!(t.countdowns(), one("Tea", false));
        t.engine.history_undo(&[change]).unwrap();
        assert!(t.countdowns().is_empty());
    }

    #[test]
    fn discarding_time_away_is_announced_with_its_undo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("time.db");
        let recorder = move |_| {
            let db = TimeDb::open(&path).unwrap();
            db.set_actor(Actor::new(Origin::User, "viewer"));
            db.cut_running(USER, 60_000, 120_000, "viewer", 130_000)
                .unwrap();
            Ok(Response::Ok { status: status() })
        };
        let events = Arc::new(Events::default());
        let engine = Engine::new(dir.path().to_path_buf(), events.clone(), Arc::new(recorder));
        let timer = NewTimer {
            owner: USER.into(),
            created_by: "viewer".into(),
            ..NewTimer::default()
        };
        engine.time(|db| db.timer_start(&timer, 0)).unwrap();
        let entries = || {
            engine
                .time(|db| db.entries_between(0, i64::MAX, &OwnerFilter::All))
                .unwrap()
        };
        let before = entries();
        events.take();

        engine.resolve_away(60_000, true).unwrap();
        assert_eq!(entries().len(), 2);
        let (_, said) = events
            .take()
            .into_iter()
            .find(|(name, _)| name == crate::engine::history::HISTORY_CHANGED)
            .expect("announced");
        assert_eq!(said["notice"], "Discarded the time away");
        let ids: Vec<i64> = serde_json::from_value(said["changes"].clone()).unwrap();
        assert_eq!(ids.len(), 2);

        let result = engine.history_undo(&ids).unwrap();
        assert!(result.conflicts.is_empty());
        let after = entries();
        assert_eq!(after.len(), 1);
        assert_eq!((after[0].id, after[0].end_ts), (before[0].id, None));
        assert!(engine.history_undo(&ids).unwrap().undone.is_empty());
        assert_eq!(entries().len(), 1);
    }

    fn status() -> Status {
        serde_json::from_str(
            r#"{"pid":1,"version":"0","paused":false,"suspended":false,"started_ts":0,
                "archive_dir":"","counters":{"captured":0,"stored":0,"duplicates":0,"dropped":0,
                "excluded":0,"errors":0,"clicks":0,"drags":0,"wheel":0,"touchpad_scrolls":0,
                "touchpad_reports":0,"typing_keys":0,"action_keys":0,"shortcuts":0,
                "window_changes":0}}"#,
        )
        .unwrap()
    }

    #[test]
    fn replies_become_status_or_sentences() {
        assert!(reply(Ok(Response::Ok { status: status() })).is_ok());
        let missing = reply(Err(io::Error::from(io::ErrorKind::NotFound))).unwrap_err();
        assert_eq!(missing, NOT_RUNNING);
        let old = reply(Ok(Response::Error {
            message: "unknown request".into(),
        }))
        .unwrap_err();
        assert_eq!(old, OLD_RECORDER);
        let other = reply(Ok(Response::Error {
            message: "There is no countdown 7.".into(),
        }))
        .unwrap_err();
        assert_eq!(other, "There is no countdown 7.");
        let broken = reply(Err(io::Error::from(io::ErrorKind::BrokenPipe))).unwrap_err();
        assert!(broken.starts_with("The recorder did not answer"));
    }

    #[test]
    fn a_refused_action_changes_nothing() {
        let t = engine();
        assert_eq!(t.engine.resolve_away(1, true).unwrap_err(), NOT_RUNNING);
        assert!(t.events.take().is_empty());
    }

    fn previews(visual: PreviewVisual, fraction: f64, sizes: &[u32]) -> Vec<Preview> {
        engine()
            .engine
            .indicator_preview(&IndicatorStyle::default(), visual, fraction, sizes)
    }

    #[test]
    fn the_preview_has_one_exact_image_per_size() {
        let out = previews(PreviewVisual::Running, 0.5, &[16, 24, 32]);
        let sizes: Vec<u32> = out.iter().map(|p| p.size).collect();
        assert_eq!(sizes, [16, 24, 32]);
        for p in &out {
            assert_eq!(p.rgba.len(), (p.size * p.size * 4) as usize);
            assert!(p.rgba.chunks(4).any(|px| px[3] > 0), "something is drawn");
        }
    }

    #[test]
    fn progress_changes_the_image_and_bad_input_is_tamed() {
        let full = previews(PreviewVisual::Running, 1.0, &[32]);
        let half = previews(PreviewVisual::Running, 0.5, &[32]);
        assert_ne!(full[0].rgba, half[0].rgba);
        let odd = previews(PreviewVisual::Running, f64::NAN, &[2, 9999]);
        assert_eq!(odd[0].size, 8);
        assert_eq!(odd[1].size, 512);
        assert_eq!(
            previews(PreviewVisual::Idle, 0.0, &[16; 20]).len(),
            MAX_SIZES
        );
    }

    #[test]
    fn sample_input_follows_the_state() {
        assert_eq!(sample_input(PreviewVisual::Finished, 0.7).remaining_ms, 0);
        assert_eq!(
            sample_input(PreviewVisual::Idle, 0.1).remaining_ms,
            SAMPLE_MS as i64
        );
        assert_eq!(
            sample_input(PreviewVisual::Paused, 0.5).remaining_ms,
            SAMPLE_MS as i64 / 2
        );
    }

    #[test]
    fn the_themes_come_with_their_names() {
        let themes = engine().engine.indicator_themes();
        assert!(themes.len() >= 3);
        assert!(themes.iter().all(|t| !t.name.is_empty()));
    }
}
