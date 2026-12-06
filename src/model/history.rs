//! Annotation list with bounded undo.
//!
//! Rules:
//! - each added annotation is one undoable step, up to `max_history`;
//! - annotations older than the limit stay visible and are exported, but can
//!   no longer be undone;
//! - erasing is **not** undoable (it only clamps the counter);
//! - there is no redo.

use crate::geom::Point;
use crate::model::annotation::{Element, Tool};
use crate::model::eraser;

/// Default undo depth (`max_history`).
pub const DEFAULT_MAX_HISTORY: usize = 100;

/// Ordered annotations (drawing order) plus undo bookkeeping.
#[derive(Debug, Clone)]
pub struct Annotations {
    elements: Vec<Element>,
    undoable: usize,
    max_history: usize,
    next_step: u32,
}

impl Default for Annotations {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_HISTORY)
    }
}

impl Annotations {
    /// Empty list; `max_history` is clamped to at least 1.
    pub fn new(max_history: usize) -> Self {
        Self {
            elements: Vec::new(),
            undoable: 0,
            max_history: max_history.max(1),
            next_step: 1,
        }
    }

    /// Annotations in drawing order.
    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    /// `true` if there are no annotations.
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// Number of annotations.
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// Number the next step marker will get.
    pub fn next_step(&self) -> u32 {
        self.next_step
    }

    /// Whether [`Annotations::undo`] would remove something.
    pub fn can_undo(&self) -> bool {
        self.undoable > 0 && !self.elements.is_empty()
    }

    /// Adds an annotation as one undoable step. Step markers get the next
    /// number automatically.
    pub fn push(&mut self, mut element: Element) {
        if element.tool == Tool::Steps {
            element.step = self.next_step;
        }
        self.elements.push(element);
        if self.undoable < self.max_history {
            self.undoable += 1;
        }
        self.recompute_next_step();
    }

    /// Last annotation, to update it while the user is still dragging.
    pub fn last_mut(&mut self) -> Option<&mut Element> {
        self.elements.last_mut()
    }

    /// Removes the last annotation. Returns `true` if something was undone.
    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.elements.pop();
        self.undoable -= 1;
        self.recompute_next_step();
        true
    }

    /// Applies the eraser at `center` with an already scaled `radius`.
    /// Returns `true` if anything changed.
    pub fn erase_at(&mut self, center: Point, radius: f64) -> bool {
        if !eraser::apply(&mut self.elements, center, radius) {
            return false;
        }
        self.undoable = self.undoable.min(self.elements.len());
        self.recompute_next_step();
        true
    }

    /// Drops the last annotation if `pred` matches (e.g. cancelled text),
    /// also releasing its undo step.
    pub fn discard_last_if(&mut self, pred: impl FnOnce(&Element) -> bool) {
        if self.elements.last().is_some_and(pred) {
            self.elements.pop();
            self.undoable = self.undoable.saturating_sub(1);
            self.recompute_next_step();
        }
    }

    fn recompute_next_step(&mut self) {
        self.next_step = self
            .elements
            .iter()
            .filter(|e| e.tool == Tool::Steps)
            .map(|e| e.step + 1)
            .max()
            .unwrap_or(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::color::Color;

    fn line(x: i32) -> Element {
        Element::two_point(
            Tool::Line,
            Point::new(x, 0),
            Point::new(x, 50),
            Color::RED,
            1.0,
        )
    }

    #[test]
    fn undo_is_capped_by_max_history() {
        let mut a = Annotations::new(2);
        a.push(line(0));
        a.push(line(10));
        a.push(line(20));
        assert!(a.undo());
        assert!(a.undo());
        assert!(!a.undo(), "only 2 undoable steps");
        assert_eq!(a.len(), 1, "the oldest annotation stays visible");
    }

    #[test]
    fn steps_are_numbered_and_renumber_after_undo() {
        let mut a = Annotations::default();
        a.push(Element::step(Point::new(0, 0), 0, Color::RED, 1.0));
        a.push(Element::step(Point::new(50, 0), 0, Color::RED, 1.0));
        assert_eq!(a.elements()[1].step, 2);
        assert_eq!(a.next_step(), 3);
        a.undo();
        assert_eq!(a.next_step(), 2);
    }

    #[test]
    fn erasing_clamps_undo_counter() {
        let mut a = Annotations::default();
        a.push(line(0));
        a.push(line(100));
        assert!(a.erase_at(Point::new(0, 25), 12.0));
        assert!(a.erase_at(Point::new(100, 25), 12.0));
        assert!(a.is_empty());
        assert!(!a.undo());
        assert!(!a.erase_at(Point::new(0, 0), 12.0));
    }

    #[test]
    fn steps_continue_from_max_after_erase() {
        let mut a = Annotations::default();
        for x in [0, 100, 200] {
            a.push(Element::step(Point::new(x, 0), 0, Color::RED, 1.0));
        }
        a.erase_at(Point::new(100, 0), 12.0);
        assert_eq!(a.next_step(), 4);
        a.erase_at(Point::new(200, 0), 12.0);
        assert_eq!(a.next_step(), 2);
    }

    #[test]
    fn discard_last() {
        let mut a = Annotations::default();
        a.push(Element::text(Point::new(0, 0), "", Color::RED, 1.0));
        a.discard_last_if(|e| e.tool == Tool::Text && e.text.trim().is_empty());
        assert!(a.is_empty());
        assert!(!a.can_undo());
    }
}
