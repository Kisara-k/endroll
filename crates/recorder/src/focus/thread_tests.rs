//! The thread against a real record in a temporary directory, with Windows stood in for.

use std::cell::Cell;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::sync_channel;

use end_core::Settings;
use end_core::browser::{FromBrowser, SitePolicy};
use end_core::focus::{
    BlockItem, FocusOptions, GoalDirection, GoalField, GoalPeriod, NewBlockList, NewSchedule,
    NewTimeGoal, PauseKind,
};
use end_core::plan;
use end_time::{NewSpan, OwnerFilter, TimeDb};
use windows_sys::Win32::Storage::FileSystem::{
    LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, UnlockFileEx,
};
use windows_sys::Win32::System::IO::OVERLAPPED;

use super::super::effects::DbRecord;
use super::super::{Claim, midnight_after};
use super::*;

const MIN: i64 = 60_000;
const DAY: u32 = 20261228;
const WAL_WRITE_LOCK: u32 = 120;

struct Fake {
    now: Cell<i64>,
    /// Added to the wall clock only.
    set: i64,
    last_input: i64,
    windows: Vec<AppWindow>,
    prompts: Vec<Ask>,
    status: FocusStatus,
    site_policy: SitePolicy,
    closed: Vec<isize>,
    minimized: Vec<isize>,
    countdowns: Vec<i64>,
    browsers: Vec<String>,
    input_wanted: bool,
}

impl World for Fake {
    fn now(&self) -> i64 {
        self.now.get()
    }
    fn ticks(&self) -> i64 {
        self.now.get() - self.set
    }
    fn settings(&self) -> Settings {
        Settings::default()
    }
    fn last_input(&self) -> i64 {
        self.last_input
    }
    fn held_present(&self) -> bool {
        false
    }
    fn open_windows(&self) -> Vec<AppWindow> {
        self.windows.clone()
    }
    fn describe(&self, hwnd: isize) -> Option<AppWindow> {
        self.windows.iter().find(|w| w.hwnd == hwnd).cloned()
    }
    fn close(&mut self, hwnd: isize) {
        self.closed.push(hwnd);
    }
    fn minimize(&mut self, hwnd: isize) {
        self.minimized.push(hwnd);
    }
    fn closing(&self, hwnd: isize) -> Closing {
        match self.describe(hwnd) {
            Some(_) => Closing::Open,
            None => Closing::Gone,
        }
    }
    fn show_window(&mut self, _: isize) {}
    fn prompt(&mut self, ask: Ask) {
        self.prompts.push(ask);
    }
    fn status(&mut self, status: FocusStatus) {
        self.status = status;
    }
    fn want_windows(&mut self, _: bool) {}
    fn want_input(&mut self, on: bool) {
        self.input_wanted = on;
    }
    fn site_policy(&mut self, policy: SitePolicy) {
        self.site_policy = policy;
    }
    fn browsers(&self) -> Vec<String> {
        self.browsers.clone()
    }
    fn break_countdown(&mut self, ms: i64) -> Result<(), String> {
        self.countdowns.push(ms);
        Ok(())
    }
}

type Thread = Focus<DbRecord, Fake>;

fn nine() -> i64 {
    plan::time_on(DAY, 9 * 60).unwrap()
}

fn start_at(path: &Path, now: i64) -> Thread {
    let fake = Fake {
        now: Cell::new(now),
        set: 0,
        last_input: now,
        windows: Vec::new(),
        prompts: Vec::new(),
        status: FocusStatus::default(),
        site_policy: SitePolicy::default(),
        closed: Vec::new(),
        minimized: Vec::new(),
        countdowns: Vec::new(),
        browsers: Vec::new(),
        input_wanted: false,
    };
    let record = DbRecord::new(path.to_path_buf());
    let mut focus = Focus::new(record, fake, Planner::default(), midnight_after);
    focus.start();
    focus
}

fn setup() -> (tempfile::TempDir, PathBuf, Thread) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("time.db");
    let focus = start_at(&path, nine());
    (dir, path, focus)
}

impl Thread {
    /// Go to this time, waking on the way as the thread would.
    fn to(&mut self, at: i64) {
        for _ in 0..100 {
            match self.next_wake() {
                Some(t) if t <= at => {
                    self.world.now.set(t.max(self.world.now()));
                    self.tick();
                }
                _ => {
                    self.world.now.set(at);
                    return self.tick();
                }
            }
        }
        panic!("the thread does not stop waking: {:?}", self.next_wake());
    }

    fn ask(&mut self, change: FocusAction) -> Result<(), String> {
        let (reply, answer) = sync_channel(1);
        self.message(FocusMsg::Call(Call {
            session: None,
            by: None,
            change,
            claim: Arc::new(Claim::default()),
            reply,
        }));
        answer.try_recv().expect("answered")
    }

    fn start_session(&mut self, new: NewSession) {
        self.ask(FocusAction::Start { new }).unwrap();
    }

    fn session(&self) -> Session {
        self.world
            .status
            .current
            .clone()
            .expect("a session")
            .session
    }

    /// The newest prompt shown with this title.
    fn shown(&self, title: &str) -> Option<PromptModel> {
        self.world.prompts.iter().rev().find_map(|a| match a {
            Ask::Show(m) if m.title == title => Some(m.clone()),
            _ => None,
        })
    }

    fn press(&mut self, title: &str, button: &str) {
        let prompt = self.shown(title).expect(title);
        let id = prompt.buttons.iter().find(|b| b.text == button).unwrap().id;
        let ticked = prompt.rows.iter().filter(|r| r.ticked).map(|r| r.id);
        self.message(FocusMsg::Answer(Answer {
            prompt: prompt.id,
            button: Some(id),
            ticked: ticked.collect(),
        }));
    }
}

fn length(minutes: i64) -> NewSession {
    NewSession {
        planned_ms: Some(minutes * MIN),
        ..NewSession::default()
    }
}

/// The user's entries, from nine o'clock.
fn entries(path: &Path) -> Vec<(i64, Option<i64>)> {
    TimeDb::open(path)
        .unwrap()
        .entries_between(0, i64::MAX / 2, &OwnerFilter::User)
        .unwrap()
        .iter()
        .map(|e| (e.start_ts - nine(), e.end_ts.map(|t| t - nine())))
        .collect()
}

#[test]
fn focus_a_session_is_paused_given_time_and_completes_once() {
    let (_dir, path, mut focus) = setup();
    focus.start_session(length(25));
    assert!(focus.ask(FocusAction::Start { new: length(5) }).is_err());
    focus.to(nine() + 10 * MIN);
    focus.ask(FocusAction::Pause).unwrap();
    focus.ask(FocusAction::AddTime { ms: 5 * MIN }).unwrap();
    assert_eq!(focus.session().paused_left_ms, Some(20 * MIN));
    let ends_ts = Some(nine() + 25 * MIN);
    focus.ask(FocusAction::SetEnd { ends_ts }).unwrap();
    assert_eq!(focus.session().paused_left_ms, Some(15 * MIN));
    focus.to(nine() + 30 * MIN);
    focus.ask(FocusAction::Resume).unwrap();
    focus.to(nine() + 60 * MIN);
    assert!(focus.world.status.current.is_none());
    assert_eq!(
        entries(&path),
        [(0, Some(10 * MIN)), (30 * MIN, Some(45 * MIN))]
    );
    let shown = focus.shown("Session complete").unwrap();
    assert_eq!(shown.lines, ["25 min."]);
}

#[test]
fn focus_a_change_given_up_by_its_caller_never_happens() {
    let (_dir, _path, mut focus) = setup();
    let claim = Arc::new(Claim::default());
    assert!(claim.take(), "the caller answered busy");
    let (reply, _answer) = sync_channel(1);
    focus.message(FocusMsg::Call(Call {
        session: None,
        by: None,
        change: FocusAction::Start { new: length(25) },
        claim,
        reply,
    }));
    assert!(focus.world.status.current.is_none());
}

#[test]
fn focus_an_open_session_is_paused_at_the_last_recorded_presence_after_a_restart() {
    let (_dir, path, mut focus) = setup();
    focus.start_session(NewSession::default());
    focus.world.now.set(nine() + 5 * MIN);
    focus.world.last_input = nine() + 5 * MIN;
    focus.shutdown();
    drop(focus);

    let mut focus = start_at(&path, nine() + 120 * MIN);
    let session = focus.session();
    assert_eq!(session.pause_kind, Some(PauseKind::Away));
    assert_eq!(session.paused_ts, Some(nine() + 5 * MIN));
    assert!(focus.world.input_wanted);
    focus.message(FocusMsg::Input);
    assert!(focus.shown("Session paused").is_some());
    assert!(!focus.world.input_wanted);
}

#[test]
fn focus_a_short_lock_keeps_an_open_session_and_a_long_one_pauses_it() {
    let (_dir, _path, mut focus) = setup();
    focus.start_session(NewSession::default());
    for (away, paused) in [(10, false), (20, true)] {
        let locked = focus.world.now();
        focus.message(FocusMsg::Suspended(locked));
        let back = locked + away * MIN;
        focus.world.now.set(back);
        focus.world.last_input = back;
        focus.message(FocusMsg::Resumed(back));
        assert_eq!(focus.session().pause_kind.is_some(), paused);
    }
}

#[test]
fn focus_a_clock_change_moves_the_end_in_the_record() {
    let (_dir, _path, mut focus) = setup();
    focus.start_session(length(25));
    focus.world.set = 60 * MIN;
    focus.world.now.set(nine() + 60 * MIN);
    focus.message(FocusMsg::ClockChanged);
    assert_eq!(focus.session().ends_ts, Some(nine() + 85 * MIN));
    focus.message(FocusMsg::Reload);
    assert_eq!(focus.session().ends_ts, Some(nine() + 85 * MIN));
}

#[test]
fn focus_a_break_after_the_end_continues_at_the_click() {
    let (_dir, path, mut focus) = setup();
    assert!(focus.ask(FocusAction::TakeBreak { ms: None }).is_err());
    let mut new = length(25);
    new.options = FocusOptions {
        break_ms: Some(30 * MIN),
        ..FocusOptions::default()
    };
    focus.start_session(new);
    focus.to(nine() + 26 * MIN);
    focus.press("Session complete", "Take a break");
    assert!(focus.world.countdowns.is_empty(), "its end is told once");

    // The break is remembered over a restart.
    focus.shutdown();
    drop(focus);
    let mut focus = start_at(&path, nine() + 50 * MIN);
    assert!(focus.world.status.finished.is_some());
    focus.to(nine() + 57 * MIN);
    focus.press("Break is over", "Continue");
    assert_eq!(focus.session().planned_ms, Some(25 * MIN));
    assert_eq!(entries(&path).last(), Some(&(57 * MIN, None)));
}

#[test]
fn focus_goals_ticked_in_a_closed_prompt_are_kept() {
    let (_dir, _path, mut focus) = setup();
    let mut new = length(25);
    new.goals = vec![NewGoal {
        text: "Draft".into(),
        todo_id: None,
    }];
    focus.start_session(new);
    focus.to(nine() + 26 * MIN);
    let prompt = focus.shown("Session complete").unwrap();
    focus.message(FocusMsg::Answer(Answer {
        prompt: prompt.id,
        button: None,
        ticked: vec![prompt.rows[0].id],
    }));
    let finished = focus.world.status.finished.clone().unwrap();
    assert!(finished.goals[0].done_ts.is_some());
    focus.ask(FocusAction::Continue).unwrap();
    assert!(focus.session().goals.is_empty(), "only open goals go on");
}

#[test]
fn focus_connected_browsers_are_listed_once() {
    let (_dir, _path, mut focus) = setup();
    focus.world.browsers = vec![
        "msedge.exe".into(),
        "chrome.exe".into(),
        "msedge.exe".into(),
    ];
    focus.message(FocusMsg::BrowserConnected("msedge.exe".into()));
    assert_eq!(focus.world.status.browsers, ["chrome.exe", "msedge.exe"]);
}

fn plan_at(path: &Path, minute: u32) {
    let new = NewSchedule {
        name: "Writing".into(),
        day: Some(DAY),
        weekdays: None,
        start_minute: minute,
        session: length(60),
    };
    TimeDb::open(path)
        .unwrap()
        .schedule_create(&new, nine())
        .unwrap();
}

#[test]
fn schedule_a_planned_session_starts_once_at_its_time() {
    let (_dir, path, mut focus) = setup();
    plan_at(&path, 9 * 60 + 30);
    focus.message(FocusMsg::Reload);
    assert_eq!(focus.next_wake(), Some(nine() + 30 * MIN + 1));
    // Exactly at the start it is on time, not missed.
    focus.world.now.set(nine() + 30 * MIN);
    focus.world.last_input = nine() + 30 * MIN;
    focus.tick();
    assert_eq!(focus.session().schedule_day, Some(DAY));
    focus.ask(FocusAction::End).unwrap();
    focus.to(nine() + 31 * MIN);
    assert!(focus.world.status.current.is_none());
    assert!(focus.world.status.missed.is_empty());
}

#[test]
fn schedule_missed_while_away_is_offered_on_return() {
    let (_dir, path, mut focus) = setup();
    plan_at(&path, 9 * 60 + 30);
    focus.message(FocusMsg::Reload);
    focus.to(nine() + 40 * MIN);
    assert!(focus.world.status.current.is_none());
    assert_eq!(focus.world.status.missed.len(), 1);
    assert!(focus.shown("Planned session missed").is_none());
    assert!(focus.world.input_wanted);
    focus.world.last_input = focus.world.now();
    focus.message(FocusMsg::Input);
    let prompt = focus.shown("Planned session missed").unwrap();
    assert_eq!(
        prompt.lines,
        ["Writing was planned for 09:30. Start it now?"]
    );
    focus.press("Planned session missed", "Start now");
    assert!(focus.session().schedule_id.is_some());
    assert!(focus.world.status.missed.is_empty());
}

#[test]
fn schedule_never_replaces_a_session_and_stays_listed_meanwhile() {
    let (_dir, path, mut focus) = setup();
    plan_at(&path, 9 * 60 + 30);
    focus.message(FocusMsg::Reload);
    focus.start_session(NewSession::default());
    let running = focus.session().id;
    focus.world.now.set(nine() + 30 * MIN);
    focus.world.last_input = focus.world.now();
    focus.tick();
    assert_eq!(focus.session().id, running);
    let missed = focus.world.status.missed[0].clone();
    let refused = focus.ask(FocusAction::StartMissed {
        schedule_id: missed.schedule_id,
        day: missed.day,
    });
    assert_eq!(refused, Err("A session is running already.".into()));
    focus.ask(FocusAction::End).unwrap();
    assert!(focus.shown("Planned session missed").is_some());
}

fn window(hwnd: isize, exe: &str, started_ts: i64) -> AppWindow {
    AppWindow {
        hwnd,
        pid: hwnd as u32,
        exe: exe.into(),
        name: exe.into(),
        started_ts,
        system: false,
        elevated: false,
    }
}

fn list(path: &Path, kind: ItemKind, pattern: &str) -> i64 {
    TimeDb::open(path)
        .unwrap()
        .block_list_create(&NewBlockList {
            name: "Games".into(),
            mode: Default::default(),
            items: vec![BlockItem {
                kind,
                pattern: pattern.into(),
                action: Default::default(),
            }],
        })
        .unwrap()
        .id
}

#[test]
fn block_a_listed_application_is_closed_until_it_is_allowed() {
    let (_dir, path, mut focus) = setup();
    let mut new = length(25);
    new.options.list_id = Some(list(&path, ItemKind::App, "game.exe"));
    focus.start_session(new);
    focus.world.now.set(nine() + MIN);
    focus.world.windows = vec![window(7, "game.exe", nine() + MIN)];
    focus.message(FocusMsg::Window(7));
    assert_eq!(focus.world.closed, [7]);
    focus.press("game.exe is kept away", "Allow for 5 minutes");
    focus.message(FocusMsg::Window(7));
    assert_eq!(focus.world.closed, [7]);

    // The five minutes end by themselves, and what is open then is asked about.
    focus.to(nine() + 7 * MIN);
    assert!(focus.shown("Okay to close these?").is_some());
    assert_eq!(focus.world.minimized, [7]);
}

#[test]
fn block_a_website_allowed_in_the_browser_goes_into_the_policy() {
    let (_dir, path, mut focus) = setup();
    let mut new = length(25);
    new.options.list_id = Some(list(&path, ItemKind::Site, "video.example"));
    focus.start_session(new);
    assert_eq!(focus.world.site_policy.sites, ["video.example"]);
    focus.message(FocusMsg::Browser(FromBrowser::Allow {
        host: "video.example".into(),
        minutes: Some(5),
    }));
    let allowed = &focus.world.site_policy.allowed;
    assert_eq!(allowed.len(), 1);
    assert_eq!(allowed[0].until_ts, Some(nine() + 5 * MIN));
    focus.ask(FocusAction::Pause).unwrap();
    assert!(focus.world.site_policy.is_free());
}

#[test]
fn limit_a_reached_limit_is_announced_once_also_after_a_restart_and_keeps_the_application_away() {
    let (_dir, path, mut focus) = setup();
    let db = TimeDb::open(&path).unwrap();
    let span = db
        .span_open(&NewSpan {
            start_ts: nine() - 20 * MIN,
            app: "game.exe".into(),
            app_name: "Game".into(),
            title: "Game".into(),
            ..NewSpan::default()
        })
        .unwrap();
    db.span_touch(span, nine() - 5 * MIN).unwrap();
    db.time_goal_create(&NewTimeGoal {
        direction: GoalDirection::AtMost,
        ms: 10 * MIN,
        per: GoalPeriod::Day,
        field: GoalField::App,
        value: "game.exe".into(),
        block: true,
    })
    .unwrap();
    focus.message(FocusMsg::Reload);
    focus.message(FocusMsg::Reload);
    let announced = |focus: &Thread| {
        let title = "Time limit reached";
        let asks = focus.world.prompts.iter();
        asks.filter(|a| matches!(a, Ask::Show(m) if m.title == title))
            .count()
    };
    assert_eq!(announced(&focus), 1);
    assert_eq!(focus.world.status.limited.len(), 1);
    drop(focus);
    let mut focus = start_at(&path, nine() + MIN);
    assert_eq!(announced(&focus), 0);
    assert_eq!(focus.world.status.limited.len(), 1, "still kept away");
    focus.to(midnight_after(nine()) + MIN);
    assert!(focus.world.status.limited.is_empty());
}

/// Hold the record as another program writing would: by SQLite's write lock, one byte of the
/// shared memory file.
struct Writer(std::fs::File);

fn lock(path: &Path) -> Writer {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path.with_file_name("time.db-shm"))
        .unwrap();
    // SAFETY: a valid handle and an offset in an otherwise empty structure.
    let locked = unsafe {
        let mut at: OVERLAPPED = std::mem::zeroed();
        at.Anonymous.Anonymous.Offset = WAL_WRITE_LOCK;
        LockFileEx(
            file.as_raw_handle(),
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            1,
            0,
            &mut at,
        )
    };
    assert_ne!(locked, 0, "the write lock is taken");
    Writer(file)
}

impl Drop for Writer {
    fn drop(&mut self) {
        // SAFETY: the range locked above.
        unsafe {
            let mut at: OVERLAPPED = std::mem::zeroed();
            at.Anonymous.Anonymous.Offset = WAL_WRITE_LOCK;
            UnlockFileEx(self.0.as_raw_handle(), 0, 1, 0, &mut at);
        }
    }
}

#[test]
fn focus_a_busy_database_answers_busy_and_never_acts_later() {
    let (_dir, path, mut focus) = setup();
    let held = lock(&path);
    let refused = focus.ask(FocusAction::Start { new: length(25) });
    assert_eq!(refused, Err(crate::focus::BUSY.to_string()));
    drop(held);
    focus.to(nine() + 30 * MIN);
    assert!(focus.world.status.current.is_none());
    assert!(entries(&path).is_empty());
}

#[test]
fn focus_an_end_that_cannot_be_written_is_written_later() {
    let (_dir, path, mut focus) = setup();
    focus.start_session(length(25));
    let held = lock(&path);
    focus.world.now.set(nine() + 25 * MIN);
    focus.tick();
    assert!(focus.world.status.current.is_some());
    drop(held);
    focus.to(nine() + 26 * MIN);
    assert!(focus.world.status.current.is_none());
    assert_eq!(entries(&path), [(0, Some(25 * MIN))]);
}

#[test]
fn break_is_suggested_after_the_work_time_and_okay_pauses_the_session() {
    let (_dir, _path, mut focus) = setup();
    let mut new = length(120);
    new.options.break_every_ms = Some(50 * MIN);
    new.options.break_ms = Some(10 * MIN);
    new.options.checkin_every_ms = Some(55 * MIN);
    focus.start_session(new);
    focus.to(nine() + 49 * MIN);
    assert!(focus.shown("Time for a break").is_none());
    focus.to(nine() + 50 * MIN);
    focus.press("Time for a break", "10 more minutes");
    // Due within ten minutes of the break prompt: the check-in is left out.
    focus.to(nine() + 59 * MIN);
    assert!(focus.shown("Still on track?").is_none());
    focus.to(nine() + 60 * MIN);
    focus.press("Time for a break", "Okay");
    let session = focus.session();
    assert_eq!(session.pause_kind, Some(PauseKind::Break));
    assert_eq!(session.pause_until, Some(nine() + 70 * MIN));
    focus.to(nine() + 71 * MIN);
    focus.press("Break is over", "Continue");
    assert_eq!(focus.session().status, SessionStatus::Running);
}

#[test]
fn focus_a_check_in_is_asked_and_its_answer_kept() {
    let (_dir, path, mut focus) = setup();
    let mut new = length(60);
    new.options.checkin_every_ms = Some(20 * MIN);
    focus.start_session(new);
    focus.to(nine() + 20 * MIN);
    focus.press("Still on track?", "On track");
    let events = TimeDb::open(&path)
        .unwrap()
        .session_events(focus.session().id)
        .unwrap();
    let notes: Vec<&str> = events.iter().map(|e| e.note.as_str()).collect();
    assert_eq!(notes, ["asked", "on_track"]);
    let prompts = focus.world.prompts.len();
    focus.message(FocusMsg::Suspended(nine() + 21 * MIN));
    let closed = &focus.world.prompts[prompts..];
    assert!(closed.contains(&Ask::Close(texts::id(Purpose::Checkin, 0))));
}

#[test]
fn block_a_browser_without_the_extension_in_front_is_named_once() {
    let (_dir, path, mut focus) = setup();
    let id = list(&path, ItemKind::Site, "video.example");
    focus.world.windows = vec![window(3, "firefox.exe", nine())];
    let mut new = length(25);
    new.options.list_id = Some(id);
    focus.start_session(new);
    assert!(focus.shown("Websites are not blocked here").is_some());
    let prompts = focus.world.prompts.len();
    focus.message(FocusMsg::Uncovered("firefox.exe".into()));
    assert!(
        !focus.world.prompts[prompts..]
            .iter()
            .any(|a| matches!(a, Ask::Show(_)))
    );
}
