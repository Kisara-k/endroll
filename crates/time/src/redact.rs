//! What agents may see of the activity record. Every tool result that carries periods, activity
//! totals or suggestions passes through here; the caller reads the switches from the settings.

use std::collections::HashMap;

use crate::model::{ActivityTotal, Span, Suggestion};
use crate::reports::sort_totals;
use crate::{EXCLUDED_APP, EXCLUDED_NAME};

/// Periods that become equal through redaction are merged when the second starts no later than
/// this after the first ends. Longer gaps are time away and stay gaps.
pub const REDACT_MERGE_GAP_MS: i64 = 1000;

/// Whether `app` is an unnamed period already or an application that is excluded now.
/// `excluded` holds executable names; case and surrounding blanks do not matter.
fn is_excluded(app: &str, excluded: &[String]) -> bool {
    if app == EXCLUDED_APP {
        return true;
    }
    let app = app.trim().to_lowercase();
    !app.is_empty() && excluded.iter().any(|x| x.trim().to_lowercase() == app)
}

/// Redact periods (by start) for an agent.
///
/// Periods of applications in `excluded` (the exclusion list as it is now) become unnamed
/// periods, like the ones the recorder writes: app [`EXCLUDED_APP`], name [`EXCLUDED_NAME`], no
/// title. Titles are emptied unless `titles` is true. Periods that follow each other directly
/// and are then equal in application and title are merged into one, which keeps the id of the
/// first.
pub fn redact(spans: Vec<Span>, titles: bool, excluded: &[String]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    for mut s in spans {
        if is_excluded(&s.app, excluded) {
            s.app = EXCLUDED_APP.to_string();
            s.app_name = EXCLUDED_NAME.to_string();
            s.title.clear();
        } else if !titles {
            s.title.clear();
        }
        match out.last_mut() {
            Some(last)
                if last.app == s.app
                    && last.title == s.title
                    && s.start_ts - last.end_ts <= REDACT_MERGE_GAP_MS =>
            {
                last.end_ts = last.end_ts.max(s.end_ts);
            }
            _ => out.push(s),
        }
    }
    out
}

/// Redact activity totals for an agent, with the same switches as [`redact`].
///
/// Totals of excluded applications are added up under one unnamed total. With `titles` off, the
/// totals of a `Title` grouping collapse to one total per application. Totals grouped by project
/// name no application and pass unchanged. The result is longest first again.
pub fn redact_totals(
    totals: Vec<ActivityTotal>,
    titles: bool,
    excluded: &[String],
) -> Vec<ActivityTotal> {
    let mut order: Vec<String> = Vec::new();
    let mut merged: HashMap<String, ActivityTotal> = HashMap::new();
    for mut t in totals {
        // Grouped by project: no application in it.
        let by_project = t.app.is_empty();
        if !by_project && is_excluded(&t.app, excluded) {
            t.key = EXCLUDED_APP.to_string();
            t.label = EXCLUDED_NAME.to_string();
            t.app = EXCLUDED_APP.to_string();
            t.app_name = EXCLUDED_NAME.to_string();
            t.project_id = None;
        } else if !by_project && !titles && t.key != t.app {
            // A window total: the key carries the title, and so does the label.
            t.key = t.app.clone();
            t.label = if t.app_name.is_empty() {
                t.app.clone()
            } else {
                t.app_name.clone()
            };
        }
        match merged.get_mut(&t.key) {
            Some(sum) => sum.ms += t.ms,
            None => {
                order.push(t.key.clone());
                merged.insert(t.key.clone(), t);
            }
        }
    }
    let mut out: Vec<ActivityTotal> = order.iter().filter_map(|key| merged.remove(key)).collect();
    sort_totals(&mut out);
    out
}

/// Redact suggestions for an agent: applications that are excluded now appear as
/// [`EXCLUDED_APP`] in `apps`, once.
pub fn redact_suggestions(suggestions: Vec<Suggestion>, excluded: &[String]) -> Vec<Suggestion> {
    suggestions
        .into_iter()
        .map(|mut s| {
            let mut apps: Vec<String> = Vec::with_capacity(s.apps.len());
            for app in s.apps {
                let app = if is_excluded(&app, excluded) {
                    EXCLUDED_APP.to_string()
                } else {
                    app
                };
                if !apps.contains(&app) {
                    apps.push(app);
                }
            }
            s.apps = apps;
            s
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn span(id: i64, start: i64, end: i64, app: &str, name: &str, title: &str) -> Span {
        Span {
            id,
            start_ts: start,
            end_ts: end,
            app: app.into(),
            app_name: name.into(),
            title: title.into(),
            ..Default::default()
        }
    }

    fn day() -> Vec<Span> {
        vec![
            span(1, 0, 10 * MIN, "code.exe", "Code", "main.rs"),
            span(2, 10 * MIN, 20 * MIN, "code.exe", "Code", "lib.rs"),
            span(3, 20 * MIN, 25 * MIN, "keepass.exe", "KeePass", "Vault"),
            span(4, 25 * MIN, 30 * MIN, EXCLUDED_APP, EXCLUDED_NAME, ""),
            span(5, 30 * MIN, 40 * MIN, "code.exe", "Code", "lib.rs"),
            // After a break: not merged with the period before it.
            span(6, 60 * MIN, 70 * MIN, "code.exe", "Code", "lib.rs"),
        ]
    }

    fn total(key: &str, label: &str, app: &str, name: &str, ms: i64) -> ActivityTotal {
        ActivityTotal {
            key: key.into(),
            label: label.into(),
            app: app.into(),
            app_name: name.into(),
            project_id: None,
            ms,
        }
    }

    #[test]
    fn with_titles_allowed_and_nothing_excluded_periods_pass_unchanged() {
        assert_eq!(redact(day(), true, &[]), day());
        assert!(redact(Vec::new(), false, &[]).is_empty());
    }

    #[test]
    fn titles_are_emptied_and_periods_that_became_equal_are_merged() {
        let got = redact(day(), false, &[]);
        assert!(got.iter().all(|s| s.title.is_empty()));
        assert_eq!(
            got,
            vec![
                span(1, 0, 20 * MIN, "code.exe", "Code", ""),
                span(3, 20 * MIN, 25 * MIN, "keepass.exe", "KeePass", ""),
                span(4, 25 * MIN, 30 * MIN, EXCLUDED_APP, EXCLUDED_NAME, ""),
                span(5, 30 * MIN, 40 * MIN, "code.exe", "Code", ""),
                span(6, 60 * MIN, 70 * MIN, "code.exe", "Code", ""),
            ]
        );
    }

    #[test]
    fn applications_excluded_now_become_unnamed_periods_also_with_titles_on() {
        let excluded = vec![" KeePass.EXE ".to_string()];
        let got = redact(day(), true, &excluded);
        assert_eq!(
            got,
            vec![
                span(1, 0, 10 * MIN, "code.exe", "Code", "main.rs"),
                span(2, 10 * MIN, 20 * MIN, "code.exe", "Code", "lib.rs"),
                // The earlier KeePass period and the recorder's unnamed one are one now.
                span(3, 20 * MIN, 30 * MIN, EXCLUDED_APP, EXCLUDED_NAME, ""),
                span(5, 30 * MIN, 40 * MIN, "code.exe", "Code", "lib.rs"),
                span(6, 60 * MIN, 70 * MIN, "code.exe", "Code", "lib.rs"),
            ]
        );
        let json = serde_json::to_string(&got).unwrap().to_lowercase();
        assert!(
            !json.contains("keepass") && !json.contains("vault"),
            "{json}"
        );

        let both = redact(day(), false, &excluded);
        let json = serde_json::to_string(&both).unwrap().to_lowercase();
        assert!(
            !json.contains("keepass") && !json.contains("main.rs"),
            "{json}"
        );
        assert_eq!(both.len(), 4);
    }

    #[test]
    fn a_marker_period_stays_unnamed_whatever_it_carries() {
        let odd = vec![span(1, 0, MIN, EXCLUDED_APP, "Secret", "secret title")];
        assert_eq!(
            redact(odd, true, &[]),
            vec![span(1, 0, MIN, EXCLUDED_APP, EXCLUDED_NAME, "")]
        );
    }

    #[test]
    fn window_totals_collapse_to_applications_when_titles_are_off() {
        let totals = vec![
            total("code.exe\tmain.rs", "main.rs", "code.exe", "Code", 30 * MIN),
            total(
                "firefox.exe\tNews",
                "News",
                "firefox.exe",
                "Firefox",
                25 * MIN,
            ),
            total("code.exe\tlib.rs", "lib.rs", "code.exe", "Code", 20 * MIN),
            total(
                "firefox.exe\tDocs",
                "Docs",
                "firefox.exe",
                "Firefox",
                30 * MIN,
            ),
            total("bare.exe\t", "", "bare.exe", "", MIN),
        ];
        assert_eq!(redact_totals(totals.clone(), true, &[]), {
            let mut same = totals.clone();
            sort_totals(&mut same);
            same
        });
        assert_eq!(
            redact_totals(totals, false, &[]),
            vec![
                total("firefox.exe", "Firefox", "firefox.exe", "Firefox", 55 * MIN),
                total("code.exe", "Code", "code.exe", "Code", 50 * MIN),
                total("bare.exe", "bare.exe", "bare.exe", "", MIN),
            ]
        );
    }

    #[test]
    fn totals_of_excluded_applications_are_added_up_unnamed() {
        let excluded = vec!["keepass.exe".to_string(), "bank.exe".to_string()];
        let unnamed = |ms: i64| total(EXCLUDED_APP, EXCLUDED_NAME, EXCLUDED_APP, EXCLUDED_NAME, ms);
        // Grouped by application.
        let apps = vec![
            total("code.exe", "Code", "code.exe", "Code", 30 * MIN),
            total("keepass.exe", "KeePass", "keepass.exe", "KeePass", 20 * MIN),
            total("Bank.exe", "My Bank", "Bank.exe", "My Bank", 15 * MIN),
            total(
                EXCLUDED_APP,
                EXCLUDED_NAME,
                EXCLUDED_APP,
                EXCLUDED_NAME,
                5 * MIN,
            ),
        ];
        for titles in [true, false] {
            assert_eq!(
                redact_totals(apps.clone(), titles, &excluded),
                vec![
                    unnamed(40 * MIN),
                    total("code.exe", "Code", "code.exe", "Code", 30 * MIN),
                ]
            );
        }
        // Grouped by window, titles allowed: the excluded titles go all the same.
        let windows = vec![
            total("code.exe\tmain.rs", "main.rs", "code.exe", "Code", 30 * MIN),
            total(
                "keepass.exe\tVault",
                "Vault",
                "keepass.exe",
                "KeePass",
                20 * MIN,
            ),
            total(
                "keepass.exe\tEntry",
                "Entry",
                "keepass.exe",
                "KeePass",
                5 * MIN,
            ),
        ];
        let got = redact_totals(windows, true, &excluded);
        assert_eq!(
            got,
            vec![
                total("code.exe\tmain.rs", "main.rs", "code.exe", "Code", 30 * MIN),
                unnamed(25 * MIN),
            ]
        );
        let json = serde_json::to_string(&got).unwrap().to_lowercase();
        assert!(
            !json.contains("keepass") && !json.contains("vault"),
            "{json}"
        );
    }

    #[test]
    fn project_totals_pass_unchanged() {
        let totals = vec![
            ActivityTotal {
                project_id: Some(3),
                ..total("3", "Endroll", "", "", 30 * MIN)
            },
            total("", "No project", "", "", 10 * MIN),
        ];
        assert_eq!(
            redact_totals(totals.clone(), false, &["code.exe".to_string()]),
            totals
        );
    }

    #[test]
    fn excluded_applications_are_hidden_in_suggestions() {
        let s = Suggestion {
            start_ts: 0,
            end_ts: 10 * MIN,
            project_id: 1,
            active_ms: 10 * MIN,
            apps: vec!["keepass.exe".into(), "code.exe".into(), "bank.exe".into()],
        };
        let excluded = vec!["keepass.exe".to_string(), "bank.exe".to_string()];
        assert_eq!(
            redact_suggestions(vec![s.clone()], &excluded)[0].apps,
            vec![EXCLUDED_APP.to_string(), "code.exe".to_string()]
        );
        assert_eq!(redact_suggestions(vec![s.clone()], &[]), vec![s]);
    }
}
