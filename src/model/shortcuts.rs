//! Keyboard shortcuts: toolkit-independent representation, defaults per
//! platform and conflict detection. The .NET `Keys` format of an imported
//! `settings.xml` is read by `dotnet_keys.rs`.
//!
//! Keys are stored by canonical name (`"P"`, `"1"`, `"Escape"`,
//! `"PrintScreen"`, `"F5"`, `"Comma"`…). The UI layer maps its physical key
//! codes to these names.

use std::fmt;
use std::str::FromStr;

use crate::model::annotation::Tool;

/// Which modifier a platform uses for its standard shortcuts (copy, save,
/// undo…) and how modifiers are named on screen. The binary picks it per OS
/// (`platform::KEY_STYLE`); the core stays OS-independent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyStyle {
    /// Windows and Linux: Ctrl.
    #[default]
    Ctrl,
    /// macOS: Command (stored as `Meta`), shown as `Cmd` / `Option`.
    Command,
}

/// A key plus modifiers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shortcut {
    /// Control key.
    pub ctrl: bool,
    /// Shift key.
    pub shift: bool,
    /// Alt / Option key.
    pub alt: bool,
    /// Windows / Super / Command key.
    pub meta: bool,
    /// Canonical key name (see [`canonical_key`]).
    pub key: String,
}

impl Shortcut {
    /// Key without modifiers, or `None` if the name is unknown.
    pub fn new(key: &str) -> Option<Self> {
        Some(Self {
            ctrl: false,
            shift: false,
            alt: false,
            meta: false,
            key: canonical_key(key)?,
        })
    }

    /// Infallible constructor for key names hard-coded in this crate.
    #[expect(
        clippy::expect_used,
        reason = "only called with literal key names that are covered by tests"
    )]
    pub(crate) fn known(key: &str) -> Self {
        Self::new(key).expect("hard-coded key name must be canonical")
    }

    /// Like [`Shortcut::known`] with Ctrl held.
    pub(crate) fn known_ctrl(key: &str) -> Self {
        Self {
            ctrl: true,
            ..Self::known(key)
        }
    }

    /// Like [`Shortcut::known`] with the standard modifier of `style` held
    /// (Ctrl, or Command on macOS).
    fn known_primary(key: &str, style: KeyStyle) -> Self {
        match style {
            KeyStyle::Ctrl => Self::known_ctrl(key),
            KeyStyle::Command => Self {
                meta: true,
                ..Self::known(key)
            },
        }
    }

    /// Text shown to the user. [`KeyStyle::Ctrl`] gives the stored form
    /// (`Ctrl+Shift+Alt+Meta+Key`); [`KeyStyle::Command`] names the macOS
    /// keys (`Option`, `Cmd`).
    pub fn label(&self, style: KeyStyle) -> String {
        match style {
            KeyStyle::Ctrl => self.to_string(),
            KeyStyle::Command => {
                let mut out = String::new();
                for (held, name) in [
                    (self.ctrl, "Ctrl+"),
                    (self.shift, "Shift+"),
                    (self.alt, "Option+"),
                    (self.meta, "Cmd+"),
                ] {
                    if held {
                        out.push_str(name);
                    }
                }
                out.push_str(&self.key);
                out
            }
        }
    }

    /// Whether any modifier is held.
    pub fn has_modifiers(&self) -> bool {
        self.ctrl || self.shift || self.alt || self.meta
    }
}

impl fmt::Display for Shortcut {
    /// `Ctrl+Shift+Alt+Meta+Key`: a fixed order, so equal shortcuts are
    /// written the same way in the settings file.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.meta {
            f.write_str("Meta+")?;
        }
        f.write_str(&self.key)
    }
}

/// Error returned when a string is not a valid shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseShortcutError(pub String);

impl fmt::Display for ParseShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid shortcut {:?}", self.0)
    }
}

impl std::error::Error for ParseShortcutError {}

impl FromStr for Shortcut {
    type Err = ParseShortcutError;

    /// Parses `"Ctrl+Shift+P"`, case-insensitive. Accepts `Control`, `Cmd`,
    /// `Super`, `Win` and `Option` as synonyms. The plus key is written
    /// `Equal` (or `Plus`), never `Ctrl++`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseShortcutError(s.to_string());
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        let (key, mods) = parts.split_last().ok_or_else(err)?;
        let mut sc = Shortcut::new(key).ok_or_else(err)?;
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => sc.ctrl = true,
                "shift" => sc.shift = true,
                "alt" | "option" => sc.alt = true,
                "meta" | "super" | "win" | "cmd" | "command" => sc.meta = true,
                _ => return Err(err()),
            }
        }
        Ok(sc)
    }
}

/// Normalises a key name. `None` if it is not recognised.
pub fn canonical_key(name: &str) -> Option<String> {
    let n = name.trim();
    if n.is_empty() {
        return None;
    }
    let lower = n.to_ascii_lowercase();

    if n.len() == 1 {
        let c = n.chars().next()?;
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
        return PUNCTUATION
            .iter()
            .find(|(ch, _)| *ch == c)
            .map(|(_, name)| (*name).to_string());
    }

    if let Some(num) = lower.strip_prefix('f')
        && let Ok(v) = num.parse::<u8>()
        && (1..=24).contains(&v)
    {
        return Some(format!("F{v}"));
    }
    if let Some(num) = lower.strip_prefix("numpad")
        && let Ok(v) = num.parse::<u8>()
        && v <= 9
    {
        return Some(format!("Numpad{v}"));
    }

    let alias = match lower.as_str() {
        "esc" | "escape" => "Escape",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "space" | "spacebar" => "Space",
        "backspace" | "back" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" | "prior" => "PageUp",
        "pagedown" | "pgdn" | "next" => "PageDown",
        "up" | "arrowup" => "Up",
        "down" | "arrowdown" => "Down",
        "left" | "arrowleft" => "Left",
        "right" | "arrowright" => "Right",
        "printscreen" | "print" | "prtsc" | "prtscr" | "snapshot" => "PrintScreen",
        "pause" => "Pause",
        "minus" => "Minus",
        "equal" | "plus" => "Equal",
        "comma" => "Comma",
        "period" | "dot" => "Period",
        "slash" => "Slash",
        "backslash" => "Backslash",
        "semicolon" => "Semicolon",
        "quote" | "apostrophe" => "Quote",
        "bracketleft" => "BracketLeft",
        "bracketright" => "BracketRight",
        "backquote" | "grave" => "Backquote",
        _ => return None,
    };
    Some(alias.to_string())
}

const PUNCTUATION: &[(char, &str)] = &[
    ('-', "Minus"),
    ('=', "Equal"),
    (',', "Comma"),
    ('.', "Period"),
    ('/', "Slash"),
    ('\\', "Backslash"),
    (';', "Semicolon"),
    ('\'', "Quote"),
    ('[', "BracketLeft"),
    (']', "BracketRight"),
    ('`', "Backquote"),
];

/// Actions with a configurable shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// **Global** hotkey that starts a capture.
    Capture,
    /// Undo the last annotation.
    Undo,
    /// Save the selection to a file.
    Save,
    /// Copy the selection to the clipboard.
    Copy,
    /// Close the overlay.
    Cancel,
    /// Run OCR on the selection.
    Ocr,
    /// Run OCR on the selection and translate the text.
    Translate,
    /// Upload the selection over SCP.
    Scp,
    /// Pin the selection in a floating window.
    Pin,
    /// Enter colour-picker (eyedropper) mode.
    ColorPicker,
    /// Toggle "move selection" mode.
    MoveSelection,
    /// Select a drawing tool.
    Tool(Tool),
}

impl Action {
    /// Actions available inside the overlay (all except [`Action::Capture`]).
    pub fn overlay_actions() -> impl Iterator<Item = Action> {
        [
            Action::Undo,
            Action::Save,
            Action::Copy,
            Action::Pin,
            Action::Ocr,
            Action::Translate,
            Action::Scp,
            Action::ColorPicker,
            Action::Cancel,
            Action::MoveSelection,
        ]
        .into_iter()
        .chain(Tool::ALL.into_iter().map(Action::Tool))
    }

    /// Every action: the global capture hotkey, then the overlay actions.
    pub fn all() -> impl Iterator<Item = Action> {
        std::iter::once(Action::Capture).chain(Action::overlay_actions())
    }

    /// Stable identifier used in settings files. Tools use [`Tool::name`].
    pub const fn name(self) -> &'static str {
        match self {
            Action::Capture => "Capture",
            Action::Undo => "Undo",
            Action::Save => "Save",
            Action::Copy => "Copy",
            Action::Cancel => "Cancel",
            Action::Ocr => "Ocr",
            Action::Translate => "Translate",
            Action::Scp => "Scp",
            Action::Pin => "Pin",
            Action::ColorPicker => "ColorPicker",
            Action::MoveSelection => "MoveSelection",
            Action::Tool(t) => t.name(),
        }
    }

    /// Inverse of [`Action::name`], case-insensitive.
    pub fn from_name(s: &str) -> Option<Action> {
        Action::all().find(|a| a.name().eq_ignore_ascii_case(s.trim()))
    }

    /// Default shortcut on Windows and Linux ([`KeyStyle::Ctrl`]).
    pub fn default_shortcut(self) -> Shortcut {
        self.default_shortcut_for(KeyStyle::Ctrl)
    }

    /// Default shortcut on a platform with `style`.
    pub fn default_shortcut_for(self, style: KeyStyle) -> Shortcut {
        let primary = |key| Shortcut::known_primary(key, style);
        match self {
            // Mac keyboards have no Print Screen key, and Cmd+Shift+3/4/5 are
            // taken by macOS's own screenshots.
            Action::Capture if style == KeyStyle::Command => Shortcut {
                shift: true,
                ..primary("2")
            },
            Action::Capture => Shortcut::known("PrintScreen"),
            Action::Undo => primary("Z"),
            Action::Save => primary("S"),
            Action::Copy => primary("C"),
            Action::Cancel => Shortcut::known("Escape"),
            Action::Ocr => primary("R"),
            Action::Translate => primary("T"),
            Action::Scp => primary("X"),
            Action::Pin => primary("K"),
            Action::ColorPicker => primary("V"),
            Action::MoveSelection => Shortcut::known("M"),
            Action::Tool(t) => Shortcut::known(match t {
                Tool::Pen => "P",
                Tool::Rectangle => "R",
                Tool::FilledRectangle => "F",
                Tool::Pixelate => "X",
                Tool::Arrow => "A",
                Tool::Highlighter => "H",
                Tool::Line => "L",
                Tool::Steps => "N",
                Tool::Text => "T",
                Tool::Eraser => "E",
            }),
        }
    }
}

/// Shortcut table: the global capture hotkey plus every overlay action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings {
    entries: Vec<(Action, Option<Shortcut>)>,
}

impl Default for Bindings {
    /// The Windows / Linux defaults ([`KeyStyle::Ctrl`]).
    fn default() -> Self {
        Self::defaults(KeyStyle::Ctrl)
    }
}

impl Bindings {
    /// Every action with its default shortcut for `style`.
    pub fn defaults(style: KeyStyle) -> Self {
        let entries = Action::all()
            .map(|a| (a, Some(a.default_shortcut_for(style))))
            .collect();
        Self { entries }
    }

    /// Shortcut bound to `action`, if any.
    pub fn get(&self, action: Action) -> Option<&Shortcut> {
        self.entries
            .iter()
            .find(|(a, _)| *a == action)
            .and_then(|(_, s)| s.as_ref())
    }

    /// Binds (or unbinds, with `None`) an action.
    pub fn set(&mut self, action: Action, shortcut: Option<Shortcut>) {
        if let Some(entry) = self.entries.iter_mut().find(|(a, _)| *a == action) {
            entry.1 = shortcut;
        } else {
            self.entries.push((action, shortcut));
        }
    }

    /// All bindings, including unbound actions.
    pub fn iter(&self) -> impl Iterator<Item = (Action, Option<&Shortcut>)> {
        self.entries.iter().map(|(a, s)| (*a, s.as_ref()))
    }

    /// Overlay action bound to the pressed combination. Only the configured
    /// shortcut matches: there are no hidden aliases.
    pub fn overlay_action_for(&self, pressed: &Shortcut) -> Option<Action> {
        self.entries
            .iter()
            .filter(|(a, _)| *a != Action::Capture)
            .find(|(_, s)| s.as_ref() == Some(pressed))
            .map(|(a, _)| *a)
    }

    /// Pairs of overlay actions sharing the same shortcut.
    pub fn conflicts(&self) -> Vec<(Action, Action, Shortcut)> {
        let overlay: Vec<_> = self
            .entries
            .iter()
            .filter(|(a, _)| *a != Action::Capture)
            .filter_map(|(a, s)| s.as_ref().map(|s| (*a, s)))
            .collect();
        let mut out = Vec::new();
        for (i, (a, sa)) in overlay.iter().enumerate() {
            for (b, sb) in &overlay[i + 1..] {
                if sa == sb {
                    out.push((*a, *b, (*sa).clone()));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_names_roundtrip_and_are_unique() {
        let names: Vec<&str> = Action::all().map(Action::name).collect();
        for a in Action::all() {
            assert_eq!(Action::from_name(a.name()), Some(a));
        }
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
        assert_eq!(
            Action::from_name(" colorpicker "),
            Some(Action::ColorPicker)
        );
        assert_eq!(Action::from_name("nope"), None);
    }

    #[test]
    fn parse_and_display() {
        let s: Shortcut = "ctrl+shift+p".parse().unwrap();
        assert_eq!(s.to_string(), "Ctrl+Shift+P");
        assert_eq!("Esc".parse::<Shortcut>().unwrap().key, "Escape");
        assert_eq!(
            "Cmd+,".parse::<Shortcut>().unwrap().to_string(),
            "Meta+Comma"
        );
        assert_eq!("prtsc".parse::<Shortcut>().unwrap().key, "PrintScreen");
        assert_eq!("f12".parse::<Shortcut>().unwrap().key, "F12");
        assert!("Ctrl+Nope".parse::<Shortcut>().is_err());
        assert!("Hyper+A".parse::<Shortcut>().is_err());
        assert!("F25".parse::<Shortcut>().is_err());
    }

    #[test]
    fn display_parse_roundtrip_for_defaults() {
        for (_, s) in Bindings::default().iter() {
            let s = s.unwrap();
            assert_eq!(&s.to_string().parse::<Shortcut>().unwrap(), s);
        }
    }

    #[test]
    fn defaults_match_the_specification_and_have_no_conflicts() {
        let b = Bindings::default();
        assert_eq!(b.get(Action::Ocr).unwrap().to_string(), "Ctrl+R");
        assert_eq!(b.get(Action::Translate).unwrap().to_string(), "Ctrl+T");
        assert_eq!(b.get(Action::Tool(Tool::Eraser)).unwrap().to_string(), "E");
        assert_eq!(b.get(Action::Capture).unwrap().to_string(), "PrintScreen");
        assert!(b.conflicts().is_empty());
        assert_eq!(b.iter().count(), 21);
    }

    #[test]
    fn macos_defaults_use_command_and_a_capture_key_macs_have() {
        let b = Bindings::defaults(KeyStyle::Command);
        let copy = b.get(Action::Copy).unwrap();
        assert!(copy.meta && !copy.ctrl);
        assert_eq!(copy.to_string(), "Meta+C");
        assert_eq!(copy.label(KeyStyle::Command), "Cmd+C");
        let capture = b.get(Action::Capture).unwrap();
        assert_eq!(capture.label(KeyStyle::Command), "Shift+Cmd+2");
        // Keys without modifiers and Escape are the same everywhere.
        assert_eq!(b.get(Action::Tool(Tool::Pen)).unwrap().to_string(), "P");
        assert_eq!(b.get(Action::Cancel).unwrap().to_string(), "Escape");
        assert!(b.conflicts().is_empty());
        // The Windows / Linux set is the plain default.
        assert_eq!(Bindings::defaults(KeyStyle::Ctrl), Bindings::default());
    }

    #[test]
    fn labels_name_the_keys_of_the_platform() {
        let s: Shortcut = "Ctrl+Shift+Alt+Meta+S".parse().unwrap();
        assert_eq!(s.label(KeyStyle::Ctrl), "Ctrl+Shift+Alt+Meta+S");
        assert_eq!(s.label(KeyStyle::Command), "Ctrl+Shift+Option+Cmd+S");
    }

    #[test]
    fn lookup_and_conflicts() {
        let mut b = Bindings::default();
        assert_eq!(
            b.overlay_action_for(&Shortcut::known("P")),
            Some(Action::Tool(Tool::Pen))
        );
        // The global hotkey is never resolved inside the overlay.
        assert_eq!(b.overlay_action_for(&Shortcut::known("PrintScreen")), None);

        b.set(Action::Ocr, Some(Shortcut::known_ctrl("Z")));
        let c = b.conflicts();
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].0, c[0].1), (Action::Undo, Action::Ocr));

        // No hard-coded aliases: Ctrl+R no longer triggers OCR.
        assert_eq!(b.overlay_action_for(&Shortcut::known_ctrl("R")), None);
        b.set(Action::Ocr, None);
        assert!(b.get(Action::Ocr).is_none());
    }
}
