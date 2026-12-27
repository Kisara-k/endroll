//! Shapes of the focus suite that more than one program uses: sessions, schedules, lists, to-dos
//! and time goals, and the changes the recorder takes over the control pipe. All times are Unix
//! milliseconds; days are local, as YYYYMMDD.

use serde::{Deserialize, Deserializer, Serialize};

/// Shortest and longest session with a length.
pub const MIN_SESSION_MS: i64 = 60_000;
pub const MAX_SESSION_MS: i64 = 10 * 3_600_000;
pub const MAX_GOALS: usize = 20;
/// Longest intention, goal, to-do title or name, in characters.
pub const MAX_LINE_CHARS: usize = 200;
/// Longest note of a to-do, in characters.
pub const MAX_NOTE_CHARS: usize = 4_000;
/// "Continue" is offered this long after a session's end.
pub const CONTINUE_WITHIN_MS: i64 = 15 * 60_000;
/// A session without an end is paused after this long without input.
pub const AWAY_PAUSE_MS: i64 = 15 * 60_000;
/// A paused session ends after this long, or at midnight.
pub const PAUSE_LIMIT_MS: i64 = 4 * 3_600_000;
/// How long a missed planned session without an end is offered.
pub const OPEN_OFFER_MS: i64 = 2 * 3_600_000;

/// Deserialize a present key (also `null`) as `Some(..)`, so a missing key stays `None`.
pub fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// What an agent calls the thing on its own side: a source ("franziska") and an id there.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub source: String,
    pub id: String,
}

/// What a session does besides running; also "the last settings" and part of a schedule.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct FocusOptions {
    /// Block or allow list.
    pub list_id: Option<i64>,
    /// Suggest a break after this much work, and how long it is.
    pub break_every_ms: Option<i64>,
    pub break_ms: Option<i64>,
    pub checkin_every_ms: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct NewGoal {
    /// May be empty when `todo_id` is given: the to-do's title is taken.
    pub text: String,
    pub todo_id: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct NewSession {
    /// `None`: no end.
    pub planned_ms: Option<i64>,
    pub intention: String,
    pub goals: Vec<NewGoal>,
    pub project_id: Option<i64>,
    /// The to-do it was started from.
    pub todo_id: Option<i64>,
    pub options: FocusOptions,
    pub reference: Option<Reference>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Running,
    Paused,
    Completed,
    EndedEarly,
}

impl SessionStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Paused)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PauseKind {
    User,
    /// The user was away from a session without an end.
    Away,
    Break,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Goal {
    pub id: i64,
    pub text: String,
    /// When it was ticked. For a goal made from a to-do this is the to-do's.
    pub done_ts: Option<i64>,
    #[serde(default)]
    pub todo_id: Option<i64>,
}

/// One focus session. At most one is running or paused.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Session {
    /// Never reused.
    pub id: i64,
    pub status: SessionStatus,
    pub started_ts: i64,
    /// `None`: no end.
    pub planned_ms: Option<i64>,
    /// When it completes; `None` without an end and while paused.
    pub ends_ts: Option<i64>,
    /// Start of the present stretch without a pause.
    pub resumed_ts: Option<i64>,
    pub paused_ts: Option<i64>,
    pub pause_kind: Option<PauseKind>,
    /// End of the break it is paused for.
    pub pause_until: Option<i64>,
    /// Time without pauses up to `resumed_ts`; use [`Session::focused_at`].
    pub focused_ms: i64,
    /// Time left while paused; `None` without an end and while running.
    #[serde(default)]
    pub paused_left_ms: Option<i64>,
    pub ended_ts: Option<i64>,
    /// Grows with every finished session; what "after" in queries means.
    pub finish_no: Option<i64>,
    pub intention: String,
    pub goals: Vec<Goal>,
    pub project_id: Option<i64>,
    #[serde(default)]
    pub todo_id: Option<i64>,
    /// The session this one continues.
    pub continues_id: Option<i64>,
    pub schedule_id: Option<i64>,
    pub schedule_day: Option<u32>,
    pub options: FocusOptions,
    pub reference: Option<Reference>,
    pub created_by: String,
    pub updated_ts: i64,
}

impl Session {
    /// Time without pauses at `now`.
    pub fn focused_at(&self, now: i64) -> i64 {
        let open = match (self.status, self.resumed_ts) {
            (SessionStatus::Running, Some(from)) => {
                (self.ends_ts.map_or(now, |end| now.min(end)) - from).max(0)
            }
            _ => 0,
        };
        self.focused_ms + open
    }

    /// Time left at `now`; `None` without an end or when finished.
    pub fn left_at(&self, now: i64) -> Option<i64> {
        match self.status {
            SessionStatus::Running => self.ends_ts.map(|end| (end - now).max(0)),
            SessionStatus::Paused => self.paused_left_ms,
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionEventKind {
    Paused,
    Resumed,
    TimeChanged,
    /// `subject`: application or website that was kept away.
    Blocked,
    /// `subject` was allowed, until `until_ts` or for the rest of the session.
    Allowed,
    /// The user answered that `subject`, open since before, stays open (minimized).
    Kept,
    /// `note`: `suggested`, `taken`, `postponed`, `skipped`, `over`.
    Break,
    /// `note`: `asked`, `on_track`, `sidetracked`, `not_now`.
    Checkin,
}

/// Something that happened during a session. Not part of the change history.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionEvent {
    pub id: i64,
    pub session_id: i64,
    pub ts: i64,
    pub kind: SessionEventKind,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub until_ts: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckinAnswer {
    OnTrack,
    Sidetracked,
    NotNow,
}

/// What may be given another time while it runs, and corrected afterwards. A missing key leaves
/// the field, `null` clears it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SessionPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intention: Option<String>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub project_id: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<FocusOptions>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub reference: Option<Option<Reference>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "goal", rename_all = "snake_case")]
pub enum GoalChange {
    Add {
        #[serde(flatten)]
        new: NewGoal,
    },
    Edit {
        id: i64,
        text: String,
    },
    Done {
        id: i64,
        done: bool,
    },
    Remove {
        id: i64,
    },
}

/// An application (executable name) or a website a session keeps away.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct Subject {
    pub kind: ItemKind,
    /// Executable name in lower case, or host name.
    pub name: String,
}

/// A change to focus sessions, which the recorder carries out. Everything but `Start`,
/// `StartMissed` and `Skip` is about the current session, and is refused when `session` in the
/// request names another one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FocusAction {
    Start {
        new: NewSession,
    },
    Pause,
    /// Also ends a break early.
    Resume,
    /// Give this much more (or, negative, less) time.
    AddTime {
        ms: i64,
    },
    /// Complete at this time; `null` removes the end.
    SetEnd {
        ends_ts: Option<i64>,
    },
    End,
    /// Go on after a session that finished less than [`CONTINUE_WITHIN_MS`] ago.
    Continue,
    /// Pause for a break; without a length the session's, else ten minutes.
    TakeBreak {
        ms: Option<i64>,
    },
    /// "10 more minutes" to a suggested break; `skip` leaves this one out.
    PostponeBreak {
        skip: bool,
    },
    Edit {
        patch: SessionPatch,
    },
    Goal {
        change: GoalChange,
    },
    /// Let something through: for `minutes`, or for the rest of the session.
    Allow {
        subject: Subject,
        minutes: Option<u32>,
    },
    Checkin {
        answer: CheckinAnswer,
    },
    /// Start a planned session that was missed on `day`.
    StartMissed {
        schedule_id: i64,
        day: u32,
    },
    /// Leave out a planned session on `day` (`undo` takes that back).
    Skip {
        schedule_id: i64,
        day: u32,
        #[serde(default)]
        undo: bool,
    },
}

/// The current session as a status shows it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CurrentSession {
    pub session: Session,
    /// At the status's `now_ts`.
    pub left_ms: Option<i64>,
    pub focused_ms: i64,
    /// Name of the project, for programs that do not read the time record.
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub list: Option<ListName>,
    /// When a break is suggested, if work goes on.
    #[serde(default)]
    pub break_due_ts: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ListName {
    pub id: i64,
    pub name: String,
    pub mode: ListMode,
}

/// A planned session that did not start; offered until `until_ts`, listed until the day ends.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MissedStart {
    pub schedule_id: i64,
    pub day: u32,
    pub name: String,
    pub start_ts: i64,
    pub until_ts: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NextStart {
    pub schedule_id: i64,
    pub day: u32,
    pub name: String,
    pub start_ts: i64,
}

/// The focus part of the recorder's status.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct FocusStatus {
    pub current: Option<CurrentSession>,
    /// The session that finished last, while it can be continued.
    pub finished: Option<Session>,
    pub missed: Vec<MissedStart>,
    pub next: Option<NextStart>,
    /// Applications and websites kept away because a time goal's limit is reached.
    pub limited: Vec<Subject>,
    /// Browsers whose extension is connected, by executable name.
    pub browsers: Vec<String>,
}

// ----- schedules --------------------------------------------------------------------------------

/// A session to start once (`day`) or on weekdays (`weekdays`), at a local time.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Schedule {
    pub id: i64,
    /// Shown in notices; empty: the intention, else "Focus".
    pub name: String,
    pub enabled: bool,
    pub day: Option<u32>,
    /// Bit 0 is Monday, bit 6 Sunday.
    pub weekdays: Option<u8>,
    /// Minutes after local midnight.
    pub start_minute: u32,
    /// The first day it applies to: later than the day it was made or turned on when its time had
    /// passed.
    pub from_day: u32,
    /// What starts. Its `reference` is the schedule's.
    pub session: NewSession,
    pub created_by: String,
    pub updated_ts: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewSchedule {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub day: Option<u32>,
    #[serde(default)]
    pub weekdays: Option<u8>,
    pub start_minute: u32,
    #[serde(default)]
    pub session: NewSession,
}

/// A missing key leaves a field. Setting `day` clears `weekdays` and the other way round.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SchedulePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_minute: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<NewSession>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DayState {
    Started,
    Missed,
    Skipped,
}

/// What became of a schedule on one day. No row: nothing yet.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScheduleDay {
    pub schedule_id: i64,
    pub day: u32,
    pub state: DayState,
    pub session_id: Option<i64>,
}

// ----- lists ------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ListMode {
    /// What is on the list is kept away.
    #[default]
    Block,
    /// Only what is on the list is allowed.
    Allow,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    App,
    Site,
}

/// What happens to a blocked application.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlockAction {
    #[default]
    Close,
    Minimize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BlockItem {
    pub kind: ItemKind,
    /// An executable name in lower case, or a host name with its subdomains, optionally with the
    /// beginning of a path (`example.com/videos`).
    pub pattern: String,
    /// Applications only.
    #[serde(default)]
    pub action: BlockAction,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BlockList {
    pub id: i64,
    pub name: String,
    pub mode: ListMode,
    pub items: Vec<BlockItem>,
    pub created_by: String,
    pub updated_ts: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewBlockList {
    pub name: String,
    #[serde(default)]
    pub mode: ListMode,
    #[serde(default)]
    pub items: Vec<BlockItem>,
}

/// `items` replaces all items.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct BlockListPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<ListMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<BlockItem>>,
}

// ----- to-dos and time goals --------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Todo {
    /// Never reused.
    pub id: i64,
    pub title: String,
    pub note: String,
    pub project_id: Option<i64>,
    /// Lower comes first.
    pub position: i64,
    pub done_ts: Option<i64>,
    /// Set on a deleted one, which only queries by `change_no` return.
    pub deleted_ts: Option<i64>,
    pub created_ts: i64,
    pub updated_ts: i64,
    /// Grows with every change to any to-do; what "after" in queries means.
    pub change_no: i64,
    pub reference: Option<Reference>,
    pub created_by: String,
    /// Time of the entries started from it, milliseconds.
    #[serde(default)]
    pub tracked_ms: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct NewTodo {
    pub title: String,
    pub note: String,
    pub project_id: Option<i64>,
    pub reference: Option<Reference>,
}

/// A missing key leaves a field, `null` clears it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct TodoPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub project_id: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    /// Put it before this to-do; `null` puts it last.
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub before: Option<Option<i64>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub reference: Option<Option<Reference>>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GoalDirection {
    AtLeast,
    AtMost,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GoalPeriod {
    Day,
    /// From Monday.
    Week,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GoalField {
    /// `value` is the project's id.
    Project,
    /// `value` is an executable name.
    App,
    /// `value` is a host name; its subdomains count too.
    Site,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TimeGoal {
    pub id: i64,
    pub direction: GoalDirection,
    pub ms: i64,
    pub per: GoalPeriod,
    pub field: GoalField,
    pub value: String,
    /// At the limit, keep the application or website away (`at_most` only, not for projects).
    pub block: bool,
    pub enabled: bool,
    pub created_by: String,
    pub updated_ts: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewTimeGoal {
    pub direction: GoalDirection,
    pub ms: i64,
    pub per: GoalPeriod,
    pub field: GoalField,
    pub value: String,
    #[serde(default)]
    pub block: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct TimeGoalPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<GoalDirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per: Option<GoalPeriod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

// ----- questions and reports --------------------------------------------------------------------

/// Which sessions to read; all conditions hold. The default is every session, newest first.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SessionFilter {
    /// Started in `[from, to)`.
    pub from: Option<i64>,
    pub to: Option<i64>,
    /// Finished with a number above this one, in the order of the numbers.
    pub after_no: Option<i64>,
    pub limit: Option<u32>,
}

/// Which to-dos to read. The default is every to-do that is not deleted, by position.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct TodoFilter {
    /// Changed with a number above this one, deleted ones too, in the order of the numbers.
    pub after_no: Option<i64>,
    /// Only those not done.
    pub open: bool,
    pub limit: Option<u32>,
}

/// What a session came to. Computed when asked, from the session, its events and the activity.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SessionSummary {
    pub planned_ms: Option<i64>,
    /// From the start to the end (or now), pauses included.
    pub elapsed_ms: i64,
    /// Without pauses.
    pub focused_ms: i64,
    pub goals_done: u32,
    pub goals_total: u32,
    /// Recorded activity outside pauses: sorted to the session's project, and everything else.
    /// Without a project everything is `elsewhere_ms`.
    pub in_project_ms: i64,
    pub elsewhere_ms: i64,
    /// Outside pauses, without recorded activity.
    pub away_ms: i64,
    /// Changes from one application to another.
    pub switches: u32,
    pub blocked: u32,
    pub allowed: u32,
    pub breaks: u32,
    pub break_ms: i64,
    pub on_track: u32,
    pub sidetracked: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionReport {
    pub session: Session,
    pub events: Vec<SessionEvent>,
    pub summary: SessionSummary,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GoalProgress {
    pub goal: TimeGoal,
    /// What it is about, for people: project, application or website.
    pub name: String,
    /// Time in the present day or week.
    pub used_ms: i64,
    pub from_ts: i64,
    pub to_ts: i64,
    /// At least: reached. At most: used up.
    pub reached: bool,
}

/// The longest time on one project; other activity of up to a minute in between is part of it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Stretch {
    pub from_ts: i64,
    pub to_ts: i64,
    pub ms: i64,
    pub project_id: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Figures {
    pub longest: Option<Stretch>,
    /// Changes between applications per hour of active time.
    pub switches_per_hour: Option<f64>,
    pub sessions_completed: u32,
    pub sessions_ended_early: u32,
    /// Of finished sessions with a length.
    pub planned_ms: i64,
    pub planned_focused_ms: i64,
    /// Time without pauses in sessions by local hour, 24 values.
    pub focus_by_hour: Vec<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProjectShare {
    /// `None`: not sorted.
    pub project_id: Option<i64>,
    pub name: String,
    pub activity_ms: i64,
    pub entries_ms: i64,
    pub is_break: bool,
}

/// Everything the page of one day shows. Suggestions are left to the caller, which has their
/// options.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct DayReview {
    pub day: u32,
    pub from_ts: i64,
    pub to_ts: i64,
    /// Recorded activity without breaks.
    pub active_ms: i64,
    /// Of it, without input.
    pub passive_ms: i64,
    /// Activity sorted to projects that are breaks.
    pub break_ms: i64,
    pub unsorted_ms: i64,
    /// The user's entries.
    pub entries_ms: i64,
    pub projects: Vec<ProjectShare>,
    pub sessions: Vec<SessionReport>,
    pub missed: Vec<MissedStart>,
    pub todos_done: Vec<Todo>,
    pub goals: Vec<GoalProgress>,
    pub figures: Figures,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_key_leaves_a_field_and_null_clears_it() {
        let p: SessionPatch = serde_json::from_str(r#"{"project_id":null}"#).unwrap();
        assert_eq!((p.project_id, p.reference.is_none()), (Some(None), true));
        assert_eq!(serde_json::to_string(&p).unwrap(), r#"{"project_id":null}"#);
        assert_eq!(
            serde_json::to_string(&SessionPatch::default()).unwrap(),
            "{}"
        );
    }

    #[test]
    fn a_goal_change_reads_flat() {
        let c: GoalChange = serde_json::from_str(r#"{"goal":"add","text":"Draft"}"#).unwrap();
        assert!(matches!(c, GoalChange::Add { new } if new.text == "Draft"));
    }
}
