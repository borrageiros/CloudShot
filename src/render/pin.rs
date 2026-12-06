//! Pinned-capture window frame: background, top bar with the "Always on
//! top" check box, and the fitted image.
//!
//! Colours: docs/BEHAVIOUR.md § Actions, Pin. The check box is drawn here
//! (no native controls in a winit window), in the dark style of the bar.

use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint,
    Rect as SkRect, Stroke, Transform,
};

use crate::font;
use crate::geom::Rect;
use crate::model::color::Color;
use crate::model::pin::{self, metrics};

/// Window background.
pub const BACKGROUND: Color = Color::rgb(24, 24, 24);
/// Top bar.
pub const BAR: Color = Color::rgb(32, 32, 32);
const CHECK: Color = Color::rgb(33, 33, 33);

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

fn sk(r: Rect) -> Option<SkRect> {
    SkRect::from_xywh(r.x as f32, r.y as f32, r.width as f32, r.height as f32)
}

/// Width of the check box label, for [`pin::press`].
pub fn label_width(label: &str, scale: f32) -> f32 {
    font::measure(label, metrics::LABEL_PX * scale).0
}

/// Draws the whole window. `canvas` is the client area.
pub fn draw_pin(canvas: &mut Pixmap, image: &Pixmap, on_top: bool, label: &str, scale: f32) {
    canvas.fill(tiny_skia::Color::from_rgba8(
        BACKGROUND.r,
        BACKGROUND.g,
        BACKGROUND.b,
        255,
    ));
    let width = canvas.width();
    if let Some(r) = sk(pin::bar(width, scale)) {
        canvas.fill_rect(r, &paint(BAR), Transform::identity(), None);
    }
    draw_check_box(canvas, on_top, label, scale);

    let client = (canvas.width(), canvas.height());
    let target = pin::image_rect((image.width(), image.height()), client, scale);
    let sx = target.width as f32 / image.width().max(1) as f32;
    let sy = target.height as f32 / image.height().max(1) as f32;
    let quality = if (sx - 1.0).abs() < f32::EPSILON && (sy - 1.0).abs() < f32::EPSILON {
        FilterQuality::Nearest
    } else {
        FilterQuality::Bicubic
    };
    let paint = PixmapPaint {
        quality,
        ..PixmapPaint::default()
    };
    let transform = Transform::from_row(sx, 0.0, 0.0, sy, target.x as f32, target.y as f32);
    // Clip to the area below the bar: bicubic sampling may bleed a pixel.
    let below = Rect::new(0, target.y, width as i32, target.height);
    let mask = sk(below).and_then(|r| {
        let mut m = tiny_skia::Mask::new(canvas.width(), canvas.height())?;
        m.fill_path(
            &PathBuilder::from_rect(r),
            FillRule::Winding,
            false,
            Transform::identity(),
        );
        Some(m)
    });
    canvas.draw_pixmap(0, 0, image.as_ref(), &paint, transform, mask.as_ref());
}

fn draw_check_box(canvas: &mut Pixmap, on: bool, label: &str, scale: f32) {
    let b = pin::check_box(scale);
    let Some(r) = sk(b) else { return };
    canvas.fill_rect(r, &paint(Color::WHITE), Transform::identity(), None);
    if on {
        let mut pb = PathBuilder::new();
        let (x, y, s) = (r.left(), r.top(), r.width());
        pb.move_to(x + s * 0.22, y + s * 0.52);
        pb.line_to(x + s * 0.42, y + s * 0.72);
        pb.line_to(x + s * 0.78, y + s * 0.30);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: 2.0 * scale,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            canvas.stroke_path(&path, &paint(CHECK), &stroke, Transform::identity(), None);
        }
    }
    let px = metrics::LABEL_PX * scale;
    let (_, th) = font::measure(label, px);
    let x = r.right() + metrics::LABEL_GAP * scale;
    let y = (r.top() + r.height() / 2.0 - th / 2.0).round();
    if let Some(path) = font::text_path(label, px, x.round(), y) {
        canvas.fill_path(
            &path,
            &paint(Color::WHITE),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}
