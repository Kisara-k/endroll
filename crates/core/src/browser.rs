//! Messages between the browser extension and the recorder, as JSON lines on the browser pipe.
//! The helper program passes them through unchanged, apart from [`Hello`], which it writes, and
//! [`ToBrowser::RecorderGone`], which it makes when the pipe closes.

use serde::{Deserialize, Serialize};

use crate::focus::{ListMode, Subject};

/// First line on each of a helper's two pipe connections.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    /// Random; the same on both connections.
    pub connection: String,
    pub direction: Direction,
    /// Executable name of the browser that started the helper, lower case.
    pub browser: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The helper writes, the recorder reads.
    ToRecorder,
    ToBrowser,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromBrowser {
    /// The active tab of the focused window. `host` is empty for pages that are no website.
    Tab { title: String, host: String },
    /// No window of this browser that the extension sees has the focus.
    Blurred,
    /// Pages of this website were kept away.
    Blocked { host: String },
    /// The user's choice on the block page: `minutes` or, without, the rest of the session.
    Allow { host: String, minutes: Option<u32> },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToBrowser {
    /// Replaces the policy before it. Without any rule everything is free.
    Policy { policy: SitePolicy },
    /// From the helper: no recorder.
    RecorderGone,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SitePolicy {
    /// The session's list, when it names websites.
    pub mode: Option<ListMode>,
    /// `host` or `host/path-beginning`; a host stands for its subdomains too.
    pub sites: Vec<String>,
    /// Websites over their limit; blocked whatever `mode` says.
    pub limited: Vec<String>,
    /// Let through until `until_ts` (`None`: until the policy changes).
    pub allowed: Vec<AllowedSite>,
    /// The extension lifts everything from the list then, by itself.
    pub ends_ts: Option<i64>,
    pub intention: String,
    /// Goals not done yet.
    pub left: Vec<String>,
    /// Seconds before "allow for five minutes" works.
    pub allow_wait_s: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AllowedSite {
    pub site: String,
    pub until_ts: Option<i64>,
}

impl SitePolicy {
    pub fn is_free(&self) -> bool {
        self.mode.is_none() && self.limited.is_empty()
    }
}

/// Websites as subjects of exceptions and limits.
pub fn site(host: &str) -> Subject {
    Subject {
        kind: crate::focus::ItemKind::Site,
        name: host.trim().to_lowercase(),
    }
}

/// Name of the native-messaging host, in the registration and in the extension.
pub const HOST_NAME: &str = "com.endroll.browser";

/// Id of the extension, fixed by the `key` in its manifest.
pub const EXTENSION_ID: &str = "kkabmcenklbigkgkhkjblggjopgafpea";
