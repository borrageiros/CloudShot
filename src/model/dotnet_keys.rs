//! Shortcuts in the `settings.xml` of earlier versions, stored as .NET
//! `System.Windows.Forms.Keys` values.
//!
//! `Keys` is a `[Flags]` enum, and `XmlSerializer` writes a flags value as
//! every name whose bits it contains: Ctrl+Z (0x2005A) is written
//! `RButton Back LineFeed ShiftKey Menu FinalMode B H J P R X Z Control`.
//! The value is rebuilt by OR-ing the names back together, then split into
//! the key code (low 16 bits) and the modifiers. Short forms such as
//! `Z Control` or `Z, Control` give the same value.

use super::shortcuts::{ParseShortcutError, Shortcut, canonical_key};

const SHIFT: u32 = 0x1_0000;
const CONTROL: u32 = 0x2_0000;
const ALT: u32 = 0x4_0000;
const KEY_CODE: u32 = 0xFFFF;

/// Converts a `Keys` value as written by `XmlSerializer`. `Ok(None)` means
/// "no shortcut" (`None`).
pub fn parse_dotnet_keys(s: &str) -> Result<Option<Shortcut>, ParseShortcutError> {
    let err = || ParseShortcutError(s.to_string());
    let mut value = 0u32;
    for token in s.split([' ', ',']).filter(|t| !t.is_empty()) {
        value |= key_value(token).ok_or_else(err)?;
    }
    let code = value & KEY_CODE;
    if code == 0 {
        return if value == 0 { Ok(None) } else { Err(err()) };
    }
    let key = key_name(code)
        .and_then(dotnet_name_to_canonical)
        .ok_or_else(err)?;
    Ok(Some(Shortcut {
        ctrl: value & CONTROL != 0,
        shift: value & SHIFT != 0,
        alt: value & ALT != 0,
        meta: false,
        key,
    }))
}

fn key_value(name: &str) -> Option<u32> {
    match name {
        "Shift" => return Some(SHIFT),
        "Control" => return Some(CONTROL),
        "Alt" => return Some(ALT),
        "KeyCode" => return Some(KEY_CODE),
        "Modifiers" => return Some(0xFFFF_0000),
        _ => {}
    }
    if let Some(v) = letter_or_digit(name) {
        return Some(v);
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
        && (1..=24).contains(&n)
    {
        return Some(111 + n);
    }
    if let Some(n) = name
        .strip_prefix("NumPad")
        .and_then(|n| n.parse::<u32>().ok())
        && n <= 9
    {
        return Some(96 + n);
    }
    NAMED.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// `A`–`Z` and `D0`–`D9`.
fn letter_or_digit(name: &str) -> Option<u32> {
    let mut chars = name.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some(c @ 'A'..='Z'), None, None) => Some(u32::from(c)),
        (Some('D'), Some(d @ '0'..='9'), None) => Some(u32::from(d)),
        _ => None,
    }
}

/// The .NET name of a key code, preferring the names CloudShot knows.
fn key_name(code: u32) -> Option<String> {
    match code {
        65..=90 => char::from_u32(code).map(String::from),
        48..=57 => char::from_u32(code).map(|d| format!("D{d}")),
        96..=105 => Some(format!("NumPad{}", code - 96)),
        112..=135 => Some(format!("F{}", code - 111)),
        _ => NAMED
            .iter()
            .find(|(_, v)| *v == code)
            .map(|(n, _)| (*n).to_string()),
    }
}

/// Canonical CloudShot key name for a .NET key name.
fn dotnet_name_to_canonical(name: String) -> Option<String> {
    if let Some(d) = name.strip_prefix('D')
        && d.len() == 1
        && d.chars().all(|c| c.is_ascii_digit())
    {
        return Some(d.to_string());
    }
    if let Some(d) = name.strip_prefix("NumPad") {
        return canonical_key(&format!("Numpad{d}"));
    }
    let mapped = match name.as_str() {
        "Oemcomma" => "Comma",
        "OemPeriod" => "Period",
        "OemMinus" => "Minus",
        "Oemplus" => "Equal",
        "OemQuestion" => "Slash",
        "OemSemicolon" => "Semicolon",
        "OemQuotes" => "Quote",
        "OemOpenBrackets" => "BracketLeft",
        "OemCloseBrackets" => "BracketRight",
        "OemPipe" | "OemBackslash" => "Backslash",
        "Oemtilde" => "Backquote",
        other => return canonical_key(other),
    };
    Some(mapped.to_string())
}

/// `Keys` members other than letters, digits, F-keys and the numpad. For a
/// code with several names, the first one listed is preferred.
const NAMED: &[(&str, u32)] = &[
    ("None", 0),
    ("LButton", 1),
    ("RButton", 2),
    ("Cancel", 3),
    ("MButton", 4),
    ("XButton1", 5),
    ("XButton2", 6),
    ("Back", 8),
    ("Tab", 9),
    ("LineFeed", 10),
    ("Clear", 12),
    ("Enter", 13),
    ("Return", 13),
    ("ShiftKey", 16),
    ("ControlKey", 17),
    ("Menu", 18),
    ("Pause", 19),
    ("CapsLock", 20),
    ("Capital", 20),
    ("KanaMode", 21),
    ("HanguelMode", 21),
    ("HangulMode", 21),
    ("JunjaMode", 23),
    ("FinalMode", 24),
    ("HanjaMode", 25),
    ("KanjiMode", 25),
    ("Escape", 27),
    ("IMEConvert", 28),
    ("IMENonconvert", 29),
    ("IMEAccept", 30),
    ("IMEAceept", 30),
    ("IMEModeChange", 31),
    ("Space", 32),
    ("PageUp", 33),
    ("Prior", 33),
    ("PageDown", 34),
    ("Next", 34),
    ("End", 35),
    ("Home", 36),
    ("Left", 37),
    ("Up", 38),
    ("Right", 39),
    ("Down", 40),
    ("Select", 41),
    ("Print", 42),
    ("Execute", 43),
    ("PrintScreen", 44),
    ("Snapshot", 44),
    ("Insert", 45),
    ("Delete", 46),
    ("Help", 47),
    ("LWin", 91),
    ("RWin", 92),
    ("Apps", 93),
    ("Sleep", 95),
    ("Multiply", 106),
    ("Add", 107),
    ("Separator", 108),
    ("Subtract", 109),
    ("Decimal", 110),
    ("Divide", 111),
    ("NumLock", 144),
    ("Scroll", 145),
    ("LShiftKey", 160),
    ("RShiftKey", 161),
    ("LControlKey", 162),
    ("RControlKey", 163),
    ("LMenu", 164),
    ("RMenu", 165),
    ("BrowserBack", 166),
    ("BrowserForward", 167),
    ("BrowserRefresh", 168),
    ("BrowserStop", 169),
    ("BrowserSearch", 170),
    ("BrowserFavorites", 171),
    ("BrowserHome", 172),
    ("VolumeMute", 173),
    ("VolumeDown", 174),
    ("VolumeUp", 175),
    ("MediaNextTrack", 176),
    ("MediaPreviousTrack", 177),
    ("MediaStop", 178),
    ("MediaPlayPause", 179),
    ("LaunchMail", 180),
    ("SelectMedia", 181),
    ("LaunchApplication1", 182),
    ("LaunchApplication2", 183),
    ("OemSemicolon", 186),
    ("Oem1", 186),
    ("Oemplus", 187),
    ("Oemcomma", 188),
    ("OemMinus", 189),
    ("OemPeriod", 190),
    ("OemQuestion", 191),
    ("Oem2", 191),
    ("Oemtilde", 192),
    ("Oem3", 192),
    ("OemOpenBrackets", 219),
    ("Oem4", 219),
    ("OemPipe", 220),
    ("Oem5", 220),
    ("OemCloseBrackets", 221),
    ("Oem6", 221),
    ("OemQuotes", 222),
    ("Oem7", 222),
    ("Oem8", 223),
    ("OemBackslash", 226),
    ("Oem102", 226),
    ("ProcessKey", 229),
    ("Packet", 231),
    ("Attn", 246),
    ("Crsel", 247),
    ("Exsel", 248),
    ("EraseEof", 249),
    ("Play", 250),
    ("Zoom", 251),
    ("NoName", 252),
    ("Pa1", 253),
    ("OemClear", 254),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> String {
        parse_dotnet_keys(s).unwrap().unwrap().to_string()
    }

    #[test]
    fn xml_serializer_flag_lists_are_rebuilt() {
        // As found in a real settings.xml for Ctrl+Z, Ctrl+S, Escape, P.
        assert_eq!(
            parse("RButton Back LineFeed ShiftKey Menu FinalMode B H J P R X Z Control"),
            "Ctrl+Z"
        );
        assert_eq!(
            parse("LButton RButton Cancel ShiftKey ControlKey Menu Pause A B C P Q R S Control"),
            "Ctrl+S"
        );
        assert_eq!(
            parse(
                "LButton RButton Cancel Back Tab LineFeed ShiftKey ControlKey Menu Pause FinalMode HanjaMode KanjiMode Escape"
            ),
            "Escape"
        );
        assert_eq!(parse("ShiftKey P"), "P");
    }

    #[test]
    fn short_forms_work_too() {
        assert_eq!(parse("Z Control"), "Ctrl+Z");
        assert_eq!(parse("Z, Control"), "Ctrl+Z");
        assert_eq!(parse("D1 Shift Control"), "Ctrl+Shift+1");
        assert_eq!(parse("Oemcomma, Alt"), "Alt+Comma");
        assert_eq!(parse("Snapshot"), "PrintScreen");
        assert_eq!(parse("NumPad5"), "Numpad5");
        assert_eq!(parse("F12"), "F12");
        assert_eq!(parse("Next"), "PageDown");
        assert_eq!(parse("OemQuestion"), "Slash");
    }

    #[test]
    fn none_and_invalid_values() {
        assert_eq!(parse_dotnet_keys("None").unwrap(), None);
        assert_eq!(parse_dotnet_keys("").unwrap(), None);
        assert!(parse_dotnet_keys("Control").is_err());
        assert!(parse_dotnet_keys("Foo").is_err());
        // A mouse button is not a keyboard shortcut.
        assert!(parse_dotnet_keys("LButton").is_err());
    }
}
