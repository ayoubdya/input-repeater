//! Button names and evdev key codes.

use crate::evdev::KEY_MAX;

pub const BTN_LEFT: u16 = 0x110;
pub const BTN_RIGHT: u16 = 0x111;
pub const BTN_MIDDLE: u16 = 0x112;
pub const BTN_SIDE: u16 = 0x113;
pub const BTN_EXTRA: u16 = 0x114;
pub const BTN_FORWARD: u16 = 0x115;
pub const BTN_BACK: u16 = 0x116;
pub const BTN_TASK: u16 = 0x117;

/// Parse a button name or numeric evdev code.
///
/// Names are case-insensitive and accept `-`/`_` separators and an optional
/// `key_` or `btn_` prefix, e.g. `mouse4`, `MOUSE-5`, `KEY_SPACE`, `arrow-left`.
/// Numeric codes may be decimal or `0x` hex. Names win over numbers, so `1` is
/// the keyboard key 1 while `0x1` is raw evdev code 1.
pub fn parse_button(input: &str) -> Result<u16, String> {
    let lower = input.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Err("button name cannot be empty".into());
    }

    let cleaned = lower.replace(['-', ' '], "_");
    let stripped = cleaned
        .strip_prefix("key_")
        .or_else(|| cleaned.strip_prefix("btn_"))
        .unwrap_or(&cleaned);
    let compact: String = stripped.chars().filter(|&c| c != '_').collect();

    if let Some(code) = named(&compact) {
        return Ok(code);
    }

    let parsed = match lower.strip_prefix("0x") {
        Some(hex) => u16::from_str_radix(hex, 16),
        None => lower.parse::<u16>(),
    };
    match parsed {
        Ok(code) if code <= KEY_MAX => Ok(code),
        _ => Err(format!(
            "unknown button {input:?}; use a name like mouse4, space, a, f1, arrow-left, or a numeric evdev code"
        )),
    }
}

fn named(name: &str) -> Option<u16> {
    if let Some(rest) = name.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u16>() {
            let code = match n {
                1..=10 => Some(58 + n),
                11..=12 => Some(76 + n),
                13..=24 => Some(170 + n),
                _ => None,
            };
            if code.is_some() {
                return code;
            }
        }
    }

    Some(match name {
        // Mouse buttons
        "left" | "mouse1" | "mouseleft" => BTN_LEFT,
        "right" | "mouse2" | "mouseright" => BTN_RIGHT,
        "middle" | "mouse3" | "mousemiddle" => BTN_MIDDLE,
        "mouse4" | "side" | "back" | "mouseback" | "x1" => BTN_SIDE,
        "mouse5" | "extra" | "forward" | "mouseforward" | "x2" => BTN_EXTRA,
        "mouse6" => BTN_FORWARD,
        "mouse7" => BTN_BACK,
        "mouse8" | "task" => BTN_TASK,

        // Letters (US QWERTY evdev codes)
        "q" => 16,
        "w" => 17,
        "e" => 18,
        "r" => 19,
        "t" => 20,
        "y" => 21,
        "u" => 22,
        "i" => 23,
        "o" => 24,
        "p" => 25,
        "a" => 30,
        "s" => 31,
        "d" => 32,
        "f" => 33,
        "g" => 34,
        "h" => 35,
        "j" => 36,
        "k" => 37,
        "l" => 38,
        "z" => 44,
        "x" => 45,
        "c" => 46,
        "v" => 47,
        "b" => 48,
        "n" => 49,
        "m" => 50,

        // Number row
        "1" => 2,
        "2" => 3,
        "3" => 4,
        "4" => 5,
        "5" => 6,
        "6" => 7,
        "7" => 8,
        "8" => 9,
        "9" => 10,
        "0" => 11,
        "minus" => 12,
        "equal" => 13,

        // Editing and modifiers
        "esc" | "escape" => 1,
        "backspace" => 14,
        "tab" => 15,
        "leftbrace" | "leftbracket" => 26,
        "rightbrace" | "rightbracket" => 27,
        "enter" | "return" => 28,
        "leftctrl" | "ctrl" | "control" => 29,
        "semicolon" => 39,
        "apostrophe" | "quote" => 40,
        "grave" | "backtick" => 41,
        "leftshift" | "shift" => 42,
        "backslash" => 43,
        "comma" => 51,
        "dot" | "period" => 52,
        "slash" => 53,
        "rightshift" => 54,
        "leftalt" | "alt" => 56,
        "space" => 57,
        "capslock" | "caps" => 58,
        "numlock" => 69,
        "scrolllock" => 70,
        "rightctrl" => 97,
        "rightalt" | "altgr" => 100,
        "leftmeta" | "meta" | "super" | "win" => 125,
        "rightmeta" => 126,

        // Navigation
        "sysrq" | "printscreen" | "prtsc" => 99,
        "home" => 102,
        "up" | "arrowup" => 103,
        "pageup" | "pgup" => 104,
        "arrowleft" | "leftarrow" => 105,
        "arrowright" | "rightarrow" => 106,
        "end" => 107,
        "down" | "arrowdown" => 108,
        "pagedown" | "pgdn" => 109,
        "insert" | "ins" => 110,
        "delete" | "del" => 111,
        "pause" => 119,

        // Keypad
        "kp0" => 82,
        "kp1" => 79,
        "kp2" => 80,
        "kp3" => 81,
        "kp4" => 75,
        "kp5" => 76,
        "kp6" => 77,
        "kp7" => 71,
        "kp8" => 72,
        "kp9" => 73,
        "kpasterisk" => 55,
        "kpminus" => 74,
        "kpplus" => 78,
        "kpdot" => 83,
        "kpenter" => 96,
        "kpslash" => 98,

        // Media / power
        "mute" => 113,
        "volumedown" => 114,
        "volumeup" => 115,
        "power" => 116,
        "nextsong" => 163,
        "playpause" => 164,
        "previoussong" => 165,

        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mouse_names_and_aliases() {
        assert_eq!(parse_button("mouse4"), Ok(BTN_SIDE));
        assert_eq!(parse_button("MOUSE-5"), Ok(BTN_EXTRA));
        assert_eq!(parse_button("BTN_SIDE"), Ok(BTN_SIDE));
        assert_eq!(parse_button("x1"), Ok(BTN_SIDE));
    }

    #[test]
    fn parses_keyboard_names_and_codes() {
        assert_eq!(parse_button("key_space"), Ok(57));
        assert_eq!(parse_button("KEY_A"), Ok(30));
        assert_eq!(parse_button("b"), Ok(48));
        assert_eq!(parse_button("1"), Ok(2));
        assert_eq!(parse_button("f12"), Ok(88));
        assert_eq!(parse_button("f13"), Ok(183));
        assert_eq!(parse_button("arrow-left"), Ok(105));
        assert_eq!(parse_button("57"), Ok(57));
        assert_eq!(parse_button("0x39"), Ok(57));
        assert_eq!(parse_button("0x1"), Ok(1));
    }

    #[test]
    fn rejects_unknown_or_out_of_range_codes() {
        assert!(parse_button("not-a-key").is_err());
        assert!(parse_button("768").is_err());
        assert!(parse_button("").is_err());
    }
}
