//! The one place that decides which project a period of activity belongs to: an assignment
//! first, then the first enabled rule whose start time is not after the period's start. Reports,
//! suggestions, the viewer and the command-line program all ask here.

use std::cmp::Reverse;
use std::collections::HashMap;

use end_core::block::is_site;

use crate::EXCLUDED_APP;
use crate::db::TimeDb;
use crate::error::Result;
use crate::model::{Assignment, Rule, Span};
use crate::rules::match_activity;

/// What decided the project of a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortedBy {
    /// The assignment with this id.
    Assignment(i64),
    /// The rule with this id.
    Rule(i64),
}

/// The project of a period and what gave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sorted {
    /// Project the period belongs to.
    pub project_id: i64,
    /// The assignment or rule that decided.
    pub by: SortedBy,
}

/// The assignments and rules as they were when it was made. The default sorts nothing.
#[derive(Debug, Default)]
pub struct Sorter {
    rules: Vec<Rule>,
    /// Per application name in lower case, the newest first. The titles are in lower case too.
    assignments: HashMap<String, Vec<Assignment>>,
}

impl Sorter {
    /// A sorter over these rules and assignments, in any order.
    pub fn new(rules: Vec<Rule>, mut assignments: Vec<Assignment>) -> Self {
        assignments.sort_by_key(|a| Reverse((a.created_ts, a.id)));
        let mut by_app: HashMap<String, Vec<Assignment>> = HashMap::new();
        for mut a in assignments {
            a.title = a.title.map(|t| t.to_lowercase());
            by_app.entry(a.app.to_lowercase()).or_default().push(a);
        }
        Self {
            rules,
            assignments: by_app,
        }
    }

    /// The project of a period that starts at `start_ts`; `None` when no assignment and no rule
    /// matches, and always for an unnamed period ([`EXCLUDED_APP`]).
    pub fn sort(
        &self,
        start_ts: i64,
        app: &str,
        app_name: &str,
        title: &str,
        site: &str,
    ) -> Option<Sorted> {
        if app == EXCLUDED_APP {
            return None;
        }
        if let Some(a) = self.assignment(start_ts, app, app_name, title, site) {
            return Some(Sorted {
                project_id: a.project_id,
                by: SortedBy::Assignment(a.id),
            });
        }
        match_activity(&self.rules, start_ts, app, app_name, title, site).map(|r| Sorted {
            project_id: r.project_id,
            by: SortedBy::Rule(r.id),
        })
    }

    /// The project of a recorded period. The period counts as a whole by its recorded start,
    /// also when a report clips it.
    pub fn project_of(&self, span: &Span) -> Option<i64> {
        self.sort(
            span.start_ts,
            &span.app,
            &span.app_name,
            &span.title,
            &span.site,
        )
        .map(|s| s.project_id)
    }

    /// The newest assignment that covers the period, by either of its application names.
    fn assignment(
        &self,
        start_ts: i64,
        app: &str,
        app_name: &str,
        title: &str,
        site: &str,
    ) -> Option<&Assignment> {
        if self.assignments.is_empty() {
            return None;
        }
        let (title, site) = (title.to_lowercase(), site.to_lowercase());
        [app, app_name]
            .into_iter()
            .filter_map(|name| {
                self.assignments
                    .get(&name.to_lowercase())?
                    .iter()
                    .find(|a| {
                        a.start_ts <= start_ts
                            && start_ts < a.end_ts
                            && a.title.as_deref().is_none_or(|t| title.contains(t))
                            && a.site.as_deref().is_none_or(|s| is_site(&site, s))
                    })
            })
            .max_by_key(|a| (a.created_ts, a.id))
    }
}

impl TimeDb {
    /// The sorter over the assignments and rules of now.
    pub fn sorter(&self) -> Result<Sorter> {
        Ok(Sorter::new(self.rules()?, self.assignments()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testutil::*;
    use crate::spans::testutil::span;
    use crate::{
        ActivityGroup, EXCLUDED_NAME, NewAssignment, NewRule, NewSpan, RuleField, SuggestOptions,
        USER,
    };

    struct Setup {
        _dir: tempfile::TempDir,
        db: TimeDb,
        by_rule: i64,
        assigned: i64,
    }

    fn setup() -> Setup {
        let (dir, db) = open();
        let by_rule = db.project_create("Rule", None, T0).unwrap().id;
        let assigned = db.project_create("Assigned", None, T0).unwrap().id;
        Setup {
            _dir: dir,
            db,
            by_rule,
            assigned,
        }
    }

    fn rule(s: &Setup, pattern: &str, from_ts: Option<i64>) -> i64 {
        let new = NewRule {
            project_id: s.by_rule,
            field: RuleField::App,
            pattern: pattern.into(),
            priority: 0,
            enabled: true,
        };
        s.db.rule_create_from(&new, from_ts, USER).unwrap().id
    }

    fn assign(s: &Setup, app: &str, title: Option<&str>, project: i64, created: i64) -> i64 {
        let new = NewAssignment {
            start_ts: T0,
            end_ts: T0 + HOUR,
            app: app.into(),
            title: title.map(str::to_string),
            project_id: project,
            source: USER.into(),
            ..Default::default()
        };
        s.db.assignment_create(&new, created).unwrap().id
    }

    #[test]
    fn sorter_takes_an_assignment_before_a_rule_only_inside_its_range_app_and_title() {
        let s = setup();
        let r = rule(&s, "blender", None);
        let a = assign(&s, "Blender.exe", Some("Castle"), s.assigned, T0);
        let sorter = s.db.sorter().unwrap();
        let by = |start, app, title| sorter.sort(start, app, "Blender", title, "").map(|x| x.by);
        let assignment = Some(SortedBy::Assignment(a));
        let by_rule = Some(SortedBy::Rule(r));
        assert_eq!(by(T0, "blender.exe", "my castle.blend"), assignment);
        assert_eq!(by(T0 + HOUR - 1, "blender.exe", "CASTLE"), assignment);
        // The range is half-open.
        assert_eq!(by(T0 - 1, "blender.exe", "castle"), by_rule);
        assert_eq!(by(T0 + HOUR, "blender.exe", "castle"), by_rule);
        // Another title, another application.
        assert_eq!(by(T0, "blender.exe", "ship"), by_rule);
        assert_eq!(sorter.sort(T0, "paint.exe", "Paint", "castle", ""), None);
        // The whole name, not a part of it.
        assert_eq!(by(T0, "blender.exe2", "castle"), by_rule);
    }

    #[test]
    fn sorter_takes_the_newest_assignment_and_knows_both_application_names() {
        let s = setup();
        assign(&s, "code.exe", None, s.by_rule, T0 + 2);
        let older = assign(&s, "Visual Studio Code", None, s.assigned, T0 + 1);
        let sorter = s.db.sorter().unwrap();
        assert_eq!(
            sorter
                .sort(T0, "code.exe", "Visual Studio Code", "", "")
                .map(|x| x.project_id),
            Some(s.by_rule)
        );
        assert_eq!(
            sorter
                .sort(T0, "code-insiders.exe", "Visual Studio Code", "", "")
                .map(|x| x.by),
            Some(SortedBy::Assignment(older))
        );
    }

    #[test]
    fn sorter_leaves_activity_before_the_start_time_of_a_rule_as_it_was() {
        let s = setup();
        let r = rule(&s, "blender", Some(T0));
        let sorter = s.db.sorter().unwrap();
        assert_eq!(sorter.sort(T0 - 1, "blender.exe", "", "", ""), None);
        assert_eq!(
            sorter.sort(T0, "blender.exe", "", "", "").map(|x| x.by),
            Some(SortedBy::Rule(r))
        );
        // An older rule with a later place in the order still decides for earlier activity.
        let old =
            s.db.rule_create(&NewRule {
                project_id: s.assigned,
                field: RuleField::App,
                pattern: "blender".into(),
                priority: 5,
                enabled: true,
            })
            .unwrap();
        let sorter = s.db.sorter().unwrap();
        assert_eq!(
            sorter.sort(T0 - 1, "blender.exe", "", "", "").map(|x| x.by),
            Some(SortedBy::Rule(old.id))
        );
        assert_eq!(
            sorter.sort(T0, "blender.exe", "", "", "").map(|x| x.by),
            Some(SortedBy::Rule(r))
        );
    }

    #[test]
    fn sorter_never_gives_an_unnamed_period_a_project() {
        let s = setup();
        rule(&s, "excluded", None);
        assign(&s, EXCLUDED_NAME, None, s.assigned, T0);
        let sorter = s.db.sorter().unwrap();
        assert_eq!(sorter.sort(T0, EXCLUDED_APP, EXCLUDED_NAME, "", ""), None);
    }

    #[test]
    fn sorter_decides_for_reports_and_suggestions() {
        let s = setup();
        rule(&s, "blender", Some(T0 + 20 * MIN));
        assign(&s, "blender.exe", Some("castle"), s.assigned, T0);
        span(&s.db, T0, T0 + 10 * MIN, "blender.exe", "castle");
        span(&s.db, T0 + 10 * MIN, T0 + 20 * MIN, "blender.exe", "ship");
        span(&s.db, T0 + 20 * MIN, T0 + 40 * MIN, "blender.exe", "ship");
        let id =
            s.db.span_open(&NewSpan {
                start_ts: T0 + 40 * MIN,
                app: EXCLUDED_APP.into(),
                app_name: EXCLUDED_NAME.into(),
                title: String::new(),
                ..Default::default()
            })
            .unwrap();
        s.db.span_touch(id, T0 + 45 * MIN).unwrap();

        let totals =
            s.db.activity_summary(T0, T0 + HOUR, ActivityGroup::Project)
                .unwrap();
        assert_eq!(
            totals
                .iter()
                .map(|t| (t.project_id, t.ms))
                .collect::<Vec<_>>(),
            vec![
                (Some(s.by_rule), 20 * MIN),
                (None, 15 * MIN),
                (Some(s.assigned), 10 * MIN),
            ]
        );
        // A clipped period still counts by its recorded start.
        let clipped =
            s.db.activity_summary(T0 + 15 * MIN, T0 + 20 * MIN, ActivityGroup::Project)
                .unwrap();
        assert_eq!(clipped[0].project_id, None);

        let suggestions =
            s.db.suggest(T0, T0 + HOUR, T0 + HOUR, &SuggestOptions::default())
                .unwrap();
        assert_eq!(
            suggestions
                .iter()
                .map(|x| (x.project_id, x.start_ts - T0, x.end_ts - T0))
                .collect::<Vec<_>>(),
            vec![(s.assigned, 0, 10 * MIN), (s.by_rule, 20 * MIN, 40 * MIN),]
        );
    }
}
