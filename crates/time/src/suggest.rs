//! Suggested entries: stretches of activity that assignments or rules give a project and that no
//! entry of the owner covers yet.

use std::collections::{BTreeMap, HashMap};

use crate::EXCLUDED_APP;
use crate::db::TimeDb;
use crate::error::Result;
use crate::intervals::{Interval, clip, subtract, union};
use crate::model::{OwnerFilter, Span, SuggestOptions, Suggestion};
use crate::redact::Exclusions;
use crate::reports::clip_entry;

impl TimeDb {
    /// Suggestions for `[from, to)`, by start.
    ///
    /// Periods that the [`Sorter`] gives the same project are merged when the gap between them is at
    /// most `merge_gap_ms` (whatever fills the gap). Time that entries of `opts.owner` already
    /// cover, in any project, is taken out, which can cut a suggestion in two. What is left is
    /// dropped when it holds less than `min_ms` of activity. Activity of a break project is never
    /// suggested. Nothing is written.
    pub fn suggest(
        &self,
        from: i64,
        to: i64,
        now: i64,
        opts: &SuggestOptions,
    ) -> Result<Vec<Suggestion>> {
        self.suggest_excluding(from, to, now, opts, &Exclusions::default())
    }

    /// [`TimeDb::suggest`] for agents and models: a period that `excluded` covers is listed as
    /// [`EXCLUDED_APP`] in `apps`. It is still sorted by what it was.
    pub fn suggest_excluding(
        &self,
        from: i64,
        to: i64,
        now: i64,
        opts: &SuggestOptions,
        excluded: &Exclusions,
    ) -> Result<Vec<Suggestion>> {
        let spans = self.spans_between(from, to)?;
        let sorter = self.sorter()?;
        let owner = OwnerFilter::Owner(opts.owner.trim().to_string());
        let covered = union(
            self.entries_between(from, to, &owner)?
                .iter()
                .filter_map(|e| clip_entry(e, from, to, now))
                .collect(),
        );
        let breaks = self.break_projects()?;
        let work = |s: &Span| sorter.project_of(s).filter(|p| !breaks.contains(p));
        Ok(build(&spans, work, excluded, &covered, from, to, opts))
    }
}

/// A sorted part of a period.
struct Piece<'a> {
    start: i64,
    end: i64,
    app: &'a str,
}

/// The suggestions for periods (by start), the project `work` gives each and the owner's covered time (sorted, not
/// overlapping).
fn build(
    spans: &[Span],
    work: impl Fn(&Span) -> Option<i64>,
    excluded: &Exclusions,
    covered: &[Interval],
    from: i64,
    to: i64,
    opts: &SuggestOptions,
) -> Vec<Suggestion> {
    let gap = opts.merge_gap_ms.max(0);
    let mut by_project: BTreeMap<i64, Vec<Piece>> = BTreeMap::new();
    for s in spans {
        let Some((start, end)) = clip(s.start_ts, s.end_ts, from, to) else {
            continue;
        };
        if let Some(project_id) = work(s) {
            let app = if excluded.covers(&s.app, &s.title, &s.site) {
                EXCLUDED_APP
            } else {
                &s.app
            };
            by_project
                .entry(project_id)
                .or_default()
                .push(Piece { start, end, app });
        }
    }
    let mut out = Vec::new();
    for (project_id, mut pieces) in by_project {
        pieces.sort_by_key(|p| (p.start, p.end));
        // Runs: consecutive pieces no further apart than the gap.
        let mut first = 0;
        while first < pieces.len() {
            let mut run_end = pieces[first].end;
            let mut next = first + 1;
            while next < pieces.len() && pieces[next].start - run_end <= gap {
                run_end = run_end.max(pieces[next].end);
                next += 1;
            }
            let run = &pieces[first..next];
            for part in subtract((run[0].start, run_end), covered) {
                out.extend(suggestion(project_id, run, part, opts.min_ms));
            }
            first = next;
        }
    }
    out.sort_by_key(|s| (s.start_ts, s.project_id));
    out
}

/// What a run holds inside one uncovered part, if that is enough activity.
fn suggestion(project_id: i64, run: &[Piece], part: Interval, min_ms: i64) -> Option<Suggestion> {
    let mut bounds: Option<Interval> = None;
    let mut active_ms = 0;
    let mut apps: HashMap<&str, i64> = HashMap::new();
    for p in run {
        let Some((start, end)) = clip(p.start, p.end, part.0, part.1) else {
            continue;
        };
        bounds = Some(match bounds {
            Some((s, e)) => (s.min(start), e.max(end)),
            None => (start, end),
        });
        active_ms += end - start;
        *apps.entry(p.app).or_default() += end - start;
    }
    let (start_ts, end_ts) = bounds?;
    if active_ms < min_ms {
        return None;
    }
    let mut apps: Vec<(&str, i64)> = apps.into_iter().collect();
    apps.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    Some(Suggestion {
        start_ts,
        end_ts,
        project_id,
        active_ms,
        apps: apps.into_iter().map(|(app, _)| app.to_string()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testutil::*;
    use crate::entries::testutil::{entry, timer};
    use crate::rules::testutil::rule;
    use crate::spans::testutil::span;
    use crate::{NewTimer, RuleField, USER};

    struct Setup {
        _dir: tempfile::TempDir,
        db: TimeDb,
        code: i64,
        chat: i64,
    }

    /// Rules: the editor and titles naming the project belong to `code`, Slack to `chat`.
    fn setup() -> Setup {
        let (dir, db) = open();
        let code = db.project_create("Endroll", None, T0).unwrap().id;
        let chat = db.project_create("Chat", None, T0).unwrap().id;
        rule(&db, code, RuleField::App, "code", 0);
        rule(&db, code, RuleField::Title, "endroll", 0);
        rule(&db, chat, RuleField::App, "slack", 0);
        Setup {
            _dir: dir,
            db,
            code,
            chat,
        }
    }

    fn suggest(s: &Setup, now: i64) -> Vec<Suggestion> {
        s.db.suggest(T0, T0 + 4 * HOUR, now, &SuggestOptions::default())
            .unwrap()
    }

    #[test]
    fn nearby_periods_of_one_project_merge_into_one_suggestion() {
        let s = setup();
        span(&s.db, T0, T0 + 10 * MIN, "code.exe", "main.rs");
        // Three minutes of unmatched browsing, then a matching title in the browser.
        span(&s.db, T0 + 10 * MIN, T0 + 13 * MIN, "firefox.exe", "News");
        span(
            &s.db,
            T0 + 13 * MIN,
            T0 + 15 * MIN,
            "firefox.exe",
            "Endroll docs",
        );
        // Exactly five minutes away: still merged.
        span(&s.db, T0 + 20 * MIN, T0 + 40 * MIN, "code.exe", "lib.rs");
        assert_eq!(
            suggest(&s, T0 + 4 * HOUR),
            vec![Suggestion {
                start_ts: T0,
                end_ts: T0 + 40 * MIN,
                project_id: s.code,
                active_ms: 32 * MIN,
                apps: vec!["code.exe".into(), "firefox.exe".into()],
            }]
        );
    }

    #[test]
    fn a_longer_gap_starts_a_new_suggestion_and_short_ones_are_dropped() {
        let s = setup();
        span(&s.db, T0, T0 + 10 * MIN, "code.exe", "a");
        // Five minutes and one second later.
        span(&s.db, T0 + 15 * MIN + 1000, T0 + 30 * MIN, "code.exe", "b");
        // Far away and under five minutes: dropped.
        span(&s.db, T0 + HOUR, T0 + HOUR + 4 * MIN, "code.exe", "c");
        // Another project in between: its own suggestion.
        span(
            &s.db,
            T0 + 2 * HOUR,
            T0 + 2 * HOUR + 5 * MIN,
            "slack.exe",
            "general",
        );
        // Unmatched activity suggests nothing, however long.
        span(&s.db, T0 + 3 * HOUR, T0 + 4 * HOUR, "firefox.exe", "News");
        let got = suggest(&s, T0 + 4 * HOUR);
        assert_eq!(
            got.iter()
                .map(|g| (g.start_ts - T0, g.end_ts - T0, g.project_id, g.active_ms))
                .collect::<Vec<_>>(),
            vec![
                (0, 10 * MIN, s.code, 10 * MIN),
                (15 * MIN + 1000, 30 * MIN, s.code, 15 * MIN - 1000),
                (2 * HOUR, 2 * HOUR + 5 * MIN, s.chat, 5 * MIN),
            ]
        );
        // The switches are the caller's: a wider gap merges, a higher minimum drops.
        let wide =
            s.db.suggest(
                T0,
                T0 + 4 * HOUR,
                T0 + 4 * HOUR,
                &SuggestOptions {
                    merge_gap_ms: HOUR,
                    min_ms: 20 * MIN,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            wide.iter()
                .map(|g| (g.start_ts - T0, g.end_ts - T0, g.active_ms))
                .collect::<Vec<_>>(),
            vec![(0, HOUR + 4 * MIN, 29 * MIN - 1000)]
        );
    }

    #[test]
    fn time_the_owners_entries_cover_is_left_out() {
        let s = setup();
        span(&s.db, T0, T0 + HOUR, "code.exe", "main.rs");
        span(&s.db, T0 + HOUR, T0 + 2 * HOUR, "code.exe", "lib.rs");
        // An entry in the middle (any project) cuts the suggestion in two.
        entry(&s.db, T0 + 30 * MIN, T0 + 80 * MIN, USER, None);
        // An agent's own entry does not cover the user's time.
        entry(&s.db, T0, T0 + 2 * HOUR, "codex", Some(s.code));
        // Only three minutes are left before this one: dropped.
        entry(&s.db, T0 + 83 * MIN, T0 + 100 * MIN, USER, Some(s.chat));
        let got = suggest(&s, T0 + 4 * HOUR);
        assert_eq!(
            got.iter()
                .map(|g| (g.start_ts - T0, g.end_ts - T0, g.active_ms))
                .collect::<Vec<_>>(),
            vec![(0, 30 * MIN, 30 * MIN), (100 * MIN, 2 * HOUR, 20 * MIN)]
        );
        // For the agent as owner everything is covered.
        let for_agent =
            s.db.suggest(
                T0,
                T0 + 4 * HOUR,
                T0 + 4 * HOUR,
                &SuggestOptions {
                    owner: "codex".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(for_agent.is_empty());
    }

    #[test]
    fn a_running_timer_covers_time_up_to_now() {
        let s = setup();
        span(&s.db, T0, T0 + HOUR, "code.exe", "main.rs");
        s.db.timer_start(
            &NewTimer {
                start_ts: Some(T0 + 20 * MIN),
                ..timer(USER)
            },
            T0 + 20 * MIN,
        )
        .unwrap();
        let got = suggest(&s, T0 + 50 * MIN);
        assert_eq!(
            got.iter()
                .map(|g| (g.start_ts - T0, g.end_ts - T0))
                .collect::<Vec<_>>(),
            vec![(0, 20 * MIN), (50 * MIN, HOUR)]
        );
    }

    #[test]
    fn suggestions_are_clipped_to_the_asked_range() {
        let s = setup();
        span(&s.db, T0 - HOUR, T0 + 10 * MIN, "code.exe", "main.rs");
        span(
            &s.db,
            T0 + 4 * HOUR - 6 * MIN,
            T0 + 5 * HOUR,
            "code.exe",
            "main.rs",
        );
        let got = suggest(&s, T0 + 5 * HOUR);
        assert_eq!(
            got.iter()
                .map(|g| (g.start_ts - T0, g.end_ts - T0, g.active_ms))
                .collect::<Vec<_>>(),
            vec![
                (0, 10 * MIN, 10 * MIN),
                (4 * HOUR - 6 * MIN, 4 * HOUR, 6 * MIN)
            ]
        );
    }

    #[test]
    fn a_suggestion_is_not_an_entry_until_it_is_added() {
        let s = setup();
        span(&s.db, T0, T0 + HOUR, "code.exe", "main.rs");
        assert_eq!(suggest(&s, T0 + 4 * HOUR).len(), 1);
        assert!(
            s.db.entries_between(T0 - DAY, T0 + DAY, &OwnerFilter::All)
                .unwrap()
                .is_empty()
        );
    }
}
