//! Prints what the presence questions answer, once a second:
//! `cargo run -p end-recorder --example presence_trial -- 60`. Reads only.

use std::time::Duration;

use end_recorder::presence;

fn main() {
    let seconds: u64 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(30);
    for _ in 0..seconds {
        let p = presence::read();
        let now = end_core::now_ms();
        println!(
            "{} display={} microphone={} busy={} idle_s={}",
            now / 1000,
            u8::from(p.display_kept_on),
            u8::from(p.microphone),
            u8::from(presence::is_busy()),
            (now - presence::last_input_ts()) / 1000
        );
        std::thread::sleep(Duration::from_secs(1));
    }
}
