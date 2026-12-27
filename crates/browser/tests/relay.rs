//! The helper's two directions against the recorder's pipe side.

use std::io::{PipeReader, PipeWriter, pipe};
use std::sync::Arc;
use std::sync::mpsc::{channel, sync_channel};
use std::time::Duration;

use end_browser::relay;
use end_core::Settings;
use end_core::browser::{FromBrowser, SitePolicy, ToBrowser};
use end_core::focus::ListMode;
use end_recorder::shared::{Shared, TrackMsg};

fn next(messages: &mut PipeReader) -> ToBrowser {
    serde_json::from_slice(&relay::read_message(messages).unwrap()).unwrap()
}

fn say(input: &mut PipeWriter, message: &FromBrowser) {
    relay::write_message(input, &serde_json::to_vec(message).unwrap()).unwrap();
}

#[test]
fn browser_helper_says_when_the_recorder_is_missing_then_passes_both_ways() {
    // SAFETY: the only test of this program, before any thread is started.
    unsafe {
        std::env::set_var(
            end_core::paths::HOME_ENV,
            format!("C:/endroll-test-{}", std::process::id()),
        )
    };
    let name = end_core::paths::browser_pipe_name();
    let (input, mut browser_out) = pipe().unwrap();
    let (mut browser_in, output) = pipe().unwrap();
    let (done, ended) = sync_channel(1);
    let helper_pipe = name.clone();
    std::thread::spawn(move || {
        relay::run(&helper_pipe, "brave.exe", input, output);
        let _ = done.send(());
    });
    assert_eq!(next(&mut browser_in), ToBrowser::RecorderGone);

    let (tx, _capture) = channel();
    let (track_tx, track) = channel();
    let shared = Arc::new(Shared::new(Settings::default(), tx, track_tx));
    let policy = SitePolicy {
        mode: Some(ListMode::Block),
        sites: vec!["a.test".into()],
        ..SitePolicy::default()
    };
    shared.set_site_policy(policy.clone());
    std::thread::spawn({
        let shared = shared.clone();
        move || end_recorder::browser::run(shared)
    });
    assert_eq!(next(&mut browser_in), ToBrowser::Policy { policy });
    let wait = Duration::from_secs(5);
    assert!(matches!(
        track.recv_timeout(wait),
        Ok(TrackMsg::Browser { browser, connected: true }) if browser == "brave.exe"
    ));
    say(
        &mut browser_out,
        &FromBrowser::Tab {
            title: "A".into(),
            host: "a.test".into(),
        },
    );
    assert!(matches!(
        track.recv_timeout(wait),
        Ok(TrackMsg::Tab { host, .. }) if host == "a.test"
    ));

    // The browser closes the input: the helper ends.
    drop(browser_out);
    ended.recv_timeout(wait).unwrap();
}
