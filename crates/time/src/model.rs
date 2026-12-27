//! Data shapes of the time record. Everything here crosses a process boundary as JSON.

use serde::{Deserialize, Deserializer, Serialize};

use crate::USER;

/// An activity period: one application and window title in front, from `start_ts` to `end_ts`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Span {
    /// Row id.
    pub id: i64,
    /// Start, Unix milliseconds.
    pub start_ts: i64,
    /// End, Unix milliseconds; equal to the start right after opening.
    pub end_ts: i64,
    /// Executable file name in lower case, or [`crate::EXCLUDED_APP`].
    pub app: String,
    /// Display name of the application.
    pub app_name: String,
    /// Window title; empty for an unnamed period.
    pub title: String,
    /// Host name of the website in front in a browser; empty when unknown.
    #[serde(default)]
    pub site: String,
    /// The user was there without input: a video or a call kept them.
    #[serde(default)]
    pub passive: bool,
}

/// An activity period about to be opened.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct NewSpan {
    /// Start, Unix milliseconds.
    pub start_ts: i64,
    /// Executable file name in lower case, or [`crate::EXCLUDED_APP`].
    pub app: String,
    /// Display name of the application.
    pub app_name: String,
    /// Window title.
    pub title: String,
    /// Host name of the website in front in a browser; empty when unknown.
    #[serde(default)]
    pub site: String,
    /// The user was there without input: a video or a call kept them.
    #[serde(default)]
    pub passive: bool,
}

/// A project that entries and rules refer to.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Project {
    /// Row id; never reused.
    pub id: i64,
    /// Name, unique ignoring case.
    pub name: String,
    /// Color as `#rrggbb` in lower case.
    pub color: String,
    /// Archived projects are hidden from pickers but keep their entries and rules.
    pub archived: bool,
    /// Creation time, Unix milliseconds.
    pub created_ts: i64,
    /// One line on why it matters; empty when not given.
    #[serde(default)]
    pub why: String,
    /// Its activity counts as a break.
    #[serde(default)]
    pub is_break: bool,
}

/// Changes to a project; `None` leaves a field as it is.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectPatch {
    /// New name.
    pub name: Option<String>,
    /// New color, `#rrggbb`.
    pub color: Option<String>,
    /// Archive or restore.
    pub archived: Option<bool>,
    /// New line on why it matters; empty removes it.
    pub why: Option<String>,
    /// Whether its activity counts as a break.
    pub is_break: Option<bool>,
}

/// A time entry. It is running (a timer) while `end_ts` is `None`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Entry {
    /// Row id; never reused.
    pub id: i64,
    /// Start, Unix milliseconds.
    pub start_ts: i64,
    /// End, Unix milliseconds; `None` while running. Never before the start.
    pub end_ts: Option<i64>,
    /// Project, if any.
    pub project_id: Option<i64>,
    /// Free text.
    pub description: String,
    /// Whose time this is: [`crate::USER`] or an agent's name.
    pub owner: String,
    /// Who created the entry: [`crate::USER`] or an agent's name.
    pub created_by: String,
    /// Creation time, Unix milliseconds.
    pub created_ts: i64,
    /// Time of the last change, Unix milliseconds.
    pub updated_ts: i64,
    /// Tags, sorted by name without regard to case.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The focus session it belongs to.
    #[serde(default)]
    pub session_id: Option<i64>,
    /// The to-do it was started from.
    #[serde(default)]
    pub todo_id: Option<i64>,
}

/// A tag and the number of entries that carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    /// Row id; never reused.
    pub id: i64,
    /// Name as first written; unique without regard to case.
    pub name: String,
    /// Entries (of every owner) with this tag.
    pub entries: u64,
}

/// Result of [`crate::TimeDb::import_csv`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImportReport {
    /// Entries added.
    pub added: u64,
    /// Rows left out because the user already has the entry, or an earlier row of the file is
    /// the same entry.
    pub skipped: u64,
    /// Projects created for names the record did not have.
    pub projects_created: u64,
    /// Tags created for names the record did not have.
    pub tags_created: u64,
    /// One readable sentence per row that could not be read; those rows are skipped too.
    pub errors: Vec<String>,
}

/// What a query over entries is narrowed to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryFilter {
    /// Whose entries.
    pub owner: OwnerFilter,
    /// Only entries with this tag (compared without case); an unknown tag matches nothing.
    #[serde(default)]
    pub tag: Option<String>,
}

impl EntryFilter {
    /// Every entry of the owners `owner` covers.
    pub fn owner(owner: OwnerFilter) -> Self {
        Self { owner, tag: None }
    }
}

/// A finished entry to add. `end_ts` is required by [`crate::TimeDb::entry_add`]; a running
/// entry is created only by [`crate::TimeDb::timer_start`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct NewEntry {
    /// Start, Unix milliseconds.
    pub start_ts: i64,
    /// End, Unix milliseconds. Must be given and not before the start.
    #[serde(default)]
    pub end_ts: Option<i64>,
    /// Project, if any.
    #[serde(default)]
    pub project_id: Option<i64>,
    /// Free text.
    #[serde(default)]
    pub description: String,
    /// Whose time this is.
    pub owner: String,
    /// Who creates the entry.
    pub created_by: String,
    /// Tags; created when new. Names are trimmed, 1 to 40 characters, without a comma.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// A timer to start.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct NewTimer {
    /// Start of the new entry ("I started at 9:00"); `None` means now.
    #[serde(default)]
    pub start_ts: Option<i64>,
    /// Project, if any.
    #[serde(default)]
    pub project_id: Option<i64>,
    /// Free text.
    #[serde(default)]
    pub description: String,
    /// Whose time this is.
    pub owner: String,
    /// Who starts the timer.
    pub created_by: String,
    /// Tags; created when new.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The to-do it is started from.
    #[serde(default)]
    pub todo_id: Option<i64>,
}

/// Changes to an entry; `None` leaves a field as it is. An end cannot be cleared; setting the end
/// of a running entry stops it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EntryPatch {
    /// New start.
    pub start_ts: Option<i64>,
    /// New end.
    pub end_ts: Option<i64>,
    /// New description.
    pub description: Option<String>,
    /// `Some(Some(id))` sets the project, `Some(None)` clears it. In JSON: a number sets, `null`
    /// clears, a missing key leaves it.
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub project_id: Option<Option<i64>>,
    /// Replaces the tags (an empty list removes them all); `None` leaves them.
    pub tags: Option<Vec<String>>,
}

/// Deserialize a present key (also `null`) as `Some(..)`, so a missing key stays `None`.
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Whose entries a query covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerFilter {
    /// The person's own entries.
    User,
    /// Everyone but the user.
    Agents,
    /// One named owner.
    Owner(String),
    /// Every owner.
    All,
}

impl OwnerFilter {
    /// Whether an entry of `owner` passes the filter.
    pub fn matches(&self, owner: &str) -> bool {
        match self {
            OwnerFilter::User => owner == USER,
            OwnerFilter::Agents => owner != USER,
            OwnerFilter::Owner(name) => owner == name.trim(),
            OwnerFilter::All => true,
        }
    }
}

/// What a rule looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleField {
    /// The executable name or the display name of the application.
    App,
    /// The window title.
    Title,
    /// The website of a browser period.
    Site,
}

/// Assigns activity to a project when `pattern` is a substring (ignoring case) of the field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// Row id; never reused.
    pub id: i64,
    /// Project the matching activity belongs to.
    pub project_id: i64,
    /// What the pattern is compared with.
    pub field: RuleField,
    /// Text to find; never empty.
    pub pattern: String,
    /// Lower comes first; ties go to the lower id.
    pub priority: i64,
    /// Disabled rules never match.
    pub enabled: bool,
    /// The rule applies only to periods that start at this time or later, Unix milliseconds;
    /// `None` means to all activity.
    #[serde(default)]
    pub from_ts: Option<i64>,
    /// Who made it: [`crate::USER`], or the name of the AI or agent that did.
    #[serde(default)]
    pub source: String,
}

/// Assigns the activity of one application in a time range to a project. It decides before any
/// rule.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Assignment {
    /// Row id; never reused.
    pub id: i64,
    /// A period belongs to it when the period starts in `[start_ts, end_ts)`.
    pub start_ts: i64,
    /// End of the range, exclusive.
    pub end_ts: i64,
    /// Executable name or display name, compared whole and ignoring case.
    pub app: String,
    /// Text the window title must contain, ignoring case; `None` means any title.
    pub title: Option<String>,
    /// Project the activity belongs to.
    pub project_id: i64,
    /// Who made it: [`crate::USER`], or the name of the AI or agent that did.
    pub source: String,
    /// Creation time, Unix milliseconds. Where several assignments cover a period, the newest
    /// decides.
    pub created_ts: i64,
    /// Host name of the website, with its subdomains; `None` means any.
    #[serde(default)]
    pub site: Option<String>,
}

/// An assignment to create; see [`Assignment`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct NewAssignment {
    /// Start of the range.
    pub start_ts: i64,
    /// End of the range, exclusive; after the start.
    pub end_ts: i64,
    /// Executable name or display name of the application.
    pub app: String,
    /// Text the window title must contain; `None` or blank means any title.
    #[serde(default)]
    pub title: Option<String>,
    /// Project the activity belongs to.
    pub project_id: i64,
    /// Who makes it.
    pub source: String,
    /// Host name of the website, with its subdomains; `None` means any.
    #[serde(default)]
    pub site: Option<String>,
}

/// A rule to create.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewRule {
    /// Project the matching activity belongs to.
    pub project_id: i64,
    /// What the pattern is compared with.
    pub field: RuleField,
    /// Text to find; must not be empty.
    pub pattern: String,
    /// Lower comes first.
    #[serde(default)]
    pub priority: i64,
    /// Whether the rule takes part in matching.
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// Changes to a rule; `None` leaves a field as it is.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RulePatch {
    /// New project.
    pub project_id: Option<i64>,
    /// New field.
    pub field: Option<RuleField>,
    /// New pattern.
    pub pattern: Option<String>,
    /// New priority.
    pub priority: Option<i64>,
    /// Enable or disable.
    pub enabled: Option<bool>,
    /// `Some(Some(ts))` sets the start time, `Some(None)` clears it. In JSON: a number sets,
    /// `null` clears, a missing key leaves it.
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub from_ts: Option<Option<i64>>,
}

/// How [`crate::TimeDb::activity_summary`] groups activity periods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityGroup {
    /// Per application.
    App,
    /// Per application and window title.
    Title,
    /// Per project that assignments and rules give; unmatched time under no project.
    Project,
    /// Per website; periods without one under the empty key.
    Site,
}

/// Time of one group of activity periods.
///
/// - `App`: `key` is the executable name, `label` the display name.
/// - `Title`: `key` is the executable name, a tab character and the title; `label` is the title
///   (the display name when the title is empty).
/// - `Project`: `key` is the project id as text (empty for no project), `label` the project name
///   (`No project` for unmatched time), `app` and `app_name` are empty.
/// - `Site`: `key`, `label` and `site` are the host name, all empty for periods without a
///   website (the caller labels them); `app` and `app_name` are empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityTotal {
    /// Unique within one result.
    pub key: String,
    /// Text to show.
    pub label: String,
    /// Executable name; empty when grouped by project.
    pub app: String,
    /// Display name of the application; empty when grouped by project.
    #[serde(default)]
    pub app_name: String,
    /// Project, when grouped by project and an assignment or rule matched.
    pub project_id: Option<i64>,
    /// Time inside the asked range, milliseconds.
    pub ms: i64,
    /// Host name, when grouped by website; otherwise empty.
    #[serde(default)]
    pub site: String,
    /// The project is a break; only when grouped by project.
    #[serde(default)]
    pub is_break: bool,
}

/// Entry time of one project and owner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntryTotal {
    /// Project, if any.
    pub project_id: Option<i64>,
    /// Whose time.
    pub owner: String,
    /// Time inside the asked range, milliseconds; overlapping entries each count in full.
    pub ms: i64,
    /// Number of entries that touch the range.
    pub count: u64,
}

/// Totals of one local day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DayTotal {
    /// Local calendar day as YYYYMMDD.
    pub day: u32,
    /// Time of activity periods without breaks.
    pub active_ms: i64,
    /// Time of activity periods sorted to a break project; not part of `active_ms`.
    #[serde(default)]
    pub break_ms: i64,
    /// How much of `active_ms` was without input.
    #[serde(default)]
    pub passive_ms: i64,
    /// Time covered by the user's entries; overlapping entries count once.
    pub user_ms: i64,
    /// Time covered by agents' own entries; overlapping entries of one agent count once, and the
    /// agents are added up.
    pub agent_ms: i64,
}

/// Entry time of one local day, project and owner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DayProjectTotal {
    /// Local calendar day as YYYYMMDD.
    pub day: u32,
    /// Project, if any.
    pub project_id: Option<i64>,
    /// Whose time.
    pub owner: String,
    /// Time inside the day and the asked range; overlapping entries each count in full.
    pub ms: i64,
}

/// Totals of a whole range, as [`crate::TimeDb::range_totals`] counts them, so that no caller
/// adds durations up itself. All in milliseconds.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RangeTotals {
    /// As [`DayTotal::active_ms`].
    pub active_ms: i64,
    /// As [`DayTotal::break_ms`].
    #[serde(default)]
    pub break_ms: i64,
    /// As [`DayTotal::passive_ms`].
    #[serde(default)]
    pub passive_ms: i64,
    /// Time covered by the user's entries; overlapping entries count once.
    pub user_ms: i64,
    /// Time covered by agents' own entries, as in [`DayTotal::agent_ms`].
    pub agent_ms: i64,
    /// The user's entry time with each entry in full, so overlaps count again: the sum of the
    /// user's per-project totals.
    pub entered_ms: i64,
    /// Entry time per owner, each entry in full, longest first.
    pub owners: Vec<OwnerTotal>,
    /// The days with any time, oldest first.
    pub days: Vec<RangeDay>,
}

/// Entry time of one owner in a range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnerTotal {
    /// Whose time.
    pub owner: String,
    /// Time inside the range; overlapping entries each count in full.
    pub ms: i64,
    /// Number of entries that touch the range.
    pub count: u64,
}

/// One local day of [`RangeTotals`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RangeDay {
    /// Local calendar day as YYYYMMDD.
    pub day: u32,
    /// As [`DayTotal::active_ms`].
    pub active_ms: i64,
    /// As [`DayTotal::break_ms`].
    #[serde(default)]
    pub break_ms: i64,
    /// As [`DayTotal::passive_ms`].
    #[serde(default)]
    pub passive_ms: i64,
    /// As [`DayTotal::user_ms`].
    pub user_ms: i64,
    /// As [`DayTotal::agent_ms`].
    pub agent_ms: i64,
    /// The user's entry time of the day with each entry in full.
    pub entered_ms: i64,
}

/// Switches of [`crate::TimeDb::suggest`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuggestOptions {
    /// Periods of one project no further apart than this become one suggestion.
    pub merge_gap_ms: i64,
    /// Suggestions with less activity than this are left out.
    pub min_ms: i64,
    /// Time this owner's entries already cover is not suggested.
    pub owner: String,
}

impl Default for SuggestOptions {
    fn default() -> Self {
        Self {
            merge_gap_ms: 5 * 60_000,
            min_ms: 5 * 60_000,
            owner: USER.to_string(),
        }
    }
}

/// An entry the activity suggests. It becomes an entry only when the caller adds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    /// Start of the first period in it.
    pub start_ts: i64,
    /// End of the last period in it.
    pub end_ts: i64,
    /// Project the rules assign.
    pub project_id: i64,
    /// Activity inside, without the gaps.
    pub active_ms: i64,
    /// Executable names of the applications involved, most time first.
    pub apps: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_patch_tells_a_missing_project_from_a_cleared_one() {
        let leave: EntryPatch = serde_json::from_str(r#"{"description":"x"}"#).unwrap();
        assert_eq!(leave.project_id, None);
        assert_eq!(leave.description.as_deref(), Some("x"));
        let clear: EntryPatch = serde_json::from_str(r#"{"project_id":null}"#).unwrap();
        assert_eq!(clear.project_id, Some(None));
        let set: EntryPatch = serde_json::from_str(r#"{"project_id":7}"#).unwrap();
        assert_eq!(set.project_id, Some(Some(7)));
        for p in [leave, clear, set] {
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<EntryPatch>(&json).unwrap(), p);
        }
    }

    #[test]
    fn shapes_use_the_documented_wire_names_and_defaults() {
        assert_eq!(
            serde_json::to_string(&OwnerFilter::Agents).unwrap(),
            r#""agents""#
        );
        assert_eq!(
            serde_json::to_string(&OwnerFilter::Owner("codex".into())).unwrap(),
            r#"{"owner":"codex"}"#
        );
        assert_eq!(
            serde_json::to_string(&RuleField::Title).unwrap(),
            r#""title""#
        );
        assert_eq!(
            serde_json::to_string(&ActivityGroup::Project).unwrap(),
            r#""project""#
        );
        let opts: SuggestOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(
            (opts.merge_gap_ms, opts.min_ms, opts.owner.as_str()),
            (300_000, 300_000, USER)
        );
        let rule: NewRule =
            serde_json::from_str(r#"{"project_id":1,"field":"app","pattern":"code"}"#).unwrap();
        assert!(rule.enabled);
        assert_eq!(rule.priority, 0);
        let timer: NewTimer =
            serde_json::from_str(r#"{"owner":"user","created_by":"user"}"#).unwrap();
        assert_eq!(timer.start_ts, None);
    }

    #[test]
    fn owner_filters_match_as_named() {
        assert!(OwnerFilter::User.matches(USER));
        assert!(!OwnerFilter::User.matches("codex"));
        assert!(OwnerFilter::Agents.matches("codex"));
        assert!(!OwnerFilter::Agents.matches(USER));
        assert!(OwnerFilter::Owner("codex".into()).matches("codex"));
        assert!(!OwnerFilter::Owner("codex".into()).matches("claude"));
        assert!(OwnerFilter::All.matches("anyone"));
    }
}
