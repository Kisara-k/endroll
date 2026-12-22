//! The countdown host: the engine of the lifted `end-countdown` crate, a clock, the blink state
//! of a finished countdown and the announcements that wait for the tray icon.
//!
//! The host is plain data behind one mutex in [`crate::shared::Shared`]. Its methods never
//! block: they do no I/O, so they are safe to call under that lock. Saving the state file and
//! showing anything is done by the callers after they have released the lock (see the design
//! notes in `docs/plans/m4-endroll.md`).

use std::collections::VecDeque;
use std::path::Path;

use end_core::countdown::indicator::{IndicatorInput, Visual};
use end_core::countdown::scheduler::{self, WakeInputs};
use end_core::countdown::settings::IndicatorStyle;
use end_core::countdown::timer::{
    Clock, Engine, MAX_DURATION_MS, PersistedEngine, SystemClock, TimerCommand, TimerId, TimerState,
};
use end_core::ipc::{CountdownAction, CountdownPhase, CountdownView};

use crate::log::log;

/// Blinking of a finished countdown: half a period on, half off.
pub const BLINK_PERIOD_MS: u64 = 500;
/// A finished countdown blinks for at most this long.
pub const BLINK_DURATION_MS: u64 = 60_000;
/// Names are cut to this many characters.
pub const MAX_NAME_CHARS: usize = 40;
/// Announcements kept while the tray icon does not exist (Explorer is not running).
const MAX_QUEUED: usize = 32;

/// A countdown that finished and has not been announced yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub id: TimerId,
    pub name: String,
    pub duration_ms: u64,
    /// It ended while the recorder was not running.
    pub while_closed: bool,
}

/// The countdown the tray shows, in the words the tray needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub id: TimerId,
    /// The name as shown; "Timer" when it has none.
    pub name: String,
    pub phase: CountdownPhase,
    /// Negative while counting past zero.
    pub remaining_ms: i64,
    pub duration_ms: u64,
    pub overtime: bool,
}

pub struct Host<C: Clock = SystemClock> {
    engine: Engine,
    clock: C,
    /// When the shown countdown finished, for the blink (monotonic ms).
    blink_start: Option<u64>,
    announcements: VecDeque<Announcement>,
    /// Counts snapshots, so that two threads saving at once keep the newer one.
    saves: u64,
}

impl Host<SystemClock> {
    pub fn system() -> Self {
        Self::new(SystemClock::new())
    }
}

impl<C: Clock> Host<C> {
    /// A host without countdowns.
    pub fn new(clock: C) -> Self {
        Self {
            engine: Engine::new(&clock),
            clock,
            blink_start: None,
            announcements: VecDeque::new(),
            saves: 0,
        }
    }

    /// First run: "Focus" (25 minutes) and "Short break" (5 minutes).
    pub fn with_defaults(clock: C) -> Self {
        let mut host = Self::new(clock);
        host.engine.add("Focus", 25 * 60_000);
        host.engine.add("Short break", 5 * 60_000);
        host
    }

    /// Rebuild from the state file. Countdowns that ended while the recorder was off come back
    /// finished and are queued for one announcement; the last of them is shown.
    pub fn from_persisted(persisted: PersistedEngine, clock: C) -> Self {
        let (engine, expired) = Engine::restore(persisted, &clock);
        let mut host = Self {
            engine,
            clock,
            blink_start: None,
            announcements: VecDeque::new(),
            saves: 0,
        };
        for id in expired {
            host.announce(id, true);
        }
        host
    }

    fn now(&self) -> u64 {
        self.clock.mono_ms()
    }

    fn announce(&mut self, id: TimerId, while_closed: bool) {
        let Some(t) = self.engine.get(id) else {
            return;
        };
        let announcement = Announcement {
            id,
            name: display_name(&t.spec.name),
            duration_ms: t.spec.duration_ms,
            while_closed,
        };
        // The finished countdown is the one to look at.
        self.engine.set_active(id);
        self.blink_start = Some(self.now());
        if self.announcements.len() >= MAX_QUEUED {
            self.announcements.pop_front();
        }
        self.announcements.push_back(announcement);
    }

    // ----- changes --------------------------------------------------------------------------

    /// Apply one change from the pipe or the tray. Rules: [`CountdownAction`].
    pub fn apply(&mut self, action: &CountdownAction) -> Result<(), String> {
        let now = self.now();
        match action {
            CountdownAction::Add {
                name,
                duration_ms,
                start,
            } => {
                let id = self.engine.add(&cut_name(name), *duration_ms);
                if *start {
                    self.engine.command(id, TimerCommand::Start, now);
                    self.engine.set_active(id);
                    self.blink_start = None;
                }
            }
            CountdownAction::Update {
                id,
                name,
                duration_ms,
                repeat,
                overtime,
            } => {
                self.require(*id)?;
                self.engine
                    .update_spec(*id, &cut_name(name), *duration_ms, *repeat, *overtime);
                self.settle_blink();
            }
            CountdownAction::Remove { id } => {
                self.require(*id)?;
                self.engine.remove(*id);
                self.announcements.retain(|a| a.id != *id);
                self.settle_blink();
            }
            CountdownAction::Command { id, command } => {
                self.require(*id)?;
                let command = match command {
                    // The wire value is not trusted: an absurd amount must not overflow.
                    TimerCommand::AddTime(ms) => TimerCommand::AddTime((*ms).min(MAX_DURATION_MS)),
                    other => *other,
                };
                self.engine.command(*id, command, now);
                self.settle_blink();
            }
            CountdownAction::Show { id } => {
                self.require(*id)?;
                self.engine.set_active(*id);
                self.settle_blink();
            }
        }
        Ok(())
    }

    fn require(&self, id: TimerId) -> Result<(), String> {
        if self.engine.get(id).is_some() {
            Ok(())
        } else {
            Err(format!("There is no countdown with id {id}."))
        }
    }

    /// Acknowledging a finished countdown (or showing another one) ends the blink.
    fn settle_blink(&mut self) {
        if !self.engine.active().is_some_and(|t| t.is_finished()) {
            self.blink_start = None;
        }
    }

    /// Start or pause the shown countdown (shortcut, middle click, left click). A finished or
    /// idle one starts, a running one pauses, a paused one resumes.
    pub fn toggle_shown(&mut self) -> Result<(), String> {
        let Some(shown) = self.shown() else {
            return Err("There are no countdowns.".into());
        };
        let command = match shown.phase {
            CountdownPhase::Idle | CountdownPhase::Finished => TimerCommand::Start,
            CountdownPhase::Running => TimerCommand::Pause,
            CountdownPhase::Paused => TimerCommand::Resume,
        };
        self.apply(&CountdownAction::Command {
            id: shown.id,
            command,
        })
    }

    /// Start a preset and show it. A countdown with the same name and duration that is idle or
    /// finished is reused (so repeating a preset does not pile up copies), else a new one is
    /// added. Returns the countdown it had to add.
    pub fn quick_start(&mut self, name: &str, duration_ms: u64) -> Option<CountdownView> {
        let name = cut_name(name);
        let duration_ms =
            duration_ms.clamp(end_core::countdown::timer::MIN_DURATION_MS, MAX_DURATION_MS);
        let reusable = self
            .engine
            .timers()
            .iter()
            .find(|t| {
                t.spec.name == name
                    && t.spec.duration_ms == duration_ms
                    && matches!(t.state, TimerState::Idle | TimerState::Finished { .. })
            })
            .map(|t| t.spec.id);
        let id = reusable.unwrap_or_else(|| self.engine.add(&name, duration_ms));
        let now = self.now();
        self.engine.command(id, TimerCommand::Restart, now);
        self.engine.set_active(id);
        self.blink_start = None;
        if reusable.is_some() {
            return None;
        }
        self.views().into_iter().find(|v| v.id == id)
    }

    // ----- time -----------------------------------------------------------------------------

    /// Detect countdowns that reached zero, queue their announcements and return their ids.
    /// The caller must not call this while the machine sleeps (see [`Host::resume`]).
    pub fn tick(&mut self) -> Vec<TimerId> {
        let events = self.engine.tick(&self.clock);
        let mut ids = Vec::new();
        for event in events {
            let end_core::countdown::timer::TimerEvent::Finished(id) = event;
            self.announce(id, false);
            ids.push(id);
        }
        ids
    }

    /// The machine woke up: time that passed on the wall clock only is taken off the running
    /// deadlines. Call before the first [`Host::tick`] after the wake.
    pub fn resume(&mut self) {
        self.engine.resume_from_suspend(&self.clock);
    }

    /// The announcements waiting for the tray, oldest first.
    pub fn take_announcements(&mut self) -> Vec<Announcement> {
        self.announcements.drain(..).collect()
    }

    pub fn has_announcements(&self) -> bool {
        !self.announcements.is_empty()
    }

    // ----- views ----------------------------------------------------------------------------

    /// Every countdown as the pipe shows it. Times come from the wall clock at this moment.
    pub fn views(&self) -> Vec<CountdownView> {
        let mono = self.now() as i64;
        let wall = self.clock.wall_ms();
        let active = self.engine.active_id();
        self.engine
            .timers()
            .iter()
            .map(|t| {
                let (phase, ends_ts) = match t.state {
                    TimerState::Idle => (CountdownPhase::Idle, None),
                    TimerState::Paused { .. } => (CountdownPhase::Paused, None),
                    TimerState::Running { deadline } => {
                        (CountdownPhase::Running, Some(wall + deadline as i64 - mono))
                    }
                    TimerState::Finished { deadline } => (
                        CountdownPhase::Finished,
                        Some(wall + deadline as i64 - mono),
                    ),
                };
                CountdownView {
                    id: t.spec.id,
                    name: t.spec.name.clone(),
                    duration_ms: t.spec.duration_ms,
                    repeat: t.spec.repeat,
                    overtime: t.spec.overtime,
                    phase,
                    remaining_ms: t.remaining_ms(mono as u64),
                    ends_ts,
                    shown: Some(t.spec.id) == active,
                }
            })
            .collect()
    }

    /// The countdown the tray shows, if there is any.
    pub fn shown(&self) -> Option<Shown> {
        let now = self.now();
        let t = self.engine.active()?;
        Some(Shown {
            id: t.spec.id,
            name: display_name(&t.spec.name),
            phase: phase_of(t.state),
            remaining_ms: t.remaining_ms(now),
            duration_ms: t.spec.duration_ms,
            overtime: t.spec.overtime,
        })
    }

    /// Whether the finished countdown is blinking now.
    pub fn blinking(&self, blink_enabled: bool) -> bool {
        let now = self.now();
        blink_enabled
            && self
                .blink_start
                .is_some_and(|s| now < s.saturating_add(BLINK_DURATION_MS))
            && self.engine.active().is_some_and(|t| t.is_finished())
    }

    fn blink_on(&self, blink_enabled: bool) -> bool {
        match self.blink_start {
            Some(s) if self.blinking(blink_enabled) => {
                (self.now().saturating_sub(s) / BLINK_PERIOD_MS).is_multiple_of(2)
            }
            _ => true,
        }
    }

    /// What the indicator draws for the shown countdown. `None` without countdowns.
    pub fn indicator_input(&self, blink_enabled: bool) -> Option<IndicatorInput> {
        let now = self.now();
        let t = self.engine.active()?;
        Some(IndicatorInput {
            visual: visual_of(t.state),
            remaining_ms: t.remaining_ms(now),
            total_ms: t.spec.duration_ms,
            blink_on: self.blink_on(blink_enabled),
        })
    }

    /// Milliseconds until the host must be ticked or the icon drawn again; `None` when nothing
    /// runs or blinks (no timer is then armed, N1). With `deadlines_only` (the session is
    /// locked or the display is off) only the end of a running countdown counts.
    pub fn next_wake_ms(
        &self,
        style: &IndicatorStyle,
        icon_size: u32,
        deadlines_only: bool,
    ) -> Option<u64> {
        let now = self.now();
        if deadlines_only {
            return self
                .engine
                .next_deadline()
                .map(|deadline| deadline.saturating_sub(now));
        }
        let mut best = scheduler::next_wakeup_ms(&WakeInputs {
            engine: &self.engine,
            now_mono: now,
            style,
            icon_size,
            active: self.indicator_input(style.blink_finished),
            // The blink is aligned to its own phase below.
            blinking: false,
            window_visible: false,
        });
        if self.blinking(style.blink_finished) {
            let start = self.blink_start.unwrap_or(now);
            let elapsed = now.saturating_sub(start);
            let to_toggle = BLINK_PERIOD_MS - elapsed % BLINK_PERIOD_MS;
            let to_end = (start + BLINK_DURATION_MS).saturating_sub(now);
            let d = to_toggle.min(to_end.max(1));
            best = Some(best.map_or(d, |b| b.min(d)));
        }
        best
    }

    // ----- persistence ----------------------------------------------------------------------

    /// The state to write, with a number that grows with every call.
    pub fn snapshot(&mut self) -> (u64, PersistedEngine) {
        self.saves += 1;
        (self.saves, self.engine.snapshot(&self.clock))
    }
}

fn phase_of(state: TimerState) -> CountdownPhase {
    match state {
        TimerState::Idle => CountdownPhase::Idle,
        TimerState::Running { .. } => CountdownPhase::Running,
        TimerState::Paused { .. } => CountdownPhase::Paused,
        TimerState::Finished { .. } => CountdownPhase::Finished,
    }
}

fn visual_of(state: TimerState) -> Visual {
    match state {
        TimerState::Idle => Visual::Idle,
        TimerState::Running { .. } => Visual::Running,
        TimerState::Paused { .. } => Visual::Paused,
        TimerState::Finished { .. } => Visual::Finished,
    }
}

/// Trimmed and cut to [`MAX_NAME_CHARS`] characters.
fn cut_name(name: &str) -> String {
    name.trim().chars().take(MAX_NAME_CHARS).collect()
}

pub fn display_name(name: &str) -> String {
    if name.is_empty() {
        "Timer".to_string()
    } else {
        name.to_string()
    }
}

/// `m:ss`, or `h:mm:ss` from one hour on; a minus sign for overtime. Rounded up, so a
/// countdown never reads zero before it has finished.
pub fn clock_text(ms: i64) -> String {
    let secs = (ms.abs() + 999) / 1000;
    let sign = if ms < 0 { "-" } else { "" };
    if secs >= 3600 {
        format!(
            "{sign}{}:{:02}:{:02}",
            secs / 3600,
            (secs % 3600) / 60,
            secs % 60
        )
    } else {
        format!("{sign}{}:{:02}", secs / 60, secs % 60)
    }
}

pub fn duration_text(ms: u64) -> String {
    clock_text(ms as i64)
}

/// The shown countdown in a few words, for the tooltip and the menu.
pub fn status_text(shown: &Shown) -> String {
    let name = &shown.name;
    match shown.phase {
        CountdownPhase::Idle => format!("{name}: ready ({})", duration_text(shown.duration_ms)),
        CountdownPhase::Running => format!("{name}: {} left", clock_text(shown.remaining_ms)),
        CountdownPhase::Paused => {
            format!("{name}: paused, {} left", clock_text(shown.remaining_ms))
        }
        CountdownPhase::Finished if shown.overtime => {
            format!("{name}: finished, +{}", clock_text(-shown.remaining_ms))
        }
        CountdownPhase::Finished => format!("{name}: finished"),
    }
}

// ----- the state file -----------------------------------------------------------------------

/// Read the state file. A missing file is the first run and yields the default countdowns. A
/// file that cannot be read is renamed to `countdowns.json.bad`, logged and replaced by the
/// default, so one bad write never costs the recorder its countdowns for good.
pub fn load_host(path: &Path) -> Host {
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<PersistedEngine>(&bytes) {
            Ok(persisted) => Host::from_persisted(persisted, SystemClock::new()),
            Err(e) => {
                log(&format!(
                    "countdowns file could not be read, starting over: {e}"
                ));
                set_aside(path);
                Host::with_defaults(SystemClock::new())
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Host::with_defaults(SystemClock::new())
        }
        Err(e) => {
            log(&format!(
                "countdowns file could not be read, starting over: {e}"
            ));
            set_aside(path);
            Host::with_defaults(SystemClock::new())
        }
    }
}

fn set_aside(path: &Path) {
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    if let Err(e) = std::fs::rename(path, &bad) {
        log(&format!("countdowns file could not be set aside: {e}"));
    }
}

/// Write the state file through a temporary file, so a reader never sees half of it.
pub fn write_state(path: &Path, state: &PersistedEngine) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(state)?;
    end_core::storage::write_atomic(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use end_core::countdown::timer::{ManualClock, PersistedState};

    const WALL: i64 = 1_700_000_000_000;

    fn host() -> Host<ManualClock> {
        Host::with_defaults(ManualClock::new(10_000, WALL))
    }

    fn add(name: &str, duration_ms: u64, start: bool) -> CountdownAction {
        CountdownAction::Add {
            name: name.into(),
            duration_ms,
            start,
        }
    }

    fn command(id: u64, command: TimerCommand) -> CountdownAction {
        CountdownAction::Command { id, command }
    }

    fn phase(h: &Host<ManualClock>, id: u64) -> CountdownPhase {
        h.views().iter().find(|v| v.id == id).unwrap().phase
    }

    #[test]
    fn countdown_first_run_has_focus_and_short_break() {
        let h = host();
        let views = h.views();
        let names: Vec<_> = views
            .iter()
            .map(|v| (v.name.as_str(), v.duration_ms))
            .collect();
        assert_eq!(names, vec![("Focus", 1_500_000), ("Short break", 300_000)]);
        assert!(views.iter().all(|v| v.phase == CountdownPhase::Idle));
        assert!(views[0].shown && !views[1].shown);
    }

    #[test]
    fn countdown_add_gives_the_highest_id_cuts_the_name_and_can_start_and_show() {
        let mut h = host();
        h.apply(&add(&"x".repeat(60), 60_000, false)).unwrap();
        let views = h.views();
        let last = views.last().unwrap();
        assert_eq!(last.id, views.iter().map(|v| v.id).max().unwrap());
        assert_eq!(last.name.chars().count(), 40);
        assert_eq!(last.phase, CountdownPhase::Idle);
        assert!(
            !last.shown,
            "adding alone does not change what the tray shows"
        );

        h.apply(&add("  Tea ", 180_000, true)).unwrap();
        let views = h.views();
        let tea = views.last().unwrap();
        assert_eq!(tea.name, "Tea");
        assert_eq!(tea.phase, CountdownPhase::Running);
        assert!(tea.shown);
        assert_eq!(views.iter().filter(|v| v.shown).count(), 1);
    }

    #[test]
    fn countdown_unknown_id_is_an_error_and_a_no_op_command_is_ok() {
        let mut h = host();
        let before = h.views();
        for action in [
            command(99, TimerCommand::Start),
            CountdownAction::Remove { id: 99 },
            CountdownAction::Show { id: 99 },
            CountdownAction::Update {
                id: 99,
                name: "x".into(),
                duration_ms: 1000,
                repeat: false,
                overtime: false,
            },
        ] {
            let message = h.apply(&action).unwrap_err();
            assert!(message.contains("99"), "{message}");
        }
        assert_eq!(h.views(), before);
        // Pausing an idle countdown changes nothing and is not an error.
        h.apply(&command(1, TimerCommand::Pause)).unwrap();
        assert_eq!(h.views(), before);
    }

    #[test]
    fn countdown_commands_run_pause_resume_and_finish_with_the_wall_clock_end() {
        let mut h = host();
        h.apply(&add("Short", 10_000, false)).unwrap();
        let id = h.views().last().unwrap().id;
        h.apply(&command(id, TimerCommand::Start)).unwrap();
        let v = h.views().into_iter().find(|v| v.id == id).unwrap();
        assert_eq!((v.remaining_ms, v.ends_ts), (10_000, Some(WALL + 10_000)));
        h.clock.advance(4_000);
        let v = h.views().into_iter().find(|v| v.id == id).unwrap();
        assert_eq!((v.remaining_ms, v.ends_ts), (6_000, Some(WALL + 10_000)));
        h.apply(&command(id, TimerCommand::Pause)).unwrap();
        let v = h.views().into_iter().find(|v| v.id == id).unwrap();
        assert_eq!((v.phase, v.ends_ts), (CountdownPhase::Paused, None));
        h.apply(&command(id, TimerCommand::Resume)).unwrap();
        h.clock.advance(6_000);
        assert_eq!(h.tick(), vec![id]);
        let v = h.views().into_iter().find(|v| v.id == id).unwrap();
        assert_eq!(v.phase, CountdownPhase::Finished);
        assert_eq!(v.remaining_ms, 0);
        assert_eq!(v.ends_ts, Some(WALL + 10_000), "when it reached zero");
        assert_eq!(h.tick(), Vec::<u64>::new(), "announced once");
        // Dismiss: stop goes back to idle.
        h.apply(&command(id, TimerCommand::Stop)).unwrap();
        assert_eq!(phase(&h, id), CountdownPhase::Idle);
    }

    #[test]
    fn countdown_update_with_a_new_duration_goes_back_to_idle_but_a_new_name_does_not() {
        let mut h = host();
        h.apply(&command(1, TimerCommand::Start)).unwrap();
        let update = |name: &str, duration_ms: u64| CountdownAction::Update {
            id: 1,
            name: name.into(),
            duration_ms,
            repeat: true,
            overtime: true,
        };
        h.apply(&update("Deep work", 1_500_000)).unwrap();
        let v = &h.views()[0];
        assert_eq!(
            (v.name.as_str(), v.phase, v.repeat, v.overtime),
            ("Deep work", CountdownPhase::Running, true, true)
        );
        h.apply(&update("Deep work", 600_000)).unwrap();
        let v = &h.views()[0];
        assert_eq!((v.phase, v.duration_ms), (CountdownPhase::Idle, 600_000));
    }

    #[test]
    fn countdown_remove_and_show_move_the_tray_choice() {
        let mut h = host();
        h.apply(&CountdownAction::Show { id: 2 }).unwrap();
        assert_eq!(h.shown().unwrap().id, 2);
        h.apply(&CountdownAction::Remove { id: 2 }).unwrap();
        assert_eq!(h.views().len(), 1);
        assert_eq!(h.shown().unwrap().id, 1, "falls back to another countdown");
        h.apply(&CountdownAction::Remove { id: 1 }).unwrap();
        assert!(h.views().is_empty() && h.shown().is_none());
        assert!(h.indicator_input(true).is_none());
    }

    #[test]
    fn countdown_add_time_cannot_overflow() {
        let mut h = host();
        h.apply(&command(1, TimerCommand::Start)).unwrap();
        h.apply(&command(1, TimerCommand::AddTime(u64::MAX)))
            .unwrap();
        assert!(h.views()[0].remaining_ms > 0);
    }

    #[test]
    fn countdown_restore_announces_what_ended_while_closed_exactly_once() {
        let clock = ManualClock::new(10_000, WALL);
        let mut first = Host::with_defaults(clock);
        first.apply(&command(1, TimerCommand::Start)).unwrap();
        first.apply(&command(2, TimerCommand::Start)).unwrap();
        let (_, mut persisted) = first.snapshot();
        // One of them ended an hour ago, the other has ten minutes to go.
        for t in &mut persisted.timers {
            t.state = if t.spec.id == 1 {
                PersistedState::Running {
                    deadline_wall_ms: WALL - 3_600_000,
                }
            } else {
                PersistedState::Running {
                    deadline_wall_ms: WALL + 600_000,
                }
            };
        }
        let mut host = Host::from_persisted(persisted, ManualClock::new(50_000, WALL));
        assert_eq!(phase(&host, 1), CountdownPhase::Finished);
        assert_eq!(phase(&host, 2), CountdownPhase::Running);
        let announced = host.take_announcements();
        assert_eq!(
            announced,
            vec![Announcement {
                id: 1,
                name: "Focus".into(),
                duration_ms: 1_500_000,
                while_closed: true
            }]
        );
        assert!(host.take_announcements().is_empty());
        assert!(host.tick().is_empty(), "restoring does not announce again");
        assert!(host.take_announcements().is_empty());
        assert_eq!(host.shown().unwrap().id, 1, "the finished one is shown");
        // The state written right after the restore keeps it finished: the next start does
        // not announce it a second time.
        let (_, saved) = host.snapshot();
        let again = Host::from_persisted(saved, ManualClock::new(60_000, WALL + 5_000));
        assert!(!again.has_announcements());
        assert_eq!(phase(&again, 1), CountdownPhase::Finished);
    }

    #[test]
    fn countdown_finish_queues_an_announcement_and_shows_the_countdown() {
        let mut h = host();
        h.apply(&add("Tea", 3_000, true)).unwrap();
        let tea = h.views().last().unwrap().id;
        h.apply(&CountdownAction::Show { id: 1 }).unwrap();
        h.clock.advance(3_000);
        assert_eq!(h.tick(), vec![tea]);
        assert_eq!(h.shown().unwrap().id, tea);
        let a = h.take_announcements();
        assert_eq!(a.len(), 1);
        assert_eq!(
            (a[0].name.as_str(), a[0].duration_ms, a[0].while_closed),
            ("Tea", 3_000, false)
        );
        assert!(h.take_announcements().is_empty());
    }

    #[test]
    fn countdown_wakes_nothing_while_idle_and_at_the_deadline_while_running() {
        let mut h = host();
        let style = IndicatorStyle::default();
        assert_eq!(
            h.next_wake_ms(&style, 16, false),
            None,
            "idle: no timer (N1)"
        );
        assert_eq!(h.next_wake_ms(&style, 16, true), None);
        h.apply(&command(1, TimerCommand::Start)).unwrap();
        let wake = h.next_wake_ms(&style, 16, false).unwrap();
        assert!((1..=1_500_000).contains(&wake), "{wake}");
        // Locked: only the end counts.
        assert_eq!(h.next_wake_ms(&style, 16, true), Some(1_500_000));
        h.apply(&command(1, TimerCommand::Pause)).unwrap();
        assert_eq!(h.next_wake_ms(&style, 16, false), None, "paused: no timer");
    }

    #[test]
    fn countdown_wakes_every_half_second_while_blinking_for_at_most_a_minute() {
        let mut h = host();
        let style = IndicatorStyle::default();
        assert!(style.blink_finished);
        h.apply(&add("Tea", 1_000, true)).unwrap();
        h.clock.advance(1_000);
        h.tick();
        assert!(h.blinking(true));
        assert!(!h.blinking(false), "blinking turned off in the style");
        assert_eq!(h.next_wake_ms(&style, 16, false), Some(500));
        assert!(h.indicator_input(true).unwrap().blink_on);
        h.clock.advance(500);
        assert!(!h.indicator_input(true).unwrap().blink_on);
        assert_eq!(h.next_wake_ms(&style, 16, false), Some(500));
        h.clock.advance(59_500);
        assert!(!h.blinking(true));
        assert!(h.indicator_input(true).unwrap().blink_on);
        assert_eq!(
            h.next_wake_ms(&style, 16, false),
            None,
            "finished and still"
        );
        // Locked: no blink wake-ups at all.
        let mut h = host();
        h.apply(&add("Tea", 1_000, true)).unwrap();
        h.clock.advance(1_000);
        h.tick();
        assert_eq!(h.next_wake_ms(&style, 16, true), None);
    }

    #[test]
    fn countdown_acknowledging_a_finished_one_ends_the_blink() {
        let mut h = host();
        h.apply(&add("Tea", 1_000, true)).unwrap();
        let id = h.views().last().unwrap().id;
        h.clock.advance(1_000);
        h.tick();
        assert!(h.blinking(true));
        h.apply(&command(id, TimerCommand::Stop)).unwrap();
        assert!(!h.blinking(true));
    }

    #[test]
    fn countdown_resume_from_sleep_takes_the_slept_time_off_the_deadline() {
        let mut h = host();
        h.apply(&add("Tea", 600_000, true)).unwrap();
        h.tick();
        h.clock.suspend(300_000);
        h.resume();
        let v = h.views().into_iter().last().unwrap();
        assert_eq!(v.phase, CountdownPhase::Running);
        h.clock.advance(300_000);
        assert_eq!(h.tick().len(), 1, "ends 600 s after the start in wall time");
    }

    #[test]
    fn countdown_quick_start_reuses_an_idle_copy_and_otherwise_adds_one() {
        let mut h = host();
        h.quick_start("Focus", 1_500_000);
        assert_eq!(h.views().len(), 2, "the idle Focus is reused");
        assert_eq!(phase(&h, 1), CountdownPhase::Running);
        h.quick_start("Focus", 1_500_000);
        assert_eq!(h.views().len(), 3, "the first one is busy: a new one");
        let last = h.views().pop().unwrap();
        assert!(last.shown && last.phase == CountdownPhase::Running);
        h.quick_start("Tea", 180_000);
        assert_eq!(h.views().len(), 4);
        assert_eq!(h.shown().unwrap().name, "Tea");
    }

    #[test]
    fn countdown_toggle_follows_the_shown_state() {
        let mut h = host();
        h.toggle_shown().unwrap();
        assert_eq!(phase(&h, 1), CountdownPhase::Running);
        h.toggle_shown().unwrap();
        assert_eq!(phase(&h, 1), CountdownPhase::Paused);
        h.toggle_shown().unwrap();
        assert_eq!(phase(&h, 1), CountdownPhase::Running);
        let mut empty = Host::new(ManualClock::new(0, WALL));
        assert!(empty.toggle_shown().is_err());
    }

    #[test]
    fn countdown_status_text_says_name_and_time() {
        let shown = |phase, remaining_ms, overtime| Shown {
            id: 1,
            name: "Tea".into(),
            phase,
            remaining_ms,
            duration_ms: 180_000,
            overtime,
        };
        assert_eq!(
            status_text(&shown(CountdownPhase::Idle, 180_000, false)),
            "Tea: ready (3:00)"
        );
        assert_eq!(
            status_text(&shown(CountdownPhase::Running, 61_000, false)),
            "Tea: 1:01 left"
        );
        assert_eq!(
            status_text(&shown(CountdownPhase::Paused, 3_661_000, false)),
            "Tea: paused, 1:01:01 left"
        );
        assert_eq!(
            status_text(&shown(CountdownPhase::Finished, 0, false)),
            "Tea: finished"
        );
        assert_eq!(
            status_text(&shown(CountdownPhase::Finished, -5_000, true)),
            "Tea: finished, +0:05"
        );
        assert_eq!(clock_text(1), "0:01", "rounded up");
    }

    #[test]
    fn countdown_state_file_missing_is_first_run_and_unreadable_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("countdowns.json");
        let host = load_host(&path);
        assert_eq!(host.views().len(), 2, "first run");

        let mut host = host;
        host.apply(&command(1, TimerCommand::Start)).unwrap();
        let (_, state) = host.snapshot();
        write_state(&path, &state).unwrap();
        assert!(!dir.path().join("countdowns.json.tmp").exists());
        let back = load_host(&path);
        assert_eq!(phase_of_first(&back), CountdownPhase::Running);

        std::fs::write(&path, b"{ not json").unwrap();
        let reset = load_host(&path);
        assert_eq!(reset.views().len(), 2);
        assert_eq!(phase_of_first(&reset), CountdownPhase::Idle);
        assert!(dir.path().join("countdowns.json.bad").exists());
        assert!(!path.exists());
    }

    fn phase_of_first(h: &Host) -> CountdownPhase {
        h.views()[0].phase
    }
}
