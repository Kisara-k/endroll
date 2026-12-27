//! The one prompt window: small, centered, never takes the keyboard. Its content is data, so
//! texts and rules are tested without a window. It lives on the main thread.

use windows_sys::Win32::Foundation::HWND;

/// What a prompt is about; it says when it may appear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The end of a session, a missed start, a break that is over, a pause through absence.
    Session,
    /// Blocks and limits: at once, over everything.
    Block,
    /// Waits for a pause in input or a change of window, for five minutes at most, and for the end
    /// of calls and full screen.
    Break,
    Checkin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What comes back in the answer.
    pub id: i64,
    pub text: String,
    pub ticked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub id: u32,
    pub text: String,
    pub look: Look,
    /// Works only after this many milliseconds; the button counts down.
    pub after_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The first choice; one per prompt.
    Main,
    Plain,
    /// Less prominent, as text.
    Quiet,
}

/// One prompt. Every one also has a close button, which answers nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptModel {
    /// The caller's number. A prompt with the number of one that waits or shows replaces it.
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub lines: Vec<String>,
    /// With tick boxes; what is ticked comes with the answer.
    pub rows: Vec<Row>,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub prompt: u64,
    /// `None`: closed without an answer, or given up after waiting too long.
    pub button: Option<u32>,
    /// Ids of the ticked rows.
    pub ticked: Vec<i64>,
}

/// What other threads ask of the prompt window, through `Shared::prompt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Show(PromptModel),
    /// Take it back, shown or waiting.
    Close(u64),
    /// Input stopped for a moment, or another window came to the front: a waiting one may show.
    Quiet,
}

/// The queue and the window. Made and used on the main thread only.
pub struct Prompts {
    answer: Box<dyn Fn(Answer)>,
}

impl Prompts {
    /// `owner` is the recorder's hidden window, `answer` gets every answer.
    pub fn new(_owner: HWND, answer: Box<dyn Fn(Answer)>) -> Self {
        Self { answer }
    }

    pub fn handle(&mut self, ask: Ask) {
        // No window yet: nothing is answered.
        if let Ask::Show(model) = ask {
            (self.answer)(Answer {
                prompt: model.id,
                button: None,
                ticked: Vec::new(),
            });
        }
    }
}
