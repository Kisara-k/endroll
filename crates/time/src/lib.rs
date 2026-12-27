//! The time record of Endroll: activity periods written by the recorder, and the projects,
//! entries, rules and reports the viewer and the command-line program work with.
//!
//! The interface is specified in `docs/plans/m3-time-tracking.md`.
//!
//! Three processes (recorder, viewer, command-line program) open the one SQLite file at the same
//! time. Every operation that reads and then writes runs in a `BEGIN IMMEDIATE` transaction, and
//! the schema itself forbids a second running entry per owner, so the rules of the record hold
//! whatever the callers do.
//!
//! All times are Unix milliseconds in UTC. Ranges are half-open: `[from, to)`.

mod assignments;
mod changes;
mod csv;
mod days;
mod db;
mod entries;
mod error;
mod focus;
mod goals;
mod intervals;
mod lists;
mod model;
mod projects;
mod redact;
mod reports;
mod review;
mod rules;
mod schedules;
mod sorter;
mod spans;
mod suggest;
mod tags;
mod todos;

/// The journal's types, for callers that list and undo changes.
pub use agent_kit::history;
pub use changes::{Actor, TARGET_KINDS, TimeApplier};
pub use days::local_day_range;
pub use db::{SCHEMA_VERSION, TimeDb};
pub use error::{Error, Result};
pub use focus::{NewEvent, StartedBy};
pub use model::{
    ActivityGroup, ActivityTotal, Assignment, DayProjectTotal, DayTotal, Entry, EntryFilter,
    EntryPatch, EntryTotal, ImportReport, NewAssignment, NewEntry, NewRule, NewSpan, NewTimer,
    OwnerFilter, OwnerTotal, Project, ProjectPatch, RangeDay, RangeTotals, Rule, RuleField,
    RulePatch, Span, SuggestOptions, Suggestion, Tag,
};
pub use projects::PALETTE;
pub use redact::{Exclusions, REDACT_MERGE_GAP_MS, redact, redact_suggestions, redact_totals};
pub use sorter::{Sorted, SortedBy, Sorter};
pub use tags::MAX_TAG_CHARS;

/// Owner of the person's own time. Every other owner is the name of an agent.
pub const USER: &str = "user";

/// `app` of an unnamed period: an excluded application was in front. Such a period has the
/// display name [`EXCLUDED_NAME`] and an empty title.
pub const EXCLUDED_APP: &str = "(excluded)";

/// Display name (`app_name`) of an unnamed period.
pub const EXCLUDED_NAME: &str = "Excluded";

/// Longest owner or creator name, in characters.
pub const MAX_NAME_CHARS: usize = 64;
