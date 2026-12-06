//! Colour palette: swatches, the "+" cell and the colour picker.
//!
//! Look: docs/BEHAVIOUR.md § Toolbar; it reuses the toolbar's colours.

use tiny_skia::{
    FillRule, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    Point as SkPoint, Rect as SkRect, Shader, SpreadMode, Stroke, Transform,
};

use crate::font;
use crate::geom::{Point, Rect};
use crate::model::color::Color;
use crate::model::overlay::palette::Palette;
use crate::model::overlay::picker::{Hsv, Picker};
use crate::model::toolbar::metrics;
use crate::render::icons;
use crate::render::toolbar::{
    BACKGROUND, BUTTON, BUTTON_ACTIVE, BUTTON_HOVER, fill_rounded, local, paint, rounded,
};

/// Size of the hexadecimal value next to the picker preview.
const HEX_PX: f32 = 10.0 * 96.0 / 72.0;

/// Draws the palette. The swatch of `current` gets a white ring; the open
/// picker shows `current` too.
pub fn draw_palette(canvas: &mut Pixmap, palette: &Palette, origin: Point, current: Color) {
    let scale = palette.scale;
    fill_rounded(
        canvas,
        palette.rect,
        origin,
        metrics::RADIUS * scale,
        BACKGROUND,
    );
    for &(c, r) in &palette.swatches {
        swatch(canvas, r, origin, scale, c);
        if c == current.with_alpha(255) {
            ring(canvas, r, origin, scale);
        }
    }
    add_cell(canvas, palette.add, origin, scale, palette.picker.is_some());
    if let Some(picker) = &palette.picker {
        draw_picker(canvas, picker, origin, scale, current);
    }
}

fn stroke(canvas: &mut Pixmap, path: &Path, c: Color, width: f32) {
    let s = Stroke {
        width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    canvas.stroke_path(path, &paint(c), &s, Transform::identity(), None);
}

fn fill(canvas: &mut Pixmap, path: &Path, p: &Paint) {
    canvas.fill_path(path, p, FillRule::Winding, Transform::identity(), None);
}

fn swatch(canvas: &mut Pixmap, r: Rect, origin: Point, scale: f32, c: Color) {
    let Some(path) = local(r, origin).and_then(|sk| rounded(sk, 4.0 * scale)) else {
        return;
    };
    fill(canvas, &path, &paint(c));
    stroke(canvas, &path, BUTTON_HOVER, scale);
}

/// White ring around the swatch of the current colour.
fn ring(canvas: &mut Pixmap, r: Rect, origin: Point, scale: f32) {
    let inset = 3.0 * scale;
    let outer = local(r, origin)
        .and_then(|sk| {
            SkRect::from_ltrb(
                sk.left() - inset,
                sk.top() - inset,
                sk.right() + inset,
                sk.bottom() + inset,
            )
        })
        .and_then(|o| rounded(o, 6.0 * scale));
    if let Some(outer) = outer {
        stroke(canvas, &outer, Color::WHITE, 2.0 * scale);
    }
}

/// The "+" cell: a button that turns green while the picker is open.
fn add_cell(canvas: &mut Pixmap, r: Rect, origin: Point, scale: f32, open: bool) {
    let Some(sk) = local(r, origin) else { return };
    if let Some(path) = rounded(sk, 4.0 * scale) {
        fill(
            canvas,
            &path,
            &paint(if open { BUTTON_ACTIVE } else { BUTTON }),
        );
    }
    let (cx, cy) = (sk.left() + sk.width() / 2.0, sk.top() + sk.height() / 2.0);
    let arm = 5.0 * scale;
    let mut pb = PathBuilder::new();
    pb.move_to(cx - arm, cy);
    pb.line_to(cx + arm, cy);
    pb.move_to(cx, cy - arm);
    pb.line_to(cx, cy + arm);
    if let Some(plus) = pb.finish() {
        let c = if open { icons::ACTIVE } else { icons::NORMAL };
        stroke(canvas, &plus, c, 2.0 * scale);
    }
}

fn gradient(rect: SkRect, vertical: bool, colors: &[Color]) -> Option<Shader<'static>> {
    let start = SkPoint::from_xy(rect.left(), rect.top());
    let end = if vertical {
        SkPoint::from_xy(rect.left(), rect.bottom())
    } else {
        SkPoint::from_xy(rect.right(), rect.top())
    };
    let last = colors.len().saturating_sub(1).max(1) as f32;
    let stops = colors
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let c = tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a);
            GradientStop::new(i as f32 / last, c)
        })
        .collect();
    LinearGradient::new(start, end, stops, SpreadMode::Pad, Transform::identity())
}

fn fill_gradient(canvas: &mut Pixmap, path: &Path, shader: Option<Shader<'static>>) {
    if let Some(shader) = shader {
        let p = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        fill(canvas, path, &p);
    }
}

/// A white marker with a dark edge, readable on any colour.
fn marker(canvas: &mut Pixmap, path: &Path, scale: f32) {
    stroke(canvas, path, Color::rgba(0, 0, 0, 140), 4.0 * scale);
    stroke(canvas, path, Color::WHITE, 2.0 * scale);
}

fn draw_picker(canvas: &mut Pixmap, k: &Picker, origin: Point, scale: f32, current: Color) {
    let radius = 4.0 * scale;
    let hsv = k.hsv;
    if let Some(area) = local(k.area, origin)
        && let Some(path) = rounded(area, radius)
    {
        // Saturation left to right, then value top to bottom on top.
        let saturation = gradient(area, false, &[Color::WHITE, hsv.pure_hue()]);
        fill_gradient(canvas, &path, saturation);
        let value = gradient(area, true, &[Color::BLACK.with_alpha(0), Color::BLACK]);
        fill_gradient(canvas, &path, value);
        let x = area.left() + hsv.s * (area.width() - 1.0);
        let y = area.top() + (1.0 - hsv.v) * (area.height() - 1.0);
        if let Some(circle) = PathBuilder::from_circle(x, y, 5.0 * scale) {
            marker(canvas, &circle, scale);
        }
    }
    if let Some(bar) = local(k.hue, origin)
        && let Some(path) = rounded(bar, radius)
    {
        let spectrum: Vec<Color> = (0..=6)
            .map(|i| {
                Hsv {
                    h: i as f32 * 60.0,
                    s: 1.0,
                    v: 1.0,
                }
                .to_color()
            })
            .collect();
        fill_gradient(canvas, &path, gradient(bar, true, &spectrum));
        let y = bar.top() + hsv.h / 360.0 * (bar.height() - 1.0);
        let notch = SkRect::from_ltrb(
            bar.left() - scale,
            y - 2.5 * scale,
            bar.right() + scale,
            y + 2.5 * scale,
        )
        .and_then(|r| rounded(r, 2.5 * scale));
        if let Some(notch) = notch {
            marker(canvas, &notch, scale);
        }
    }
    swatch(canvas, k.preview, origin, scale, current.with_alpha(255));
    if let Some(preview) = local(k.preview, origin) {
        let hex = current.to_hex();
        let px = HEX_PX * scale;
        let (_, h) = font::measure(&hex, px);
        let x = preview.right() + 8.0 * scale;
        let y = preview.top() + (preview.height() - h) / 2.0;
        if let Some(text) = font::text_path(&hex, px, x.round(), y.round()) {
            fill(canvas, &text, &paint(Color::WHITE));
        }
    }
}
