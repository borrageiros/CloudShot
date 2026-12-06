//! Selection geometry: initial drag, 8 resize handles and moving.
//!
//! Everything is in image space;
//! `bounds` is the screenshot rectangle (normally `0, 0, width, height`).

use crate::geom::{Point, Rect};

/// Minimum selection side, in image px.
pub const MIN_SIZE: i32 = 10;
/// Resize handle side at scale 1.0.
pub const HANDLE_SIZE: i32 = 8;

/// The 8 resize handles, clockwise from the top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Handle {
    /// Top-left corner.
    TopLeft,
    /// Middle of the top edge.
    Top,
    /// Top-right corner.
    TopRight,
    /// Middle of the right edge.
    Right,
    /// Bottom-right corner.
    BottomRight,
    /// Middle of the bottom edge.
    Bottom,
    /// Bottom-left corner.
    BottomLeft,
    /// Middle of the left edge.
    Left,
}

impl Handle {
    /// All handles, clockwise from the top-left corner.
    pub const ALL: [Handle; 8] = [
        Handle::TopLeft,
        Handle::Top,
        Handle::TopRight,
        Handle::Right,
        Handle::BottomRight,
        Handle::Bottom,
        Handle::BottomLeft,
        Handle::Left,
    ];

    /// Cursor shown while hovering or dragging this handle.
    pub const fn cursor(self) -> ResizeCursor {
        match self {
            Handle::TopLeft | Handle::BottomRight => ResizeCursor::NwSe,
            Handle::Top | Handle::Bottom => ResizeCursor::NS,
            Handle::TopRight | Handle::BottomLeft => ResizeCursor::NeSw,
            Handle::Right | Handle::Left => ResizeCursor::WE,
        }
    }

    const fn moves_left(self) -> bool {
        matches!(self, Handle::TopLeft | Handle::BottomLeft | Handle::Left)
    }

    const fn moves_top(self) -> bool {
        matches!(self, Handle::TopLeft | Handle::Top | Handle::TopRight)
    }
}

/// Resize cursor shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResizeCursor {
    /// Diagonal ↖↘.
    NwSe,
    /// Vertical ↕.
    NS,
    /// Diagonal ↗↙.
    NeSw,
    /// Horizontal ↔.
    WE,
}

/// Selection produced by the initial drag: normalised and at least
/// [`MIN_SIZE`] on each side (a plain click yields a 10×10 selection).
pub fn from_drag(start: Point, end: Point) -> Rect {
    let r = Rect::from_points(start, end);
    Rect::new(r.x, r.y, r.width.max(MIN_SIZE), r.height.max(MIN_SIZE))
}

/// Rectangles of the 8 handles, or none if the selection is too small.
/// Handles are kept inside `bounds` (half a handle of margin).
pub fn handles(selection: Rect, bounds: Rect, handle_size: i32) -> Vec<(Handle, Rect)> {
    if selection.is_empty() {
        return Vec::new();
    }
    let half = handle_size / 2;
    let mut adj = selection;
    adj.x = adj.x.min(bounds.right() - half).max(bounds.x + half);
    adj.y = adj.y.min(bounds.bottom() - half).max(bounds.y + half);
    adj.width = adj.width.min(bounds.right() - adj.x - half);
    adj.height = adj.height.min(bounds.bottom() - adj.y - half);
    if adj.width < MIN_SIZE || adj.height < MIN_SIZE {
        return Vec::new();
    }

    let cx = adj.left() + adj.width / 2;
    let cy = adj.top() + adj.height / 2;
    let at = |x: i32, y: i32| Rect::new(x - half, y - half, handle_size, handle_size);
    vec![
        (Handle::TopLeft, at(adj.left(), adj.top())),
        (Handle::Top, at(cx, adj.top())),
        (Handle::TopRight, at(adj.right(), adj.top())),
        (Handle::Right, at(adj.right(), cy)),
        (Handle::BottomRight, at(adj.right(), adj.bottom())),
        (Handle::Bottom, at(cx, adj.bottom())),
        (Handle::BottomLeft, at(adj.left(), adj.bottom())),
        (Handle::Left, at(adj.left(), cy)),
    ]
}

/// Handle under `p`, if any.
pub fn handle_at(handles: &[(Handle, Rect)], p: Point) -> Option<Handle> {
    handles.iter().find(|(_, r)| r.contains(p)).map(|(h, _)| *h)
}

/// Resizes by dragging `handle` by (`dx`, `dy`) since the last pointer
/// position. The opposite edge stays fixed, sides never go below
/// [`MIN_SIZE`] and the result is clamped to `bounds`.
pub fn resize(selection: Rect, handle: Handle, dx: i32, dy: i32, bounds: Rect) -> Rect {
    let mut r = selection;
    if handle.moves_left() {
        r.x += dx;
        r.width -= dx;
    } else if matches!(
        handle,
        Handle::TopRight | Handle::Right | Handle::BottomRight
    ) {
        r.width += dx;
    }
    if handle.moves_top() {
        r.y += dy;
        r.height -= dy;
    } else if matches!(
        handle,
        Handle::BottomLeft | Handle::Bottom | Handle::BottomRight
    ) {
        r.height += dy;
    }

    if r.width < MIN_SIZE {
        if handle.moves_left() {
            r.x = selection.right() - MIN_SIZE;
        }
        r.width = MIN_SIZE;
    }
    if r.height < MIN_SIZE {
        if handle.moves_top() {
            r.y = selection.bottom() - MIN_SIZE;
        }
        r.height = MIN_SIZE;
    }

    r.x = r.x.min(bounds.right() - MIN_SIZE).max(bounds.x);
    r.y = r.y.min(bounds.bottom() - MIN_SIZE).max(bounds.y);
    r.width = r.width.min(bounds.right() - r.x);
    r.height = r.height.min(bounds.bottom() - r.y);
    r
}

/// Moves the selection so its top-left corner is at `top_left`, keeping its
/// size and staying inside `bounds`.
pub fn move_to(selection: Rect, top_left: Point, bounds: Rect) -> Rect {
    let x = top_left
        .x
        .min(bounds.right() - selection.width)
        .max(bounds.x);
    let y = top_left
        .y
        .min(bounds.bottom() - selection.height)
        .max(bounds.y);
    Rect::new(x, y, selection.width, selection.height)
}

/// Selection clipped to the image (what actually gets exported).
pub fn clamp_to(selection: Rect, bounds: Rect) -> Rect {
    selection.intersect(&bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Rect = Rect::new(0, 0, 1920, 1080);

    #[test]
    fn click_creates_min_selection() {
        assert_eq!(
            from_drag(Point::new(5, 5), Point::new(5, 5)),
            Rect::new(5, 5, 10, 10)
        );
        assert_eq!(
            from_drag(Point::new(100, 80), Point::new(20, 10)),
            Rect::new(20, 10, 80, 70)
        );
    }

    #[test]
    fn eight_handles_in_original_order() {
        let h = handles(Rect::new(100, 100, 200, 100), B, HANDLE_SIZE);
        assert_eq!(h.len(), 8);
        assert_eq!(h[0], (Handle::TopLeft, Rect::new(96, 96, 8, 8)));
        assert_eq!(h[3], (Handle::Right, Rect::new(296, 146, 8, 8)));
        assert_eq!(
            handle_at(&h, Point::new(299, 199)),
            Some(Handle::BottomRight)
        );
        assert_eq!(handle_at(&h, Point::new(150, 150)), None);
    }

    #[test]
    fn handles_hidden_for_tiny_selection() {
        assert!(handles(Rect::new(0, 0, 9, 50), B, HANDLE_SIZE).is_empty());
        assert!(handles(Rect::default(), B, HANDLE_SIZE).is_empty());
    }

    #[test]
    fn handles_stay_inside_bounds() {
        let h = handles(Rect::new(0, 0, 1920, 1080), B, HANDLE_SIZE);
        assert_eq!(h[0].1, Rect::new(0, 0, 8, 8));
        assert!(h.iter().all(|(_, r)| r.intersect(&B) == *r));
    }

    #[test]
    fn resize_from_each_side() {
        let s = Rect::new(100, 100, 200, 100);
        assert_eq!(
            resize(s, Handle::Right, 50, 0, B),
            Rect::new(100, 100, 250, 100)
        );
        assert_eq!(
            resize(s, Handle::TopLeft, -10, -20, B),
            Rect::new(90, 80, 210, 120)
        );
        assert_eq!(
            resize(s, Handle::Bottom, 30, 15, B),
            Rect::new(100, 100, 200, 115)
        );
    }

    #[test]
    fn resize_never_flips_and_pins_opposite_edge() {
        let s = Rect::new(100, 100, 200, 100);
        assert_eq!(
            resize(s, Handle::Left, 500, 0, B),
            Rect::new(290, 100, 10, 100)
        );
        assert_eq!(
            resize(s, Handle::Top, 0, 500, B),
            Rect::new(100, 190, 200, 10)
        );
        assert_eq!(
            resize(s, Handle::Right, -500, 0, B),
            Rect::new(100, 100, 10, 100)
        );
    }

    #[test]
    fn resize_is_clamped_to_bounds() {
        let s = Rect::new(1800, 1000, 100, 50);
        assert_eq!(
            resize(s, Handle::BottomRight, 500, 500, B),
            Rect::new(1800, 1000, 120, 80)
        );
        assert_eq!(
            resize(Rect::new(10, 10, 50, 50), Handle::TopLeft, -100, -100, B).x,
            0
        );
    }

    #[test]
    fn move_keeps_size_and_stays_inside() {
        let s = Rect::new(100, 100, 200, 100);
        assert_eq!(
            move_to(s, Point::new(-50, 2000), B),
            Rect::new(0, 980, 200, 100)
        );
        assert_eq!(
            move_to(s, Point::new(300, 300), B),
            Rect::new(300, 300, 200, 100)
        );
    }

    #[test]
    fn handle_cursors() {
        assert_eq!(Handle::TopLeft.cursor(), ResizeCursor::NwSe);
        assert_eq!(Handle::BottomLeft.cursor(), ResizeCursor::NeSw);
        assert_eq!(Handle::Left.cursor(), ResizeCursor::WE);
    }
}
