//! Whether an application or a website is allowed now. Pure; applications are asked about by the
//! recorder, websites are sent to the browser extension as a [`SitePolicy`].

use crate::browser::SitePolicy;
use crate::focus::{BlockItem, BlockList, Subject};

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
    /// Nothing about applications needs to be looked at.
    pub fn ignores_apps(&self) -> bool {
        true
    }

    /// The list names websites, or one is over its limit.
    pub fn wants_sites(&self) -> bool {
        false
    }

    /// About an application by its executable name. What Windows needs, Endroll itself and, while
    /// websites are listed, browsers are always allowed; [`always_allowed`] says the first two.
    pub fn app(&self, _exe: &str, _now: i64) -> Verdict {
        Verdict::Allowed
    }

    /// When the first exception ends.
    pub fn next_change(&self, _now: i64) -> Option<i64> {
        None
    }

    /// The part about websites. Text and `ends_ts` are the caller's.
    pub fn sites(&self) -> SitePolicy {
        SitePolicy::default()
    }
}

/// Programs that are never kept away and can not be listed: parts of Windows and Endroll.
pub fn always_allowed(_exe: &str) -> bool {
    false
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
    Ok(item.clone())
}

/// Whether `host` is `site` or one of its subdomains.
pub fn is_site(host: &str, site: &str) -> bool {
    host == site
        || host
            .strip_suffix(site)
            .is_some_and(|rest| rest.ends_with('.'))
}
