//! Pure countdown timer model and state machine. No I/O, no UI; time comes from a [`Clock`].
//!
//! Running timers hold a monotonic deadline. Persisted state holds the wall-clock deadline so a
//! restart resumes the same end time (see `snapshot` and `restore`).

mod clock;

pub use clock::{Clock, ManualClock, SystemClock};
use serde::{Deserialize, Serialize};

pub type TimerId = u64;

pub const MIN_DURATION_MS: u64 = 1_000;
pub const MAX_DURATION_MS: u64 = 99 * 3_600_000 + 59 * 60_000 + 59_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimerSpec {
    pub id: TimerId,
    pub name: String,
    pub duration_ms: u64,
    /// Restart automatically after completion.
    #[serde(default)]
    pub repeat: bool,
    /// Keep counting past zero (negative time) until dismissed.
    #[serde(default)]
    pub overtime: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerState {
    Idle,
    Running {
        deadline: u64,
    },
    Paused {
        remaining: u64,
    },
    /// `deadline` is when it reached zero (monotonic ms), used for overtime.
    Finished {
        deadline: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerCommand {
    /// Idle: start; Paused: resume; Finished: restart.
    Start,
    Pause,
    Resume,
    /// Back to the full duration, keeping running/paused. Finished becomes Idle.
    Reset,
    /// Start again from the full duration.
    Restart,
    /// Back to Idle.
    Stop,
    /// Add time when running, paused or finished (finished: snooze).
    AddTime(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerEvent {
    Finished(TimerId),
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub spec: TimerSpec,
    pub state: TimerState,
}

impl Timer {
    pub fn new(spec: TimerSpec) -> Self {
        Self {
            spec,
            state: TimerState::Idle,
        }
    }

    /// Remaining milliseconds; negative only for finished overtime timers.
    pub fn remaining_ms(&self, now: u64) -> i64 {
        match self.state {
            TimerState::Idle => self.spec.duration_ms as i64,
            TimerState::Paused { remaining } => remaining as i64,
            TimerState::Running { deadline } => {
                let r = deadline as i64 - now as i64;
                if self.spec.overtime { r } else { r.max(0) }
            }
            TimerState::Finished { deadline } => {
                if self.spec.overtime {
                    deadline as i64 - now as i64
                } else {
                    0
                }
            }
        }
    }

    /// Fraction of the duration still remaining, 0.0..=1.0.
    pub fn fraction_remaining(&self, now: u64) -> f32 {
        if self.spec.duration_ms == 0 {
            return 0.0;
        }
        (self.remaining_ms(now).max(0) as f64 / self.spec.duration_ms as f64).clamp(0.0, 1.0) as f32
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, TimerState::Running { .. })
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.state, TimerState::Finished { .. })
    }
}

/// Persisted form of the timer state (wall-clock based).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PersistedState {
    Idle,
    Running { deadline_wall_ms: i64 },
    Paused { remaining_ms: u64 },
    Finished { deadline_wall_ms: i64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersistedTimer {
    #[serde(flatten)]
    pub spec: TimerSpec,
    pub state: PersistedState,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PersistedEngine {
    #[serde(default)]
    pub active: Option<TimerId>,
    #[serde(default)]
    pub next_id: TimerId,
    #[serde(default)]
    pub timers: Vec<PersistedTimer>,
}

#[derive(Clone, Copy, Debug)]
struct SyncPoint {
    mono: u64,
    wall: i64,
}

/// A timer taken out of the engine, kept so the removal can be undone.
pub struct Removed {
    index: usize,
    timer: Timer,
    was_active: bool,
}

impl Removed {
    pub fn name(&self) -> &str {
        &self.timer.spec.name
    }
}

pub struct Engine {
    timers: Vec<Timer>,
    active: Option<TimerId>,
    next_id: TimerId,
    sync: SyncPoint,
}

impl Engine {
    pub fn new(clock: &dyn Clock) -> Self {
        Self {
            timers: Vec::new(),
            active: None,
            next_id: 1,
            sync: SyncPoint {
                mono: clock.mono_ms(),
                wall: clock.wall_ms(),
            },
        }
    }

    pub fn timers(&self) -> &[Timer] {
        &self.timers
    }

    pub fn get(&self, id: TimerId) -> Option<&Timer> {
        self.timers.iter().find(|t| t.spec.id == id)
    }

    fn get_mut(&mut self, id: TimerId) -> Option<&mut Timer> {
        self.timers.iter_mut().find(|t| t.spec.id == id)
    }

    /// The timer shown in the tray: the chosen one, else the first running one, else the first.
    pub fn active(&self) -> Option<&Timer> {
        self.active
            .and_then(|id| self.get(id))
            .or_else(|| self.timers.iter().find(|t| t.is_running()))
            .or_else(|| self.timers.first())
    }

    pub fn active_id(&self) -> Option<TimerId> {
        self.active().map(|t| t.spec.id)
    }

    pub fn set_active(&mut self, id: TimerId) {
        if self.get(id).is_some() {
            self.active = Some(id);
        }
    }

    pub fn add(&mut self, name: &str, duration_ms: u64) -> TimerId {
        let id = self.next_id;
        self.next_id += 1;
        self.timers.push(Timer::new(TimerSpec {
            id,
            name: name.trim().to_string(),
            duration_ms: duration_ms.clamp(MIN_DURATION_MS, MAX_DURATION_MS),
            repeat: false,
            overtime: false,
        }));
        if self.active.is_none() {
            self.active = Some(id);
        }
        id
    }

    /// Replace the editable fields. A changed duration resets the timer to Idle.
    pub fn update_spec(
        &mut self,
        id: TimerId,
        name: &str,
        duration_ms: u64,
        repeat: bool,
        overtime: bool,
    ) {
        let duration_ms = duration_ms.clamp(MIN_DURATION_MS, MAX_DURATION_MS);
        if let Some(t) = self.get_mut(id) {
            if t.spec.duration_ms != duration_ms {
                t.state = TimerState::Idle;
            }
            t.spec.name = name.trim().to_string();
            t.spec.duration_ms = duration_ms;
            t.spec.repeat = repeat;
            t.spec.overtime = overtime;
        }
    }

    pub fn remove(&mut self, id: TimerId) {
        self.take(id);
    }

    /// Remove a timer and return everything needed to put it back with `put_back`.
    pub fn take(&mut self, id: TimerId) -> Option<Removed> {
        let index = self.timers.iter().position(|t| t.spec.id == id)?;
        let timer = self.timers.remove(index);
        let was_active = self.active == Some(id);
        if was_active {
            self.active = None;
        }
        Some(Removed {
            index,
            timer,
            was_active,
        })
    }

    /// Put a taken timer back at its old position, with its state and tray choice. Its deadline is
    /// unchanged, so a running timer has kept counting while it was gone.
    pub fn put_back(&mut self, r: Removed) -> TimerId {
        let id = r.timer.spec.id;
        let index = r.index.min(self.timers.len());
        self.timers.insert(index, r.timer);
        if r.was_active {
            self.active = Some(id);
        }
        id
    }

    /// Apply a command. Returns whether the state changed.
    pub fn command(&mut self, id: TimerId, cmd: TimerCommand, now: u64) -> bool {
        let Some(t) = self.get_mut(id) else {
            return false;
        };
        let full = t.spec.duration_ms;
        let before = t.state;
        t.state = match (t.state, cmd) {
            (TimerState::Idle, TimerCommand::Start) => TimerState::Running {
                deadline: now + full,
            },
            (TimerState::Paused { remaining }, TimerCommand::Start | TimerCommand::Resume) => {
                TimerState::Running {
                    deadline: now + remaining,
                }
            }
            (TimerState::Finished { .. }, TimerCommand::Start) => TimerState::Running {
                deadline: now + full,
            },
            (TimerState::Running { deadline }, TimerCommand::Pause) => TimerState::Paused {
                remaining: deadline.saturating_sub(now),
            },
            (_, TimerCommand::Restart) => TimerState::Running {
                deadline: now + full,
            },
            (_, TimerCommand::Stop) => TimerState::Idle,
            (TimerState::Running { .. }, TimerCommand::Reset) => TimerState::Running {
                deadline: now + full,
            },
            (TimerState::Paused { .. }, TimerCommand::Reset) => {
                TimerState::Paused { remaining: full }
            }
            (TimerState::Finished { .. }, TimerCommand::Reset) => TimerState::Idle,
            (TimerState::Running { deadline }, TimerCommand::AddTime(ms)) => TimerState::Running {
                deadline: deadline + ms,
            },
            (TimerState::Paused { remaining }, TimerCommand::AddTime(ms)) => TimerState::Paused {
                remaining: remaining + ms,
            },
            (TimerState::Finished { .. }, TimerCommand::AddTime(ms)) => {
                TimerState::Running { deadline: now + ms }
            }
            (s, _) => s,
        };
        let changed = t.state != before;
        if changed
            && matches!(t.state, TimerState::Running { .. })
            && !matches!(before, TimerState::Running { .. })
        {
            self.active = Some(id);
        }
        changed
    }

    /// Detect finished timers. Repeating timers restart without drift.
    pub fn tick(&mut self, clock: &dyn Clock) -> Vec<TimerEvent> {
        let now = clock.mono_ms();
        let mut events = Vec::new();
        for t in &mut self.timers {
            if let TimerState::Running { deadline } = t.state
                && deadline <= now
            {
                events.push(TimerEvent::Finished(t.spec.id));
                t.state = if t.spec.repeat {
                    let mut next = deadline + t.spec.duration_ms;
                    if next <= now {
                        next = now + t.spec.duration_ms;
                    }
                    TimerState::Running { deadline: next }
                } else {
                    TimerState::Finished { deadline }
                };
            }
        }
        self.sync = SyncPoint {
            mono: now,
            wall: clock.wall_ms(),
        };
        events
    }

    /// Earliest monotonic deadline among running timers.
    pub fn next_deadline(&self) -> Option<u64> {
        self.timers
            .iter()
            .filter_map(|t| match t.state {
                TimerState::Running { deadline } => Some(deadline),
                _ => None,
            })
            .min()
    }

    pub fn any_running(&self) -> bool {
        self.timers.iter().any(|t| t.is_running())
    }

    /// Call when the PC resumes from sleep: time that passed on the wall clock but not on the
    /// monotonic clock is subtracted from running deadlines.
    pub fn resume_from_suspend(&mut self, clock: &dyn Clock) {
        let mono = clock.mono_ms();
        let wall = clock.wall_ms();
        let lost = ((wall - self.sync.wall) - (mono as i64 - self.sync.mono as i64)).max(0) as u64;
        if lost > 0 {
            for t in &mut self.timers {
                if let TimerState::Running { deadline } = &mut t.state {
                    *deadline = deadline.saturating_sub(lost);
                }
            }
        }
        self.sync = SyncPoint { mono, wall };
    }

    pub fn snapshot(&self, clock: &dyn Clock) -> PersistedEngine {
        let mono = clock.mono_ms();
        let wall = clock.wall_ms();
        let to_wall = |deadline: u64| wall + (deadline as i64 - mono as i64);
        PersistedEngine {
            active: self.active_id(),
            next_id: self.next_id,
            timers: self
                .timers
                .iter()
                .map(|t| PersistedTimer {
                    spec: t.spec.clone(),
                    state: match t.state {
                        TimerState::Idle => PersistedState::Idle,
                        TimerState::Running { deadline } => PersistedState::Running {
                            deadline_wall_ms: to_wall(deadline),
                        },
                        TimerState::Paused { remaining } => PersistedState::Paused {
                            remaining_ms: remaining,
                        },
                        TimerState::Finished { deadline } => PersistedState::Finished {
                            deadline_wall_ms: to_wall(deadline),
                        },
                    },
                })
                .collect(),
        }
    }

    /// Rebuild an engine from persisted state. Returns the ids of timers that ended while the app
    /// was not running (their state is `Finished`).
    pub fn restore(p: PersistedEngine, clock: &dyn Clock) -> (Self, Vec<TimerId>) {
        let mono = clock.mono_ms();
        let wall = clock.wall_ms();
        let mut engine = Engine::new(clock);
        let mut expired = Vec::new();
        let mut max_id = 0;
        for pt in p.timers {
            let mut spec = pt.spec;
            spec.duration_ms = spec.duration_ms.clamp(MIN_DURATION_MS, MAX_DURATION_MS);
            max_id = max_id.max(spec.id);
            if engine.timers.iter().any(|t| t.spec.id == spec.id) {
                continue;
            }
            let mono_of = |deadline_wall: i64| (mono as i64 + (deadline_wall - wall)).max(0) as u64;
            let state = match pt.state {
                PersistedState::Idle => TimerState::Idle,
                PersistedState::Paused { remaining_ms } => TimerState::Paused {
                    remaining: remaining_ms.min(MAX_DURATION_MS),
                },
                PersistedState::Running { deadline_wall_ms } => {
                    if deadline_wall_ms <= wall {
                        expired.push(spec.id);
                        TimerState::Finished {
                            deadline: mono_of(deadline_wall_ms).min(mono),
                        }
                    } else {
                        TimerState::Running {
                            deadline: mono_of(deadline_wall_ms),
                        }
                    }
                }
                PersistedState::Finished { deadline_wall_ms } => TimerState::Finished {
                    deadline: mono_of(deadline_wall_ms).min(mono),
                },
            };
            engine.timers.push(Timer { spec, state });
        }
        engine.next_id = p.next_id.max(max_id + 1).max(1);
        engine.active = p.active.filter(|id| engine.get(*id).is_some());
        (engine, expired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (ManualClock, Engine, TimerId) {
        let clock = ManualClock::new(1_000, 1_700_000_000_000);
        let mut e = Engine::new(&clock);
        let id = e.add("Tea", 10_000);
        (clock, e, id)
    }

    #[test]
    fn start_pause_resume_reset() {
        let (clock, mut e, id) = setup();
        assert!(e.command(id, TimerCommand::Start, clock.mono_ms()));
        clock.advance(4_000);
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 6_000);
        e.command(id, TimerCommand::Pause, clock.mono_ms());
        clock.advance(60_000);
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 6_000);
        e.command(id, TimerCommand::Resume, clock.mono_ms());
        clock.advance(1_000);
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 5_000);
        e.command(id, TimerCommand::Reset, clock.mono_ms());
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 10_000);
        assert!(e.get(id).unwrap().is_running());
    }

    #[test]
    fn reset_paused_stays_paused_and_stop_goes_idle() {
        let (clock, mut e, id) = setup();
        e.command(id, TimerCommand::Start, clock.mono_ms());
        clock.advance(2_000);
        e.command(id, TimerCommand::Pause, clock.mono_ms());
        e.command(id, TimerCommand::Reset, clock.mono_ms());
        assert_eq!(
            e.get(id).unwrap().state,
            TimerState::Paused { remaining: 10_000 }
        );
        e.command(id, TimerCommand::Stop, clock.mono_ms());
        assert_eq!(e.get(id).unwrap().state, TimerState::Idle);
    }

    #[test]
    fn add_time_variants() {
        let (clock, mut e, id) = setup();
        assert!(
            !e.command(id, TimerCommand::AddTime(5_000), clock.mono_ms()),
            "ignored while idle"
        );
        e.command(id, TimerCommand::Start, clock.mono_ms());
        e.command(id, TimerCommand::AddTime(60_000), clock.mono_ms());
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 70_000);
        clock.advance(70_000);
        e.tick(&clock);
        assert!(e.get(id).unwrap().is_finished());
        e.command(id, TimerCommand::AddTime(5_000), clock.mono_ms());
        assert_eq!(
            e.get(id).unwrap().remaining_ms(clock.mono_ms()),
            5_000,
            "snooze"
        );
    }

    #[test]
    fn finish_event_fires_once() {
        let (clock, mut e, id) = setup();
        e.command(id, TimerCommand::Start, clock.mono_ms());
        clock.advance(9_999);
        assert!(e.tick(&clock).is_empty());
        clock.advance(1);
        assert_eq!(e.tick(&clock), vec![TimerEvent::Finished(id)]);
        clock.advance(5_000);
        assert!(e.tick(&clock).is_empty());
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 0);
    }

    #[test]
    fn start_from_finished_restarts() {
        let (clock, mut e, id) = setup();
        e.command(id, TimerCommand::Start, clock.mono_ms());
        clock.advance(10_000);
        e.tick(&clock);
        e.command(id, TimerCommand::Start, clock.mono_ms());
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 10_000);
    }

    #[test]
    fn repeat_restarts_without_drift() {
        let (clock, mut e, id) = setup();
        e.update_spec(id, "Tea", 10_000, true, false);
        e.command(id, TimerCommand::Start, clock.mono_ms());
        clock.advance(10_300);
        assert_eq!(e.tick(&clock).len(), 1);
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 9_700);
    }

    #[test]
    fn overtime_counts_negative() {
        let (clock, mut e, id) = setup();
        e.update_spec(id, "Tea", 10_000, false, true);
        e.command(id, TimerCommand::Start, clock.mono_ms());
        clock.advance(13_000);
        e.tick(&clock);
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), -3_000);
    }

    /// AC6: a 60-minute timer with jitter, a suspend gap and a wall-clock jump completes on time.
    #[test]
    fn accuracy_with_jitter_suspend_and_clock_jump() {
        let clock = ManualClock::new(5_000, 1_700_000_000_000);
        let mut e = Engine::new(&clock);
        let id = e.add("Long", 3_600_000);
        e.command(id, TimerCommand::Start, clock.mono_ms());
        let end = clock.mono_ms() + 3_600_000;

        // 10 minutes in jittery steps.
        let mut spent = 0;
        let mut step = 997;
        while spent < 600_000 {
            clock.advance(step);
            spent += step;
            e.tick(&clock);
            step = 500 + (step * 7 + 13) % 1_500;
        }
        // User moves the wall clock back two hours: no effect.
        clock.jump_wall(-7_200_000);
        e.tick(&clock);
        assert_eq!(
            e.get(id).unwrap().remaining_ms(clock.mono_ms()),
            (end - clock.mono_ms()) as i64
        );

        // Suspend for 20 minutes (monotonic clock stopped): resume reconciles.
        clock.suspend(1_200_000);
        e.resume_from_suspend(&clock);
        let expect = end - clock.mono_ms() - 1_200_000;
        assert_eq!(
            e.get(id).unwrap().remaining_ms(clock.mono_ms()),
            expect as i64
        );

        // Run until just before and just at the end.
        clock.advance(expect - 100);
        assert!(e.tick(&clock).is_empty());
        clock.advance(100);
        assert_eq!(e.tick(&clock).len(), 1);
    }

    #[test]
    fn resume_when_end_passed_during_suspend_finishes() {
        let (clock, mut e, id) = setup();
        e.command(id, TimerCommand::Start, clock.mono_ms());
        e.tick(&clock);
        clock.suspend(60_000);
        e.resume_from_suspend(&clock);
        assert_eq!(e.tick(&clock), vec![TimerEvent::Finished(id)]);
    }

    #[test]
    fn suspend_counted_by_monotonic_clock_is_not_subtracted_twice() {
        let (clock, mut e, id) = setup();
        e.command(id, TimerCommand::Start, clock.mono_ms());
        e.tick(&clock);
        clock.advance(4_000); // both clocks advanced across the sleep
        e.resume_from_suspend(&clock);
        assert_eq!(e.get(id).unwrap().remaining_ms(clock.mono_ms()), 6_000);
    }

    #[test]
    fn snapshot_restore_round_trip() {
        let (clock, mut e, id) = setup();
        let paused = e.add("Paused", 300_000);
        e.command(id, TimerCommand::Start, clock.mono_ms());
        e.command(paused, TimerCommand::Start, clock.mono_ms());
        clock.advance(5_000);
        e.command(paused, TimerCommand::Pause, clock.mono_ms());
        e.set_active(paused);
        let snap = e.snapshot(&clock);

        let later = ManualClock::new(77, clock.wall_ms() + 2_000);
        let (restored, expired) = Engine::restore(snap, &later);
        assert!(expired.is_empty());
        assert_eq!(
            restored.get(id).unwrap().remaining_ms(later.mono_ms()),
            3_000
        );
        assert_eq!(
            restored.get(paused).unwrap().state,
            TimerState::Paused { remaining: 295_000 }
        );
        assert_eq!(restored.active_id(), Some(paused));
    }

    #[test]
    fn restore_expired_marks_finished() {
        let (clock, mut e, id) = setup();
        e.command(id, TimerCommand::Start, clock.mono_ms());
        let snap = e.snapshot(&clock);
        let later = ManualClock::new(5, clock.wall_ms() + 3_600_000);
        let (restored, expired) = Engine::restore(snap, &later);
        assert_eq!(expired, vec![id]);
        assert!(restored.get(id).unwrap().is_finished());
    }

    #[test]
    fn update_spec_changes_duration_resets() {
        let (clock, mut e, id) = setup();
        e.command(id, TimerCommand::Start, clock.mono_ms());
        e.update_spec(id, "  Tea  ", 20_000, false, false);
        let t = e.get(id).unwrap();
        assert_eq!(t.spec.name, "Tea");
        assert_eq!(t.state, TimerState::Idle);
        e.update_spec(id, "x", 0, false, false);
        assert_eq!(e.get(id).unwrap().spec.duration_ms, MIN_DURATION_MS);
    }

    #[test]
    fn starting_a_timer_makes_it_active() {
        let (clock, mut e, a) = setup();
        let b = e.add("B", 5_000);
        assert_eq!(e.active_id(), Some(a));
        e.command(b, TimerCommand::Start, clock.mono_ms());
        assert_eq!(e.active_id(), Some(b));
        e.remove(b);
        assert_eq!(e.active_id(), Some(a));
    }

    #[test]
    fn taken_timer_is_put_back_in_place() {
        let (clock, mut e, a) = setup();
        let b = e.add("B", 5_000);
        let c = e.add("C", 5_000);
        e.command(b, TimerCommand::Start, clock.mono_ms());
        e.set_active(b);
        let r = e.take(b).unwrap();
        assert_eq!(r.name(), "B");
        assert!(e.get(b).is_none());
        assert_eq!(e.put_back(r), b);
        let ids: Vec<_> = e.timers().iter().map(|t| t.spec.id).collect();
        assert_eq!(ids, vec![a, b, c]);
        assert!(e.get(b).unwrap().is_running());
        assert_eq!(e.active_id(), Some(b));
        assert!(e.take(99).is_none());
    }
}
