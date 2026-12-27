//! What the tray says and offers about focus sessions. Pure: the status and the time come in,
//! menu items, texts, the icon's input and the next wake-up go out.

use end_core::countdown::indicator::{IndicatorInput, Visual};
use end_core::countdown::scheduler::next_icon_change_ms;
use end_core::countdown::settings::IndicatorStyle;
use end_core::countdown::settings::indicator::{Content, ProgressMode, TimeFormat};
use end_core::focus::{
    FocusAction, FocusOptions, FocusStatus, GoalChange, NewSession, NextStart, PauseKind, Session,
    SessionStatus,
};

use super::{Item, MenuAction, away_duration_text, fit_units, menu_escape};
use crate::countdown::clock_text;
use crate::prompt::PromptModel;

/// The usual lengths of a session, and what can be added to one, in minutes.
const LENGTHS: [i64; 3] = [25, 50, 90];
const ADD: [i64; 2] = [5, 15];

/// Length and options of the session started last.
pub type Last = (Option<i64>, FocusOptions);

/// A menu item about sessions. Indexes are into what the menu was made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    StartLast,
    Start(usize),
    StartOpen,
    Pause,
    Resume,
    Add(usize),
    TakeBreak,
    End,
    Continue,
    Goal(usize),
    Missed(usize),
    Skip,
    /// The n-th button of the current prompt.
    Answer(usize),
}

/// Command ids lie between those of recent entries and of presets.
const SINGLE: usize = 200;
const START: usize = 220;
const ADD_AT: usize = 240;
const GOAL: usize = 300;
const MISSED: usize = 400;
const ANSWER: usize = 500;
const END: usize = 600;

const SINGLES: [Choice; 8] = [
    Choice::StartLast,
    Choice::StartOpen,
    Choice::Pause,
    Choice::Resume,
    Choice::TakeBreak,
    Choice::End,
    Choice::Continue,
    Choice::Skip,
];

impl Choice {
    pub fn id(self) -> usize {
        match self {
            Choice::Start(i) => START + i,
            Choice::Add(i) => ADD_AT + i,
            Choice::Goal(i) => GOAL + i,
            Choice::Missed(i) => MISSED + i,
            Choice::Answer(i) => ANSWER + i,
            single => {
                SINGLE
                    + SINGLES
                        .iter()
                        .position(|s| *s == single)
                        .expect("every other choice is listed")
            }
        }
    }

    pub fn from_id(id: usize) -> Option<Self> {
        Some(match id {
            SINGLE..START => *SINGLES.get(id - SINGLE)?,
            START..ADD_AT => Choice::Start(id - START),
            ADD_AT..GOAL => Choice::Add(id - ADD_AT),
            GOAL..MISSED => Choice::Goal(id - GOAL),
            MISSED..ANSWER => Choice::Missed(id - MISSED),
            ANSWER..END => Choice::Answer(id - ANSWER),
            _ => return None,
        })
    }
}

/// The change a choice asks for, with the session it is meant for. `None` for what is gone and
/// for answers of prompts.
pub fn change(
    choice: Choice,
    status: &FocusStatus,
    last: Option<&Last>,
) -> Option<(Option<i64>, FocusAction)> {
    let session = status.current.as_ref().map(|c| &c.session);
    let id = session.map(|s| s.id);
    let start = |planned_ms, options| FocusAction::Start {
        new: NewSession {
            planned_ms,
            options,
            ..NewSession::default()
        },
    };
    Some(match choice {
        Choice::StartLast => {
            let (planned, options) = last?.clone();
            (None, start(planned, options))
        }
        Choice::Start(i) => {
            let ms = LENGTHS.get(i)? * 60_000;
            (None, start(Some(ms), FocusOptions::default()))
        }
        Choice::StartOpen => (None, start(None, FocusOptions::default())),
        Choice::Pause => (Some(id?), FocusAction::Pause),
        Choice::Resume => (Some(id?), FocusAction::Resume),
        Choice::Add(i) => {
            let ms = ADD.get(i)? * 60_000;
            (Some(id?), FocusAction::AddTime { ms })
        }
        Choice::TakeBreak => (id, FocusAction::TakeBreak { ms: None }),
        Choice::End => (Some(id?), FocusAction::End),
        Choice::Continue => (None, FocusAction::Continue),
        Choice::Goal(i) => {
            let goal = session?.goals.get(i)?;
            let change = GoalChange::Done {
                id: goal.id,
                done: goal.done_ts.is_none(),
            };
            (Some(id?), FocusAction::Goal { change })
        }
        Choice::Missed(i) => {
            let missed = status.missed.get(i)?;
            let action = FocusAction::StartMissed {
                schedule_id: missed.schedule_id,
                day: missed.day,
            };
            (None, action)
        }
        Choice::Skip => {
            let next = status.next.as_ref()?;
            let action = FocusAction::Skip {
                schedule_id: next.schedule_id,
                day: next.day,
                undo: false,
            };
            (None, action)
        }
        Choice::Answer(_) => return None,
    })
}

/// What a click that pauses or goes on means for the session in the icon.
pub fn toggle(status: &FocusStatus) -> Option<Choice> {
    let session = &status.current.as_ref()?.session;
    Some(match session.status {
        SessionStatus::Paused => Choice::Resume,
        _ => Choice::Pause,
    })
}

/// The session in one line, for the tooltip and the menu.
pub fn session_text(session: &Session, now: i64) -> String {
    let left = session.left_at(now).map(clock_text);
    match (session.status, session.pause_kind) {
        (SessionStatus::Paused, Some(PauseKind::Break)) => "Session: on a break".into(),
        (SessionStatus::Paused, _) => match left {
            Some(left) => format!("Session: paused, {left} left"),
            None => "Session: paused, no end".into(),
        },
        _ => match left {
            Some(left) => format!("Session: {left} left"),
            None => format!("Session: {}, no end", clock_text(session.focused_at(now))),
        },
    }
}

/// What the indicator draws for an active session: the time left, or without an end the time
/// worked inside a full figure.
pub fn indicator(
    style: &IndicatorStyle,
    session: &Session,
    now: i64,
) -> (IndicatorStyle, IndicatorInput) {
    let mut style = style.clone();
    let visual = if session.status == SessionStatus::Paused {
        Visual::Paused
    } else {
        Visual::Running
    };
    let (remaining_ms, total_ms) = match session.left_at(now) {
        Some(left) => {
            let planned = session.planned_ms.unwrap_or(0).max(left).max(1);
            (left, planned as u64)
        }
        None => {
            // A percentage and a warning mean nothing without an end.
            if style.content == Content::Percent {
                style.content = Content::Time;
            }
            style.warning_enabled = false;
            let mut worked = session.focused_at(now);
            // Whole minutes: the compact label rounds up.
            if style.time_format == TimeFormat::Compact && worked >= 60_000 {
                worked -= worked % 60_000;
            }
            let full = match style.progress_mode {
                ProgressMode::Remaining => worked.max(1),
                ProgressMode::Elapsed => 0,
            };
            (worked.max(1), full as u64)
        }
    };
    let input = IndicatorInput {
        visual,
        remaining_ms,
        total_ms,
        blink_on: true,
    };
    (style, input)
}

/// Milliseconds until the session's icon looks different; `None` when it stays as it is.
pub fn icon_wake_ms(style: &IndicatorStyle, session: &Session, now: i64, size: u32) -> Option<u64> {
    if session.status != SessionStatus::Running {
        return None;
    }
    if let Some(left) = session.left_at(now) {
        // At the end the focus thread completes it and says so.
        if left == 0 {
            return None;
        }
        let (style, input) = indicator(style, session, now);
        return next_icon_change_ms(&style, &input, size);
    }
    let shows_time = matches!(style.content, Content::Time | Content::Percent);
    if !shows_time {
        return None;
    }
    let worked = session.focused_at(now).max(0);
    let step = match style.time_format {
        TimeFormat::Compact if worked < 60_000 => 1_000,
        TimeFormat::Clock if worked < 3_600_000 => 1_000,
        _ => 60_000,
    };
    Some((step - worked % step) as u64)
}

/// What to do about the next planned session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Nothing,
    /// Look again in this many milliseconds.
    In(u64),
    /// Tell now.
    Tell(String),
}

/// One notice per planned start, `minutes` before it; 0 turns it off.
pub fn notice(
    next: Option<&NextStart>,
    minutes: u32,
    now: i64,
    told: Option<(i64, u32)>,
) -> Notice {
    let Some(next) = next else {
        return Notice::Nothing;
    };
    if minutes == 0 || told == Some((next.schedule_id, next.day)) || now >= next.start_ts {
        return Notice::Nothing;
    }
    let at = next.start_ts - i64::from(minutes) * 60_000;
    if now < at {
        return Notice::In((at - now) as u64);
    }
    let left = ((next.start_ts - now) as u64).div_ceil(60_000);
    let plural = if left == 1 { "" } else { "s" };
    Notice::Tell(format!("{} starts in {left} minute{plural}.", next.name))
}

pub struct MenuInput<'a> {
    pub status: &'a FocusStatus,
    pub last: Option<&'a Last>,
    /// The current prompt and which of its buttons work now.
    pub prompt: Option<&'a (PromptModel, Vec<bool>)>,
    pub now: i64,
    /// The local day, as YYYYMMDD, and the minute of the day of the next planned start.
    pub today: u32,
    pub next_minute: u32,
}

fn item(label: impl Into<String>, choice: Choice) -> Item {
    Item::action(label, MenuAction::Focus(choice))
}

fn text(value: &str, units: usize) -> String {
    menu_escape(&fit_units(value, units))
}

/// The part of the menu below the first line; ends with a separator when it has anything.
pub fn menu(input: &MenuInput) -> Vec<Item> {
    let mut m = Vec::new();
    let status = input.status;
    if let Some((prompt, ready)) = input.prompt
        && !prompt.buttons.is_empty()
    {
        m.push(Item::Submenu {
            label: format!("Answer: {}", text(&prompt.title, 48)),
            enabled: true,
            items: prompt
                .buttons
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if ready.get(i) == Some(&true) {
                        item(text(&b.text, 60), Choice::Answer(i))
                    } else {
                        Item::Info(text(&b.text, 60))
                    }
                })
                .collect(),
        });
    }
    if let Some(current) = &status.current {
        let session = &current.session;
        m.push(Item::Info(session_text(session, input.now)));
        if !session.intention.is_empty() {
            m.push(Item::Info(text(&session.intention, 60)));
        }
        if session.status == SessionStatus::Paused {
            let label = if session.pause_kind == Some(PauseKind::Break) {
                "End break"
            } else {
                "Resume session"
            };
            m.push(item(label, Choice::Resume));
        } else {
            m.push(item("Pause session", Choice::Pause));
        }
        if session.planned_ms.is_some() {
            for (i, minutes) in ADD.iter().enumerate() {
                m.push(item(format!("+{minutes} minutes"), Choice::Add(i)));
            }
        }
        if session.status == SessionStatus::Running {
            m.push(item("Take a break", Choice::TakeBreak));
        }
        m.push(item("End session", Choice::End));
        if !session.goals.is_empty() {
            m.push(Item::Submenu {
                label: "Goals".into(),
                enabled: true,
                items: session
                    .goals
                    .iter()
                    .enumerate()
                    .map(|(i, goal)| Item::Action {
                        label: text(&goal.text, 60),
                        action: MenuAction::Focus(Choice::Goal(i)),
                        checked: goal.done_ts.is_some(),
                    })
                    .collect(),
            });
        }
    } else {
        let length = |ms: Option<i64>| ms.map_or_else(|| "no end".to_string(), away_duration_text);
        let mut start = Vec::new();
        if let Some((planned, _)) = input.last {
            let label = format!("Last settings ({})", length(*planned));
            start.push(item(label, Choice::StartLast));
            start.push(Item::Separator);
        }
        for (i, minutes) in LENGTHS.iter().enumerate() {
            start.push(item(format!("{minutes} minutes"), Choice::Start(i)));
        }
        start.push(item("Without an end", Choice::StartOpen));
        m.push(Item::Submenu {
            label: "Start focus session".into(),
            enabled: true,
            items: start,
        });
        if status.finished.is_some() {
            m.push(item("Continue last session", Choice::Continue));
            m.push(item("Take a break", Choice::TakeBreak));
        }
        for (i, missed) in status.missed.iter().take(5).enumerate() {
            let label = format!("Start missed: {}", text(&missed.name, 48));
            m.push(item(label, Choice::Missed(i)));
        }
    }
    if let Some(next) = &status.next
        && next.day == input.today
    {
        let (hours, minutes) = (input.next_minute / 60, input.next_minute % 60);
        m.push(item(
            format!(
                "Skip today: {} ({hours:02}:{minutes:02})",
                text(&next.name, 40)
            ),
            Choice::Skip,
        ));
    }
    if !m.is_empty() {
        m.push(Item::Separator);
    }
    m
}

#[cfg(test)]
pub mod tests {
    use end_core::focus::{CurrentSession, Goal, MissedStart};

    use super::*;
    use crate::prompt::{Button, Kind, Look};

    pub const NOW: i64 = 1_800_000_000_000;

    /// A running session of 25 minutes of which `worked` passed; without `planned` an open one.
    pub fn session(planned: Option<i64>, worked: i64) -> Session {
        Session {
            id: 4,
            status: SessionStatus::Running,
            started_ts: NOW - worked,
            planned_ms: planned,
            ends_ts: planned.map(|p| NOW - worked + p),
            resumed_ts: Some(NOW - worked),
            paused_ts: None,
            pause_kind: None,
            pause_until: None,
            focused_ms: 0,
            paused_left_ms: None,
            ended_ts: None,
            finish_no: None,
            intention: "Write & check".into(),
            goals: vec![Goal {
                id: 8,
                text: "Draft".into(),
                done_ts: None,
                todo_id: None,
            }],
            project_id: None,
            todo_id: None,
            continues_id: None,
            schedule_id: None,
            schedule_day: None,
            options: FocusOptions::default(),
            reference: None,
            created_by: "user".into(),
            updated_ts: NOW,
        }
    }

    fn paused(mut s: Session, kind: PauseKind) -> Session {
        s.paused_left_ms = s.left_at(NOW);
        s.focused_ms = s.focused_at(NOW);
        s.status = SessionStatus::Paused;
        s.pause_kind = Some(kind);
        s.resumed_ts = None;
        s.ends_ts = None;
        s
    }

    fn running(session: Session) -> FocusStatus {
        FocusStatus {
            current: Some(CurrentSession {
                left_ms: session.left_at(NOW),
                focused_ms: session.focused_at(NOW),
                session,
                project: None,
                list: None,
                break_due_ts: None,
            }),
            ..FocusStatus::default()
        }
    }

    fn next() -> NextStart {
        NextStart {
            schedule_id: 3,
            day: 20_270_115,
            name: "Writing".into(),
            start_ts: NOW + 20 * 60_000,
        }
    }

    fn labels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .flat_map(|i| match i {
                Item::Info(t) => vec![format!("info:{t}")],
                Item::Separator => vec!["-".into()],
                Item::Action { label, checked, .. } => {
                    vec![format!("{}{label}", if *checked { "x " } else { "" })]
                }
                Item::Submenu { label, items, .. } => std::iter::once(format!("{label}:"))
                    .chain(labels(items).into_iter().map(|l| format!("  {l}")))
                    .collect(),
            })
            .collect()
    }

    fn input<'a>(status: &'a FocusStatus, last: Option<&'a Last>) -> MenuInput<'a> {
        MenuInput {
            status,
            last,
            prompt: None,
            now: NOW,
            today: 20_270_115,
            next_minute: 14 * 60 + 5,
        }
    }

    #[test]
    fn tray_menu_controls_the_running_and_the_paused_session() {
        let status = running(session(Some(25 * 60_000), 60_000));
        assert_eq!(
            labels(&menu(&input(&status, None))),
            [
                "info:Session: 24:00 left",
                "info:Write && check",
                "Pause session",
                "+5 minutes",
                "+15 minutes",
                "Take a break",
                "End session",
                "Goals:",
                "  Draft",
                "-"
            ]
        );
        let status = running(paused(session(None, 60_000), PauseKind::Break));
        let shown = labels(&menu(&input(&status, None)));
        assert_eq!(shown[0], "info:Session: on a break");
        assert_eq!(shown[2..4], ["End break", "End session"]);
    }

    #[test]
    fn tray_menu_without_a_session_starts_continues_and_skips() {
        let status = FocusStatus {
            finished: Some(session(Some(60_000), 60_000)),
            missed: vec![MissedStart {
                schedule_id: 2,
                day: 20_270_115,
                name: "Mail".into(),
                start_ts: NOW - 60_000,
                until_ts: NOW + 60_000,
            }],
            next: Some(next()),
            ..FocusStatus::default()
        };
        let last = (Some(50 * 60_000), FocusOptions::default());
        assert_eq!(
            labels(&menu(&input(&status, Some(&last)))),
            [
                "Start focus session:",
                "  Last settings (50 min)",
                "  -",
                "  25 minutes",
                "  50 minutes",
                "  90 minutes",
                "  Without an end",
                "Continue last session",
                "Take a break",
                "Start missed: Mail",
                "Skip today: Writing (14:05)",
                "-"
            ]
        );
        // Tomorrow's is not offered to skip.
        let other = MenuInput {
            today: 20_270_114,
            ..input(&status, None)
        };
        assert!(!labels(&menu(&other)).iter().any(|l| l.starts_with("Skip")));
    }

    #[test]
    fn tray_menu_offers_the_buttons_of_the_current_prompt() {
        let button = |text: &str| Button {
            id: 1,
            text: text.into(),
            look: Look::Plain,
            after_ms: 0,
        };
        let prompt = (
            PromptModel {
                id: 1,
                kind: Kind::Block,
                title: "Chat is kept away".into(),
                lines: Vec::new(),
                rows: Vec::new(),
                buttons: vec![button("Back to work"), button("Allow")],
            },
            vec![true, false],
        );
        let status = FocusStatus::default();
        let shown = menu(&MenuInput {
            prompt: Some(&prompt),
            ..input(&status, None)
        });
        assert_eq!(
            labels(&shown)[..3],
            [
                "Answer: Chat is kept away:",
                "  Back to work",
                "  info:Allow"
            ]
        );
    }

    #[test]
    fn tray_menu_choices_ask_for_the_right_change() {
        let status = running(session(Some(25 * 60_000), 0));
        assert_eq!(
            change(Choice::Add(1), &status, None),
            Some((Some(4), FocusAction::AddTime { ms: 900_000 }))
        );
        assert_eq!(
            change(Choice::Goal(0), &status, None),
            Some((
                Some(4),
                FocusAction::Goal {
                    change: GoalChange::Done { id: 8, done: true }
                }
            ))
        );
        let last = (None, FocusOptions::default());
        let Some((None, FocusAction::Start { new })) =
            change(Choice::StartLast, &FocusStatus::default(), Some(&last))
        else {
            panic!("a start");
        };
        assert_eq!(new.planned_ms, None);
        assert_eq!(change(Choice::Pause, &FocusStatus::default(), None), None);
    }

    #[test]
    fn tray_menu_choice_ids_survive_the_round_trip() {
        let many = [
            Choice::Start(2),
            Choice::Add(1),
            Choice::Goal(19),
            Choice::Missed(4),
            Choice::Answer(3),
        ];
        for choice in SINGLES.into_iter().chain(many) {
            assert_eq!(
                MenuAction::from_id(choice.id()),
                Some(MenuAction::Focus(choice))
            );
        }
    }

    #[test]
    fn tray_tooltip_session_text_has_no_long_dash() {
        let open = session(None, 3_900_000);
        assert_eq!(session_text(&open, NOW), "Session: 1:05:00, no end");
        let all = [
            session(Some(36_000_000), 0),
            open.clone(),
            paused(open, PauseKind::User),
            paused(session(Some(60_000), 0), PauseKind::Away),
        ];
        for s in all {
            assert!(!session_text(&s, NOW).contains('\u{2014}'));
            let status = running(s);
            let menu = labels(&menu(&input(&status, None))).join("\n");
            assert!(!menu.contains('\u{2014}'), "{menu}");
        }
        let idle = FocusStatus {
            finished: Some(session(None, 0)),
            next: Some(next()),
            ..FocusStatus::default()
        };
        let last = (None, FocusOptions::default());
        let menu = labels(&menu(&input(&idle, Some(&last)))).join("\n");
        assert!(menu.contains("Last settings (no end)") && !menu.contains('\u{2014}'));
    }

    #[test]
    fn tray_icon_of_a_session_shows_time_left_or_worked() {
        let style = IndicatorStyle::default();
        let (_, left) = indicator(&style, &session(Some(1_500_000), 300_000), NOW);
        assert_eq!((left.remaining_ms, left.total_ms), (1_200_000, 1_500_000));
        assert_eq!(left.visual, Visual::Running);
        let (open_style, worked) = indicator(&style, &session(None, 150_000), NOW);
        assert_ne!(open_style.content, Content::Percent);
        assert!(!open_style.warning_enabled && worked.remaining_ms > 0);
        let held = paused(session(Some(60_000), 0), PauseKind::User);
        assert_eq!(indicator(&style, &held, NOW).1.visual, Visual::Paused);
        // Paused and ended ones ask for no wake-up; an open one for its next label.
        assert_eq!(icon_wake_ms(&style, &held, NOW, 16), None);
        let over = session(Some(60_000), 120_000);
        assert_eq!(icon_wake_ms(&style, &over, NOW, 16), None);
        let time = IndicatorStyle {
            content: Content::Time,
            time_format: TimeFormat::Compact,
            ..style
        };
        let open = session(None, 150_000);
        assert_eq!(icon_wake_ms(&time, &open, NOW, 16), Some(30_000));
        // Just past a step of the ring: the next one is some seconds away.
        let running = session(Some(1_500_000), 1_000);
        let wait = icon_wake_ms(&time, &running, NOW, 16).expect("it changes");
        assert!((250..=60_000).contains(&wait), "{wait}");
    }

    #[test]
    fn tray_notice_before_a_planned_session_comes_once() {
        let next = next();
        let ten = |now, told| notice(Some(&next), 10, now, told);
        assert_eq!(ten(NOW, None), Notice::In(600_000));
        assert_eq!(
            ten(NOW + 600_000, None),
            Notice::Tell("Writing starts in 10 minutes.".into())
        );
        assert_eq!(ten(NOW + 600_000, Some((3, 20_270_115))), Notice::Nothing);
        assert_eq!(ten(next.start_ts, None), Notice::Nothing);
        assert_eq!(notice(Some(&next), 0, NOW, None), Notice::Nothing);
        assert_eq!(notice(None, 10, NOW, None), Notice::Nothing);
    }

    #[test]
    fn tray_click_acts_on_the_session_in_the_icon() {
        assert_eq!(toggle(&FocusStatus::default()), None);
        let running = session(Some(25 * 60_000), 60_000);
        assert_eq!(toggle(&running(running.clone())), Some(Choice::Pause));
        let paused = paused(running, PauseKind::Break);
        assert_eq!(toggle(&running(paused)), Some(Choice::Resume));
    }
}
