//! Colour picker inside the overlay palette: a saturation / value square,
//! a hue bar and a preview of the colour.
//!
//! The picker keeps its own HSV value, so dragging the hue of a grey (no
//! saturation) or of black (no value) is not lost in the RGB round trip.

use crate::geom::{Point, Rect};
use crate::model::color::Color;

/// Sizes at scale 1.0.
pub mod metrics {
    /// Height of the saturation / value square and of the hue bar.
    pub const AREA_HEIGHT: i32 = 140;
    /// Width of the hue bar.
    pub const HUE_WIDTH: i32 = 20;
    /// Height of the preview row.
    pub const PREVIEW_HEIGHT: i32 = 24;
    /// Width of the preview swatch.
    pub const PREVIEW_WIDTH: i32 = 54;
}

/// Hue (degrees, 0–360), saturation and value (0–1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    /// Hue in degrees.
    pub h: f32,
    /// Saturation.
    pub s: f32,
    /// Value (brightness).
    pub v: f32,
}

impl Hsv {
    /// The HSV value of an RGB colour (alpha ignored).
    pub fn from_color(c: Color) -> Self {
        let (r, g, b) = (
            f32::from(c.r) / 255.0,
            f32::from(c.g) / 255.0,
            f32::from(c.b) / 255.0,
        );
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        let h = if delta <= 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        let s = if max <= 0.0 { 0.0 } else { delta / max };
        Self { h, s, v: max }
    }

    /// The opaque RGB colour.
    pub fn to_color(self) -> Color {
        let h = self.h.rem_euclid(360.0) / 60.0;
        let c = self.v * self.s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = self.v - c;
        let byte = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Color::rgb(byte(r), byte(g), byte(b))
    }

    /// The fully saturated, full value colour of this hue.
    pub fn pure_hue(self) -> Color {
        Hsv {
            h: self.h,
            s: 1.0,
            v: 1.0,
        }
        .to_color()
    }
}

/// The draggable parts of the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerPart {
    /// Saturation (x) and value (y).
    Area,
    /// Hue (y).
    Hue,
}

/// A placed picker, in image space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picker {
    /// Saturation / value square.
    pub area: Rect,
    /// Hue bar, red at the top through the spectrum back to red.
    pub hue: Rect,
    /// Preview swatch; the hexadecimal value is written to its right.
    pub preview: Rect,
    /// Current value.
    pub hsv: Hsv,
}

impl Picker {
    /// Lays the picker out at `(x, y)`, `width` wide, showing `color`.
    pub fn place(x: i32, y: i32, width: i32, gap: i32, scale: f32, color: Color) -> Self {
        let s = |v: i32| (v as f32 * scale).round() as i32;
        let hue_w = s(metrics::HUE_WIDTH);
        let height = s(metrics::AREA_HEIGHT);
        Self {
            area: Rect::new(x, y, width - hue_w - gap, height),
            hue: Rect::new(x + width - hue_w, y, hue_w, height),
            preview: Rect::new(
                x,
                y + height + gap,
                s(metrics::PREVIEW_WIDTH),
                s(metrics::PREVIEW_HEIGHT),
            ),
            hsv: Hsv::from_color(color),
        }
    }

    /// Height of a picker laid out at `scale`, gap included above the
    /// preview row.
    pub fn height(gap: i32, scale: f32) -> i32 {
        let s = |v: i32| (v as f32 * scale).round() as i32;
        s(metrics::AREA_HEIGHT) + gap + s(metrics::PREVIEW_HEIGHT)
    }

    /// Part under `p`.
    pub fn part_at(&self, p: Point) -> Option<PickerPart> {
        if self.area.contains(p) {
            Some(PickerPart::Area)
        } else if self.hue.contains(p) {
            Some(PickerPart::Hue)
        } else {
            None
        }
    }

    /// Moves `part` to `p` (clamped to the part, so a drag may leave it)
    /// and returns the new colour.
    pub fn drag(&mut self, part: PickerPart, p: Point) -> Color {
        let fraction = |v: i32, start: i32, len: i32| {
            ((v - start) as f32 / (len - 1).max(1) as f32).clamp(0.0, 1.0)
        };
        match part {
            PickerPart::Area => {
                self.hsv.s = fraction(p.x, self.area.x, self.area.width);
                self.hsv.v = 1.0 - fraction(p.y, self.area.y, self.area.height);
            }
            PickerPart::Hue => {
                self.hsv.h = 360.0 * fraction(p.y, self.hue.y, self.hue.height);
            }
        }
        self.hsv.to_color()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips_every_primary_and_grey() {
        for c in [
            Color::RED,
            Color::rgb(0, 255, 0),
            Color::rgb(0, 0, 255),
            Color::rgb(255, 214, 0),
            Color::rgb(0x29, 0x62, 0xFF),
            Color::rgb(170, 0, 255),
            Color::rgb(97, 97, 97),
            Color::BLACK,
            Color::WHITE,
        ] {
            assert_eq!(Hsv::from_color(c).to_color(), c);
        }
        assert_eq!(Hsv::from_color(Color::rgb(0, 0, 255)).h, 240.0);
    }

    fn picker() -> Picker {
        Picker::place(100, 200, 204, 6, 1.0, Color::RED)
    }

    #[test]
    fn layout_puts_the_hue_bar_right_of_the_square() {
        let p = picker();
        assert_eq!(p.area, Rect::new(100, 200, 178, 140));
        assert_eq!(p.hue, Rect::new(284, 200, 20, 140));
        assert_eq!(p.preview, Rect::new(100, 346, 54, 24));
        assert_eq!(Picker::height(6, 1.0), 170);
    }

    #[test]
    fn dragging_the_square_sets_saturation_and_value() {
        let mut p = picker();
        assert_eq!(p.part_at(Point::new(150, 250)), Some(PickerPart::Area));
        // Top-right corner: the pure hue; bottom: black; left: white.
        assert_eq!(p.drag(PickerPart::Area, Point::new(277, 200)), Color::RED);
        assert_eq!(p.drag(PickerPart::Area, Point::new(150, 339)), Color::BLACK);
        assert_eq!(p.drag(PickerPart::Area, Point::new(100, 200)), Color::WHITE);
        // Outside the square the drag is clamped.
        assert_eq!(p.drag(PickerPart::Area, Point::new(900, -50)), Color::RED);
    }

    #[test]
    fn hue_survives_a_grey_and_the_bar_runs_the_spectrum() {
        let mut p = picker();
        p.drag(PickerPart::Area, Point::new(100, 200)); // white
        assert_eq!(p.part_at(Point::new(290, 260)), Some(PickerPart::Hue));
        assert_eq!(p.drag(PickerPart::Hue, Point::new(290, 339)), Color::WHITE);
        let c = p.drag(PickerPart::Area, Point::new(277, 200));
        assert_eq!(c, Color::RED, "hue 360 is red again");
        let c = p.drag(PickerPart::Hue, Point::new(290, 200 + 139 / 3));
        assert!(
            c.g == 255 && c.r < 10 && c.b == 0,
            "a third of the bar is green, got {c:?}"
        );
        assert_eq!(p.part_at(Point::new(281, 260)), None, "gap");
    }
}
