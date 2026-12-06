//! Integer geometry in **image space**: physical pixels of the virtual
//! desktop, origin at the top-left corner of the captured image.
//!
//! See `docs/ARCHITECTURE.md` § Coordinate spaces.

/// A pixel position in image space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Point {
    /// Horizontal position, growing to the right.
    pub x: i32,
    /// Vertical position, growing downwards.
    pub y: i32,
}

impl Point {
    /// Creates a point.
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Euclidean distance to `other`.
    pub fn distance(self, other: Point) -> f64 {
        let dx = f64::from(self.x - other.x);
        let dy = f64::from(self.y - other.y);
        (dx * dx + dy * dy).sqrt()
    }

    /// Shortest distance from this point to the segment `a`–`b`.
    pub fn distance_to_segment(self, a: Point, b: Point) -> f64 {
        let dx = f64::from(b.x - a.x);
        let dy = f64::from(b.y - a.y);
        let len_sq = dx * dx + dy * dy;
        if len_sq < 1.0 {
            return self.distance(a);
        }
        let t = ((f64::from(self.x - a.x) * dx + f64::from(self.y - a.y) * dy) / len_sq)
            .clamp(0.0, 1.0);
        let cx = f64::from(a.x) + t * dx;
        let cy = f64::from(a.y) + t * dy;
        let ex = f64::from(self.x) - cx;
        let ey = f64::from(self.y) - cy;
        (ex * ex + ey * ey).sqrt()
    }
}

/// Axis-aligned rectangle with `System.Drawing.Rectangle` semantics:
/// `right = x + width` is exclusive for pixel coverage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width in pixels; `<= 0` means empty.
    pub width: i32,
    /// Height in pixels; `<= 0` means empty.
    pub height: i32,
}

impl Rect {
    /// Creates a rectangle from its top-left corner and size.
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Normalised rectangle spanning two arbitrary corners.
    pub fn from_points(a: Point, b: Point) -> Self {
        Self::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs(),
            (a.y - b.y).abs(),
        )
    }

    /// Left edge (inclusive).
    pub const fn left(&self) -> i32 {
        self.x
    }

    /// Top edge (inclusive).
    pub const fn top(&self) -> i32 {
        self.y
    }

    /// Right edge (exclusive).
    pub const fn right(&self) -> i32 {
        self.x + self.width
    }

    /// Bottom edge (exclusive).
    pub const fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// Centre point (rounded towards the top-left).
    pub const fn center(&self) -> Point {
        Point::new(self.x + self.width / 2, self.y + self.height / 2)
    }

    /// `true` if the rectangle covers no pixels.
    pub const fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// Like `Rectangle.Contains`: includes the left/top edges and excludes
    /// the right/bottom ones.
    pub const fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    /// Overlapping area; empty if the rectangles do not overlap.
    pub fn intersect(&self, other: &Rect) -> Rect {
        let x1 = self.x.max(other.x);
        let y1 = self.y.max(other.y);
        let x2 = self.right().min(other.right());
        let y2 = self.bottom().min(other.bottom());
        if x2 <= x1 || y2 <= y1 {
            Rect::default()
        } else {
            Rect::new(x1, y1, x2 - x1, y2 - y1)
        }
    }

    /// Smallest rectangle containing both; empty inputs are ignored.
    pub fn union(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let x1 = self.x.min(other.x);
        let y1 = self.y.min(other.y);
        let x2 = self.right().max(other.right());
        let y2 = self.bottom().max(other.bottom());
        Rect::new(x1, y1, x2 - x1, y2 - y1)
    }

    /// Grows the rectangle by `dx` on the left and right and `dy` on the top
    /// and bottom (negative values shrink it).
    pub fn inflate(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(
            self.x - dx,
            self.y - dy,
            self.width + 2 * dx,
            self.height + 2 * dy,
        )
    }

    /// The same rectangle moved by (`dx`, `dy`).
    pub const fn offset(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    /// `true` if the circle (`center`, `radius`) touches the rectangle,
    /// edges included.
    pub fn intersects_circle(&self, center: Point, radius: f64) -> bool {
        let cx = center.x.clamp(self.left(), self.right().max(self.left()));
        let cy = center.y.clamp(self.top(), self.bottom().max(self.top()));
        Point::new(cx, cy).distance(center) <= radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_rounds_towards_top_left() {
        assert_eq!(Rect::new(10, 20, 5, 4).center(), Point::new(12, 22));
    }

    #[test]
    fn rect_from_points_normalizes() {
        let r = Rect::from_points(Point::new(10, 20), Point::new(4, 2));
        assert_eq!(r, Rect::new(4, 2, 6, 18));
    }

    #[test]
    fn segment_distance() {
        let d = Point::new(5, 5).distance_to_segment(Point::new(0, 0), Point::new(10, 0));
        assert!((d - 5.0).abs() < 1e-9);
        // Beyond the segment: distance to the nearest endpoint.
        let d = Point::new(13, 4).distance_to_segment(Point::new(0, 0), Point::new(10, 0));
        assert!((d - 5.0).abs() < 1e-9);
    }

    #[test]
    fn intersect_and_union() {
        let a = Rect::new(0, 0, 10, 10);
        let b = Rect::new(5, 5, 10, 10);
        assert_eq!(a.intersect(&b), Rect::new(5, 5, 5, 5));
        assert_eq!(a.union(&b), Rect::new(0, 0, 15, 15));
        assert!(a.intersect(&Rect::new(20, 20, 1, 1)).is_empty());
    }

    #[test]
    fn offset_moves_without_resizing() {
        assert_eq!(Rect::new(1, 2, 3, 4).offset(10, -2), Rect::new(11, 0, 3, 4));
    }
}
