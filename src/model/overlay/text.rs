//! Single-line text editor of the text tool.
//!
//! Enter commits, Esc cancels, the committed text is trimmed and empty text
//! is discarded.

use crate::geom::{Point, Rect};
use crate::model::color::Color;

/// Editor box size at scale 1.0 (200×28).
pub const BOX_WIDTH: i32 = 200;
/// Editor box height at scale 1.0.
pub const BOX_HEIGHT: i32 = 28;

/// An open text editor.
#[derive(Debug, Clone, PartialEq)]
pub struct TextEdit {
    /// Top-left of the box, and of the committed text (image space).
    pub at: Point,
    /// Scale of the monitor it was opened on.
    pub scale: f32,
    /// Text colour (the drawing colour when it was opened).
    pub color: Color,
    /// Current content.
    pub text: String,
    /// Caret position, a byte index on a char boundary.
    pub caret: usize,
}

/// Editing keys the editor understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKey {
    /// Delete the char before the caret.
    Backspace,
    /// Delete the char after the caret.
    Delete,
    /// Caret one char left.
    Left,
    /// Caret one char right.
    Right,
    /// Caret to the start.
    Home,
    /// Caret to the end.
    End,
}

impl EditKey {
    /// Maps a canonical key name (see `model::shortcuts`).
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "Backspace" => Self::Backspace,
            "Delete" => Self::Delete,
            "Left" => Self::Left,
            "Right" => Self::Right,
            "Home" => Self::Home,
            "End" => Self::End,
            _ => return None,
        })
    }
}

impl TextEdit {
    /// Empty editor at `at`.
    pub fn new(at: Point, scale: f32, color: Color) -> Self {
        Self {
            at,
            scale,
            color,
            text: String::new(),
            caret: 0,
        }
    }

    /// Box rectangle in image space. It grows with long text.
    pub fn rect(&self, text_width: i32) -> Rect {
        let s = |v: i32| (v as f32 * self.scale).round() as i32;
        Rect::new(
            self.at.x,
            self.at.y,
            s(BOX_WIDTH).max(text_width + s(8)),
            s(BOX_HEIGHT),
        )
    }

    /// Inserts typed text at the caret. Control characters (including
    /// newlines) are dropped: the editor is single-line.
    pub fn insert(&mut self, s: &str) {
        let clean: String = s.chars().filter(|c| !c.is_control()).collect();
        self.text.insert_str(self.caret, &clean);
        self.caret += clean.len();
    }

    /// Applies an editing key.
    pub fn edit(&mut self, key: EditKey) {
        match key {
            EditKey::Backspace => {
                if let Some(prev) = self.prev_boundary() {
                    self.text.replace_range(prev..self.caret, "");
                    self.caret = prev;
                }
            }
            EditKey::Delete => {
                if let Some(next) = self.next_boundary() {
                    self.text.replace_range(self.caret..next, "");
                }
            }
            EditKey::Left => self.caret = self.prev_boundary().unwrap_or(self.caret),
            EditKey::Right => self.caret = self.next_boundary().unwrap_or(self.caret),
            EditKey::Home => self.caret = 0,
            EditKey::End => self.caret = self.text.len(),
        }
    }

    /// Text to commit: trimmed, `None` when empty.
    pub fn committed_text(&self) -> Option<&str> {
        Some(self.text.trim()).filter(|t| !t.is_empty())
    }

    fn prev_boundary(&self) -> Option<usize> {
        self.text[..self.caret]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
    }

    fn next_boundary(&self) -> Option<usize> {
        self.text[self.caret..]
            .chars()
            .next()
            .map(|c| self.caret + c.len_utf8())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> TextEdit {
        TextEdit::new(Point::new(10, 20), 1.0, Color::RED)
    }

    #[test]
    fn typing_and_caret_moves() {
        let mut e = editor();
        e.insert("hola");
        e.edit(EditKey::Left);
        e.insert("X");
        assert_eq!(e.text, "holXa");
        e.edit(EditKey::Home);
        e.edit(EditKey::Delete);
        assert_eq!(e.text, "olXa");
        e.edit(EditKey::End);
        e.edit(EditKey::Backspace);
        assert_eq!(e.text, "olX");
        assert_eq!(e.caret, 3);
    }

    #[test]
    fn multibyte_chars_are_handled_whole() {
        let mut e = editor();
        e.insert("año€");
        e.edit(EditKey::Backspace);
        e.edit(EditKey::Left);
        e.edit(EditKey::Backspace);
        assert_eq!(e.text, "ao");
        e.edit(EditKey::Right);
        e.edit(EditKey::Right);
        assert_eq!(e.caret, 2);
    }

    #[test]
    fn control_chars_are_dropped() {
        let mut e = editor();
        e.insert("a\nb\tc\u{8}");
        assert_eq!(e.text, "abc");
    }

    #[test]
    fn commit_trims_and_discards_empty() {
        let mut e = editor();
        e.insert("   ");
        assert_eq!(e.committed_text(), None);
        e.insert(" hi ");
        assert_eq!(e.committed_text(), Some("hi"));
    }

    #[test]
    fn box_scales_and_grows() {
        let e = TextEdit::new(Point::new(0, 0), 2.0, Color::RED);
        assert_eq!(e.rect(0), Rect::new(0, 0, 400, 56));
        assert_eq!(e.rect(500).width, 516);
    }

    #[test]
    fn edit_keys_from_names() {
        assert_eq!(EditKey::from_key("Backspace"), Some(EditKey::Backspace));
        assert_eq!(EditKey::from_key("Z"), None);
    }
}
