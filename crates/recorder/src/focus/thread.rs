//! The focus thread's work: it carries out what the pure parts decide, through [`Record`] and
//! [`World`]. Everything is looked at again in [`Focus::tick`], which may run at any time.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use end_core::block::{BROWSERS, Exception, OTHER_BROWSERS, Policy, Verdict, is_site};
use end_core::browser::{FromBrowser, SitePolicy, site};
use end_core::focus::{
    BlockAction, BlockList, CheckinAnswer, CurrentSession, DayState, FocusAction, FocusOptions,
    FocusStatus, GoalChange, GoalDirection, GoalField, ItemKind, ListName, NewGoal, NewSession,
    Session, SessionEventKind, SessionStatus, Subject, TimeGoal,
};
use end_time::{EXCLUDED_NAME, NewEvent, Project, Sorter, StartedBy};

use super::blocker::{self, Blocker, Reply};
use super::breaks::{BreakClock, Rule};
use super::checkins::CheckinClock;
use super::effects::{Record, World};
use super::machine::{Change, Command, DEFAULT_BREAK_MS, Look, Machine, RETRY_MS};
use super::planned::{Due, Planned, Planner};
use super::texts::{self, Purpose};
use super::{Activity, Call, FocusMsg};
use crate::log::log;
use crate::prompt::{Answer, Ask, PromptModel};
use crate::windows::{AppWindow, Closing};

/// A change of the clock smaller than this is left alone.
const CLOCK_JUMP_MS: i64 = 2_000;
/// Of a break and a check-in due this close to each other, the check-in is left out.
const CHECKIN_APART_MS: i64 = 10 * 60_000;
/// A limit is not looked at again sooner than this.
const LIMIT_LOOK_MS: i64 = 30_000;
/// Note of the event of a break chosen after the end; its `until_ts` survives a restart.
const TAKEN: &str = "taken";

/// An application or website over its time limit.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Limited {
    goal_id: i64,
    subject: Subject,
    to_ts: i64,
}

/// The goals a prompt was shown with: of which session, and which were done.
struct Ticks {
    prompt: u64,
    session: i64,
    goals: Vec<(i64, bool)>,
}

/// What of a session the clocks were last told.
type Known = (i64, SessionStatus, Option<i64>, FocusOptions);

pub struct Focus<R, W> {
    pub(super) record: R,
    pub(super) world: W,
    pub(super) machine: Machine,
    planned: Planned,
    midnight_after: fn(i64) -> i64,
    plan_wake: Option<i64>,
    breaks: BreakClock,
    break_rule: Rule,
    /// The due time already suggested, and when.
    break_asked: Option<i64>,
    break_asked_at: Option<i64>,
    checkins: CheckinClock,
    blocker: Blocker,
    /// What the block was last begun with.
    block: Option<Policy>,
    exceptions: Vec<Exception>,
    kept: Vec<String>,
    /// Windows to look at again after a close request.
    checks: Vec<(isize, i64)>,
    ask_open: Vec<AppWindow>,
    ask_close: Option<AppWindow>,
    ticks: Vec<Ticks>,
    /// What the block prompt is about.
    blocked: Option<Subject>,
    /// Applications the user agreed to close: no further word about them.
    agreed: HashSet<String>,
    known: Option<Known>,
    list: Option<BlockList>,
    projects: Vec<Project>,
    sorter: Sorter,
    goals: Vec<TimeGoal>,
    limited: Vec<Limited>,
    /// Limits announced since the start, by goal and start of its period; the record keeps the
    /// newest of each.
    announced: HashSet<(i64, i64)>,
    activity: Option<Activity>,
    limit_at: Option<i64>,
    /// The limits the activity counts for.
    counting: Vec<i64>,
    period_ends: Option<i64>,
    /// Events not written yet.
    events: Vec<(i64, NewEvent)>,
    retry_at: Option<i64>,
    suspended: bool,
    /// Wall clock and ticks of one moment, to size a change of the clock.
    anchor: (i64, i64),
    browsers: Vec<String>,
    uncovered_told: bool,
    /// The record is taken over: what begins from now on is new.
    ready: bool,
    published: Option<FocusStatus>,
}

impl<R: Record, W: World> Focus<R, W> {
    pub fn new(record: R, world: W, planner: Planner, midnight_after: fn(i64) -> i64) -> Self {
        let anchor = (world.now(), world.ticks());
        Self {
            record,
            world,
            machine: Machine::new(midnight_after),
            planned: Planned::new(planner),
            midnight_after,
            plan_wake: None,
            breaks: BreakClock::default(),
            break_rule: Rule::default(),
            break_asked: None,
            break_asked_at: None,
            checkins: CheckinClock::default(),
            blocker: Blocker::default(),
            block: None,
            exceptions: Vec::new(),
            kept: Vec::new(),
            checks: Vec::new(),
            ask_open: Vec::new(),
            ask_close: None,
            ticks: Vec::new(),
            blocked: None,
            agreed: HashSet::new(),
            known: None,
            list: None,
            projects: Vec::new(),
            sorter: Sorter::default(),
            goals: Vec::new(),
            limited: Vec::new(),
            announced: HashSet::new(),
            activity: None,
            limit_at: None,
            counting: Vec::new(),
            period_ends: None,
            events: Vec::new(),
            retry_at: None,
            suspended: false,
            anchor,
            browsers: Vec::new(),
            uncovered_told: false,
            ready: false,
            published: None,
        }
    }

    /// Take over the record, then what became due while the recorder was off: the 15 minutes
    /// away, ends, midnight, and last the schedules.
    pub fn start(&mut self) {
        let now = self.world.now();
        noted(self.record.seed_break_project(now));
        let active = noted(self.record.current()).flatten();
        let finished = noted(self.record.newest_finished()).flatten();
        let mut seen = now;
        if let Some(s) = &active {
            let recorded = noted(self.record.last_presence(s, now)).flatten();
            seen = recorded
                .unwrap_or(s.started_ts)
                .max(s.resumed_ts.unwrap_or(s.started_ts));
            self.restore_events(s.id, now);
        }
        let last = finished.as_ref().map(|s| s.id);
        self.machine.restore(active, finished, seen);
        if let Some(id) = last
            && self.machine.session().is_none()
        {
            self.restore_rest(id);
        }
        self.settle(now, Look::default());
        self.reload();
        self.tick();
        self.ready = true;
    }

    /// Kept applications and exceptions, so that nothing is asked twice.
    fn restore_events(&mut self, id: i64, now: i64) {
        for event in noted(self.record.events(id)).unwrap_or_default() {
            match event.kind {
                SessionEventKind::Kept => self.kept.push(event.subject),
                SessionEventKind::Allowed if event.until_ts.is_none_or(|t| t > now) => {
                    let subject = if event.subject.ends_with(".exe") {
                        app_subject(&event.subject)
                    } else {
                        site(&event.subject)
                    };
                    self.exceptions.push(Exception {
                        subject,
                        until_ts: event.until_ts,
                    });
                }
                _ => {}
            }
        }
    }

    /// The break chosen after the last session, if one was.
    fn restore_rest(&mut self, id: i64) {
        let until = noted(self.record.events(id))
            .unwrap_or_default()
            .iter()
            .rev()
            .find(|e| e.kind == SessionEventKind::Break && e.note == TAKEN)
            .and_then(|e| e.until_ts);
        if let Some(until) = until {
            self.machine.rest(until);
        }
    }

    /// Read again what others change: the session, schedules, lists, projects, rules, goals.
    fn reload(&mut self) {
        let now = self.world.now();
        self.record.actor(None);
        if let Some(id) = self.machine.session().map(|s| s.id)
            && let Some(s) = noted(self.record.current()).flatten()
            && s.id == id
        {
            self.machine.adopt(s, now);
        }
        self.projects = noted(self.record.projects()).unwrap_or_default();
        self.sorter = noted(self.record.sorter()).unwrap_or_default();
        self.goals = noted(self.record.time_goals()).unwrap_or_default();
        self.load_list();
        self.load_plans(now);
        self.look_at_limits(now);
    }

    fn load_list(&mut self) {
        let id = self.machine.session().and_then(|s| s.options.list_id);
        self.list = id.and_then(|id| noted(self.record.list(id)).flatten());
    }

    fn load_plans(&mut self, now: i64) {
        let today = end_core::storage::day_of(now);
        if let Some((schedules, days)) = noted(self.record.plans(today)) {
            self.planned.schedules = schedules;
            self.planned.days = days;
        }
    }

    /// Wait for messages and due moments until `Shutdown`.
    pub fn serve(mut self, rx: Receiver<FocusMsg>) {
        loop {
            let msg = match self.next_wake() {
                None => match rx.recv() {
                    Ok(msg) => Some(msg),
                    Err(_) => break,
                },
                Some(at) => {
                    let wait = (at - self.world.now()).max(0) as u64;
                    match rx.recv_timeout(Duration::from_millis(wait)) {
                        Ok(msg) => Some(msg),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            };
            match msg {
                Some(FocusMsg::Shutdown) => {
                    self.shutdown();
                    break;
                }
                Some(msg) => self.message(msg),
                None => self.tick(),
            }
        }
    }

    pub(super) fn shutdown(&mut self) {
        if !self.suspended {
            let last = self.world.last_input();
            self.machine.left(last);
        }
        self.note_seen();
        self.flush();
    }

    pub(super) fn message(&mut self, msg: FocusMsg) {
        match msg {
            FocusMsg::Call(call) => return self.call(call),
            FocusMsg::Answer(answer) => self.answer(answer),
            // Nothing is written before the request to the window has left.
            FocusMsg::Window(hwnd) => {
                if let Some(window) = self.world.describe(hwnd) {
                    self.judge(&window);
                }
                self.look_after_asked();
            }
            FocusMsg::Input => self.user_is_back(),
            FocusMsg::Activity(activity) => self.activity(activity),
            FocusMsg::ActivityEnded(ts) => {
                self.breaks.resting(ts);
                self.activity = None;
                self.counting.clear();
                self.limit_at = None;
            }
            FocusMsg::Back { from_ts, to_ts } => {
                self.breaks.resting(from_ts);
                self.breaks.working(to_ts);
                self.user_is_back();
            }
            FocusMsg::Suspended(_) => {
                if !self.suspended {
                    let last = self.world.last_input();
                    self.machine.left(last);
                    self.note_seen();
                }
                self.suspended = true;
                // Nothing of this kind belongs on a locked screen.
                self.close(Purpose::Break, 0);
                self.close(Purpose::Checkin, 0);
            }
            FocusMsg::Resumed(_) => {
                self.check_clock();
                // Before any look: the last input is the one that woke the computer.
                let now = self.world.now();
                self.settle(now, Look::default());
                self.suspended = false;
                self.user_is_back();
            }
            // Every tick compares the clocks.
            FocusMsg::ClockChanged => {}
            FocusMsg::Reload => self.reload(),
            FocusMsg::BrowserConnected(_) | FocusMsg::BrowserGone(_) => {
                self.browsers = self.world.browsers();
                self.browsers.sort();
                self.browsers.dedup();
            }
            FocusMsg::Browser(from) => self.browser(from),
            FocusMsg::Uncovered(browser) => self.uncovered(&browser),
            FocusMsg::Shutdown => {}
        }
        self.tick();
    }

    fn call(&mut self, call: Call) {
        self.tick();
        if !call.claim.take() {
            return;
        }
        let result = self.act(call.change, call.by.as_deref(), call.session);
        // The reply's status carries the result.
        self.tick();
        let _ = call.reply.send(result);
    }

    fn running(&self) -> Option<&Session> {
        self.machine
            .session()
            .filter(|s| s.status == SessionStatus::Running)
    }

    /// One change asked for by a caller or a prompt.
    pub(super) fn act(
        &mut self,
        action: FocusAction,
        by: Option<&str>,
        session: Option<i64>,
    ) -> Result<(), String> {
        let now = self.world.now();
        if let Some(named) = session
            && !matches!(action, FocusAction::Start { .. })
        {
            let meant = match action {
                FocusAction::Continue => self.machine.finished(now),
                FocusAction::TakeBreak { .. } => self
                    .machine
                    .session()
                    .or_else(|| self.machine.finished(now)),
                _ => self.machine.session(),
            };
            if meant.map(|s| s.id) != Some(named) {
                return Err("That session is no longer the current one.".into());
            }
        }
        self.record.actor(by);
        match action {
            FocusAction::Start { new } => self.begin(&new, StartedBy::default()),
            FocusAction::Continue => self.go_on(),
            FocusAction::StartMissed { schedule_id, day } => self.start_missed(schedule_id, day),
            FocusAction::Skip {
                schedule_id,
                day,
                undo,
            } => {
                let state = (!undo).then_some(DayState::Skipped);
                self.record.mark(schedule_id, day, state)?;
                self.load_plans(now);
                Ok(())
            }
            FocusAction::Pause
            | FocusAction::Resume
            | FocusAction::AddTime { .. }
            | FocusAction::SetEnd { .. }
            | FocusAction::End => {
                let change = self.machine.request(&action, now)?;
                self.transition(change, now)
            }
            FocusAction::TakeBreak { ms } => self.take_break(ms),
            FocusAction::PostponeBreak { skip } => {
                let note = if skip {
                    self.breaks.skip(now);
                    "skipped"
                } else {
                    self.breaks.postpone(now);
                    "postponed"
                };
                self.close(Purpose::Break, 0);
                self.note(SessionEventKind::Break, "", note, None);
                Ok(())
            }
            FocusAction::Edit { patch } => {
                let id = self.current_id()?;
                let session = self.record.edit(id, &patch, now)?;
                self.machine.adopt(session, now);
                self.load_list();
                Ok(())
            }
            FocusAction::Goal { change } => self.goal(&change),
            FocusAction::Allow { subject, minutes } => self.allow(subject, minutes),
            FocusAction::Checkin { answer } => {
                self.current_id()?;
                self.checkin(answer);
                Ok(())
            }
        }
    }

    fn current_id(&self) -> Result<i64, String> {
        self.machine
            .session()
            .map(|s| s.id)
            .ok_or_else(|| "No session is running.".to_string())
    }

    fn goal(&mut self, change: &GoalChange) -> Result<(), String> {
        let id = self.current_id()?;
        let now = self.world.now();
        let session = self.record.goal(id, change, now)?;
        self.machine.adopt(session, now);
        Ok(())
    }

    fn begin(&mut self, new: &NewSession, from: StartedBy) -> Result<(), String> {
        if self.machine.session().is_some() {
            return Err("A session is running already.".into());
        }
        let now = self.world.now();
        let session = self.record.start(new, from, now)?;
        self.forget_session();
        self.machine.adopt(session, now);
        Ok(())
    }

    fn start_missed(&mut self, schedule_id: i64, day: u32) -> Result<(), String> {
        let now = self.world.now();
        let listed = self
            .planned
            .missed(now)
            .iter()
            .any(|m| m.schedule_id == schedule_id && m.day == day);
        let schedule = self.planned.schedules.iter().find(|s| s.id == schedule_id);
        let Some(new) = schedule.filter(|_| listed).map(|s| s.session.clone()) else {
            return Err("That planned session is not waiting to start.".into());
        };
        let from = StartedBy {
            schedule: Some((schedule_id, day)),
            ..StartedBy::default()
        };
        self.begin(&new, from)?;
        self.load_plans(now);
        Ok(())
    }

    /// A new session with the settings and open goals of the one that just finished.
    fn go_on(&mut self) -> Result<(), String> {
        let now = self.world.now();
        if self.machine.session().is_some() {
            return Err("A session is running already.".into());
        }
        let Some(last) = self.machine.finished(now) else {
            return Err("There is no session to continue.".into());
        };
        let new = NewSession {
            planned_ms: last.planned_ms,
            intention: last.intention.clone(),
            goals: last
                .goals
                .iter()
                .filter(|g| g.done_ts.is_none())
                .map(|g| NewGoal {
                    text: g.text.clone(),
                    todo_id: g.todo_id,
                })
                .collect(),
            project_id: last.project_id,
            todo_id: last.todo_id,
            options: last.options.clone(),
            reference: last.reference.clone(),
        };
        let from = StartedBy {
            continues: Some(last.id),
            after_break: self.machine.rested(),
            ..StartedBy::default()
        };
        self.begin(&new, from)
    }

    /// Pause the session for a break, or take one after the session that just finished.
    fn take_break(&mut self, ms: Option<i64>) -> Result<(), String> {
        let now = self.world.now();
        if self.machine.session().is_some() {
            let change = self.machine.request(&FocusAction::TakeBreak { ms }, now)?;
            self.transition(change, now)?;
            self.note(SessionEventKind::Break, "", TAKEN, None);
        } else {
            let Some(last) = self.machine.finished(now) else {
                return Err("There is no session to take a break from.".into());
            };
            let id = last.id;
            let ms = ms.or(last.options.break_ms).unwrap_or(DEFAULT_BREAK_MS);
            if ms <= 0 {
                return Err("A break needs a length.".into());
            }
            self.machine.rest(now + ms);
            let taken = event(now, SessionEventKind::Break, "", TAKEN, Some(now + ms));
            self.events.push((id, taken));
            self.close(Purpose::Finished, 0);
        }
        self.breaks.taken(now);
        self.close(Purpose::Break, 0);
        Ok(())
    }

    /// How long a suggested break is: the session's, else the settings'.
    fn break_ms(&self) -> i64 {
        self.machine
            .session()
            .and_then(|s| s.options.break_ms)
            .unwrap_or_else(|| match self.world.settings().breaks.length_min {
                0 => DEFAULT_BREAK_MS,
                min => i64::from(min) * 60_000,
            })
    }

    fn transition(&mut self, change: Change, now: i64) -> Result<(), String> {
        let id = self.current_id()?;
        let session = self.record.apply(id, change, now)?;
        for command in self.machine.applied(change, session, now) {
            self.run(command);
        }
        Ok(())
    }

    /// Write and carry out everything that is due for the session.
    fn settle(&mut self, now: i64, look: Look) {
        let mut look = look;
        // A clock change, the 15 minutes and then the pause they begin: never more.
        for _ in 0..4 {
            let mut again = false;
            for command in self.machine.wake(now, look) {
                let Command::Transition(change) = command else {
                    self.run(command);
                    continue;
                };
                self.record.actor(None);
                match self.transition(change, now) {
                    Ok(()) => again = true,
                    Err(e) => {
                        log(&format!("focus: not written yet: {e}"));
                        self.machine.failed(now);
                    }
                }
            }
            if !again {
                break;
            }
            look = Look::default();
        }
    }

    fn run(&mut self, command: Command) {
        let now = self.world.now();
        match command {
            Command::Transition(_) => {}
            Command::Finished(s) => {
                self.planned.offer_again();
                self.forget_session();
                if s.status == SessionStatus::Completed {
                    let can = self.machine.finished(now).is_some();
                    let prompt = texts::finished(&s, self.project_name(&s), can);
                    self.show_goals(prompt, s.id);
                }
            }
            Command::PausedAway => {
                if let Some(s) = self.machine.session() {
                    let prompt = texts::paused_away(s);
                    self.show(prompt);
                }
            }
            Command::BreakOver => {
                let prompt = match self.machine.session() {
                    Some(s) => Some(texts::break_over(s, true)),
                    None => self
                        .machine
                        .finished(now)
                        .map(|s| texts::break_over(s, false)),
                };
                if let Some(prompt) = prompt {
                    self.show(prompt);
                }
            }
        }
    }

    /// Everything that only holds for one session.
    fn forget_session(&mut self) {
        self.exceptions.clear();
        self.kept.clear();
        self.agreed.clear();
        self.uncovered_told = false;
        for purpose in [
            Purpose::Finished,
            Purpose::PausedAway,
            Purpose::BreakOver,
            Purpose::Break,
            Purpose::Checkin,
            Purpose::Block,
        ] {
            self.close(purpose, 0);
        }
    }

    fn user_is_back(&mut self) {
        for command in self.machine.input() {
            self.run(command);
        }
    }

    fn project_name(&self, s: &Session) -> Option<&str> {
        let id = s.project_id?;
        let found = self.projects.iter().find(|p| p.id == id);
        found.map(|p| p.name.as_str())
    }

    /// Show a prompt whose rows are the session's goals.
    fn show_goals(&mut self, prompt: PromptModel, session: i64) {
        self.ticks.retain(|t| t.prompt != prompt.id);
        self.ticks.push(Ticks {
            prompt: prompt.id,
            session,
            goals: prompt.rows.iter().map(|r| (r.id, r.ticked)).collect(),
        });
        self.show(prompt);
    }

    /// Goals ticked or unticked in a prompt, also in one that was closed.
    fn apply_ticks(&mut self, answer: &Answer) {
        let Some(at) = self.ticks.iter().position(|t| t.prompt == answer.prompt) else {
            return;
        };
        let shown = self.ticks.remove(at);
        for (id, done) in shown.goals {
            if answer.ticked.contains(&id) == done {
                continue;
            }
            let change = GoalChange::Done { id, done: !done };
            let now = self.world.now();
            self.record.actor(None);
            if let Some(s) = noted(self.record.goal(shown.session, &change, now)) {
                self.machine.adopt(s, now);
            }
        }
    }

    fn show(&mut self, prompt: PromptModel) {
        self.world.prompt(Ask::Show(prompt));
    }

    fn close(&mut self, purpose: Purpose, detail: i64) {
        self.world.prompt(Ask::Close(texts::id(purpose, detail)));
    }

    fn answer(&mut self, answer: Answer) {
        let purpose = answer.prompt & 0xff;
        let detail = (answer.prompt >> 8) as i64;
        let is = |p: Purpose| purpose == p as u64;
        let now = self.world.now();
        self.apply_ticks(&answer);
        let Some(button) = answer.button else {
            // Closed or given up: nothing changes about the session.
            return;
        };
        let action = match button {
            texts::CONTINUE => Some(FocusAction::Continue),
            texts::RESUME => Some(FocusAction::Resume),
            texts::END => Some(FocusAction::End),
            texts::TAKE_BREAK => Some(FocusAction::TakeBreak { ms: None }),
            texts::START => self
                .planned
                .missed(now)
                .iter()
                .find(|m| m.schedule_id == detail)
                .map(|m| FocusAction::StartMissed {
                    schedule_id: detail,
                    day: m.day,
                }),
            texts::OKAY if is(Purpose::Break) => {
                let ms = self.break_ms();
                if self.machine.session().is_some() {
                    Some(FocusAction::TakeBreak { ms: Some(ms) })
                } else {
                    // Outside sessions "okay" only starts the break.
                    if noted(self.world.break_countdown(ms)).is_some() {
                        self.breaks.taken(now);
                    }
                    None
                }
            }
            texts::TEN_MORE => Some(FocusAction::PostponeBreak { skip: false }),
            texts::SKIP => Some(FocusAction::PostponeBreak { skip: true }),
            _ => None,
        };
        if let Some(action) = action {
            noted(self.act(action, None, None));
        } else if is(Purpose::AskOpen) {
            self.answer_open(button, &answer.ticked);
        } else if is(Purpose::Checkin) {
            self.answer_checkin(button);
        } else if is(Purpose::AskClose) && button == texts::OKAY {
            // Back to work: it stays open, minimized.
            if let Some(app) = self.ask_close.take() {
                self.reply(Reply::Keep(vec![app.exe]));
            }
        } else if button == texts::SHOW_APP {
            if let Some(app) = &self.ask_close {
                self.world.show_window(app.hwnd);
            }
        } else if button == texts::ALLOW_FIVE || button == texts::ALLOW_SESSION {
            let subject = if is(Purpose::Limit) {
                self.limited
                    .iter()
                    .find(|l| l.goal_id == detail)
                    .map(|l| l.subject.clone())
            } else if is(Purpose::AskClose) {
                self.ask_close.as_ref().map(|a| app_subject(&a.exe))
            } else {
                self.blocked.clone()
            };
            let minutes = (button == texts::ALLOW_FIVE).then_some(texts::ALLOW_MINUTES);
            if let Some(subject) = subject {
                self.record.actor(None);
                noted(self.allow(subject, minutes));
            }
        }
    }

    fn answer_open(&mut self, button: u32, ticked: &[i64]) {
        let apps = std::mem::take(&mut self.ask_open);
        let (mut chosen, mut rest) = (Vec::new(), Vec::new());
        for (i, app) in apps.into_iter().enumerate() {
            if button != texts::NOT_NOW && ticked.contains(&(i as i64)) {
                chosen.push(app.exe);
            } else {
                rest.push(app.exe);
            }
        }
        if button == texts::ALLOW_TICKED {
            for exe in &chosen {
                noted(self.allow(app_subject(exe), None));
            }
        } else if !chosen.is_empty() {
            self.agreed.extend(chosen.iter().cloned());
            self.reply(Reply::Close(chosen));
        }
        if !rest.is_empty() {
            self.reply(Reply::Keep(rest));
        }
    }

    fn reply(&mut self, reply: Reply) {
        let now = self.world.now();
        let commands = self.blocker.answered(&reply, now);
        self.block_commands(commands);
    }

    fn answer_checkin(&mut self, button: u32) {
        let answer = match button {
            texts::ON_TRACK => CheckinAnswer::OnTrack,
            texts::SIDETRACKED => CheckinAnswer::Sidetracked,
            _ => CheckinAnswer::NotNow,
        };
        self.checkin(answer);
    }

    fn checkin(&mut self, answer: CheckinAnswer) {
        let note = match answer {
            CheckinAnswer::OnTrack => "on_track",
            CheckinAnswer::Sidetracked => "sidetracked",
            CheckinAnswer::NotNow => "not_now",
        };
        self.checkins.done(self.world.now());
        self.close(Purpose::Checkin, 0);
        self.note(SessionEventKind::Checkin, "", note, None);
    }

    /// An event of the current session, written when the database lets.
    fn note(&mut self, kind: SessionEventKind, subject: &str, note: &str, until_ts: Option<i64>) {
        let Some(id) = self.machine.session().map(|s| s.id) else {
            return;
        };
        let event = event(self.world.now(), kind, subject, note, until_ts);
        self.events.push((id, event));
    }

    fn flush(&mut self) {
        while let Some((id, event)) = self.events.first() {
            if let Err(e) = self.record.add_event(*id, event) {
                log(&format!("focus: an event is not written yet: {e}"));
                self.retry_at = Some(self.world.now() + RETRY_MS);
                return;
            }
            self.events.remove(0);
        }
    }

    // ----- blocks -------------------------------------------------------------------------------

    fn policy(&self) -> Policy {
        Policy {
            list: self.running().and(self.list.clone()),
            exceptions: self.exceptions.clone(),
            limited: self.limited.iter().map(|l| l.subject.clone()).collect(),
        }
    }

    /// A window that came to the front.
    fn judge(&mut self, window: &AppWindow) {
        let policy = self.policy();
        if window.system || (policy.list.is_none() && policy.limited.is_empty()) {
            return;
        }
        let now = self.world.now();
        let action = match policy.app(&window.exe, now) {
            Verdict::Listed(Some(item)) => item.action,
            _ => BlockAction::Close,
        };
        let commands = self.blocker.window(&policy, window, action, now);
        self.block_commands(commands);
    }

    /// The application the user was asked to close may be gone; only a look tells.
    fn look_after_asked(&mut self) {
        let Some(hwnd) = self.ask_close.as_ref().map(|a| a.hwnd) else {
            return;
        };
        let state = self.world.closing(hwnd);
        if matches!(state, Closing::Gone | Closing::Hidden) {
            let now = self.world.now();
            let commands = self.blocker.checked(hwnd, state, now);
            self.block_commands(commands);
        }
    }

    /// An excluded application or website keeps its name to itself.
    fn recorded_name(&self, subject: &Subject) -> String {
        let settings = self.world.settings();
        let excluded = match subject.kind {
            ItemKind::App => settings
                .excluded_apps
                .iter()
                .any(|a| a.eq_ignore_ascii_case(&subject.name)),
            ItemKind::Site => settings
                .excluded_sites
                .iter()
                .any(|s| is_site(&subject.name, s)),
        };
        if excluded {
            EXCLUDED_NAME.to_string()
        } else {
            subject.name.clone()
        }
    }

    fn block_commands(&mut self, commands: Vec<blocker::Command>) {
        use blocker::Command as C;
        for command in commands {
            match command {
                C::Close(hwnd) => self.world.close(hwnd),
                C::Minimize(hwnd) => self.world.minimize(hwnd),
                C::Check { window, at } => self.checks.push((window, at)),
                C::AskOpen(mut apps) => {
                    // Just allowed ones are withdrawn by the next look at the policy.
                    let (policy, now) = (self.policy(), self.world.now());
                    apps.retain(|a| policy.app(&a.exe, now) != Verdict::Allowed);
                    if !apps.is_empty() {
                        self.withdraw();
                        self.show(texts::ask_open(&apps));
                        self.ask_open = apps;
                    }
                }
                C::AskClose { app, waiting } => {
                    self.withdraw();
                    let wait = self.world.settings().allow_wait_s;
                    self.show(texts::ask_close(&app, waiting, wait));
                    self.ask_close = Some(app);
                }
                C::Withdraw => self.withdraw(),
                C::Blocked(app) => {
                    let subject = app_subject(&app.exe);
                    let name = self.recorded_name(&subject);
                    self.note(SessionEventKind::Blocked, &name, "", None);
                    let asking = self.ask_close.is_some() || !self.ask_open.is_empty();
                    if !asking && !self.agreed.contains(&app.exe) {
                        self.show_blocked(&app.name, subject);
                    }
                }
                C::Kept(app) => {
                    let name = self.recorded_name(&app_subject(&app.exe));
                    self.note(SessionEventKind::Kept, &name, "", None);
                    self.kept.push(app.exe);
                }
            }
        }
    }

    /// Take back the block prompt, whichever it is: there is one at a time.
    fn withdraw(&mut self) {
        for purpose in [Purpose::AskOpen, Purpose::AskClose, Purpose::Block] {
            self.close(purpose, 0);
        }
        self.ask_open.clear();
        self.ask_close = None;
    }

    fn show_blocked(&mut self, name: &str, subject: Subject) {
        let by_limit = self.over_limit(&subject);
        let list = self.list.as_ref().filter(|_| !by_limit);
        let prompt = texts::blocked(
            name,
            list.map(|l| l.name.as_str()),
            self.machine.session(),
            self.world.settings().allow_wait_s,
        );
        self.blocked = Some(subject);
        self.show(prompt);
    }

    fn over_limit(&self, subject: &Subject) -> bool {
        self.limited.iter().any(|l| covers(&l.subject, subject))
    }

    fn allow(&mut self, subject: Subject, minutes: Option<u32>) -> Result<(), String> {
        if self.machine.session().is_none() && !self.over_limit(&subject) {
            return Err("No session is running.".into());
        }
        let now = self.world.now();
        let until_ts = minutes.map(|m| now + i64::from(m) * 60_000);
        let name = self.recorded_name(&subject);
        self.note(SessionEventKind::Allowed, &name, "", until_ts);
        self.exceptions.retain(|e| e.subject != subject);
        self.exceptions.push(Exception { subject, until_ts });
        self.close(Purpose::Block, 0);
        Ok(())
    }

    /// Say once per session that websites are not blocked in this browser.
    fn uncovered(&mut self, browser: &str) {
        if !self.uncovered_told && self.running().is_some() && self.policy().wants_sites() {
            self.uncovered_told = true;
            self.show(texts::uncovered(browser));
        }
    }

    /// The tracker looks at a browser at its next change: the one in front now is looked at here.
    fn check_front_browser(&mut self) {
        let Some(front) = self.world.open_windows().into_iter().next() else {
            return;
        };
        let exe = front.exe.as_str();
        let without = OTHER_BROWSERS.contains(&exe)
            || (BROWSERS.contains(&exe) && !self.world.browsers().iter().any(|b| b == exe));
        if without {
            self.uncovered(&front.name);
        }
    }

    fn browser(&mut self, from: FromBrowser) {
        match from {
            FromBrowser::Blocked { host } => {
                let name = self.recorded_name(&site(&host));
                self.note(SessionEventKind::Blocked, &name, "", None);
            }
            FromBrowser::Allow { host, minutes } => {
                self.record.actor(None);
                noted(self.allow(site(&host), minutes));
            }
            FromBrowser::Tab { .. } | FromBrowser::Blurred => {}
        }
    }

    fn sync_block(&mut self, now: i64) {
        let policy = self.policy();
        let active = policy.list.is_some() || !policy.limited.is_empty();
        let wanted = active.then(|| policy.clone());
        // Also after an exception began or ended: questions about what is allowed now go.
        if wanted != self.block {
            if self.block.is_none() && self.ready && policy.wants_sites() {
                self.check_front_browser();
            }
            let commands = if active {
                let open = self.world.open_windows();
                self.blocker.begin(&policy, &open, &self.kept, now)
            } else {
                self.checks.clear();
                self.withdraw();
                self.blocker.end()
            };
            self.block = wanted;
            self.block_commands(commands);
        }
        self.world
            .want_windows(self.block.is_some() && !policy.ignores_apps());

        let mut sites = policy.sites();
        if sites.is_free() {
            sites = SitePolicy::default();
        } else {
            if let Some(s) = self.running() {
                sites.intention = s.intention.clone();
                sites.left = s
                    .goals
                    .iter()
                    .filter(|g| g.done_ts.is_none())
                    .map(|g| g.text.clone())
                    .collect();
                sites.ends_ts = s.ends_ts;
            }
            sites.allow_wait_s = self.world.settings().allow_wait_s;
        }
        self.world.site_policy(sites);
    }

    // ----- breaks, check-ins, limits ------------------------------------------------------------

    fn checkin_every(&self, s: &Session) -> Option<i64> {
        let every = s
            .options
            .checkin_every_ms
            .unwrap_or_else(|| i64::from(self.world.settings().checkin_every_min) * 60_000);
        (every > 0).then_some(every)
    }

    /// Tell the clocks of breaks and check-ins what the session does now.
    fn sync_session(&mut self, now: i64) {
        let known = self
            .machine
            .session()
            .map(|s| (s.id, s.status, s.resumed_ts, s.options.clone()));
        if known != self.known {
            let was_running = matches!(self.known, Some((_, SessionStatus::Running, ..)));
            match self.machine.session() {
                Some(s) if s.status == SessionStatus::Running => {
                    let every = self.checkin_every(s);
                    let (focused, from) = (s.focused_ms, s.resumed_ts.unwrap_or(now));
                    self.checkins.running(every, focused, from);
                    if !was_running {
                        self.breaks.working(now);
                        self.close(Purpose::BreakOver, 0);
                        self.close(Purpose::PausedAway, 0);
                    }
                }
                Some(s) => {
                    let at = s.paused_ts.unwrap_or(now);
                    self.checkins.stopped();
                    self.breaks.resting(at);
                    self.close(Purpose::Checkin, 0);
                    self.close(Purpose::Break, 0);
                }
                None => self.checkins.stopped(),
            }
            self.known = known;
            self.load_list();
        }
        let settings = self.world.settings().breaks;
        let session = self.machine.session();
        let every = match session.and_then(|s| s.options.break_every_ms) {
            Some(every) => every,
            None if session.is_some() || settings.always => i64::from(settings.every_min) * 60_000,
            None => 0,
        };
        let rule = Rule {
            every_ms: (every > 0).then_some(every),
            break_ms: self.break_ms(),
        };
        if rule != self.break_rule {
            self.break_rule = rule;
            self.breaks.set_rule(rule, now);
        }
    }

    /// When a break is to be suggested; `None` also when it was.
    fn break_due(&self) -> Option<i64> {
        let paused = self
            .machine
            .session()
            .is_some_and(|s| s.status == SessionStatus::Paused);
        self.breaks
            .due()
            .filter(|due| !paused && !self.suspended && self.break_asked != Some(*due))
    }

    fn checkin_due(&self) -> Option<i64> {
        self.checkins
            .due()
            .filter(|_| !self.suspended && self.running().is_some())
    }

    fn suggest(&mut self, now: i64) {
        if let Some(due) = self.break_due().filter(|t| *t <= now) {
            self.break_asked = Some(due);
            self.break_asked_at = Some(now);
            let worked = self.breaks.worked_ms(now);
            let session = self.machine.session();
            let prompt = texts::take_a_break(session, worked);
            match session.map(|s| s.id) {
                Some(id) => self.show_goals(prompt, id),
                None => self.show(prompt),
            }
            self.note(SessionEventKind::Break, "", "suggested", None);
        }
        if self.checkin_due().is_some_and(|t| t <= now) {
            let near = self
                .break_asked_at
                .is_some_and(|t| now - t < CHECKIN_APART_MS)
                || self
                    .break_due()
                    .is_some_and(|t| t <= now + CHECKIN_APART_MS);
            if !near && let Some(s) = self.running() {
                let (prompt, id) = (texts::checkin(s), s.id);
                self.show_goals(prompt, id);
                self.note(SessionEventKind::Checkin, "", "asked", None);
            }
            self.checkins.done(now);
        }
    }

    fn sorted_project(&self, a: &Activity) -> Option<i64> {
        self.sorter
            .sort(a.ts, &a.app, &a.app_name, &a.title, &a.site)
            .map(|s| s.project_id)
    }

    fn matches(&self, goal: &TimeGoal, a: &Activity) -> bool {
        match goal.field {
            GoalField::App => a.app.eq_ignore_ascii_case(&goal.value),
            GoalField::Site => !a.site.is_empty() && is_site(&a.site, &goal.value),
            GoalField::Project => self
                .sorted_project(a)
                .is_some_and(|id| id.to_string() == goal.value),
        }
    }

    fn activity(&mut self, a: Activity) {
        let project = self.sorted_project(&a);
        if self
            .projects
            .iter()
            .any(|p| p.is_break && Some(p.id) == project)
        {
            self.breaks.resting(a.ts);
        } else {
            self.breaks.working(a.ts);
        }
        let counting: Vec<i64> = self
            .goals
            .iter()
            .filter(|g| is_limit(g) && self.matches(g, &a))
            .map(|g| g.id)
            .collect();
        self.activity = Some(a);
        // Reading the time is costly: only when a period begins to count for a limit.
        if counting != self.counting {
            self.counting = counting;
            if self.counting.is_empty() {
                self.limit_at = None;
            } else {
                let now = self.world.now();
                self.look_at_limits(now);
            }
        }
    }

    /// Announce and keep away what has reached its limit, and find when the next one would.
    fn look_at_limits(&mut self, now: i64) {
        (self.limit_at, self.period_ends) = (None, None);
        if !self.goals.iter().any(is_limit) {
            self.limited.clear();
            return;
        }
        let Some(progress) = noted(self.record.progress(now)) else {
            self.limit_at = Some(now + LIMIT_LOOK_MS);
            return;
        };
        let mut limited = Vec::new();
        for p in progress
            .iter()
            .filter(|p| p.goal.direction == GoalDirection::AtMost)
        {
            if !p.reached {
                if self
                    .activity
                    .as_ref()
                    .is_some_and(|a| self.matches(&p.goal, a))
                {
                    let at = now + (p.goal.ms - p.used_ms).max(LIMIT_LOOK_MS);
                    self.limit_at = Some(self.limit_at.map_or(at, |t| t.min(at)));
                }
                continue;
            }
            let kind = match p.goal.field {
                GoalField::App => Some(ItemKind::App),
                GoalField::Site => Some(ItemKind::Site),
                GoalField::Project => None,
            };
            let kept_away = kind.filter(|_| p.goal.block);
            if let Some(kind) = kept_away {
                limited.push(Limited {
                    goal_id: p.goal.id,
                    subject: Subject {
                        kind,
                        name: p.goal.value.to_lowercase(),
                    },
                    to_ts: p.to_ts,
                });
            }
            if p.to_ts > now {
                self.period_ends = Some(self.period_ends.map_or(p.to_ts, |t| t.min(p.to_ts)));
            }
            // When it cannot be noted, telling twice is better than not at all.
            if self.announced.insert((p.goal.id, p.from_ts))
                && noted(self.record.limit_told(p.goal.id, p.from_ts)).unwrap_or(true)
            {
                let wait = self.world.settings().allow_wait_s;
                self.show(texts::limit(p.goal.id, &p.name, kept_away.is_some(), wait));
            }
        }
        // Without a session an exception lasts as long as the limit it is from.
        if self.machine.session().is_none() {
            self.exceptions
                .retain(|e| limited.iter().any(|l| covers(&l.subject, &e.subject)));
        }
        self.limited = limited;
    }

    // ----- time ---------------------------------------------------------------------------------

    fn check_clock(&mut self) {
        let (now, ticks) = (self.world.now(), self.world.ticks());
        let by = (now - self.anchor.0) - (ticks - self.anchor.1);
        self.anchor = (now, ticks);
        if by.abs() < CLOCK_JUMP_MS {
            return;
        }
        self.machine.shift(by);
        for e in &mut self.exceptions {
            e.until_ts = e.until_ts.map(|t| t + by);
        }
        for check in &mut self.checks {
            check.1 += by;
        }
        self.break_asked_at = self.break_asked_at.map(|t| t + by);
        // The check-in clock is told the moved times again.
        self.known = None;
    }

    /// The user can be asked or have something started: unlocked, awake and not away.
    fn user_here(&self, now: i64) -> bool {
        let idle = i64::from(self.world.settings().idle_after_s) * 1000;
        !self.suspended && (now - self.world.last_input() < idle || self.held_present(now))
    }

    fn held_present(&self, now: i64) -> bool {
        let settings = self.world.settings();
        let limit = i64::from(settings.presence_limit_min) * 60_000;
        settings.presence && now - self.world.last_input() < limit && self.world.held_present()
    }

    fn note_seen(&mut self) {
        let Some(s) = self.machine.session() else {
            return;
        };
        if s.status == SessionStatus::Running && s.ends_ts.is_none() {
            let id = s.id;
            noted(self.record.seen(id, self.machine.seen()));
        }
    }

    fn planned_tick(&mut self, now: i64) {
        if self.plan_wake.is_some_and(|t| t <= now) {
            self.load_plans(now);
        }
        if !self.planned.due(now, false).is_empty() {
            self.record_due(now);
        }
        if self.machine.session().is_none()
            && self.planned.waiting(now).is_some()
            && self.user_here(now)
            && let Some(missed) = self.planned.offer(now)
        {
            let minute = self
                .planned
                .schedules
                .iter()
                .find(|s| s.id == missed.schedule_id)
                .map_or(0, |s| s.start_minute);
            self.show(texts::missed(&missed, minute));
        }
        self.plan_wake = self.planned.next_wake(now, (self.midnight_after)(now));
    }

    /// Start what is on time and free to start, record the rest as missed.
    fn record_due(&mut self, now: i64) {
        let free = self.machine.session().is_none() && self.user_here(now);
        self.record.actor(None);
        for due in self.planned.due(now, free) {
            let written = match due {
                Due::Start { schedule_id, day } => {
                    let new = self
                        .planned
                        .schedules
                        .iter()
                        .find(|s| s.id == schedule_id)
                        .map(|s| s.session.clone());
                    let from = StartedBy {
                        schedule: Some((schedule_id, day)),
                        ..StartedBy::default()
                    };
                    new.map_or(Ok(()), |new| self.begin(&new, from))
                }
                Due::Miss { schedule_id, day } => {
                    self.record.mark(schedule_id, day, Some(DayState::Missed))
                }
            };
            if let Err(e) = written {
                log(&format!(
                    "focus: a planned session is not recorded yet: {e}"
                ));
                self.retry_at = Some(now + RETRY_MS);
            }
        }
        self.load_plans(now);
    }

    /// Do what is due and bring everything that follows from the state up to date.
    pub(super) fn tick(&mut self) {
        self.check_clock();
        let now = self.world.now();
        self.retry_at = None;

        let mut look = Look::default();
        let looked = !self.suspended && self.machine.needs_look(now);
        if looked {
            look = Look {
                last_input: self.world.last_input(),
                there: self.held_present(now),
            };
        }
        self.settle(now, look);
        if looked {
            self.note_seen();
        }
        self.planned_tick(now);
        self.sync_session(now);

        if self.limit_at.is_some_and(|t| t <= now) || self.period_ends.is_some_and(|t| t <= now) {
            self.look_at_limits(now);
        }
        let over = |e: &Exception| e.until_ts.is_some_and(|t| t <= now);
        self.exceptions.retain(|e| !over(e));
        self.sync_block(now);
        let due: Vec<isize> = self
            .checks
            .iter()
            .filter(|c| c.1 <= now)
            .map(|c| c.0)
            .collect();
        self.checks.retain(|c| c.1 > now);
        for window in due {
            let state = self.world.closing(window);
            let commands = self.blocker.checked(window, state, now);
            self.block_commands(commands);
        }
        self.suggest(now);
        self.flush();

        let wanted = self.machine.waiting_return()
            || (self.machine.session().is_none() && self.planned.waiting(now).is_some());
        self.world.want_input(wanted);
        self.publish(now);
    }

    /// The next moment something is due; `None` waits for a message.
    pub(super) fn next_wake(&self) -> Option<i64> {
        let now = self.world.now();
        [
            self.machine.next_wake(now),
            self.plan_wake,
            self.checks.iter().map(|c| c.1).min(),
            self.exceptions.iter().filter_map(|e| e.until_ts).min(),
            self.break_due(),
            self.checkin_due(),
            self.limit_at,
            self.period_ends,
            self.retry_at,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn publish(&mut self, now: i64) {
        let current = self.machine.session().map(|s| CurrentSession {
            left_ms: s.left_at(now),
            focused_ms: s.focused_at(now),
            project: s
                .project_id
                .and_then(|id| self.projects.iter().find(|p| p.id == id))
                .map(|p| p.name.clone()),
            list: self.list.as_ref().map(|l| ListName {
                id: l.id,
                name: l.name.clone(),
                mode: l.mode,
            }),
            break_due_ts: self
                .breaks
                .due()
                .filter(|_| s.status == SessionStatus::Running),
            session: s.clone(),
        });
        let status = FocusStatus {
            current,
            finished: self.machine.finished(now).cloned(),
            missed: self.planned.missed(now),
            next: self.planned.next(now),
            limited: self.limited.iter().map(|l| l.subject.clone()).collect(),
            browsers: self.browsers.clone(),
        };
        // The times left move by themselves; they are no news.
        let mut news = status.clone();
        if let Some(c) = &mut news.current {
            (c.left_ms, c.focused_ms) = (None, 0);
        }
        if self.published.as_ref() != Some(&news) {
            self.published = Some(news);
            self.world.status(status);
        }
    }
}

/// A time goal that can be reached.
fn is_limit(goal: &TimeGoal) -> bool {
    goal.enabled && goal.direction == GoalDirection::AtMost
}

/// A website's limit counts for its subdomains.
fn covers(limit: &Subject, subject: &Subject) -> bool {
    limit.kind == subject.kind
        && match limit.kind {
            ItemKind::App => limit.name == subject.name,
            ItemKind::Site => is_site(&subject.name, &limit.name),
        }
}

fn app_subject(exe: &str) -> Subject {
    Subject {
        kind: ItemKind::App,
        name: exe.to_string(),
    }
}

fn event(
    ts: i64,
    kind: SessionEventKind,
    subject: &str,
    note: &str,
    until_ts: Option<i64>,
) -> NewEvent {
    NewEvent {
        ts,
        kind,
        subject: subject.to_string(),
        note: note.to_string(),
        until_ts,
    }
}

/// A failure that changes nothing for the caller: into the log.
fn noted<T>(result: Result<T, String>) -> Option<T> {
    result.map_err(|e| log(&format!("focus: {e}"))).ok()
}

#[cfg(test)]
#[path = "thread_tests.rs"]
mod tests;
