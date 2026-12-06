//! Annotation rendering with tiny-skia.
//!
//! The same code paints annotations in the overlay and in the exported image,
//! so what the user sees is what gets copied/saved.
//!
//! Convention: an integer image-space point `p` is drawn at `p + 0.5` (the
//! pixel centre), so odd-width strokes are crisp.

mod blit;
pub mod cursor;
pub mod icons;
pub mod lens;
pub mod overlay;
pub mod palette;
mod path_data;
pub mod pin;
mod pixelate;
pub mod toolbar;

use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect as SkRect, Stroke, Transform,
};

use crate::font;
use crate::geom::{Point, Rect};
use crate::model::annotation::{Element, Tool, metrics};
use crate::model::color::Color;

pub use pixelate::pixelate;

/// Point in canvas coordinates.
pub type Pt = (f32, f32);

/// Builds a `Pixmap` from straight (non-premultiplied) RGBA8 pixels.
/// `None` if the buffer length does not match the size.
pub fn pixmap_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Pixmap> {
    pixmap_from_rgba_vec(width, height, rgba.to_vec())
}

/// Like [`pixmap_from_rgba`], but takes the buffer and reuses it: opaque
/// pixels (every screenshot) are already premultiplied, so only translucent
/// ones change and a capture needs no copy.
pub fn pixmap_from_rgba_vec(width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Pixmap> {
    let size = tiny_skia::IntSize::from_wh(width, height)?;
    if rgba.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }
    for px in rgba.as_chunks_mut::<4>().0 {
        if px[3] != 255 {
            let c = tiny_skia::ColorU8::from_rgba(px[0], px[1], px[2], px[3]).premultiply();
            *px = [c.red(), c.green(), c.blue(), c.alpha()];
        }
    }
    Pixmap::from_vec(rgba, size)
}

/// Straight (non-premultiplied) RGBA8 pixels of a `Pixmap`.
pub fn pixmap_to_rgba(pm: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pm.data().len());
    for p in pm.pixels() {
        let c = p.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    out
}

/// Crops the selection out of the screenshot and optionally paints the
/// annotations on top (offset to the selection origin). `None` if the
/// selection lies outside the image.
pub fn render_selection(
    screenshot: &Pixmap,
    selection: Rect,
    elements: &[Element],
    include_annotations: bool,
) -> Option<Pixmap> {
    let bounds = Rect::new(0, 0, screenshot.width() as i32, screenshot.height() as i32);
    let valid = selection.intersect(&bounds);
    if valid.is_empty() {
        return None;
    }
    let mut out = Pixmap::new(valid.width as u32, valid.height as u32)?;
    blit::copy_area(&mut out, screenshot, valid, (0, 0));
    if include_annotations {
        draw_elements(&mut out, elements, screenshot, Point::new(valid.x, valid.y));
    }
    Some(out)
}

/// Paints every annotation. `origin` is the image-space point that maps to
/// `(0, 0)` of `canvas`.
pub fn draw_elements(
    canvas: &mut Pixmap,
    elements: &[Element],
    screenshot: &Pixmap,
    origin: Point,
) {
    for e in elements {
        draw_element(canvas, e, screenshot, origin);
    }
}

/// Paints one annotation. `screenshot` is only read by the pixelate tool,
/// which samples the original capture rather than what is already drawn,
/// so annotations underneath are not pixelated into it.
pub fn draw_element(canvas: &mut Pixmap, e: &Element, screenshot: &Pixmap, origin: Point) {
    let Some(&first) = e.points.first() else {
        return;
    };
    let map = |p: Point| ((p.x - origin.x) as f32 + 0.5, (p.y - origin.y) as f32 + 0.5);

    match e.tool {
        Tool::Pen => {
            if e.points.len() < 2 {
                return;
            }
            let mut pb = PathBuilder::new();
            let (x, y) = map(first);
            pb.move_to(x, y);
            for &p in &e.points[1..] {
                let (x, y) = map(p);
                pb.line_to(x, y);
            }
            // Round joins and caps, so a fast stroke has no gaps or spikes at
            // its corners.
            stroke(
                canvas,
                pb.finish(),
                e.color,
                e.pen_width(),
                LineCap::Round,
                LineJoin::Round,
            );
        }
        Tool::Line => {
            let (a, b) = (map(first), map(second(e)));
            let mut pb = PathBuilder::new();
            pb.move_to(a.0, a.1);
            pb.line_to(b.0, b.1);
            stroke(
                canvas,
                pb.finish(),
                e.color,
                e.pen_width(),
                LineCap::Round,
                LineJoin::Miter,
            );
        }
        Tool::Highlighter => {
            let (a, b) = (map(first), map(second(e)));
            let mut pb = PathBuilder::new();
            pb.move_to(a.0, a.1);
            pb.line_to(b.0, b.1);
            let color = e.color.with_alpha(metrics::HIGHLIGHTER_ALPHA);
            stroke(
                canvas,
                pb.finish(),
                color,
                e.highlighter_width(),
                LineCap::Butt,
                LineJoin::Miter,
            );
        }
        Tool::Arrow => draw_arrow(canvas, e, map(first), map(second(e))),
        Tool::Rectangle => {
            let r = e.rect();
            if r.is_empty() {
                return;
            }
            let (x, y) = map(Point::new(r.x, r.y));
            if let Some(rect) = SkRect::from_xywh(x, y, r.width as f32, r.height as f32) {
                stroke(
                    canvas,
                    Some(PathBuilder::from_rect(rect)),
                    e.color,
                    e.pen_width(),
                    LineCap::Butt,
                    LineJoin::Miter,
                );
            }
        }
        Tool::FilledRectangle => {
            let r = e.rect();
            if let Some(rect) = SkRect::from_xywh(
                (r.x - origin.x) as f32,
                (r.y - origin.y) as f32,
                r.width as f32,
                r.height as f32,
            ) {
                canvas.fill_rect(rect, &paint(e.color, false), Transform::identity(), None);
            }
        }
        Tool::Pixelate => {
            let block = (metrics::PIXELATE_BLOCK * e.scale).round().max(1.0) as u32;
            pixelate(canvas, screenshot, e.rect(), block, origin);
        }
        Tool::Steps => draw_step(canvas, e, map(first)),
        Tool::Text => {
            if e.text.is_empty() {
                return;
            }
            let (x, y) = ((first.x - origin.x) as f32, (first.y - origin.y) as f32);
            if let Some(path) = font::text_path(&e.text, e.text_font_px(), x, y) {
                canvas.fill_path(
                    &path,
                    &paint(e.color, true),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        Tool::Eraser => {}
    }
}

fn second(e: &Element) -> Point {
    e.points.get(1).copied().unwrap_or(e.points[0])
}

fn paint(color: Color, anti_alias: bool) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(color.r, color.g, color.b, color.a);
    p.anti_alias = anti_alias;
    p
}

fn stroke(
    canvas: &mut Pixmap,
    path: Option<tiny_skia::Path>,
    color: Color,
    width: f32,
    cap: LineCap,
    join: LineJoin,
) {
    let Some(path) = path else {
        return;
    };
    let s = Stroke {
        width,
        line_cap: cap,
        line_join: join,
        ..Stroke::default()
    };
    canvas.stroke_path(&path, &paint(color, true), &s, Transform::identity(), None);
}

/// Arrow head geometry: (base centre, left corner, right corner).
/// `None` if the arrow is shorter than 1 px.
pub fn arrow_head(tail: Pt, tip: Pt, scale: f32) -> Option<(Pt, Pt, Pt)> {
    let (dx, dy) = (tip.0 - tail.0, tip.1 - tail.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let head = metrics::ARROW_HEAD_LENGTH * scale;
    let half = metrics::ARROW_HEAD_WIDTH * scale / 2.0;
    let base = (tip.0 - ux * head, tip.1 - uy * head);
    let (px, py) = (-uy, ux);
    Some((
        base,
        (base.0 + px * half, base.1 + py * half),
        (base.0 - px * half, base.1 - py * half),
    ))
}

fn draw_arrow(canvas: &mut Pixmap, e: &Element, tail: Pt, tip: Pt) {
    let Some((base, left, right)) = arrow_head(tail, tip, e.scale) else {
        return;
    };
    let width = e.pen_width();

    // Shaft: round start cap, flat end cap. tiny-skia applies one cap to both
    // ends, so the round start is added as a dot.
    let mut pb = PathBuilder::new();
    pb.move_to(tail.0, tail.1);
    pb.line_to(base.0, base.1);
    stroke(
        canvas,
        pb.finish(),
        e.color,
        width,
        LineCap::Butt,
        LineJoin::Miter,
    );
    if let Some(dot) = PathBuilder::from_circle(tail.0, tail.1, width / 2.0) {
        canvas.fill_path(
            &dot,
            &paint(e.color, true),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    let mut pb = PathBuilder::new();
    pb.move_to(tip.0, tip.1);
    pb.line_to(left.0, left.1);
    pb.line_to(right.0, right.1);
    pb.close();
    if let Some(head) = pb.finish() {
        canvas.fill_path(
            &head,
            &paint(e.color, true),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn draw_step(canvas: &mut Pixmap, e: &Element, center: Pt) {
    let r = e.step_radius();
    let label = e.color.contrasting_label();
    if let Some(circle) = PathBuilder::from_circle(center.0, center.1, r) {
        canvas.fill_path(
            &circle,
            &paint(e.color, true),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let s = Stroke {
            width: e.scale.max(1.0),
            ..Stroke::default()
        };
        canvas.stroke_path(
            &circle,
            &paint(label, true),
            &s,
            Transform::identity(),
            None,
        );
    }
    if let Some(text) =
        font::centered_text_path(&e.step.to_string(), e.step_font_px(), center.0, center.1)
    {
        canvas.fill_path(
            &text,
            &paint(label, true),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}
