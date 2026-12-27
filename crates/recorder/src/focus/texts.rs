//! Every prompt of focus sessions, as data: texts, buttons and the numbers that tell them apart.

use end_core::focus::{MissedStart, Session};

use crate::prompt::{Button, Kind, Look, PromptModel, Row};
use crate::timer::minutes_text;
use crate::windows::AppWindow;

/// What a prompt is for. With its detail it makes the prompt's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Finished = 1,
    PausedAway,
    BreakOver,
    Missed,
    Block,
    AskOpen,
    AskClose,
    Break,
    Checkin,
    Limit,
    Uncovered,
}

/// `detail` is the schedule or time goal it is about, else 0.
pub fn id(purpose: Purpose, detail: i64) -> u64 {
    (detail as u64) << 8 | purpose as u64
}

// Buttons.
pub const OKAY: u32 = 1;
pub const TEN_MORE: u32 = 2;
pub const SKIP: u32 = 3;
pub const CONTINUE: u32 = 4;
pub const TAKE_BREAK: u32 = 5;
pub const START: u32 = 6;
pub const NOT_NOW: u32 = 7;
pub const CLOSE_APPS: u32 = 8;
pub const ALLOW_TICKED: u32 = 9;
pub const SHOW_APP: u32 = 10;
pub const ALLOW_FIVE: u32 = 11;
pub const ALLOW_SESSION: u32 = 12;
pub const ON_TRACK: u32 = 13;
pub const SIDETRACKED: u32 = 14;
pub const RESUME: u32 = 15;
pub const END: u32 = 16;

pub const ALLOW_MINUTES: u32 = 5;

fn button(id: u32, text: &str, look: Look) -> Button {
    Button {
        id,
        text: text.to_string(),
        look,
        after_ms: 0,
    }
}

fn model(purpose: Purpose, detail: i64, kind: Kind, title: &str) -> PromptModel {
    PromptModel {
        id: id(purpose, detail),
        kind,
        title: title.to_string(),
        lines: Vec::new(),
        rows: Vec::new(),
        buttons: Vec::new(),
    }
}

fn intention(s: &Session) -> Option<String> {
    (!s.intention.is_empty()).then(|| format!("Intention: {}", s.intention))
}

/// The goals, ticked when done.
fn goals(s: &Session) -> Vec<Row> {
    s.goals
        .iter()
        .map(|g| Row {
            id: g.id,
            text: g.text.clone(),
            ticked: g.done_ts.is_some(),
        })
        .collect()
}

pub fn finished(s: &Session, project: Option<&str>, can_continue: bool) -> PromptModel {
    let mut m = model(Purpose::Finished, 0, Kind::Session, "Session complete");
    let mut line = minutes_text(s.focused_ms);
    if let Some(project) = project {
        line = format!("{line} on {project}");
    }
    line.push('.');
    if !s.goals.is_empty() {
        let done = s.goals.iter().filter(|g| g.done_ts.is_some()).count();
        line = format!("{line} {done} of {} goals done.", s.goals.len());
    }
    m.lines.push(line);
    m.rows = goals(s);
    if can_continue {
        m.buttons = vec![
            button(CONTINUE, "Continue", Look::Main),
            button(TAKE_BREAK, "Take a break", Look::Plain),
        ];
    }
    m
}

pub fn paused_away(s: &Session) -> PromptModel {
    let mut m = model(Purpose::PausedAway, 0, Kind::Session, "Session paused");
    m.lines
        .push("It was paused while you were away.".to_string());
    m.lines.extend(intention(s));
    m.buttons = vec![
        button(RESUME, "Resume", Look::Main),
        button(END, "End session", Look::Plain),
    ];
    m
}

/// `resume`: a paused session goes on; else a new one continues the last.
pub fn break_over(s: &Session, resume: bool) -> PromptModel {
    let mut m = model(Purpose::BreakOver, 0, Kind::Session, "Break is over");
    m.lines.extend(intention(s));
    let id = if resume { RESUME } else { CONTINUE };
    m.buttons = vec![button(id, "Continue", Look::Main)];
    m
}

/// `minute`: the planned start, after local midnight.
pub fn missed(start: &MissedStart, minute: u32) -> PromptModel {
    let mut m = model(
        Purpose::Missed,
        start.schedule_id,
        Kind::Session,
        "Planned session missed",
    );
    m.lines.push(format!(
        "{} was planned for {:02}:{:02}. Start it now?",
        start.name,
        minute / 60,
        minute % 60
    ));
    m.buttons = vec![
        button(START, "Start now", Look::Main),
        button(NOT_NOW, "Not now", Look::Plain),
    ];
    m
}

fn allow_buttons(wait_s: u32) -> [Button; 2] {
    let mut five = button(ALLOW_FIVE, "Allow for 5 minutes", Look::Plain);
    five.after_ms = wait_s.saturating_mul(1000);
    [
        five,
        button(ALLOW_SESSION, "Allow for this session", Look::Quiet),
    ]
}

/// `subject` was kept away. `reason`: the list's name, or `None` for a time limit.
pub fn blocked(
    subject: &str,
    reason: Option<&str>,
    s: Option<&Session>,
    wait_s: u32,
) -> PromptModel {
    let title = format!("{subject} is kept away");
    let mut m = model(Purpose::Block, 0, Kind::Block, &title);
    m.lines.push(match (s.and_then(intention), reason) {
        (Some(intention), Some(_)) => intention,
        (None, Some(list)) => format!("It is kept away by the list {list}."),
        (_, None) => "Its time limit is reached.".to_string(),
    });
    m.buttons = vec![button(OKAY, "Back to work", Look::Main)];
    m.buttons.extend(allow_buttons(wait_s));
    m
}

/// Applications that were open before; the rows are their places in `apps`.
pub fn ask_open(apps: &[AppWindow]) -> PromptModel {
    let mut m = model(Purpose::AskOpen, 0, Kind::Block, "Okay to close these?");
    m.lines
        .push("What stays open is kept minimized.".to_string());
    m.rows = apps
        .iter()
        .enumerate()
        .map(|(i, a)| Row {
            id: i as i64,
            text: a.name.clone(),
            ticked: true,
        })
        .collect();
    m.buttons = vec![
        button(CLOSE_APPS, "Close them", Look::Main),
        button(NOT_NOW, "Not now", Look::Plain),
        button(ALLOW_TICKED, "Allow ticked for this session", Look::Quiet),
    ];
    m
}

pub fn ask_close(app: &AppWindow, waiting: bool, wait_s: u32) -> PromptModel {
    let title = format!("Please close {}", app.name);
    let mut m = model(Purpose::AskClose, 0, Kind::Block, &title);
    m.lines.push(if waiting {
        "It may be waiting for your answer.".to_string()
    } else {
        "It did not close by itself.".to_string()
    });
    m.buttons = vec![button(OKAY, "Back to work", Look::Main)];
    // Without a question of its own it would be minimized again at once.
    if waiting {
        m.buttons.push(button(SHOW_APP, "Show it", Look::Plain));
    }
    m.buttons.extend(allow_buttons(wait_s));
    m
}

pub fn take_a_break(s: Option<&Session>, worked_ms: i64) -> PromptModel {
    let mut m = model(Purpose::Break, 0, Kind::Break, "Time for a break");
    m.lines
        .push(format!("You have worked for {}.", minutes_text(worked_ms)));
    m.rows = s.map(goals).unwrap_or_default();
    m.buttons = vec![
        button(OKAY, "Okay", Look::Main),
        button(TEN_MORE, "10 more minutes", Look::Plain),
        button(SKIP, "Skip this break", Look::Quiet),
    ];
    m
}

pub fn checkin(s: &Session) -> PromptModel {
    let mut m = model(Purpose::Checkin, 0, Kind::Checkin, "Still on track?");
    m.lines.extend(intention(s));
    m.rows = goals(s);
    m.buttons = vec![
        button(ON_TRACK, "On track", Look::Main),
        button(SIDETRACKED, "Sidetracked", Look::Plain),
        button(NOT_NOW, "Not now", Look::Quiet),
    ];
    m
}

/// `subject`: what the limit is now kept away, when it blocks.
pub fn limit(goal_id: i64, name: &str, subject_blocked: bool, wait_s: u32) -> PromptModel {
    let mut m = model(Purpose::Limit, goal_id, Kind::Block, "Time limit reached");
    m.lines.push(format!("The limit for {name} is used up."));
    m.buttons = vec![button(OKAY, "Okay", Look::Main)];
    if subject_blocked {
        m.buttons.extend(allow_buttons(wait_s));
    }
    m
}

pub fn uncovered(browser: &str) -> PromptModel {
    let mut m = model(
        Purpose::Uncovered,
        0,
        Kind::Block,
        "Websites are not blocked here",
    );
    m.lines.push(format!(
        "Endroll's extension does not cover this window of {browser}."
    ));
    m.buttons = vec![button(OKAY, "Okay", Look::Main)];
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_prompt_numbers_differ_by_purpose_and_detail() {
        let all = [
            id(Purpose::Finished, 0),
            id(Purpose::Missed, 1),
            id(Purpose::Missed, 2),
            id(Purpose::Limit, 1),
            id(Purpose::Uncovered, 0),
        ];
        let mut unique = all.to_vec();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), all.len());
    }

    #[test]
    fn focus_prompt_texts_have_no_long_dash() {
        assert!(!include_str!("texts.rs").contains('\u{2014}'));
    }
}
