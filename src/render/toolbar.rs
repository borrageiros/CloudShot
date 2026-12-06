//! Toolbar and tooltip.
//!
//! Colours: docs/BEHAVIOUR.md § Toolbar. The palette and the tooltip reuse
//! the toolbar look.

use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Rect as SkRect, Stroke, Transform};

use crate::font;
use crate::geom::{Point, Rect};
use crate::model::color::Color;
use crate::model::toolbar::{Layout, ToolbarItem, metrics};
use crate::render::icons::draw_icon;

/// Toolbar background.
pub const BACKGROUND: Color = Color::rgb(33, 33, 33);
/// Button, normal.
pub const BUTTON: Color = Color::rgb(48, 48, 48);
/// Button under the pointer.
pub const BUTTON_HOVER: Color = Color::rgb(66, 66, 66);
/// Button of the active tool or mode.
pub const BUTTON_ACTIVE: Color = Color::rgb(46, 125, 50);
const TOOLTIP_PX: f32 = 9.0 * 96.0 / 72.0;

pub(crate) fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

pub(crate) fn local(r: Rect, origin: Point) -> Option<SkRect> {
    SkRect::from_xywh(
        (r.x - origin.x) as f32,
        (r.y - origin.y) as f32,
        r.width as f32,
        r.height as f32,
    )
}

/// Rounded rectangle path.
pub(crate) fn rounded(r: SkRect, radius: f32) -> Option<Path> {
    let k = 0.552_284_8 * radius;
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut pb = PathBuilder::new();
    pb.move_to(l + radius, t);
    pb.line_to(rt - radius, t);
    pb.cubic_to(rt - radius + k, t, rt, t + radius - k, rt, t + radius);
    pb.line_to(rt, b - radius);
    pb.cubic_to(rt, b - radius + k, rt - radius + k, b, rt - radius, b);
    pb.line_to(l + radius, b);
    pb.cubic_to(l + radius - k, b, l, b - radius + k, l, b - radius);
    pb.line_to(l, t + radius);
    pb.cubic_to(l, t + radius - k, l + radius - k, t, l + radius, t);
    pb.close();
    pb.finish()
}

pub(crate) fn fill_rounded(canvas: &mut Pixmap, r: Rect, origin: Point, radius: f32, c: Color) {
    if let Some(path) = local(r, origin).and_then(|r| rounded(r, radius)) {
        canvas.fill_path(
            &path,
            &paint(c),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Draws the toolbar. `active` tells whether a button is the active tool or
/// mode; `color` is the drawing colour shown by the Color button.
pub fn draw_toolbar(
    canvas: &mut Pixmap,
    layout: &Layout,
    origin: Point,
    hovered: Option<ToolbarItem>,
    active: impl Fn(ToolbarItem) -> bool,
    color: Color,
) {
    let radius = metrics::RADIUS * layout.scale;
    fill_rounded(canvas, layout.rect, origin, radius, BACKGROUND);
    for &(item, r) in &layout.buttons {
        let is_active = active(item);
        let fill = if is_active {
            BUTTON_ACTIVE
        } else if hovered == Some(item) {
            BUTTON_HOVER
        } else {
            BUTTON
        };
        let (cx, cy) = (
            (r.x - origin.x) as f32 + r.width as f32 / 2.0,
            (r.y - origin.y) as f32 + r.height as f32 / 2.0,
        );
        if let Some(circle) = PathBuilder::from_circle(cx, cy, r.width as f32 / 2.0) {
            canvas.fill_path(
                &circle,
                &paint(fill),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        draw_icon(canvas, item, cx, cy, layout.scale, is_active, color);
    }
}

/// Draws a tooltip below `anchor` (image space), or above it when it does
/// not fit, kept inside the canvas.
/// Drawn in the toolbar style, the same on every OS.
pub fn draw_tooltip(canvas: &mut Pixmap, text: &str, anchor: Rect, origin: Point, scale: f32) {
    let px = TOOLTIP_PX * scale;
    let (tw, th) = font::measure(text, px);
    let pad = (4.0 * scale).round();
    let (w, h) = (tw.ceil() + 2.0 * pad, th.ceil() + 2.0 * pad);
    let gap = 6.0 * scale;
    let (cw, ch) = (canvas.width() as f32, canvas.height() as f32);
    let a = local(anchor, origin);
    let Some(a) = a else { return };
    let mut x = a.left() + a.width() / 2.0 - w / 2.0;
    let mut y = a.bottom() + gap;
    if y + h > ch {
        y = a.top() - gap - h;
    }
    x = x.min(cw - w).max(0.0).round();
    y = y.min(ch - h).max(0.0).round();
    if let Some(r) = SkRect::from_xywh(x, y, w, h).and_then(|r| rounded(r, 4.0 * scale)) {
        canvas.fill_path(
            &r,
            &paint(BACKGROUND),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let edge = Stroke {
            width: scale,
            ..Stroke::default()
        };
        canvas.stroke_path(&r, &paint(BUTTON_HOVER), &edge, Transform::identity(), None);
    }
    if let Some(path) = font::text_path(text, px, x + pad, y + pad) {
        canvas.fill_path(
            &path,
            &paint(Color::WHITE),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}
