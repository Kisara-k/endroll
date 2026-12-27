//! What agents may see of the activity record. Every tool result that carries periods, activity
//! totals or suggestions passes through here; the caller reads the switches from the settings.
//! Host names count as window titles.

use std::collections::HashMap;

use end_core::Settings;
use end_core::block::is_site;

use crate::model::{ActivityTotal, Span, Suggestion};
use crate::reports::sort_totals;
use crate::rules::clean_site;
use crate::{EXCLUDED_APP, EXCLUDED_NAME};

/// Periods that become equal through redaction are merged when the second starts no later than
/// this after the first ends. Longer gaps are time away and stay gaps.
pub const REDACT_MERGE_GAP_MS: i64 = 1000;

/// What the user excludes, as it is now: applications by executable name, websites with their
/// subdomains and texts in window titles. Case and surrounding blanks do not matter.
#[derive(Debug, Clone, Default)]
pub struct Exclusions {
    /// Executable names.
    pub apps: Vec<String>,
    /// Host names.
    pub sites: Vec<String>,
    /// Texts in window titles.
    pub titles: Vec<String>,
}

impl From<&Settings> for Exclusions {
    fn from(s: &Settings) -> Self {
        Self {
            apps: s.excluded_apps.clone(),
            sites: s.excluded_sites.clone(),
            titles: s.excluded_titles.clone(),
        }
    }
}

impl Exclusions {
    /// Whether a period is an unnamed one already or one that is excluded now.
    pub fn covers(&self, app: &str, title: &str, site: &str) -> bool {
        self.covers_app(app) || self.covers_title(title) || self.covers_site(site)
    }

    /// Whether the website is excluded, itself or by a domain above it.
    pub fn covers_site(&self, site: &str) -> bool {
        let site = site.trim().to_lowercase();
        !site.is_empty()
            && self
                .sites
                .iter()
                .any(|x| clean_site(x).is_ok_and(|x| is_site(&site, &x)))
    }

    fn covers_app(&self, app: &str) -> bool {
        if app == EXCLUDED_APP {
            return true;
        }
        let app = app.trim().to_lowercase();
        !app.is_empty() && self.apps.iter().any(|x| x.trim().to_lowercase() == app)
    }

    fn covers_title(&self, title: &str) -> bool {
        let title = title.to_lowercase();
        self.titles.iter().any(|x| {
            let x = x.trim().to_lowercase();
            !x.is_empty() && title.contains(&x)
        })
    }

    /// Make `s` an unnamed period, like the ones the recorder writes.
    pub(crate) fn unname(&self, s: &mut Span) {
        s.app = EXCLUDED_APP.to_string();
        s.app_name = EXCLUDED_NAME.to_string();
        s.title.clear();
        s.site.clear();
    }
}

/// Redact periods (by start) for an agent.
///
/// Periods that `excluded` covers become unnamed periods, like the ones the recorder writes: app
/// [`EXCLUDED_APP`], name [`EXCLUDED_NAME`], no title, no website. Titles and websites are emptied
/// unless `titles` is true. Periods that follow each other directly and are then equal are merged
/// into one, which keeps the id of the first.
pub fn redact(spans: Vec<Span>, titles: bool, excluded: &Exclusions) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    for mut s in spans {
        if excluded.covers(&s.app, &s.title, &s.site) {
            excluded.unname(&mut s);
        } else if !titles {
            s.title.clear();
            s.site.clear();
        }
        match out.last_mut() {
            Some(last)
                if last.app == s.app
                    && last.title == s.title
                    && last.site == s.site
                    && last.passive == s.passive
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
/// Totals that `excluded` covers are added up under one unnamed total. With `titles` off, the
/// totals of a `Title` grouping collapse to one total per application and those of a `Site`
/// grouping to the one without a website. Totals grouped by project name nothing and pass
/// unchanged. The result is longest first again.
///
/// A total no longer says which periods it holds, so take them from
/// [`crate::TimeDb::activity_summary_excluding`].
pub fn redact_totals(
    totals: Vec<ActivityTotal>,
    titles: bool,
    excluded: &Exclusions,
) -> Vec<ActivityTotal> {
    let mut order: Vec<String> = Vec::new();
    let mut merged: HashMap<String, ActivityTotal> = HashMap::new();
    for mut t in totals {
        // Grouped by project or website: no application in it.
        let by_app = !t.app.is_empty();
        let title = t.key.split_once('\t').map_or("", |(_, title)| title);
        if (by_app && (excluded.covers_app(&t.app) || excluded.covers_title(title)))
            || excluded.covers_site(&t.site)
        {
            t.key = EXCLUDED_APP.to_string();
            t.label = EXCLUDED_NAME.to_string();
            t.app = EXCLUDED_APP.to_string();
            t.app_name = EXCLUDED_NAME.to_string();
            t.project_id = None;
            t.site.clear();
        } else if !titles && !t.site.is_empty() {
            t.key.clear();
            t.label.clear();
            t.site.clear();
        } else if by_app && !titles && t.key != t.app {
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
/// [`EXCLUDED_APP`] in `apps`, once. Excluded websites and titles are a matter of single periods:
/// see [`crate::TimeDb::suggest_excluding`].
pub fn redact_suggestions(suggestions: Vec<Suggestion>, excluded: &Exclusions) -> Vec<Suggestion> {
    suggestions
        .into_iter()
        .map(|mut s| {
            let mut apps: Vec<String> = Vec::with_capacity(s.apps.len());
            for app in s.apps {
                let app = if excluded.covers_app(&app) {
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
    use crate::{ActivityGroup, NewSpan, TimeDb};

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

    fn apps(names: &[&str]) -> Exclusions {
        Exclusions {
            apps: names.iter().map(|n| n.to_string()).collect(),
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
            site: String::new(),
            is_break: false,
        }
    }

    #[test]
    fn with_titles_allowed_and_nothing_excluded_periods_pass_unchanged() {
        assert_eq!(redact(day(), true, &apps(&[])), day());
        assert!(redact(Vec::new(), false, &apps(&[])).is_empty());
    }

    #[test]
    fn titles_are_emptied_and_periods_that_became_equal_are_merged() {
        let got = redact(day(), false, &apps(&[]));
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
        let excluded = apps(&[" KeePass.EXE "]);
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
            redact(odd, true, &apps(&[])),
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
        assert_eq!(redact_totals(totals.clone(), true, &apps(&[])), {
            let mut same = totals.clone();
            sort_totals(&mut same);
            same
        });
        assert_eq!(
            redact_totals(totals, false, &apps(&[])),
            vec![
                total("firefox.exe", "Firefox", "firefox.exe", "Firefox", 55 * MIN),
                total("code.exe", "Code", "code.exe", "Code", 50 * MIN),
                total("bare.exe", "bare.exe", "bare.exe", "", MIN),
            ]
        );
    }

    #[test]
    fn totals_of_excluded_applications_are_added_up_unnamed() {
        let excluded = apps(&["keepass.exe", "bank.exe"]);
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
            redact_totals(totals.clone(), false, &apps(&["code.exe"])),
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
        let excluded = apps(&["keepass.exe", "bank.exe"]);
        assert_eq!(
            redact_suggestions(vec![s.clone()], &excluded)[0].apps,
            vec![EXCLUDED_APP.to_string(), "code.exe".to_string()]
        );
        assert_eq!(redact_suggestions(vec![s.clone()], &apps(&[])), vec![s]);
    }

    fn past() -> Exclusions {
        Exclusions {
            apps: Vec::new(),
            sites: vec!["https://www.bank.example/".into()],
            titles: vec!["Salary".into()],
        }
    }

    /// Recorded before the website and the text were excluded.
    fn browsing() -> Vec<Span> {
        let on = |id: i64, title: &str, site: &str| Span {
            site: site.into(),
            ..span(
                id,
                id * MIN,
                (id + 1) * MIN,
                "firefox.exe",
                "Firefox",
                title,
            )
        };
        vec![
            on(0, "Account", "login.bank.example"),
            on(1, "my salary.xlsx", ""),
            on(2, "Docs", "docs.example"),
        ]
    }

    #[test]
    fn site_and_title_exclusions_unname_past_periods() {
        for titles in [true, false] {
            let got = redact(browsing(), titles, &past());
            assert_eq!(got.len(), 2);
            assert_eq!(got[0], span(0, 0, 2 * MIN, EXCLUDED_APP, EXCLUDED_NAME, ""));
            assert_eq!(got[1].site, if titles { "docs.example" } else { "" });
            let json = serde_json::to_string(&got).unwrap().to_lowercase();
            assert!(!json.contains("bank") && !json.contains("salary"), "{json}");
        }
    }

    #[test]
    fn site_totals_and_window_totals_hide_what_is_excluded_or_not_shared() {
        let dir = tempfile::tempdir().unwrap();
        let db = TimeDb::open(&dir.path().join("time.db")).unwrap();
        for s in browsing() {
            let id = db
                .span_open(&NewSpan {
                    start_ts: s.start_ts,
                    app: s.app,
                    app_name: s.app_name,
                    title: s.title,
                    site: s.site,
                    passive: false,
                })
                .unwrap();
            db.span_touch(id, s.end_ts).unwrap();
        }
        for by in [
            ActivityGroup::App,
            ActivityGroup::Title,
            ActivityGroup::Site,
        ] {
            for titles in [true, false] {
                let totals = db
                    .activity_summary_excluding(0, 10 * MIN, by, &past())
                    .unwrap();
                let got = redact_totals(totals, titles, &past());
                assert_eq!(got.iter().map(|t| t.ms).sum::<i64>(), 3 * MIN);
                let json = serde_json::to_string(&got).unwrap().to_lowercase();
                assert!(!json.contains("bank") && !json.contains("salary"), "{json}");
                assert!(titles || !json.contains("docs"), "{json}");
            }
        }
        // Totals that were not taken apart by period still hide the excluded website.
        let totals = db
            .activity_summary(0, 10 * MIN, ActivityGroup::Site)
            .unwrap();
        let json = serde_json::to_string(&redact_totals(totals, true, &past())).unwrap();
        assert!(!json.contains("bank"), "{json}");
    }

    #[test]
    fn site_and_title_exclusions_are_unnamed_in_suggestions() {
        let dir = tempfile::tempdir().unwrap();
        let db = TimeDb::open(&dir.path().join("time.db")).unwrap();
        let p = db.project_create("P", None, 0).unwrap();
        crate::rules::testutil::rule(&db, p.id, crate::RuleField::App, "firefox", 0);
        let id = db
            .span_open(&NewSpan {
                app: "firefox.exe".into(),
                site: "bank.example".into(),
                ..Default::default()
            })
            .unwrap();
        db.span_touch(id, 10 * MIN).unwrap();
        let got = db
            .suggest_excluding(0, 10 * MIN, 10 * MIN, &Default::default(), &past())
            .unwrap();
        assert_eq!(got[0].apps, vec![EXCLUDED_APP.to_string()]);
    }
}
