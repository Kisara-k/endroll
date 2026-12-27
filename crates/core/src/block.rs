//! Whether an application or a website is allowed now. Pure; applications are asked about by the
//! recorder, websites are sent to the browser extension as a [`SitePolicy`].

use crate::browser::{AllowedSite, SitePolicy};
use crate::focus::{BlockItem, BlockList, ItemKind, ListMode, MAX_LINE_CHARS, Subject};
use crate::paths::{BROWSER_EXE, CLI_EXE, RECORDER_EXE, VIEWER_EXE};

/// Something let through for a while; `until_ts: None` is for the rest of the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exception {
    pub subject: Subject,
    pub until_ts: Option<i64>,
}

/// What is kept away at the moment. The default keeps nothing away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    /// The running session's list.
    pub list: Option<BlockList>,
    pub exceptions: Vec<Exception>,
    /// Over their time limit; a list or a session is not needed for these.
    pub limited: Vec<Subject>,
}

/// Why something is kept away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    /// By the list; the matching item of a block list, `None` for an allow list.
    Listed(Option<BlockItem>),
    /// Over its time limit.
    Limited,
}

impl Policy {
    fn items(&self, kind: ItemKind) -> impl Iterator<Item = &BlockItem> {
        self.list
            .iter()
            .flat_map(|l| &l.items)
            .filter(move |i| i.kind == kind)
    }

    fn limits(&self, kind: ItemKind) -> impl Iterator<Item = &Subject> {
        self.limited.iter().filter(move |s| s.kind == kind)
    }

    /// Nothing about applications needs to be looked at.
    pub fn ignores_apps(&self) -> bool {
        self.items(ItemKind::App).next().is_none() && self.limits(ItemKind::App).next().is_none()
    }

    /// The list names websites, or one is over its limit.
    pub fn wants_sites(&self) -> bool {
        self.items(ItemKind::Site).next().is_some() || self.limits(ItemKind::Site).next().is_some()
    }

    /// About an application by its executable name. What Windows needs, Endroll itself and, while
    /// websites are listed, browsers are always allowed; [`always_allowed`] says the first two.
    pub fn app(&self, exe: &str, now: i64) -> Verdict {
        let exe = exe.to_lowercase();
        let excepted = self.exceptions.iter().any(|e| {
            e.subject.kind == ItemKind::App
                && e.subject.name == exe
                && e.until_ts.is_none_or(|until| now < until)
        });
        if always_allowed(&exe) || excepted {
            return Verdict::Allowed;
        }
        if self.limits(ItemKind::App).any(|s| s.name == exe) {
            return Verdict::Limited;
        }
        let Some(list) = &self.list else {
            return Verdict::Allowed;
        };
        // A list without applications does not restrict them.
        if self.items(ItemKind::App).next().is_none()
            || (BROWSERS.contains(&exe.as_str()) && self.items(ItemKind::Site).next().is_some())
        {
            return Verdict::Allowed;
        }
        let item = self.items(ItemKind::App).find(|i| i.pattern == exe);
        match (list.mode, item) {
            (ListMode::Block, Some(item)) => Verdict::Listed(Some(item.clone())),
            (ListMode::Allow, None) => Verdict::Listed(None),
            _ => Verdict::Allowed,
        }
    }

    /// When the first exception ends.
    pub fn next_change(&self, now: i64) -> Option<i64> {
        self.exceptions
            .iter()
            .filter_map(|e| e.until_ts)
            .filter(|until| *until > now)
            .min()
    }

    /// The part about websites. Text and `ends_ts` are the caller's.
    pub fn sites(&self) -> SitePolicy {
        let sites: Vec<String> = self
            .items(ItemKind::Site)
            .map(|i| i.pattern.clone())
            .collect();
        SitePolicy {
            mode: self
                .list
                .as_ref()
                .filter(|_| !sites.is_empty())
                .map(|l| l.mode),
            sites,
            limited: self
                .limits(ItemKind::Site)
                .map(|s| s.name.clone())
                .collect(),
            allowed: self
                .exceptions
                .iter()
                .filter(|e| e.subject.kind == ItemKind::Site)
                .map(|e| AllowedSite {
                    site: e.subject.name.clone(),
                    until_ts: e.until_ts,
                })
                .collect(),
            ..SitePolicy::default()
        }
    }
}

/// Parts of Windows: desktop and taskbar, Start, search, notifications and input, lock and
/// sign-in, permission prompts, Settings, Task Manager.
const WINDOWS_PARTS: [&str; 22] = [
    "explorer.exe",
    "shellexperiencehost.exe",
    "shellhost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
    "lockapp.exe",
    "logonui.exe",
    "winlogon.exe",
    "consent.exe",
    "credentialuibroker.exe",
    "applicationframehost.exe",
    "systemsettings.exe",
    "taskmgr.exe",
    "textinputhost.exe",
    "tabtip.exe",
    "osk.exe",
    "ctfmon.exe",
    "sihost.exe",
    "dwm.exe",
    "csrss.exe",
    "smartscreen.exe",
];

/// Programs that are never kept away and can not be listed: parts of Windows and Endroll.
pub fn always_allowed(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    WINDOWS_PARTS.contains(&exe.as_str())
        || [RECORDER_EXE, VIEWER_EXE, CLI_EXE, BROWSER_EXE].contains(&exe.as_str())
}

/// Executable names of the browsers the extension works in.
pub const BROWSERS: [&str; 3] = ["chrome.exe", "msedge.exe", "brave.exe"];
/// Known browsers without it.
pub const OTHER_BROWSERS: [&str; 5] = [
    "firefox.exe",
    "opera.exe",
    "vivaldi.exe",
    "arc.exe",
    "zen.exe",
];

/// An item as it is stored: an executable name in lower case, or a host (with the beginning of a
/// path) without scheme, `www.`, port, query and trailing slash. An error is a sentence for people.
pub fn clean_item(item: &BlockItem) -> Result<BlockItem, String> {
    let pattern = match item.kind {
        ItemKind::App => {
            let name = app_name(&item.pattern)?;
            if always_allowed(&name) {
                return Err(format!("{name} is always allowed and cannot be listed."));
            }
            name
        }
        ItemKind::Site => site_pattern(&item.pattern)?,
    };
    Ok(BlockItem {
        pattern,
        ..item.clone()
    })
}

/// A typed program name or path as the executable name in lower case, with `.exe` when it has no
/// extension.
pub fn app_name(input: &str) -> Result<String, String> {
    let typed = input.trim().trim_matches('"');
    let mut name = typed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let odd = |c: char| c.is_control() || "<>:\"|?*".contains(c);
    if name.is_empty()
        || name.starts_with('.')
        || name.chars().any(odd)
        || name.chars().count() > MAX_LINE_CHARS
    {
        return Err(format!("'{}' is not the name of a program.", input.trim()));
    }
    if !name.contains('.') {
        name.push_str(".exe");
    }
    Ok(name)
}

fn site_pattern(input: &str) -> Result<String, String> {
    let refuse = || {
        format!(
            "'{}' is not a website. Give an address like example.com or example.com/videos.",
            input.trim()
        )
    };
    let mut rest = input.trim();
    if let Some((scheme, after)) = rest.split_once("://") {
        if !["http", "https"].contains(&scheme.to_ascii_lowercase().as_str()) {
            return Err(refuse());
        }
        rest = after;
    }
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = match host.split_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
        Some(_) => return Err(refuse()),
        None => host,
    };
    let host = host.to_lowercase();
    let host = host.trim_end_matches('.');
    let host = host.strip_prefix("*.").unwrap_or(host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    let label = |l: &str| {
        !l.is_empty()
            && l.chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    };
    if !host.contains('.') || !host.split('.').all(label) {
        return Err(refuse());
    }
    let path = path.trim_end_matches('/');
    if path.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(refuse());
    }
    let out = if path.is_empty() {
        host.to_string()
    } else {
        format!("{host}/{path}")
    };
    if out.chars().count() > MAX_LINE_CHARS {
        return Err(format!(
            "A website entry can have at most {MAX_LINE_CHARS} characters."
        ));
    }
    Ok(out)
}

/// Whether `host` is `site` or one of its subdomains.
pub fn is_site(host: &str, site: &str) -> bool {
    host == site
        || host
            .strip_suffix(site)
            .is_some_and(|rest| rest.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::site;

    fn item(kind: ItemKind, pattern: &str) -> BlockItem {
        BlockItem {
            kind,
            pattern: pattern.into(),
            action: Default::default(),
        }
    }

    fn list(mode: ListMode, items: Vec<BlockItem>) -> Policy {
        Policy {
            list: Some(BlockList {
                id: 1,
                name: "L".into(),
                mode,
                items,
                created_by: "user".into(),
                updated_ts: 0,
            }),
            ..Policy::default()
        }
    }

    fn app(name: &str) -> Subject {
        Subject {
            kind: ItemKind::App,
            name: name.into(),
        }
    }

    #[test]
    fn block_nothing_by_default() {
        let p = Policy::default();
        assert!(p.ignores_apps() && !p.wants_sites() && p.sites().is_free());
        assert_eq!(p.app("discord.exe", 0), Verdict::Allowed);
        assert_eq!(p.next_change(0), None);
    }

    #[test]
    fn block_list_restricts_only_what_it_names() {
        let games = item(ItemKind::App, "game.exe");
        let p = list(ListMode::Block, vec![games.clone()]);
        assert_eq!(p.app("Game.exe", 0), Verdict::Listed(Some(games)));
        assert_eq!(p.app("code.exe", 0), Verdict::Allowed);
        assert!(!p.ignores_apps() && !p.wants_sites() && p.sites().mode.is_none());

        let p = list(ListMode::Allow, vec![item(ItemKind::Site, "docs.rs")]);
        assert!(p.ignores_apps() && p.wants_sites());
        assert_eq!(p.app("game.exe", 0), Verdict::Allowed);
        assert_eq!(p.sites().mode, Some(ListMode::Allow));
        assert_eq!(p.sites().sites, ["docs.rs"]);
    }

    #[test]
    fn block_allow_list_keeps_away_the_rest() {
        let mut p = list(ListMode::Allow, vec![item(ItemKind::App, "code.exe")]);
        assert_eq!(p.app("code.exe", 0), Verdict::Allowed);
        assert_eq!(p.app("chrome.exe", 0), Verdict::Listed(None));
        for exe in [
            "explorer.exe",
            "SearchHost.exe",
            "dwm.exe",
            "Taskmgr.exe",
            "endroll.exe",
            "endroll-viewer.exe",
            "endroll-cli.exe",
            "endroll-browser.exe",
        ] {
            assert_eq!(p.app(exe, 0), Verdict::Allowed, "{exe}");
        }
        // Browsers are allowed while websites are listed.
        let items = &mut p.list.as_mut().unwrap().items;
        items.push(item(ItemKind::Site, "docs.rs"));
        assert_eq!(p.app("chrome.exe", 0), Verdict::Allowed);
        assert_eq!(p.app("firefox.exe", 0), Verdict::Listed(None));
    }

    #[test]
    fn block_exceptions_end_and_limits_need_no_list() {
        let p = Policy {
            limited: vec![app("game.exe"), site("video.example")],
            exceptions: vec![
                Exception {
                    subject: app("game.exe"),
                    until_ts: Some(100),
                },
                Exception {
                    subject: site("video.example"),
                    until_ts: None,
                },
            ],
            ..Policy::default()
        };
        assert!(!p.ignores_apps() && p.wants_sites());
        assert_eq!(p.app("game.exe", 99), Verdict::Allowed);
        assert_eq!(p.app("game.exe", 100), Verdict::Limited);
        assert_eq!(p.next_change(0), Some(100));
        assert_eq!(p.next_change(100), None);
        let sites = p.sites();
        assert_eq!((sites.mode, sites.is_free()), (None, false));
        assert_eq!(sites.limited, ["video.example"]);
        assert_eq!(sites.allowed[0].site, "video.example");
        assert_eq!(sites.allowed.len(), 1);
    }

    #[test]
    fn block_items_are_tidied_and_nonsense_refused() {
        let clean = |kind, text| clean_item(&item(kind, text)).map(|i| i.pattern);
        for (typed, stored) in [
            ("https://www.YouTube.com/shorts/", "youtube.com/shorts"),
            ("  Example.COM. ", "example.com"),
            ("http://user@www.example.com:8080/A?q=1#x", "example.com/A"),
            ("*.reddit.com/", "reddit.com"),
        ] {
            assert_eq!(clean(ItemKind::Site, typed).unwrap(), stored, "{typed}");
        }
        for (typed, stored) in [
            ("Discord", "discord.exe"),
            ("\"C:\\Apps\\Steam\\Steam.EXE\"", "steam.exe"),
        ] {
            assert_eq!(clean(ItemKind::App, typed).unwrap(), stored, "{typed}");
        }
        for typed in [
            "",
            "youtube",
            "two words.com",
            "file:///c/x",
            "a..b",
            "x.com:y",
        ] {
            let error = clean(ItemKind::Site, typed).unwrap_err();
            assert!(error.ends_with('.'), "{typed}: {error}");
        }
        for typed in ["", "  ", "a|b", ".exe", "explorer", "Endroll.exe"] {
            let error = clean(ItemKind::App, typed).unwrap_err();
            assert!(error.ends_with('.'), "{typed}: {error}");
        }
    }
}
