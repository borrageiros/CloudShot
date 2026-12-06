//! Annotation model: tools, elements and their reference metrics.
//!
//! Annotations live in **image space**: they do not move or scale when the
//! user moves or resizes the selection, and are clipped to the selection on
//! export.

use crate::geom::{Point, Rect};
use crate::model::color::Color;

/// Reference sizes at scale 1.0 (96 DPI).
/// Multiply by [`Element::scale`] before use.
pub mod metrics {
    /// Stroke width of pen, line, arrow shaft and rectangle outline.
    pub const PEN_WIDTH: f32 = 3.0;
    /// Stroke width of the highlighter.
    pub const HIGHLIGHTER_WIDTH: f32 = 20.0;
    /// Alpha applied to the highlighter colour.
    pub const HIGHLIGHTER_ALPHA: u8 = 96;
    /// Distance from the arrow tip to the base of its head.
    pub const ARROW_HEAD_LENGTH: f32 = 18.0;
    /// Full width of the arrow head base.
    pub const ARROW_HEAD_WIDTH: f32 = 16.0;
    /// Radius of a step marker circle.
    pub const STEP_RADIUS: f32 = 14.0;
    /// Step number font size: 10 pt bold = 13.33 px at 96 DPI.
    pub const STEP_FONT_PX: f32 = 10.0 * 96.0 / 72.0;
    /// Text annotation font size: 16 pt bold = 21.33 px at 96 DPI.
    pub const TEXT_FONT_PX: f32 = 16.0 * 96.0 / 72.0;
    /// Side of a pixelation block.
    pub const PIXELATE_BLOCK: f32 = 10.0;
    /// Radius of the eraser.
    pub const ERASER_RADIUS: f32 = 12.0;
    /// Minimum movement (image px, per axis) before a new pen point is added.
    pub const PEN_MIN_STEP: i32 = 2;
}

/// Drawing tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    /// Freehand stroke.
    Pen,
    /// Rectangle outline.
    Rectangle,
    /// Solid rectangle.
    FilledRectangle,
    /// Pixelates the original screenshot under a rectangle.
    Pixelate,
    /// Straight arrow from tail to tip.
    Arrow,
    /// Wide, semi-transparent straight stroke.
    Highlighter,
    /// Straight line.
    Line,
    /// Numbered circular markers (1, 2, 3…).
    Steps,
    /// Single-line text.
    Text,
    /// Removes annotations it touches; creates no element.
    Eraser,
}

impl Tool {
    /// All tools in toolbar order.
    pub const ALL: [Tool; 10] = [
        Tool::Pen,
        Tool::Eraser,
        Tool::Rectangle,
        Tool::FilledRectangle,
        Tool::Pixelate,
        Tool::Arrow,
        Tool::Highlighter,
        Tool::Line,
        Tool::Steps,
        Tool::Text,
    ];

    /// Tools drawn by dragging between two points.
    pub const fn is_two_point(self) -> bool {
        matches!(
            self,
            Tool::Rectangle
                | Tool::FilledRectangle
                | Tool::Pixelate
                | Tool::Arrow
                | Tool::Highlighter
                | Tool::Line
        )
    }

    /// Tools whose element is the rectangle spanned by its two points.
    pub const fn is_rect_shape(self) -> bool {
        matches!(
            self,
            Tool::Rectangle | Tool::FilledRectangle | Tool::Pixelate
        )
    }

    /// Whether using the tool adds an [`Element`] (the eraser does not).
    pub const fn creates_element(self) -> bool {
        !matches!(self, Tool::Eraser)
    }

    /// Stable identifier used in settings files (also the tool names of
    /// the imported `settings.xml`).
    pub const fn name(self) -> &'static str {
        match self {
            Tool::Pen => "Pen",
            Tool::Rectangle => "Rectangle",
            Tool::FilledRectangle => "FilledRectangle",
            Tool::Pixelate => "Pixelate",
            Tool::Arrow => "Arrow",
            Tool::Highlighter => "Highlighter",
            Tool::Line => "Line",
            Tool::Steps => "Steps",
            Tool::Text => "Text",
            Tool::Eraser => "Eraser",
        }
    }

    /// Inverse of [`Tool::name`], case-insensitive.
    pub fn from_name(s: &str) -> Option<Tool> {
        Tool::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(s.trim()))
    }
}

/// One annotation.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Tool that created it.
    pub tool: Tool,
    /// Pen: N points · two-point tools: `[start, end]` · steps/text: `[position]`.
    pub points: Vec<Point>,
    /// Drawing colour.
    pub color: Color,
    /// Marker number (only [`Tool::Steps`]).
    pub step: u32,
    /// Content (only [`Tool::Text`]).
    pub text: String,
    /// Scale factor of the monitor it was drawn on. Stroke widths, radii and
    /// font sizes are multiplied by it so annotations look the same size on
    /// HiDPI screens.
    pub scale: f32,
}

impl Element {
    /// Generic constructor; a non-positive `scale` is treated as 1.0.
    pub fn new(tool: Tool, points: Vec<Point>, color: Color, scale: f32) -> Self {
        Self {
            tool,
            points,
            color,
            step: 0,
            text: String::new(),
            scale: if scale > 0.0 { scale } else { 1.0 },
        }
    }

    /// Freehand stroke.
    pub fn pen(points: Vec<Point>, color: Color, scale: f32) -> Self {
        Self::new(Tool::Pen, points, color, scale)
    }

    /// Element of a two-point tool (see [`Tool::is_two_point`]).
    pub fn two_point(tool: Tool, a: Point, b: Point, color: Color, scale: f32) -> Self {
        debug_assert!(tool.is_two_point(), "{tool:?} is not a two-point tool");
        Self::new(tool, vec![a, b], color, scale)
    }

    /// Step marker centred at `at`.
    pub fn step(at: Point, number: u32, color: Color, scale: f32) -> Self {
        let mut e = Self::new(Tool::Steps, vec![at], color, scale);
        e.step = number;
        e
    }

    /// Text whose line box starts at `at` (top-left).
    pub fn text(at: Point, text: impl Into<String>, color: Color, scale: f32) -> Self {
        let mut e = Self::new(Tool::Text, vec![at], color, scale);
        e.text = text.into();
        e
    }

    /// Appends a point to a freehand stroke if it moved more than
    /// [`metrics::PEN_MIN_STEP`] on some axis. Returns whether it was added.
    pub fn push_pen_point(&mut self, p: Point) -> bool {
        let step = metrics::PEN_MIN_STEP;
        match self.points.last() {
            Some(last) if (p.x - last.x).abs() <= step && (p.y - last.y).abs() <= step => false,
            _ => {
                self.points.push(p);
                true
            }
        }
    }

    /// Updates the end point of a two-point element while dragging.
    pub fn set_end(&mut self, p: Point) {
        if self.points.len() >= 2 {
            self.points[1] = p;
        }
    }

    /// Normalised rectangle between the first two points.
    pub fn rect(&self) -> Rect {
        match self.points.as_slice() {
            [a, b, ..] => Rect::from_points(*a, *b),
            _ => Rect::default(),
        }
    }

    /// Scaled [`metrics::PEN_WIDTH`].
    pub fn pen_width(&self) -> f32 {
        metrics::PEN_WIDTH * self.scale
    }

    /// Scaled [`metrics::HIGHLIGHTER_WIDTH`].
    pub fn highlighter_width(&self) -> f32 {
        metrics::HIGHLIGHTER_WIDTH * self.scale
    }

    /// Scaled [`metrics::STEP_RADIUS`].
    pub fn step_radius(&self) -> f32 {
        metrics::STEP_RADIUS * self.scale
    }

    /// Scaled [`metrics::TEXT_FONT_PX`].
    pub fn text_font_px(&self) -> f32 {
        metrics::TEXT_FONT_PX * self.scale
    }

    /// Scaled [`metrics::STEP_FONT_PX`].
    pub fn step_font_px(&self) -> f32 {
        metrics::STEP_FONT_PX * self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pen_skips_tiny_moves() {
        let mut e = Element::pen(vec![Point::new(0, 0)], Color::RED, 1.0);
        assert!(!e.push_pen_point(Point::new(2, 2)));
        assert!(!e.push_pen_point(Point::new(-2, 1)));
        assert!(e.push_pen_point(Point::new(3, 0)));
        assert_eq!(e.points.len(), 2);
    }

    #[test]
    fn tool_names_roundtrip() {
        for t in Tool::ALL {
            assert_eq!(Tool::from_name(t.name()), Some(t));
        }
        assert_eq!(
            Tool::from_name("filledrectangle"),
            Some(Tool::FilledRectangle)
        );
        assert_eq!(Tool::from_name("nope"), None);
    }

    #[test]
    fn scale_affects_metrics() {
        let e = Element::pen(vec![], Color::RED, 1.5);
        assert!((e.pen_width() - 4.5).abs() < 1e-6);
        let e = Element::pen(vec![], Color::RED, 0.0);
        assert_eq!(e.scale, 1.0);
    }
}
