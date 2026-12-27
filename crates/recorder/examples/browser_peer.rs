//! The recorder's browser side alone, for `scripts/extension-check.mjs`. Messages are printed as
//! JSON lines; a policy written to stdin replaces the one before. A choice to allow is answered as
//! the recorder would, with `ENDROLL_PEER_ALLOW_MS` in place of its five minutes.

use std::io::BufRead;
use std::sync::Arc;
use std::sync::mpsc::channel;

use end_core::Settings;
use end_core::browser::{AllowedSite, FromBrowser, SitePolicy};
use end_recorder::browser;
use end_recorder::focus::FocusMsg;
use end_recorder::shared::{Shared, TrackMsg};
use serde_json::json;

fn main() {
    let (tx, _capture) = channel();
    let (track_tx, track) = channel();
    let shared = Arc::new(Shared::new(Settings::default(), tx, track_tx));
    let (focus_tx, focus) = channel();
    shared.install_focus(focus_tx);
    std::thread::spawn({
        let shared = shared.clone();
        move || browser::run(shared)
    });
    std::thread::spawn({
        let shared = shared.clone();
        move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                match serde_json::from_str::<SitePolicy>(&line) {
                    Ok(policy) => shared.set_site_policy(policy),
                    Err(e) => eprintln!("{e}"),
                }
            }
            std::process::exit(0);
        }
    });
    std::thread::spawn(move || {
        for message in track {
            let line = match message {
                TrackMsg::Tab {
                    browser,
                    title,
                    host,
                } => json!({"is": "tab", "browser": browser, "title": title, "host": host}),
                TrackMsg::NoTab { browser } => json!({"is": "no_tab", "browser": browser}),
                TrackMsg::Browser { browser, connected } => {
                    json!({"is": "browser", "browser": browser, "connected": connected})
                }
                _ => continue,
            };
            println!("{line}");
        }
    });
    let allow_ms: Option<i64> = std::env::var("ENDROLL_PEER_ALLOW_MS")
        .ok()
        .and_then(|v| v.parse().ok());
    for message in focus {
        let FocusMsg::Browser(choice) = message else {
            continue;
        };
        println!("{}", serde_json::to_string(&choice).unwrap_or_default());
        if let FromBrowser::Allow { host, minutes } = choice {
            let mut policy = shared.site_policy();
            policy.allowed.push(AllowedSite {
                site: host,
                until_ts: minutes
                    .map(|m| end_core::now_ms() + allow_ms.unwrap_or(i64::from(m) * 60_000)),
            });
            shared.set_site_policy(policy);
        }
    }
}
