//! Whether something keeps the user there without input: the display is kept on, or the microphone
//! is in use. Asked once at the idle time and then once a minute, never while the user is away.

/// The two questions, answered by Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    pub display_kept_on: bool,
    pub microphone: bool,
}

impl Presence {
    pub fn there(self) -> bool {
        self.display_kept_on || self.microphone
    }
}

pub fn read() -> Presence {
    Presence::default()
}

/// The last input of any kind, also pointer movement, as Unix milliseconds.
pub fn last_input_ts() -> i64 {
    end_core::now_ms()
}

/// A full-screen program is in front, or the microphone is in use: break and check-in prompts
/// stay away.
pub fn is_busy() -> bool {
    false
}
