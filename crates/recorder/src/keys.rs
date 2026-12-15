//! Keyboard classification. A virtual-key code goes in, a category comes out; the code is
//! not kept anywhere, so the recorder cannot reconstruct what was typed.

use end_core::Event;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyClass {
    /// Modifier or lock key on its own, or an unknown code.
    Ignore,
    /// Ordinary typing: letters, digits, punctuation, Space, Backspace, Delete.
    Typing,
    /// Enter, Tab, Escape, navigation, function and media keys.
    Action,
    /// A non-modifier key pressed while Ctrl, Alt or Win is held.
    Shortcut,
}

impl KeyClass {
    pub fn event(self) -> Option<Event> {
        match self {
            KeyClass::Ignore => None,
            KeyClass::Typing => Some(Event::TypingKey),
            KeyClass::Action => Some(Event::ActionKey),
            KeyClass::Shortcut => Some(Event::Shortcut),
        }
    }
}

fn is_modifier_or_lock(vk: u32) -> bool {
    matches!(
        vk,
        0x10..=0x12        // Shift, Ctrl, Alt
        | 0xA0..=0xA5      // left and right variants
        | 0x5B | 0x5C      // Win
        | 0x14 | 0x90 | 0x91 // Caps Lock, Num Lock, Scroll Lock
    )
}

fn is_typing(vk: u32) -> bool {
    matches!(
        vk,
        0x30..=0x39        // digits
        | 0x41..=0x5A      // letters
        | 0x20 | 0x08 | 0x2E // Space, Backspace, Delete
        | 0x60..=0x6F      // numeric keypad
        | 0xBA..=0xC0      // punctuation (OEM keys)
        | 0xDB..=0xDF
        | 0xE2
        | 0xE5             // IME composition (VK_PROCESSKEY)
        | 0xE7             // injected Unicode character (VK_PACKET)
    )
}

/// Classify a key-down. `ctrl`, `alt` and `win` are the modifier states at that moment.
pub fn classify(vk: u32, ctrl: bool, alt: bool, win: bool) -> KeyClass {
    if vk == 0 || vk >= 0xFF || is_modifier_or_lock(vk) {
        return KeyClass::Ignore;
    }
    // Ctrl+Alt is how AltGr arrives; with a typing key it produces a character.
    let altgr = ctrl && alt && !win;
    if win || ((ctrl || alt) && !(altgr && is_typing(vk))) {
        return KeyClass::Shortcut;
    }
    if is_typing(vk) {
        KeyClass::Typing
    } else {
        KeyClass::Action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(vk: u32) -> KeyClass {
        classify(vk, false, false, false)
    }

    #[test]
    fn modifiers_and_locks_alone_are_ignored() {
        for vk in [0x10, 0x11, 0x12, 0xA0, 0xA3, 0xA5, 0x5B, 0x5C, 0x14, 0x90] {
            assert_eq!(plain(vk), KeyClass::Ignore, "{vk:#x}");
            assert_eq!(classify(vk, true, false, false), KeyClass::Ignore);
        }
        assert_eq!(plain(0), KeyClass::Ignore);
        assert_eq!(plain(0xFF), KeyClass::Ignore);
    }

    #[test]
    fn ordinary_typing_keys_are_typing() {
        for vk in [
            0x41, 0x5A, 0x30, 0x39, 0x20, 0x08, 0x2E, 0x60, 0x6E, 0xBA, 0xC0, 0xDE,
        ] {
            assert_eq!(plain(vk), KeyClass::Typing, "{vk:#x}");
        }
        // IME and injected Unicode input are typing too.
        assert_eq!(plain(0xE5), KeyClass::Typing);
        assert_eq!(plain(0xE7), KeyClass::Typing);
    }

    #[test]
    fn action_and_navigation_keys_are_actions() {
        // Enter, Tab, Esc, arrows, PageUp/Down, Home/End, Insert, F1, F12, PrintScreen, media.
        for vk in [
            0x0D, 0x09, 0x1B, 0x25, 0x26, 0x27, 0x28, 0x21, 0x22, 0x23, 0x24, 0x2D, 0x70, 0x7B,
            0x2C, 0xB3,
        ] {
            assert_eq!(plain(vk), KeyClass::Action, "{vk:#x}");
        }
    }

    #[test]
    fn keys_with_ctrl_alt_or_win_are_shortcuts() {
        assert_eq!(classify(0x43, true, false, false), KeyClass::Shortcut); // Ctrl+C
        assert_eq!(classify(0x09, false, true, false), KeyClass::Shortcut); // Alt+Tab
        assert_eq!(classify(0x44, false, false, true), KeyClass::Shortcut); // Win+D
        assert_eq!(classify(0x73, false, true, false), KeyClass::Shortcut); // Alt+F4
        assert_eq!(classify(0x2E, true, true, false), KeyClass::Typing); // see AltGr below
    }

    #[test]
    fn altgr_characters_are_typing_but_altgr_actions_are_shortcuts() {
        assert_eq!(classify(0x51, true, true, false), KeyClass::Typing); // AltGr+Q = @
        assert_eq!(classify(0x25, true, true, false), KeyClass::Shortcut); // Ctrl+Alt+Left
        assert_eq!(classify(0x51, true, true, true), KeyClass::Shortcut);
    }

    #[test]
    fn shift_does_not_change_the_class() {
        // Shift is not passed in at all: Shift+A is typing, Shift+Tab is an action.
        assert_eq!(plain(0x41), KeyClass::Typing);
        assert_eq!(plain(0x09), KeyClass::Action);
    }

    #[test]
    fn classes_map_to_scheduler_events() {
        assert_eq!(KeyClass::Ignore.event(), None);
        assert_eq!(KeyClass::Typing.event(), Some(Event::TypingKey));
        assert_eq!(KeyClass::Action.event(), Some(Event::ActionKey));
        assert_eq!(KeyClass::Shortcut.event(), Some(Event::Shortcut));
    }
}
