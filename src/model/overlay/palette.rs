//! Colour palette opened by the toolbar's Color button.
//!
//! The overlay shows the configured colours, the current colour when it is
//! not one of them, and a "+" cell that unfolds a colour picker
//! ([`super::picker`]) inside the same panel.

use super::picker::{Picker, PickerPart};
use crate::geom::{Point, Rect};
use crate::model::color::Color;

/// Default palette colours, in display order.
pub const DEFAULT_COLORS: [Color; 12] = [
    Color::rgb(0xFF, 0x00, 0x00),
    Color::rgb(0xFF, 0x80, 0x00),
    Color::rgb(0xFF, 0xD6, 0x00),
    Color::rgb(0x00, 0xC8, 0x53),
    Color::rgb(0x00, 0xB8, 0xD4),
    Color::rgb(0x29, 0x62, 0xFF),
    Color::rgb(0xAA, 0x00, 0xFF),
    Color::rgb(0xFF, 0x40, 0x81),
    Color::rgb(0xFF, 0xFF, 0xFF),
    Color::rgb(0xBD, 0xBD, 0xBD),
    Color::rgb(0x61, 0x61, 0x61),
    Color::rgb(0x00, 0x00, 0x00),
];

/// Most colours a palette may be configured with (four rows).
pub const MAX_COLORS: usize = 28;

/// Sizes at scale 1.0.
pub mod metrics {
    /// Swatch side.
    pub const SWATCH: i32 = 24;
    /// Gap between swatches.
    pub const GAP: i32 = 6;
    /// Inner padding.
    pub const PADDING: i32 = 8;
    /// Swatches per row.
    pub const COLUMNS: i32 = 7;
    /// Distance from the Color button.
    pub const OFFSET: i32 = 8;
}

/// What the pointer is over in a palette.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaletteHit {
    /// A colour swatch.
    Swatch(Color),
    /// The "+" cell that opens or closes the picker.
    Add,
    /// A draggable part of the open picker.
    Picker(PickerPart),
    /// The panel, away from anything clickable.
    Panel,
}

/// A placed palette, in image space.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    /// Container.
    pub rect: Rect,
    /// Swatches and their bounds.
    pub swatches: Vec<(Color, Rect)>,
    /// The "+" cell, after the swatches.
    pub add: Rect,
    /// The open picker, below the swatches.
    pub picker: Option<Picker>,
    /// Scale it was laid out at.
    pub scale: f32,
    anchor: Rect,
    bounds: Rect,
}

impl Palette {
    /// Lays the palette out below `anchor` (the Color button), or above it
    /// when there is no room, inside `bounds`. `current` is appended to
    /// `colors` unless it is already one of them.
    pub fn place(anchor: Rect, colors: &[Color], current: Color, bounds: Rect, scale: f32) -> Self {
        let mut colors = colors.to_vec();
        let current = current.with_alpha(255);
        if !colors.contains(&current) {
            colors.push(current);
        }
        Self::layout(anchor, colors, None, bounds, scale)
    }

    fn layout(
        anchor: Rect,
        colors: Vec<Color>,
        picker_color: Option<Color>,
        bounds: Rect,
        scale: f32,
    ) -> Self {
        let s = |v: i32| (v as f32 * scale).round() as i32;
        let (pad, gap) = (s(metrics::PADDING), s(metrics::GAP));
        let cells = colors.len() as i32 + 1;
        let rows = (cells + metrics::COLUMNS - 1) / metrics::COLUMNS;
        let cell = s(metrics::SWATCH) + gap;
        let inner_w = metrics::COLUMNS * cell - gap;
        let swatches_h = rows * cell - gap;
        let picker_h = picker_color.map_or(0, |_| gap + Picker::height(gap, scale));
        let (w, h) = (2 * pad + inner_w, 2 * pad + swatches_h + picker_h);

        let x = anchor.x + anchor.width / 2 - w / 2;
        let below = anchor.bottom() + s(metrics::OFFSET);
        let y = if below + h <= bounds.bottom() {
            below
        } else {
            anchor.top() - s(metrics::OFFSET) - h
        };
        let x = x.min(bounds.right() - w).max(bounds.x);
        let y = y.min(bounds.bottom() - h).max(bounds.y);

        let cell_rect = |i: i32| {
            let (col, row) = (i % metrics::COLUMNS, i / metrics::COLUMNS);
            Rect::new(
                x + pad + col * cell,
                y + pad + row * cell,
                s(metrics::SWATCH),
                s(metrics::SWATCH),
            )
        };
        let swatches: Vec<(Color, Rect)> = colors
            .into_iter()
            .enumerate()
            .map(|(i, c)| (c, cell_rect(i as i32)))
            .collect();
        let add = cell_rect(swatches.len() as i32);
        let picker = picker_color
            .map(|c| Picker::place(x + pad, y + pad + swatches_h + gap, inner_w, gap, scale, c));
        Self {
            rect: Rect::new(x, y, w, h),
            swatches,
            add,
            picker,
            scale,
            anchor,
            bounds,
        }
    }

    /// Opens the picker showing `current`, or closes it.
    pub fn toggle_picker(&mut self, current: Color) {
        let colors = self.swatches.iter().map(|(c, _)| *c).collect();
        let picker = self.picker.is_none().then_some(current);
        *self = Self::layout(self.anchor, colors, picker, self.bounds, self.scale);
    }

    /// What is under `p`, `None` outside the palette.
    pub fn hit(&self, p: Point) -> Option<PaletteHit> {
        if !self.rect.contains(p) {
            return None;
        }
        if let Some((c, _)) = self.swatches.iter().find(|(_, r)| r.contains(p)) {
            return Some(PaletteHit::Swatch(*c));
        }
        if self.add.contains(p) {
            return Some(PaletteHit::Add);
        }
        let part = self.picker.as_ref().and_then(|k| k.part_at(p));
        Some(part.map_or(PaletteHit::Panel, PaletteHit::Picker))
    }

    /// Whether `p` is over the palette.
    pub fn contains(&self, p: Point) -> bool {
        self.rect.contains(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0, 0, 1920, 1080);
    const ANCHOR: Rect = Rect::new(500, 100, 36, 36);

    fn default(current: Color) -> Palette {
        Palette::place(ANCHOR, &DEFAULT_COLORS, current, SCREEN, 1.0)
    }

    #[test]
    fn current_colour_is_added_once_before_the_add_cell() {
        assert_eq!(default(Color::RED).swatches.len(), 12);
        let p = default(Color::rgb(1, 2, 3));
        assert_eq!(p.swatches.len(), 13);
        assert_eq!(p.swatches[12].0, Color::rgb(1, 2, 3));
        // 14 cells: the "+" starts the second row.
        assert_eq!((p.add.x, p.add.y), (p.swatches[6].1.x, p.swatches[7].1.y));
    }

    #[test]
    fn opens_below_or_above_and_stays_inside() {
        assert_eq!(default(Color::RED).rect.y, 144);
        let p = Palette::place(Rect::new(500, 1040, 36, 36), &[], Color::RED, SCREEN, 1.0);
        assert!(p.rect.bottom() <= 1040);
        let p = Palette::place(Rect::new(0, 100, 36, 36), &[], Color::RED, SCREEN, 1.0);
        assert_eq!(p.rect.x, 0);
    }

    #[test]
    fn an_empty_palette_still_has_the_current_colour_and_the_add_cell() {
        let p = Palette::place(ANCHOR, &[], Color::RED, SCREEN, 1.0);
        assert_eq!(p.swatches.len(), 1);
        assert_eq!(p.hit(p.add.center()), Some(PaletteHit::Add));
    }

    #[test]
    fn hit_finds_swatches_the_add_cell_and_the_panel() {
        let p = default(Color::RED);
        let (c, r) = p.swatches[3];
        assert_eq!(
            p.hit(Point::new(r.x + 2, r.y + 2)),
            Some(PaletteHit::Swatch(c))
        );
        assert_eq!(p.hit(p.add.center()), Some(PaletteHit::Add));
        let corner = Point::new(p.rect.x + 1, p.rect.y + 1);
        assert_eq!(p.hit(corner), Some(PaletteHit::Panel));
        assert_eq!(p.hit(Point::new(0, 0)), None);
    }

    #[test]
    fn the_picker_unfolds_below_the_swatches_and_folds_back() {
        let mut p = default(Color::RED);
        let closed = p.rect;
        p.toggle_picker(Color::rgb(0, 0, 255));
        let k = p.picker.unwrap();
        assert_eq!(k.hsv.h, 240.0);
        assert!(k.area.y > p.add.bottom() && p.rect.contains(k.preview.center()));
        assert_eq!(
            (p.rect.x, p.rect.y, p.rect.width),
            (closed.x, closed.y, closed.width)
        );
        assert_eq!(
            p.hit(k.hue.center()),
            Some(PaletteHit::Picker(PickerPart::Hue))
        );
        p.toggle_picker(Color::RED);
        assert_eq!(p.rect, closed);
        assert!(p.picker.is_none());
    }

    #[test]
    fn an_open_picker_near_the_bottom_moves_the_palette_up() {
        let anchor = Rect::new(500, 840, 36, 36);
        let mut p = Palette::place(anchor, &DEFAULT_COLORS, Color::RED, SCREEN, 1.0);
        assert!(p.rect.y > anchor.y);
        p.toggle_picker(Color::RED);
        assert!(p.rect.bottom() <= anchor.y);
    }
}
