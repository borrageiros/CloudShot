//! Eraser hit-testing and removal.
//!
//! Rules:
//! - freehand strokes: points inside the radius are dropped and the stroke is
//!   split; pieces with ≥2 points replace the original at the same index, so
//!   drawing order is preserved;
//! - every other annotation is removed whole if the eraser touches it.

use crate::font;
use crate::geom::{Point, Rect};
use crate::model::annotation::{Element, Tool};

/// Applies the eraser. Returns `true` if anything changed.
pub fn apply(elements: &mut Vec<Element>, center: Point, radius: f64) -> bool {
    let mut changed = false;
    let mut i = elements.len();
    while i > 0 {
        i -= 1;
        if elements[i].tool == Tool::Pen {
            if let Some(pieces) = split_pen_stroke(&elements[i], center, radius) {
                let template = elements.remove(i);
                for (k, points) in pieces.into_iter().enumerate() {
                    let mut piece = template.clone();
                    piece.points = points;
                    elements.insert(i + k, piece);
                }
                changed = true;
            }
            continue;
        }
        if intersects(&elements[i], center, radius) {
            elements.remove(i);
            changed = true;
        }
    }
    changed
}

/// `None` if the stroke is untouched, otherwise the remaining pieces
/// (each with ≥2 points).
fn split_pen_stroke(element: &Element, center: Point, radius: f64) -> Option<Vec<Vec<Point>>> {
    let pts = &element.points;
    match pts.len() {
        0 => return Some(Vec::new()),
        1 => return (pts[0].distance(center) <= radius).then(Vec::new),
        _ => {}
    }

    // Padding = half the stroke + 1, like `DrawingPenSize / 2 + 1` (integer division).
    let pen_padding = f64::from((element.pen_width() / 2.0).floor()) + 1.0;
    let mut pieces: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();

    for &p in pts {
        if p.distance(center) <= radius {
            if current.len() >= 2 {
                pieces.push(std::mem::take(&mut current));
            }
            current.clear();
            continue;
        }
        let Some(&prev) = current.last() else {
            current.push(p);
            continue;
        };
        if center.distance_to_segment(prev, p) <= radius + pen_padding {
            if current.len() >= 2 {
                pieces.push(std::mem::take(&mut current));
            }
            current.clear();
        }
        current.push(p);
    }
    if current.len() >= 2 {
        pieces.push(current);
    }

    if pieces.len() == 1 && pieces[0] == *pts {
        None
    } else {
        Some(pieces)
    }
}

fn intersects(e: &Element, center: Point, radius: f64) -> bool {
    let Some(&first) = e.points.first() else {
        return false;
    };
    let second = e.points.get(1).copied().unwrap_or(first);
    match e.tool {
        Tool::Steps => first.distance(center) <= f64::from(e.step_radius()) + radius,
        Tool::Text => text_bounds(e).intersects_circle(center, radius),
        Tool::Arrow | Tool::Line => {
            center.distance_to_segment(first, second) <= radius + f64::from(e.pen_width())
        }
        Tool::Highlighter => {
            center.distance_to_segment(first, second)
                <= radius + f64::from((e.highlighter_width() / 2.0).floor())
        }
        Tool::Rectangle | Tool::FilledRectangle | Tool::Pixelate => {
            e.rect().intersects_circle(center, radius)
        }
        Tool::Pen | Tool::Eraser => false,
    }
}

/// Text bounds inflated by 4 px per side, so the eraser catches text by
/// its visible extent rather than its exact glyph box.
pub fn text_bounds(e: &Element) -> Rect {
    let Some(&at) = e.points.first() else {
        return Rect::default();
    };
    let pad = (4.0 * e.scale).round() as i32;
    if e.text.is_empty() {
        return Rect::new(at.x - pad, at.y - pad, pad * 2, pad * 2);
    }
    let (w, h) = font::measure(&e.text, e.text_font_px());
    Rect::new(
        at.x - pad,
        at.y - pad,
        w.ceil() as i32 + pad * 2,
        h.ceil() as i32 + pad * 2,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::color::Color;

    fn pen(points: &[(i32, i32)]) -> Element {
        Element::pen(
            points.iter().map(|&(x, y)| Point::new(x, y)).collect(),
            Color::RED,
            1.0,
        )
    }

    #[test]
    fn untouched_stroke_is_kept() {
        let mut v = vec![pen(&[(0, 0), (10, 0), (20, 0)])];
        assert!(!apply(&mut v, Point::new(10, 100), 12.0));
        assert_eq!(v.len(), 1);
    }

    #[test]
    fn stroke_is_split_in_the_middle() {
        let pts: Vec<(i32, i32)> = (0..=20).map(|i| (i * 10, 0)).collect();
        let mut v = vec![pen(&pts)];
        assert!(apply(&mut v, Point::new(100, 0), 12.0));
        assert_eq!(v.len(), 2);
        assert!(v[0].points.iter().all(|p| p.x < 100 - 12));
        assert!(v[1].points.iter().all(|p| p.x > 100 + 12));
    }

    #[test]
    fn split_keeps_drawing_order() {
        let pts: Vec<(i32, i32)> = (0..=20).map(|i| (i * 10, 0)).collect();
        let mut v = vec![
            pen(&[(0, 500), (10, 500)]),
            pen(&pts),
            pen(&[(0, 900), (10, 900)]),
        ];
        apply(&mut v, Point::new(100, 0), 12.0);
        assert_eq!(v.len(), 4);
        assert_eq!(v[0].points[0].y, 500);
        assert_eq!(v[3].points[0].y, 900);
    }

    #[test]
    fn long_segment_crossing_eraser_is_cut() {
        // No point inside the radius, but the segment crosses the centre.
        let mut v = vec![pen(&[(0, 0), (200, 0)])];
        assert!(apply(&mut v, Point::new(100, 5), 12.0));
        assert!(v.is_empty(), "single-point pieces are dropped");
    }

    #[test]
    fn shapes_are_removed_whole() {
        let mut v = vec![
            Element::two_point(
                Tool::Rectangle,
                Point::new(0, 0),
                Point::new(100, 100),
                Color::RED,
                1.0,
            ),
            Element::two_point(
                Tool::Arrow,
                Point::new(0, 300),
                Point::new(100, 300),
                Color::RED,
                1.0,
            ),
            Element::two_point(
                Tool::Highlighter,
                Point::new(0, 600),
                Point::new(100, 600),
                Color::RED,
                1.0,
            ),
            Element::step(Point::new(500, 500), 1, Color::RED, 1.0),
        ];
        // Inside the rectangle, far from its outline: still a hit.
        assert!(apply(&mut v, Point::new(50, 50), 12.0));
        assert_eq!(v.len(), 3);
        // Arrow: radius + stroke width.
        assert!(!apply(&mut v, Point::new(50, 316), 12.0));
        assert!(apply(&mut v, Point::new(50, 314), 12.0));
        // Highlighter: radius + half its width (10).
        assert!(apply(&mut v, Point::new(50, 621), 12.0));
        // Step: circle radius (14) + eraser radius.
        assert!(!apply(&mut v, Point::new(527, 500), 12.0));
        assert!(apply(&mut v, Point::new(526, 500), 12.0));
        assert!(v.is_empty());
    }

    #[test]
    fn text_is_hit_by_its_bounds() {
        let mut v = vec![Element::text(
            Point::new(100, 100),
            "Hola mundo",
            Color::RED,
            1.0,
        )];
        assert!(!apply(&mut v, Point::new(100, 60), 12.0));
        assert!(apply(&mut v, Point::new(150, 110), 12.0));
    }
}
