//! Activity tracking as a pure state machine: no Win32, no clock, no database.
//!
//! The tracker thread feeds [`TrackEvent`]s with their time (Unix milliseconds) and executes the
//! [`Command`]s that come back. Rules (SPEC R20, R21, N6, N7 and the M3 design review):
//!
//! - The user is present while the last input is younger than the idle threshold. Only input
//!   counts: a window that comes to the front by itself proves nothing.
//! - At the idle deadline the tracker asks whether something keeps the user there (R75). Yes: the
//!   period so far ends at the last input and a passive one starts there; it is asked again once
//!   a minute. No: it ends at the last yes. Input ends it at once. Never longer than the limit.
//!   Nothing is asked while the user is away.
//! - A website is attached to a browser period only while the extension's report matches the
//!   window title. A browser period is written once it has lasted long enough; without a report
//!   and with the extension connected, without its title (R71, R74).
//! - A period belongs to one window (application and title). It ends when another window or
//!   title is observed, at the last input when the user goes idle, and at that moment on lock,
//!   sleep, pause and exit (or at the last input if the idle threshold had already passed).
//! - A period is written once it has lasted [`MIN_PERIOD_MS`], seen at the next input or at its
//!   end, so cycling through windows leaves no rows. While input arrives its end is moved
//!   forward at least every [`FLUSH_MS`].
//! - An excluded application becomes an unnamed period: neither its name nor its title is kept.
//! - An absence is an input gap of at least the idle threshold, whatever caused it (idling,
//!   lock, sleep). The first input after it is reported as [`Command::Away`], whether or not a
//!   period was open and also while nothing is recorded (R41).
//! - The only wake-ups are the idle deadline, while screenshots are paused a delayed look at the
//!   window title after input, the next presence question, and, while websites are listed, the
//!   look at a browser that no extension covers.

use end_core::Settings;
use end_core::block::{BROWSERS, OTHER_BROWSERS, is_site};

use crate::capture::Foreground;

/// A period shorter than this is never written.
pub const MIN_PERIOD_MS: i64 = 2_000;
/// While input arrives, the written end of the open period is at most this old.
pub const FLUSH_MS: i64 = 30_000;
/// The tracker asks for its own reading of the foreground at most this often on input.
pub const READ_INTERVAL_MS: i64 = 1_000;
/// While the user is there without input, the question is asked again this often.
pub const PRESENCE_MS: i64 = 60_000;
/// A wake-up later than this (the machine slept) asks nothing: the user counts as gone.
pub const LATE_MS: i64 = 60_000;
/// A browser window that no extension covers for this long is reported.
pub const UNCOVERED_MS: i64 = 2_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackerConfig {
    /// Periods can be recorded at all: the setting is on and the time database is open.
    pub enabled: bool,
    /// No input for this long means the user is away.
    pub idle_after_ms: i64,
    /// Executable names, lower case, whose periods are unnamed.
    pub excluded: Vec<String>,
    /// Nobody forwards readings of the foreground (screenshots are paused), so the tracker asks
    /// for one itself after input.
    pub read_on_input: bool,
    /// Delay between an input and that reading, so the title shows the result of the input.
    pub read_delay_ms: i64,
    /// How long after the last input presence can still be given; `None` is off.
    pub presence_limit_ms: Option<i64>,
    /// Nothing is recorded by choice, but time away is still looked for.
    pub watch_away: bool,
    /// Name the website of a browser period.
    pub record_sites: bool,
    /// Host names whose periods, with those of their subdomains, are unnamed.
    pub excluded_sites: Vec<String>,
    /// Texts, lower case; a period whose window title contains one is unnamed.
    pub excluded_titles: Vec<String>,
}

impl TrackerConfig {
    pub fn from_settings(s: &Settings, database_open: bool, screenshots_paused: bool) -> Self {
        Self {
            enabled: s.track_activity && database_open,
            idle_after_ms: i64::from(s.idle_after_s) * 1000,
            excluded: s.excluded_apps.clone(),
            read_on_input: screenshots_paused,
            read_delay_ms: i64::from(s.click_delay_ms),
            presence_limit_ms: s.presence.then(|| i64::from(s.presence_limit_min) * 60_000),
            watch_away: !s.track_activity && s.away_prompt,
            record_sites: s.record_sites,
            excluded_sites: s.excluded_sites.clone(),
            excluded_titles: s.excluded_titles.clone(),
        }
    }

    fn is_excluded(&self, app: &str) -> bool {
        self.excluded.iter().any(|e| e.eq_ignore_ascii_case(app))
    }

    /// Nothing of such a period is written.
    fn is_hidden(&self, window: &Foreground, host: Option<&str>) -> bool {
        let title = window.title.to_lowercase();
        self.is_excluded(&window.app)
            || self.excluded_titles.iter().any(|t| title.contains(t))
            || host.is_some_and(|h| {
                let h = h.to_lowercase();
                self.excluded_sites.iter().any(|s| is_site(&h, s))
            })
    }

    /// The website that is stored for a window with this report.
    fn site<'a>(&self, host: Option<&'a str>) -> &'a str {
        host.filter(|_| self.record_sites).unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackEvent {
    /// The user did something (click, key, scroll). Carries nothing else.
    Input,
    /// Windows reported another foreground window.
    ForegroundChanged,
    /// A reading of the foreground window: the answer to [`Command::ReadForeground`], or the
    /// reading the capture thread took after its delay.
    Observed(Foreground),
    /// Tracking may run: not paused, not locked, not asleep.
    Activated,
    /// Tracking must stop: pause, lock, sleep, display off.
    Deactivated,
    /// Settings or the state they are combined with changed.
    Config(TrackerConfig),
    /// The time given by [`Tracker::next_wake`] has come.
    Wake,
    /// The answer to [`Command::ReadPresence`]: something keeps the user there.
    Presence(bool),
    /// The extension of this browser reports the tab of its focused window.
    Tab {
        browser: String,
        title: String,
        host: String,
    },
    /// That browser has no focused window the extension sees.
    NoTab { browser: String },
    /// The extension of this browser connected or went.
    Browser { browser: String, connected: bool },
    /// The recorder exits.
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Write a new period `[start_ts, end_ts]`. At most one period is open at a time.
    Open {
        start_ts: i64,
        end_ts: i64,
        app: String,
        app_name: String,
        title: String,
        site: String,
        passive: bool,
    },
    /// Move the end of the open period forward.
    Touch { end_ts: i64 },
    /// Move the end of the open period to its final value and forget the period.
    Close { end_ts: i64 },
    /// Read the foreground window now and feed it back as [`TrackEvent::Observed`] with the
    /// same time.
    ReadForeground,
    /// The user is back after being away from `from_ts` (the last input before leaving) to
    /// `to_ts` (this input). Reported for any gap of at least the idle threshold.
    Away { from_ts: i64, to_ts: i64 },
    /// Ask whether the display is kept on or the microphone is in use and feed the answer back
    /// as [`TrackEvent::Presence`] with the same time.
    ReadPresence,
    /// This browser is in front, websites are listed and its extension does not cover it.
    Uncovered(String),
}

struct Period {
    /// As read; what is written of it follows from the configuration.
    window: Foreground,
    /// The host the extension reported for this window (empty: no website); `None` when no
    /// report covers it.
    host: Option<String>,
    start: i64,
    /// The end that was last written; `None` while the period is pending (not written yet).
    written: Option<i64>,
    passive: bool,
}

/// The user is there without input.
#[derive(Clone, Copy)]
struct Passive {
    /// The last positive answer.
    yes_at: i64,
    ask_at: i64,
}

/// The extension's latest report.
struct Tab {
    browser: String,
    title: String,
    host: String,
}

impl Tab {
    fn covers(&self, window: &Foreground) -> bool {
        self.browser == window.app
            && !self.title.is_empty()
            && window.title.starts_with(&self.title)
    }
}

/// The known browser in front while websites are listed.
struct Front {
    app: String,
    /// When to report it as not covered.
    due: Option<i64>,
    told: bool,
}

pub struct Tracker {
    cfg: TrackerConfig,
    active: bool,
    last_input: Option<i64>,
    period: Option<Period>,
    /// When to ask for a reading after input (only with `read_on_input`).
    read_at: Option<i64>,
    last_read: Option<i64>,
    passive: Option<Passive>,
    /// The end of the last passive time since the last input: away from then on.
    there_until: Option<i64>,
    /// A [`Command::ReadPresence`] is unanswered.
    asking: bool,
    /// Nothing is recorded, but the idle deadline is waited for to ask about presence.
    watching: bool,
    /// Browsers whose extension is connected.
    connected: Vec<String>,
    tab: Option<Tab>,
    sites_listed: bool,
    front: Option<Front>,
}

impl Tracker {
    /// Starts inactive: the first [`TrackEvent::Activated`] turns it on.
    pub fn new(cfg: TrackerConfig) -> Self {
        Self {
            cfg,
            active: false,
            last_input: None,
            period: None,
            read_at: None,
            last_read: None,
            passive: None,
            there_until: None,
            asking: false,
            watching: false,
            connected: Vec::new(),
            tab: None,
            sites_listed: false,
            front: None,
        }
    }

    pub fn config(&self) -> &TrackerConfig {
        &self.cfg
    }

    /// A period is open or pending.
    pub fn has_period(&self) -> bool {
        self.period.is_some()
    }

    /// Whether websites are listed now, so that uncovered browsers are looked for.
    pub fn set_sites_listed(&mut self, on: bool) {
        self.sites_listed = on;
        if !on {
            self.front = None;
        }
    }

    fn running(&self) -> bool {
        self.active && self.cfg.enabled
    }

    fn present(&self, now: i64) -> bool {
        self.passive.is_some()
            || self
                .last_input
                .is_some_and(|t| now - t < self.cfg.idle_after_ms)
    }

    /// Presence is not given after this time.
    fn limit(&self) -> Option<i64> {
        Some(self.last_input? + self.cfg.presence_limit_ms?)
    }

    /// When the tracker needs [`TrackEvent::Wake`]. `None` when nothing is due: an idle or
    /// paused tracker never wakes its thread.
    pub fn next_wake(&self) -> Option<i64> {
        let deadline = match self.passive {
            Some(p) => Some(p.ask_at),
            None if self.period.is_some() || self.watching => {
                self.last_input.map(|t| t + self.cfg.idle_after_ms)
            }
            None => None,
        };
        let read = self.read_at.filter(|_| self.period.is_some());
        let uncovered = self.front.as_ref().and_then(|f| f.due);
        [deadline, read, uncovered].into_iter().flatten().min()
    }

    pub fn handle(&mut self, event: TrackEvent, now: i64, out: &mut Vec<Command>) {
        // Whatever happens now, a period whose time is over ends first. The answer to a
        // question is that end.
        if !matches!(event, TrackEvent::Presence(_)) {
            let ends = matches!(
                event,
                TrackEvent::Input | TrackEvent::Deactivated | TrackEvent::Shutdown
            );
            self.expire(now, ends, out);
        }
        match event {
            TrackEvent::Input => self.on_input(now, out),
            TrackEvent::ForegroundChanged => {
                // While the user is away a window change opens nothing.
                if self.sites_listed || self.running() && self.present(now) {
                    self.read(now, out);
                }
            }
            TrackEvent::Observed(window) => self.on_observed(window, now, out),
            TrackEvent::Activated => {
                self.active = true;
                if self.running() && self.present(now) && self.period.is_none() {
                    self.read(now, out);
                }
            }
            TrackEvent::Deactivated | TrackEvent::Shutdown => {
                // There until this moment (`expire` has ended a stale passive time).
                if self.passive.is_some() {
                    self.end_passive(now, out);
                }
                self.close(now, out);
                self.active = false;
                self.read_at = None;
                self.asking = false;
                self.watching = false;
                self.front = None;
            }
            TrackEvent::Config(cfg) => {
                // What is recorded, or how it is named, changed: start over.
                let restart = cfg.enabled != self.cfg.enabled
                    || cfg.excluded != self.cfg.excluded
                    || cfg.excluded_sites != self.cfg.excluded_sites
                    || cfg.excluded_titles != self.cfg.excluded_titles
                    || cfg.record_sites != self.cfg.record_sites;
                if restart {
                    self.close(now, out);
                }
                self.cfg = cfg;
                if !self.cfg.read_on_input {
                    self.read_at = None;
                }
                if !self.cfg.watch_away {
                    self.watching = false;
                    if !self.cfg.enabled {
                        self.passive = None;
                    }
                }
                // The idle threshold may have become shorter, or presence been turned off.
                self.expire(now, false, out);
                if restart && self.running() && self.present(now) {
                    self.read(now, out);
                }
            }
            TrackEvent::Wake => {
                if self.period.is_some() && self.read_at.is_some_and(|at| at <= now) {
                    self.read_at = None;
                    self.read(now, out);
                }
                if self.passive.is_some_and(|p| p.ask_at <= now) {
                    self.ask(out);
                }
                if let Some(f) = &mut self.front
                    && f.due.is_some_and(|at| at <= now)
                {
                    f.due = None;
                    f.told = true;
                    out.push(Command::Uncovered(f.app.clone()));
                }
            }
            TrackEvent::Presence(yes) => self.on_presence(yes, now, out),
            TrackEvent::Tab {
                browser,
                title,
                host,
            } => {
                self.tab = Some(Tab {
                    browser,
                    title,
                    host,
                });
                self.read_for_report(now, out);
            }
            TrackEvent::NoTab { browser } => {
                if self.tab.as_ref().is_some_and(|t| t.browser == browser) {
                    self.tab = None;
                    self.read_for_report(now, out);
                }
            }
            TrackEvent::Browser { browser, connected } => {
                self.connected.retain(|b| *b != browser);
                if connected {
                    self.connected.push(browser);
                } else if self.tab.as_ref().is_some_and(|t| t.browser == browser) {
                    self.tab = None;
                }
            }
        }
    }

    fn on_input(&mut self, now: i64, out: &mut Vec<Command>) {
        if self.passive.take().is_some() {
            // There all along: the passive period ends now and an ordinary one starts.
            self.close(now, out);
            self.last_read = None;
        } else if let Some(prev) = self.last_input {
            let from = self.there_until.map_or(prev, |t| t.max(prev));
            if now - from >= self.cfg.idle_after_ms {
                out.push(Command::Away {
                    from_ts: from,
                    to_ts: now,
                });
            }
        }
        // Remembered even while paused, so a resume knows whether the user is there.
        self.last_input = Some(now);
        self.there_until = None;
        self.asking = false;
        self.watching = self.active && self.cfg.watch_away && self.cfg.presence_limit_ms.is_some();
        if !self.running() {
            return;
        }
        match &self.period {
            Some(p) => match p.written {
                None if now - p.start >= MIN_PERIOD_MS => self.write(now, out),
                Some(written) if now - written >= FLUSH_MS => self.write(now, out),
                _ => {}
            },
            // First input after being away, or nothing readable was in front.
            None => {
                if self.last_read.is_none_or(|t| now - t >= READ_INTERVAL_MS) {
                    self.read(now, out);
                }
            }
        }
        if self.cfg.read_on_input && self.read_at.is_none() {
            let earliest = self.last_read.map_or(now, |t| t + READ_INTERVAL_MS);
            self.read_at = Some((now + self.cfg.read_delay_ms).max(earliest));
        }
    }

    fn on_observed(&mut self, window: Foreground, now: i64, out: &mut Vec<Command>) {
        // No foreground window at this instant (between two windows): not a change.
        if window.app.is_empty() && window.title.is_empty() {
            return;
        }
        // The report is dropped when its browser loses the front.
        if self.tab.as_ref().is_some_and(|t| t.browser != window.app) {
            self.tab = None;
        }
        self.look_for_cover(&window, now);
        if !self.running() || !self.present(now) {
            return;
        }
        // A report for another title may be ahead of the window: the same window keeps what it
        // had until there is no report at all.
        let same_window = self
            .period
            .as_ref()
            .filter(|p| p.window.app == window.app && p.window.title == window.title);
        let host = match &self.tab {
            Some(t) if t.covers(&window) => Some(t.host.clone()),
            Some(_) => same_window.and_then(|p| p.host.clone()),
            None => None,
        };
        let hidden = self.cfg.is_hidden(&window, host.as_deref());
        if let Some(p) = &mut self.period {
            let was_hidden = self.cfg.is_hidden(&p.window, p.host.as_deref());
            let same_title = p.window.app == window.app && p.window.title == window.title;
            let same = if hidden || was_hidden {
                hidden && was_hidden
            } else {
                same_title && self.cfg.site(p.host.as_deref()) == self.cfg.site(host.as_deref())
            };
            // Still pending: a report that comes now says what this window was all along, and
            // a window that has just come to the front is still settling on its title. Only
            // then: later, another title of the same application is another window or document.
            let settles = p.written.is_none()
                && p.window.app == window.app
                && (same_title && (p.host.is_none() || hidden)
                    || now - p.start < MIN_PERIOD_MS && (hidden || !was_hidden));
            if same || settles {
                p.window = window;
                p.host = host;
                return;
            }
        }
        self.close(now, out);
        self.period = Some(Period {
            window,
            host,
            start: now,
            written: None,
            passive: self.passive.is_some(),
        });
    }

    /// Arm or drop the report of a browser window that no extension covers.
    fn look_for_cover(&mut self, window: &Foreground, now: i64) {
        let app = window.app.as_str();
        if !self.sites_listed || !BROWSERS.iter().chain(&OTHER_BROWSERS).any(|b| *b == app) {
            self.front = None;
            return;
        }
        let covered = self.tab.as_ref().is_some_and(|t| t.covers(window));
        if self.front.as_ref().is_none_or(|f| f.app != app) {
            self.front = Some(Front {
                app: app.to_string(),
                due: None,
                told: false,
            });
        }
        if let Some(f) = &mut self.front {
            if covered {
                f.due = None;
                f.told = false;
            } else if !f.told && f.due.is_none() {
                f.due = Some(now + UNCOVERED_MS);
            }
        }
    }

    fn on_presence(&mut self, yes: bool, now: i64, out: &mut Vec<Command>) {
        if !std::mem::take(&mut self.asking) {
            return;
        }
        let (Some(last), Some(limit)) = (self.last_input, self.limit()) else {
            return;
        };
        if !yes {
            match self.passive {
                Some(p) => self.end_passive(p.yes_at, out),
                None => {
                    self.watching = false;
                    self.read_at = None;
                    self.close(last, out);
                }
            }
            return;
        }
        let first = self.passive.is_none();
        self.passive = Some(Passive {
            yes_at: now,
            ask_at: (now + PRESENCE_MS).min(limit),
        });
        if first && let Some(p) = &self.period {
            // The period so far ends at the last input, and a passive one starts there.
            let (window, host) = (p.window.clone(), p.host.clone());
            let start = last.max(p.start);
            self.read_at = None;
            self.close(start, out);
            self.period = Some(Period {
                window,
                host,
                start,
                written: None,
                passive: true,
            });
        }
        if self
            .period
            .as_ref()
            .is_some_and(|p| now - p.start >= MIN_PERIOD_MS)
        {
            self.write(now, out);
        }
        // Another video or another window may be in front by now.
        if self.running() {
            self.read(now, out);
        }
    }

    fn ask(&mut self, out: &mut Vec<Command>) {
        if !std::mem::replace(&mut self.asking, true) {
            out.push(Command::ReadPresence);
        }
    }

    fn read(&mut self, now: i64, out: &mut Vec<Command>) {
        self.last_read = Some(now);
        out.push(Command::ReadForeground);
    }

    /// The extension said something: see which window it was about.
    fn read_for_report(&mut self, now: i64, out: &mut Vec<Command>) {
        if self.sites_listed || self.running() && self.present(now) {
            self.read(now, out);
        }
    }

    /// Ends what is over: going idle (at the last input, unless something keeps the user there)
    /// or the passive time. `ends`: the event itself ends the period, so nothing is asked.
    fn expire(&mut self, now: i64, ends: bool, out: &mut Vec<Command>) {
        if let Some(p) = self.passive {
            match self.limit() {
                Some(limit) if now - p.yes_at <= PRESENCE_MS + LATE_MS => {
                    if now >= limit {
                        self.end_passive(limit, out);
                    }
                }
                _ => self.end_passive(p.yes_at, out),
            }
            return;
        }
        if self.period.is_none() && !self.watching {
            return;
        }
        let Some(last) = self.last_input else {
            return;
        };
        let deadline = last + self.cfg.idle_after_ms;
        if now < deadline {
            return;
        }
        if !ends
            && self.active
            && now - deadline <= LATE_MS
            && self.limit().is_some_and(|limit| now < limit)
        {
            self.ask(out);
            return;
        }
        self.watching = false;
        self.close(last, out);
        self.read_at = None;
    }

    fn end_passive(&mut self, at: i64, out: &mut Vec<Command>) {
        self.passive = None;
        self.there_until = Some(at);
        self.asking = false;
        self.watching = false;
        self.read_at = None;
        self.close(at, out);
    }

    /// What is written of a period.
    fn row(&self, p: &Period, end_ts: i64) -> Command {
        let hidden = self.cfg.is_hidden(&p.window, p.host.as_deref());
        let (app, app_name, title, site) = if hidden {
            (end_time::EXCLUDED_APP, end_time::EXCLUDED_NAME, "", "")
        } else {
            // A browser with the extension: a window it does not cover keeps its title to
            // itself (it may be private).
            let uncovered =
                self.cfg.record_sites && p.host.is_none() && self.connected.contains(&p.window.app);
            (
                p.window.app.as_str(),
                p.window.app_name.as_str(),
                if uncovered {
                    ""
                } else {
                    p.window.title.as_str()
                },
                self.cfg.site(p.host.as_deref()),
            )
        };
        Command::Open {
            start_ts: p.start,
            end_ts,
            app: app.into(),
            app_name: app_name.into(),
            title: title.into(),
            site: site.into(),
            passive: p.passive,
        }
    }

    /// Write the pending period, or move the end of the written one.
    fn write(&mut self, now: i64, out: &mut Vec<Command>) {
        let Some(p) = &self.period else {
            return;
        };
        out.push(match p.written {
            None => self.row(p, now),
            Some(_) => Command::Touch { end_ts: now },
        });
        if let Some(p) = &mut self.period {
            p.written = Some(now);
        }
    }

    fn close(&mut self, end: i64, out: &mut Vec<Command>) {
        let Some(p) = self.period.take() else {
            return;
        };
        let end = end.max(p.start);
        match p.written {
            Some(written) => out.push(Command::Close {
                end_ts: end.max(written),
            }),
            None if end - p.start >= MIN_PERIOD_MS => {
                out.push(self.row(&p, end));
                out.push(Command::Close { end_ts: end });
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1000;
    const IDLE: i64 = 180 * S;
    /// An arbitrary wall-clock start, so nothing depends on times near zero.
    const T0: i64 = 1_800_000_000_000;

    fn win(app: &str, title: &str) -> Foreground {
        Foreground {
            app: app.into(),
            app_name: app.trim_end_matches(".exe").to_uppercase(),
            title: title.into(),
        }
    }

    fn config() -> TrackerConfig {
        TrackerConfig::from_settings(&Settings::default(), true, false)
    }

    /// A written period, as the database would hold it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Row {
        start: i64,
        end: i64,
        app: String,
        name: String,
        title: String,
        site: String,
        passive: bool,
        closed: bool,
    }

    /// Drives a tracker the way the tracker thread does: answers reads with the window that is
    /// in front and applies the commands to rows. Times are seconds after `T0`.
    struct Sim {
        t: Tracker,
        front: Foreground,
        rows: Vec<Row>,
        reads: u32,
        /// `(from, to)` of every absence reported, in seconds after `T0`.
        away: Vec<(i64, i64)>,
        writes: u32,
        /// What the presence question answers, and when it was asked.
        there: bool,
        asked: Vec<i64>,
        uncovered: Vec<(i64, String)>,
    }

    impl Sim {
        fn new(cfg: TrackerConfig) -> Self {
            let mut sim = Self {
                t: Tracker::new(cfg),
                front: win("editor.exe", "notes.txt"),
                rows: Vec::new(),
                reads: 0,
                away: Vec::new(),
                writes: 0,
                there: false,
                asked: Vec::new(),
                uncovered: Vec::new(),
            };
            sim.at(0.0, TrackEvent::Activated);
            sim
        }

        fn at(&mut self, secs: f64, event: TrackEvent) {
            let now = T0 + (secs * S as f64) as i64;
            let mut queue = vec![event];
            while let Some(event) = queue.pop() {
                let mut out = Vec::new();
                self.t.handle(event, now, &mut out);
                for cmd in out {
                    match cmd {
                        Command::ReadForeground => {
                            self.reads += 1;
                            queue.push(TrackEvent::Observed(self.front.clone()));
                        }
                        Command::Open {
                            start_ts,
                            end_ts,
                            app,
                            app_name,
                            title,
                            site,
                            passive,
                        } => {
                            assert!(
                                self.rows.iter().all(|r| r.closed),
                                "one open period at a time"
                            );
                            assert!(end_ts >= start_ts);
                            self.writes += 1;
                            self.rows.push(Row {
                                start: start_ts - T0,
                                end: end_ts - T0,
                                app,
                                name: app_name,
                                title,
                                site,
                                passive,
                                closed: false,
                            });
                        }
                        Command::Touch { end_ts } => {
                            self.writes += 1;
                            let row = self.open_row();
                            assert!(end_ts - T0 >= row.end, "the end only moves forward");
                            row.end = end_ts - T0;
                        }
                        Command::Close { end_ts } => {
                            let row = self.open_row();
                            assert!(end_ts - T0 >= row.end, "the end only moves forward");
                            row.end = end_ts - T0;
                            row.closed = true;
                        }
                        Command::Away { from_ts, to_ts } => {
                            self.away.push(((from_ts - T0) / S, (to_ts - T0) / S));
                        }
                        Command::ReadPresence => {
                            self.asked.push((now - T0) / S);
                            queue.push(TrackEvent::Presence(self.there));
                        }
                        Command::Uncovered(app) => self.uncovered.push(((now - T0) / S, app)),
                    }
                }
            }
        }

        fn open_row(&mut self) -> &mut Row {
            let row = self.rows.last_mut().expect("a period was opened");
            assert!(!row.closed, "the period is still open");
            row
        }

        fn input(&mut self, secs: f64) {
            self.at(secs, TrackEvent::Input);
        }

        /// Another window comes to the front and Windows reports it.
        fn switch(&mut self, secs: f64, app: &str, title: &str) {
            self.front = win(app, title);
            self.at(secs, TrackEvent::ForegroundChanged);
        }

        /// Run the wake-ups the tracker asked for, up to `secs`.
        fn sleep_until(&mut self, secs: f64) {
            let until = T0 + (secs * S as f64) as i64;
            while let Some(at) = self.t.next_wake().filter(|at| *at <= until) {
                self.at((at - T0) as f64 / S as f64, TrackEvent::Wake);
            }
        }

        /// `(start, end, app, title)` of every written period, in seconds.
        fn periods(&self) -> Vec<(i64, i64, &str, &str)> {
            self.rows
                .iter()
                .map(|r| (r.start / S, r.end / S, r.app.as_str(), r.title.as_str()))
                .collect()
        }
    }

    #[test]
    fn tracker_foreground_change_ends_the_period_and_opens_the_next() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(5.0);
        sim.switch(60.0, "browser.exe", "News");
        sim.input(61.0);
        sim.input(100.0);
        sim.switch(120.0, "editor.exe", "notes.txt");
        assert_eq!(
            sim.periods(),
            vec![
                (0, 60, "editor.exe", "notes.txt"),
                (60, 120, "browser.exe", "News")
            ]
        );
        assert_eq!(sim.rows[0].name, "EDITOR");
        assert!(sim.rows[0].closed && sim.rows[1].closed);
        assert!(sim.t.has_period(), "the third period is pending");
    }

    #[test]
    fn tracker_observation_from_the_capture_thread_is_used_without_a_read_of_its_own() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        assert_eq!(sim.reads, 1, "first input: the tracker looks once");
        // The capture thread's delayed reading of the same window changes nothing.
        sim.at(0.5, TrackEvent::Observed(win("editor.exe", "notes.txt")));
        sim.input(10.0);
        // A window change the foreground hook did not report is still noticed.
        sim.at(30.5, TrackEvent::Observed(win("browser.exe", "News")));
        sim.input(40.0);
        sim.at(50.0, TrackEvent::Shutdown);
        assert_eq!(sim.reads, 1, "input alone causes no further reads");
        assert_eq!(
            sim.periods(),
            vec![
                (0, 30, "editor.exe", "notes.txt"),
                (30, 50, "browser.exe", "News")
            ]
        );
    }

    #[test]
    fn tracker_title_change_ends_the_period_and_opens_the_next() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(20.0);
        // Same window, another document: seen in the reading taken after the next input.
        sim.at(20.4, TrackEvent::Observed(win("editor.exe", "plan.md")));
        sim.input(45.0);
        sim.at(50.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 20, "editor.exe", "notes.txt"),
                (20, 50, "editor.exe", "plan.md")
            ]
        );
    }

    #[test]
    fn tracker_title_that_settles_right_after_a_window_change_keeps_one_period() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.switch(10.0, "browser.exe", "");
        // The reading taken after the delay has the real title: same period, same start.
        sim.at(10.6, TrackEvent::Observed(win("browser.exe", "News")));
        sim.input(15.0);
        sim.at(40.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 10, "editor.exe", "notes.txt"),
                (10, 40, "browser.exe", "News")
            ]
        );
    }

    #[test]
    fn tracker_windows_of_one_application_changed_without_input_are_separate_periods() {
        // A script, or the application itself, brings another window to the front: no input
        // comes between the changes, so nothing has been written when each one happens.
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.switch(8.0, "editor.exe", "plan.md");
        sim.switch(14.0, "editor.exe", "notes.txt");
        sim.switch(15.0, "editor.exe", "plan.md");
        sim.at(20.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 8, "editor.exe", "notes.txt"),
                (8, 14, "editor.exe", "plan.md"),
                // One second of notes.txt took the title of what followed.
                (14, 20, "editor.exe", "plan.md")
            ]
        );
    }

    #[test]
    fn tracker_idle_ends_the_period_at_the_last_input() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        sim.input(25.0);
        assert_eq!(sim.t.next_wake(), Some(T0 + 25 * S + IDLE));
        sim.sleep_until(3600.0);
        assert_eq!(sim.periods(), vec![(0, 25, "editor.exe", "notes.txt")]);
        assert!(sim.rows[0].closed);
        assert!(!sim.t.has_period());
        assert_eq!(
            sim.t.next_wake(),
            None,
            "no wake-up while the user stays away"
        );
    }

    #[test]
    fn tracker_time_away_is_never_counted() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(30.0);
        // No wake-up ran (the machine was busy or asleep): the next input still finds the
        // deadline passed and ends the period where the input stopped.
        sim.input(1000.0);
        sim.input(1010.0);
        sim.at(1020.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 30, "editor.exe", "notes.txt"),
                (1000, 1020, "editor.exe", "notes.txt")
            ]
        );
    }

    #[test]
    fn tracker_away_is_reported_only_for_a_gap_of_at_least_the_idle_threshold() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        // 179 s apart: still present. Exactly 180 s apart: away.
        sim.input(179.0);
        assert!(sim.away.is_empty());
        sim.input(358.0);
        assert!(sim.away.is_empty(), "just under the threshold");
        sim.input(538.0);
        assert_eq!(sim.away, vec![(358, 538)]);
        // The report is made once: the next input is an ordinary one.
        sim.input(540.0);
        assert_eq!(sim.away.len(), 1);
    }

    #[test]
    fn tracker_away_is_reported_with_no_period_open() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        // The idle wake-up ends the period at the last input; the user stays away.
        sim.sleep_until(400.0);
        assert!(!sim.t.has_period());
        sim.input(500.0);
        assert_eq!(sim.away, vec![(10, 500)]);
    }

    #[test]
    fn tracker_away_is_reported_with_a_period_open_when_no_wake_up_ran() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(30.0);
        sim.input(1000.0);
        assert_eq!(sim.away, vec![(30, 1000)]);
    }

    #[test]
    fn tracker_away_covers_lock_sleep_and_pause_and_needs_a_first_input() {
        let mut sim = Sim::new(config());
        // Nothing was ever typed: there is no "last input" to leave from.
        sim.at(5.0, TrackEvent::Deactivated);
        sim.at(900.0, TrackEvent::Activated);
        assert!(sim.away.is_empty());
        sim.input(901.0);
        assert!(sim.away.is_empty(), "the first input ever is not a return");
        // Locked for ten minutes, back at the keyboard.
        sim.at(905.0, TrackEvent::Deactivated);
        sim.at(1500.0, TrackEvent::Activated);
        assert!(sim.away.is_empty(), "unlocking alone is not input");
        sim.input(1510.0);
        assert_eq!(sim.away, vec![(901, 1510)]);
        // A short lock is no absence.
        sim.at(1520.0, TrackEvent::Deactivated);
        sim.at(1560.0, TrackEvent::Activated);
        sim.input(1570.0);
        assert_eq!(sim.away.len(), 1);
    }

    #[test]
    fn tracker_away_is_reported_while_nothing_is_recorded() {
        // Tracking turned off (or no time database): the absence is still seen, no period
        // is written.
        let cfg = TrackerConfig {
            enabled: false,
            ..config()
        };
        let mut sim = Sim::new(cfg);
        sim.input(0.0);
        sim.input(600.0);
        assert_eq!(sim.away, vec![(0, 600)]);
        assert!(sim.rows.is_empty());
        assert_eq!(sim.reads, 0);
        // Paused tracking sees it too.
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.at(1.0, TrackEvent::Deactivated);
        sim.input(700.0);
        assert_eq!(sim.away, vec![(0, 700)]);
    }

    #[test]
    fn tracker_away_follows_a_changed_idle_threshold() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.at(
            10.0,
            TrackEvent::Config(TrackerConfig {
                idle_after_ms: 60 * S,
                ..config()
            }),
        );
        sim.input(100.0);
        assert_eq!(sim.away, vec![(0, 100)]);
    }

    #[test]
    fn tracker_foreground_change_while_idle_opens_nothing() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        sim.sleep_until(400.0);
        let reads = sim.reads;
        sim.switch(500.0, "updater.exe", "Restart now?");
        sim.at(
            500.6,
            TrackEvent::Observed(win("updater.exe", "Restart now?")),
        );
        sim.sleep_until(5000.0);
        assert_eq!(sim.reads, reads, "not even a look at the window");
        assert!(!sim.t.has_period());
        assert_eq!(sim.t.next_wake(), None);
        assert_eq!(sim.periods(), vec![(0, 10, "editor.exe", "notes.txt")]);
    }

    #[test]
    fn tracker_foreground_change_before_any_input_opens_nothing() {
        let mut sim = Sim::new(config());
        sim.switch(5.0, "browser.exe", "News");
        sim.at(5.6, TrackEvent::Observed(win("browser.exe", "News")));
        assert_eq!(sim.reads, 0);
        assert!(!sim.t.has_period());
        assert_eq!(sim.t.next_wake(), None);
    }

    #[test]
    fn tracker_first_input_after_idle_reads_the_foreground_again() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        sim.sleep_until(400.0);
        // Another window came to the front while the user was away.
        sim.switch(500.0, "browser.exe", "News");
        let reads = sim.reads;
        sim.input(600.0);
        assert_eq!(sim.reads, reads + 1);
        sim.input(610.0);
        sim.at(620.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 10, "editor.exe", "notes.txt"),
                (600, 620, "browser.exe", "News")
            ]
        );
    }

    #[test]
    fn tracker_lock_sleep_and_pause_end_the_period_at_that_moment() {
        // Lock, sleep, display off and pause all arrive as a deactivation.
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(40.0);
        sim.at(100.0, TrackEvent::Deactivated);
        assert_eq!(sim.periods(), vec![(0, 100, "editor.exe", "notes.txt")]);
        assert!(sim.rows[0].closed);
        assert_eq!(sim.t.next_wake(), None);

        // Nothing is recorded while it lasts, whatever happens.
        sim.input(150.0);
        sim.switch(160.0, "browser.exe", "News");
        sim.at(160.5, TrackEvent::Observed(win("browser.exe", "News")));
        assert!(!sim.t.has_period());
        assert_eq!(sim.rows.len(), 1);

        // Unlocked with the user there (input 50 s ago): a new period starts at the unlock.
        sim.at(200.0, TrackEvent::Activated);
        sim.input(230.0);
        sim.at(240.0, TrackEvent::Deactivated);
        assert_eq!(sim.periods()[1], (200, 240, "browser.exe", "News"));
    }

    #[test]
    fn tracker_lock_after_the_idle_deadline_ends_the_period_at_the_last_input() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(40.0);
        // The lock arrives after the idle deadline (40 s + 180 s) but before any wake-up ran.
        sim.at(300.0, TrackEvent::Deactivated);
        assert_eq!(sim.periods(), vec![(0, 40, "editor.exe", "notes.txt")]);
        assert!(sim.rows[0].closed);
    }

    #[test]
    fn tracker_resume_without_recent_input_waits_for_input() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.at(10.0, TrackEvent::Deactivated);
        let reads = sim.reads;
        // Woken hours later with nobody there.
        sim.at(7200.0, TrackEvent::Activated);
        assert_eq!(sim.reads, reads);
        assert!(!sim.t.has_period());
        assert_eq!(sim.t.next_wake(), None);
        sim.input(7300.0);
        assert!(sim.t.has_period());
    }

    #[test]
    fn tracker_excluded_application_becomes_an_unnamed_period() {
        let mut cfg = config();
        cfg.excluded = vec!["keepass.exe".into(), "bank.exe".into()];
        let mut sim = Sim::new(cfg);
        sim.input(0.0);
        sim.switch(10.0, "keepass.exe", "Passwords - secret.kdbx");
        sim.input(15.0);
        // Moving between excluded applications and their windows stays one unnamed period.
        sim.switch(20.0, "Bank.exe", "Account 1234");
        sim.at(20.5, TrackEvent::Observed(win("keepass.exe", "Other.kdbx")));
        sim.input(30.0);
        sim.switch(40.0, "editor.exe", "notes.txt");
        sim.input(50.0);
        sim.at(60.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 10, "editor.exe", "notes.txt"),
                (10, 40, end_time::EXCLUDED_APP, ""),
                (40, 60, "editor.exe", "notes.txt")
            ]
        );
        assert_eq!(sim.rows[1].name, end_time::EXCLUDED_NAME);
        let all = format!("{:?}", sim.rows).to_lowercase();
        for secret in ["keepass", "bank", "kdbx", "1234"] {
            assert!(!all.contains(secret), "{secret} was written");
        }
    }

    #[test]
    fn tracker_period_is_written_only_once_it_has_lasted_two_seconds() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(1.0);
        sim.input(1.9);
        assert!(sim.rows.is_empty(), "pending, not written");
        assert!(sim.t.has_period());
        sim.input(2.0);
        assert_eq!(sim.periods(), vec![(0, 2, "editor.exe", "notes.txt")]);
        assert!(!sim.rows[0].closed);
    }

    #[test]
    fn tracker_cycling_through_windows_leaves_no_rows() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(3.0);
        for (i, app) in ["a.exe", "b.exe", "c.exe", "d.exe"].into_iter().enumerate() {
            let t = 10.0 + i as f64 * 1.5;
            sim.input(t - 0.1);
            sim.switch(t, app, "window");
        }
        sim.switch(16.0, "browser.exe", "News");
        sim.input(17.0);
        sim.at(30.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 10, "editor.exe", "notes.txt"),
                (16, 30, "browser.exe", "News")
            ]
        );
    }

    #[test]
    fn tracker_short_period_ended_by_idle_or_lock_is_not_written() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(1.0);
        sim.sleep_until(1000.0);
        assert!(sim.rows.is_empty(), "one second of input, then away");

        sim.input(2000.0);
        sim.at(2001.0, TrackEvent::Deactivated);
        assert!(sim.rows.is_empty(), "locked after one second");
    }

    #[test]
    fn tracker_end_moves_forward_at_least_every_30_seconds_while_input_arrives() {
        let mut sim = Sim::new(config());
        // One input per second for five minutes.
        for i in 0..=300 {
            sim.input(i as f64);
            if let Some(row) = sim.rows.last() {
                assert!(i * S - row.end < FLUSH_MS, "written end is stale at {i} s");
            }
        }
        assert_eq!(sim.rows.len(), 1);
        assert_eq!(sim.periods(), vec![(0, 272, "editor.exe", "notes.txt")]);
        assert_eq!(
            sim.writes, 10,
            "one insert and nine moves, not one per input"
        );

        // Sparse input: every input that finds the written end 30 s old moves it.
        sim.input(330.0);
        assert_eq!(sim.rows[0].end, 330 * S);
        sim.input(359.0);
        assert_eq!(sim.rows[0].end, 330 * S);
        sim.input(360.0);
        assert_eq!(sim.rows[0].end, 360 * S);
    }

    #[test]
    fn tracker_reload_changing_the_exclusion_list_starts_the_period_over() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        let mut cfg = config();
        cfg.excluded = vec!["editor.exe".into()];
        sim.at(20.0, TrackEvent::Config(cfg));
        sim.input(30.0);
        // Taken off the list again: the name comes back, in a new period.
        sim.at(40.0, TrackEvent::Config(config()));
        sim.input(50.0);
        sim.at(60.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 20, "editor.exe", "notes.txt"),
                (20, 40, end_time::EXCLUDED_APP, ""),
                (40, 60, "editor.exe", "notes.txt")
            ]
        );
    }

    #[test]
    fn tracker_reload_turning_tracking_off_and_on() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        let mut off = config();
        off.enabled = false;
        sim.at(20.0, TrackEvent::Config(off));
        assert_eq!(sim.periods(), vec![(0, 20, "editor.exe", "notes.txt")]);
        assert!(sim.rows[0].closed);
        assert_eq!(sim.t.next_wake(), None);
        let reads = sim.reads;
        sim.input(30.0);
        sim.switch(40.0, "browser.exe", "News");
        sim.at(40.5, TrackEvent::Observed(win("browser.exe", "News")));
        assert_eq!(sim.reads, reads, "off: no window is looked at");
        assert!(!sim.t.has_period());

        sim.at(50.0, TrackEvent::Config(config()));
        sim.input(60.0);
        sim.at(70.0, TrackEvent::Shutdown);
        assert_eq!(sim.periods()[1], (50, 70, "browser.exe", "News"));
        assert_eq!(sim.rows.len(), 2);
    }

    #[test]
    fn tracker_reload_changing_the_idle_threshold_moves_the_deadline() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        assert_eq!(sim.t.next_wake(), Some(T0 + 10 * S + IDLE));
        let mut cfg = config();
        cfg.idle_after_ms = 60 * S;
        sim.at(20.0, TrackEvent::Config(cfg.clone()));
        assert!(sim.rows.iter().all(|r| !r.closed), "the period goes on");
        assert_eq!(sim.t.next_wake(), Some(T0 + 70 * S));
        sim.sleep_until(100.0);
        assert_eq!(sim.periods(), vec![(0, 10, "editor.exe", "notes.txt")]);

        // A threshold that has already passed ends the period at once, at the last input.
        sim.input(200.0);
        sim.input(210.0);
        cfg.idle_after_ms = 30 * S;
        sim.at(250.0, TrackEvent::Config(cfg));
        assert_eq!(sim.periods()[1], (200, 210, "editor.exe", "notes.txt"));
        assert!(!sim.t.has_period());
    }

    #[test]
    fn tracker_reload_without_a_relevant_change_keeps_the_period() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        sim.at(20.0, TrackEvent::Config(config()));
        sim.input(30.0);
        sim.at(40.0, TrackEvent::Shutdown);
        assert_eq!(sim.periods(), vec![(0, 40, "editor.exe", "notes.txt")]);
    }

    #[test]
    fn tracker_exit_closes_the_period() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        sim.at(25.0, TrackEvent::Shutdown);
        assert_eq!(sim.periods(), vec![(0, 25, "editor.exe", "notes.txt")]);
        assert!(sim.rows[0].closed);
        assert!(!sim.t.has_period());
        assert_eq!(sim.t.next_wake(), None);
    }

    #[test]
    fn tracker_asks_for_a_wake_up_only_while_a_period_is_open_or_pending() {
        let mut sim = Sim::new(config());
        assert_eq!(sim.t.next_wake(), None, "started, no input yet");
        sim.input(0.0);
        assert!(sim.t.has_period());
        assert_eq!(sim.t.next_wake(), Some(T0 + IDLE), "pending period");
        sim.input(5.0);
        assert_eq!(sim.t.next_wake(), Some(T0 + 5 * S + IDLE), "open period");
        // Exactly one wake-up, at the idle deadline, and none after it.
        let mut wakes = 0;
        while let Some(at) = sim.t.next_wake() {
            assert_eq!(at, T0 + 5 * S + IDLE);
            sim.at((at - T0) as f64 / S as f64, TrackEvent::Wake);
            wakes += 1;
        }
        assert_eq!(wakes, 1);
        assert!(!sim.t.has_period());

        sim.input(1000.0);
        assert!(sim.t.next_wake().is_some());
        sim.at(1010.0, TrackEvent::Deactivated);
        assert_eq!(sim.t.next_wake(), None, "paused or locked");
        sim.input(1020.0);
        assert_eq!(sim.t.next_wake(), None, "input while paused");
    }

    #[test]
    fn tracker_reads_the_window_itself_after_input_while_screenshots_are_paused() {
        let mut cfg = config();
        cfg.read_on_input = true;
        cfg.read_delay_ms = 400;
        let mut sim = Sim::new(cfg);
        sim.input(0.0);
        assert_eq!(sim.reads, 1);
        // The delayed look comes after the input, not with it, and at most once per second.
        assert_eq!(sim.t.next_wake(), Some(T0 + S));
        sim.sleep_until(2.0);
        assert_eq!(sim.reads, 2);
        assert_eq!(
            sim.t.next_wake(),
            Some(T0 + IDLE),
            "then only the idle deadline"
        );

        // Typing for ten seconds, twenty keys per second: about one read per second.
        for i in 0..200 {
            let t = 10.0 + i as f64 * 0.05;
            sim.sleep_until(t);
            sim.input(t);
        }
        sim.sleep_until(25.0);
        let typing_reads = sim.reads - 2;
        assert!((9..=11).contains(&typing_reads), "{typing_reads} reads");

        // A title that changed with the last input is seen 400 ms after it.
        sim.input(30.0);
        sim.front = win("editor.exe", "plan.md");
        sim.sleep_until(31.0);
        sim.input(40.0);
        sim.at(50.0, TrackEvent::Shutdown);
        assert_eq!(
            sim.periods(),
            vec![
                (0, 30, "editor.exe", "notes.txt"),
                (30, 50, "editor.exe", "plan.md")
            ]
        );
        assert_eq!(sim.rows[1].start, 30 * S + 400);
    }

    #[test]
    fn tracker_does_not_read_on_input_while_the_capture_thread_observes() {
        let mut sim = Sim::new(config());
        for i in 0..100 {
            sim.input(i as f64 * 0.5);
            sim.sleep_until(i as f64 * 0.5 + 0.4);
        }
        assert_eq!(sim.reads, 1, "only the first input reads");
        assert_eq!(sim.t.next_wake(), Some(T0 + 49 * S + S / 2 + IDLE));
    }

    #[test]
    fn tracker_moment_without_a_foreground_window_is_not_a_change() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.input(10.0);
        sim.at(20.0, TrackEvent::Observed(Foreground::default()));
        sim.input(30.0);
        sim.at(40.0, TrackEvent::Shutdown);
        assert_eq!(sim.periods(), vec![(0, 40, "editor.exe", "notes.txt")]);
    }
    /// `(start, end, title, passive)` of every written period, in seconds.
    fn marked(sim: &Sim) -> Vec<(i64, i64, &str, bool)> {
        sim.rows
            .iter()
            .map(|r| (r.start / S, r.end / S, r.title.as_str(), r.passive))
            .collect()
    }

    #[test]
    fn tracker_presence_goes_on_without_input_and_ends_at_the_last_yes() {
        let mut sim = Sim::new(config());
        sim.there = true;
        sim.input(0.0);
        sim.input(20.0);
        sim.sleep_until(320.0);
        assert_eq!(sim.asked, vec![200, 260, 320], "once a minute");
        assert_eq!(
            marked(&sim),
            vec![(0, 20, "notes.txt", false), (20, 320, "notes.txt", true)]
        );
        sim.there = false;
        sim.sleep_until(5000.0);
        assert_eq!(sim.asked, vec![200, 260, 320, 380], "none while away");
        assert_eq!(sim.rows[1].end, 320 * S);
        assert!(sim.rows[1].closed);
        assert_eq!(sim.t.next_wake(), None);
        sim.switch(900.0, "browser.exe", "News");
        assert!(!sim.t.has_period(), "away: a window change opens nothing");
        sim.input(1000.0);
        assert_eq!(sim.away, vec![(320, 1000)], "away from the last yes");
    }

    #[test]
    fn tracker_presence_ends_at_once_with_input() {
        let mut sim = Sim::new(config());
        sim.there = true;
        sim.input(0.0);
        sim.input(10.0);
        sim.sleep_until(600.0);
        sim.input(600.0);
        sim.input(610.0);
        sim.at(620.0, TrackEvent::Shutdown);
        assert!(sim.away.is_empty(), "there all along");
        assert_eq!(
            marked(&sim),
            vec![
                (0, 10, "notes.txt", false),
                (10, 600, "notes.txt", true),
                (600, 620, "notes.txt", false)
            ]
        );
    }

    #[test]
    fn tracker_presence_ends_at_the_limit() {
        let mut cfg = config();
        cfg.presence_limit_ms = Some(600 * S);
        let mut sim = Sim::new(cfg);
        sim.there = true;
        sim.input(0.0);
        sim.input(10.0);
        sim.sleep_until(5000.0);
        assert_eq!(sim.rows[1].end, 610 * S);
        assert!(sim.rows[1].closed);
        assert!(sim.asked.iter().all(|at| *at < 610));
        assert_eq!(sim.t.next_wake(), None);
        sim.input(5000.0);
        assert_eq!(sim.away, vec![(610, 5000)]);
    }

    #[test]
    fn tracker_presence_is_not_asked_when_off_late_or_locked() {
        let mut off = config();
        off.presence_limit_ms = None;
        let mut sim = Sim::new(off);
        sim.there = true;
        sim.input(0.0);
        sim.input(10.0);
        sim.sleep_until(5000.0);
        assert!(sim.asked.is_empty());

        // The machine slept over the deadline.
        let mut sim = Sim::new(config());
        sim.there = true;
        sim.input(0.0);
        sim.input(10.0);
        sim.at(3600.0, TrackEvent::Wake);
        assert!(sim.asked.is_empty());
        assert_eq!(marked(&sim), vec![(0, 10, "notes.txt", false)]);

        // And over the next question: the passive time ended at the last yes.
        sim.input(4000.0);
        sim.input(4010.0);
        sim.sleep_until(4190.0);
        sim.at(9000.0, TrackEvent::Deactivated);
        assert_eq!(sim.rows.last().map(|r| r.end / S), Some(4190));
    }

    #[test]
    fn tracker_presence_lock_ends_it_at_that_moment_and_a_new_window_is_marked_too() {
        let mut sim = Sim::new(config());
        sim.there = true;
        sim.input(0.0);
        sim.input(10.0);
        sim.sleep_until(250.0);
        sim.switch(250.0, "browser.exe", "Next video");
        sim.at(280.0, TrackEvent::Deactivated);
        assert_eq!(
            marked(&sim),
            vec![
                (0, 10, "notes.txt", false),
                (10, 250, "notes.txt", true),
                (250, 280, "Next video", true)
            ]
        );
        sim.at(900.0, TrackEvent::Activated);
        sim.input(901.0);
        assert_eq!(sim.away, vec![(280, 901)]);
    }

    #[test]
    fn tracker_presence_counts_for_time_away_while_nothing_is_recorded() {
        let cfg = TrackerConfig {
            enabled: false,
            watch_away: true,
            ..config()
        };
        let mut sim = Sim::new(cfg);
        sim.there = true;
        sim.input(0.0);
        sim.sleep_until(600.0);
        sim.input(610.0);
        assert!(sim.away.is_empty());
        sim.sleep_until(850.0);
        sim.there = false;
        sim.sleep_until(5000.0);
        sim.input(5000.0);
        assert_eq!(sim.away, vec![(850, 5000)]);
        assert!(sim.rows.is_empty());
        assert_eq!(sim.reads, 0);
    }

    fn connected(sim: &mut Sim, secs: f64) {
        sim.at(
            secs,
            TrackEvent::Browser {
                browser: "chrome.exe".into(),
                connected: true,
            },
        );
    }

    fn tab(sim: &mut Sim, secs: f64, title: &str, host: &str) {
        sim.at(
            secs,
            TrackEvent::Tab {
                browser: "chrome.exe".into(),
                title: title.into(),
                host: host.into(),
            },
        );
    }

    /// `(start, end, app, title, site)`.
    fn sites(sim: &Sim) -> Vec<(i64, i64, &str, &str, &str)> {
        sim.rows
            .iter()
            .map(|r| {
                (
                    r.start / S,
                    r.end / S,
                    r.app.as_str(),
                    r.title.as_str(),
                    r.site.as_str(),
                )
            })
            .collect()
    }

    const CHROME: &str = "chrome.exe";

    #[test]
    fn site_is_attached_when_the_report_matches_and_a_change_ends_the_period() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        connected(&mut sim, 1.0);
        sim.switch(10.0, CHROME, "News - Chrome");
        tab(&mut sim, 10.2, "News", "news.example");
        sim.input(20.0);
        // Another page with the same title is another period.
        tab(&mut sim, 30.0, "News", "other.example");
        sim.input(40.0);
        sim.switch(50.0, "editor.exe", "notes.txt");
        sim.at(60.0, TrackEvent::Shutdown);
        assert_eq!(
            sites(&sim)[1..3],
            [
                (10, 30, CHROME, "News - Chrome", "news.example"),
                (30, 50, CHROME, "News - Chrome", "other.example"),
            ]
        );
        assert_eq!(sim.rows[3].site, "", "no other application gets one");
    }

    #[test]
    fn site_uncovered_window_of_a_connected_browser_has_no_title() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        connected(&mut sim, 1.0);
        // A private window: no report. A late report of the window before it does not fit.
        sim.switch(10.0, CHROME, "Secret - Chrome");
        sim.input(13.0);
        tab(&mut sim, 14.0, "News", "news.example");
        sim.at(20.0, TrackEvent::Shutdown);
        assert_eq!(sites(&sim)[1], (10, 20, CHROME, "", ""));

        // Without the extension, as before.
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.switch(10.0, CHROME, "Secret - Chrome");
        sim.at(20.0, TrackEvent::Shutdown);
        assert_eq!(sites(&sim)[1], (10, 20, CHROME, "Secret - Chrome", ""));
    }

    #[test]
    fn site_report_is_dropped_when_the_browser_loses_the_front_or_its_focus() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        connected(&mut sim, 1.0);
        sim.switch(10.0, CHROME, "News - Chrome");
        tab(&mut sim, 10.0, "News", "news.example");
        sim.switch(20.0, "editor.exe", "notes.txt");
        sim.switch(30.0, CHROME, "News - Chrome");
        sim.input(35.0);
        assert_eq!(sim.rows.last().map(|r| r.site.as_str()), Some(""));
        tab(&mut sim, 40.0, "News", "news.example");
        sim.input(45.0);
        // Another window of the browser with the same title, which the extension does not see.
        sim.at(
            50.0,
            TrackEvent::NoTab {
                browser: CHROME.into(),
            },
        );
        sim.at(60.0, TrackEvent::Shutdown);
        assert_eq!(
            sites(&sim)[3..],
            [
                (30, 40, CHROME, "", ""),
                (40, 50, CHROME, "News - Chrome", "news.example"),
                (50, 60, CHROME, "", ""),
            ]
        );
    }

    #[test]
    fn site_excluded_sites_and_titles_leave_nothing() {
        let mut cfg = config();
        cfg.excluded_sites = vec!["bank.example".into()];
        cfg.excluded_titles = vec!["payslip".into()];
        for record_sites in [true, false] {
            cfg.record_sites = record_sites;
            let mut sim = Sim::new(cfg.clone());
            sim.input(0.0);
            connected(&mut sim, 1.0);
            // The report arrives only after the period has lasted two seconds.
            sim.switch(10.0, CHROME, "Balance - Chrome");
            tab(&mut sim, 13.0, "Balance", "online.bank.example");
            sim.input(15.0);
            // A title ahead of the window keeps the period excluded.
            tab(&mut sim, 16.0, "Transfer", "bank.example");
            sim.input(18.0);
            sim.switch(20.0, "editor.exe", "My Payslip.pdf");
            sim.input(25.0);
            sim.at(30.0, TrackEvent::Shutdown);
            assert_eq!(
                sites(&sim)[1..],
                [(10, 30, end_time::EXCLUDED_APP, "", "")],
                "{record_sites}"
            );
            let all = format!("{:?}", sim.rows).to_lowercase();
            for secret in ["balance", "bank", "payslip", "transfer", "chrome"] {
                assert!(!all.contains(secret), "{secret} was written");
            }
        }
    }

    #[test]
    fn site_is_not_stored_when_recording_websites_is_off() {
        let mut cfg = config();
        cfg.record_sites = false;
        let mut sim = Sim::new(cfg);
        sim.input(0.0);
        connected(&mut sim, 1.0);
        sim.switch(10.0, CHROME, "News - Chrome");
        tab(&mut sim, 10.0, "News", "news.example");
        sim.input(20.0);
        tab(&mut sim, 25.0, "News", "other.example");
        sim.switch(30.0, CHROME, "Secret - Chrome");
        sim.at(40.0, TrackEvent::Shutdown);
        assert_eq!(
            sites(&sim)[1..],
            [
                (10, 30, CHROME, "News - Chrome", ""),
                (30, 40, CHROME, "Secret - Chrome", "")
            ]
        );
    }

    #[test]
    fn site_browser_without_cover_is_reported_after_two_seconds_while_sites_are_listed() {
        let mut sim = Sim::new(config());
        sim.input(0.0);
        sim.switch(10.0, CHROME, "News - Chrome");
        sim.sleep_until(20.0);
        assert!(sim.uncovered.is_empty(), "nothing listed");

        sim.t.set_sites_listed(true);
        sim.switch(30.0, "editor.exe", "notes.txt");
        sim.switch(31.0, CHROME, "News - Chrome");
        tab(&mut sim, 32.0, "News", "news.example");
        sim.sleep_until(40.0);
        assert!(sim.uncovered.is_empty(), "covered in time");

        sim.switch(50.0, "firefox.exe", "News");
        sim.sleep_until(60.0);
        sim.switch(61.0, "firefox.exe", "Sport");
        sim.sleep_until(70.0);
        assert_eq!(sim.uncovered, vec![(52, "firefox.exe".to_string())]);
        sim.switch(80.0, "editor.exe", "notes.txt");
        sim.switch(81.0, CHROME, "Private - Chrome");
        sim.sleep_until(90.0);
        assert_eq!(sim.uncovered[1], (83, CHROME.to_string()));
    }
}
