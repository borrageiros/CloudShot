//! Eyedropper lens, colour info box and hint.
//!
//! Sizes at scale 1.0 (docs/BEHAVIOUR.md § Eyedropper).

use tiny_skia::{FillRule, Paint, Pixmap, Rect as SkRect, Stroke, Transform};

use crate::font;
use crate::geom::{Point, Rect};
use crate::model::color::{Color, ColorFormat};

/// Lens side.
pub const LENS: i32 = 150;
/// Lens zoom factor (nearest neighbour).
pub const ZOOM: i32 = 3;
const INFO_W: i32 = 140;
const INFO_H: i32 = 110;
const TITLE_PX: f32 = 9.0 * 96.0 / 72.0;
const HINT_PX: f32 = 11.0 * 96.0 / 72.0;

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

fn fill(canvas: &mut Pixmap, r: Rect, c: Color) {
    if let Some(r) = SkRect::from_xywh(r.x as f32, r.y as f32, r.width as f32, r.height as f32) {
        let mut p = paint(c);
        p.anti_alias = false;
        canvas.fill_rect(r, &p, Transform::identity(), None);
    }
}

/// 1 px outline that covers `width + 1` pixels, so the border sits outside
/// the content it frames.
fn outline(canvas: &mut Pixmap, r: Rect, c: Color) {
    if let Some(sk) = SkRect::from_xywh(
        r.x as f32 + 0.5,
        r.y as f32 + 0.5,
        r.width as f32,
        r.height as f32,
    ) {
        let path = tiny_skia::PathBuilder::from_rect(sk);
        let mut p = paint(c);
        p.anti_alias = false;
        canvas.stroke_path(&path, &p, &Stroke::default(), Transform::identity(), None);
    }
}

fn text(canvas: &mut Pixmap, s: &str, px: f32, x: f32, y: f32, c: Color) {
    if let Some(path) = font::text_path(s, px, x, y) {
        canvas.fill_path(
            &path,
            &paint(c),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Colour of the screenshot pixel at `p` (image space), if inside.
pub fn color_at(screenshot: &Pixmap, p: Point) -> Option<Color> {
    // `Pixmap::pixel` wraps x past the row end, so check both axes.
    if p.x < 0 || p.y < 0 || p.x >= screenshot.width() as i32 || p.y >= screenshot.height() as i32 {
        return None;
    }
    let c = screenshot.pixel(p.x as u32, p.y as u32)?.demultiply();
    Some(Color::rgba(c.red(), c.green(), c.blue(), c.alpha()))
}

/// Draws the lens and info box for `pointer` (image space) onto `canvas`,
/// whose (0, 0) is image point `origin`.
pub fn draw_lens(
    canvas: &mut Pixmap,
    screenshot: &Pixmap,
    pointer: Point,
    origin: Point,
    scale: f32,
    format: ColorFormat,
) {
    let Some(color) = color_at(screenshot, pointer) else {
        return;
    };
    let s = |v: i32| (v as f32 * scale).round() as i32;
    let (cw, ch) = (canvas.width() as i32, canvas.height() as i32);
    let (px, py) = (pointer.x - origin.x, pointer.y - origin.y);
    let lens = s(LENS);

    // Below-right of the cursor, flipped near the edges.
    let mut x = px + s(20);
    if x + lens + s(160) > cw {
        x = px - lens - s(160);
    }
    let mut y = py + s(20);
    if y + lens + s(60) > ch {
        y = py - lens - s(10);
    }

    // Source square, clamped inside the screenshot.
    let src = LENS / ZOOM;
    let (sw, sh) = (screenshot.width() as i32, screenshot.height() as i32);
    let sx = (pointer.x - src / 2).max(0).min(sw - src);
    let sy = (pointer.y - src / 2).max(0).min(sh - src);

    fill(
        canvas,
        Rect::new(x - 2, y - 2, lens + 4, lens + 4),
        Color::WHITE,
    );
    let (w, src_px, dst) = (cw, screenshot.pixels(), canvas.pixels_mut());
    for ly in 0..lens {
        let cy = y + ly;
        if cy < 0 || cy >= ch {
            continue;
        }
        let iy = sy + ly * src / lens;
        for lx in 0..lens {
            let cx = x + lx;
            let ix = sx + lx * src / lens;
            if cx < 0 || cx >= w || ix < 0 || iy < 0 || ix >= sw || iy >= sh {
                continue;
            }
            dst[(cy * w + cx) as usize] = src_px[(iy * sw + ix) as usize];
        }
    }
    outline(canvas, Rect::new(x, y, lens, lens), Color::BLACK);

    let info = Rect::new(x + lens + s(10), y, s(INFO_W), s(INFO_H));
    fill(canvas, info, Color::rgba(230, 230, 230, 240));
    outline(canvas, info, Color::BLACK);
    let swatch = Rect::new(info.x + s(10), info.y + s(10), info.width - s(20), s(40));
    fill(canvas, swatch, color.with_alpha(255));
    outline(canvas, swatch, Color::BLACK);

    let tx = (info.x + s(10)) as f32;
    let px9 = TITLE_PX * scale;
    text(
        canvas,
        &format!("{}:", format.as_str()),
        px9,
        tx,
        (info.y + s(60)) as f32,
        Color::BLACK,
    );
    let blue = Color::rgb(0, 0, 255);
    let value_x = (info.x + s(50)) as f32;
    text(
        canvas,
        &color.format(format),
        px9,
        value_x,
        (info.y + s(60)) as f32,
        blue,
    );
    let mut rgb = format!("R: {}, G: {}, B: {}", color.r, color.g, color.b);
    if color.a < 255 {
        rgb = format!("A: {}, {rgb}", color.a);
    }
    text(canvas, &rgb, px9, tx, (info.y + s(85)) as f32, Color::BLACK);
}

/// Draws the hint box centred 40 px above the bottom of `canvas`.
pub fn draw_hint(canvas: &mut Pixmap, hint: &str, scale: f32) {
    let px = HINT_PX * scale;
    let (tw, th) = font::measure(hint, px);
    let s = |v: f32| (v * scale).round() as i32;
    let (cw, ch) = (canvas.width() as f32, canvas.height() as f32);
    let r = Rect::new(
        (cw / 2.0 - tw / 2.0) as i32 - s(10.0),
        ch as i32 - s(40.0),
        tw as i32 + s(20.0),
        th as i32 + s(10.0),
    );
    fill(canvas, r, Color::rgba(0, 0, 0, 200));
    outline(canvas, r, Color::WHITE);
    text(
        canvas,
        hint,
        px,
        (r.x + s(10.0)) as f32,
        (r.y + s(5.0)) as f32,
        Color::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Color as SkColor;

    #[test]
    fn color_at_reads_straight_rgba() {
        let mut pm = Pixmap::new(4, 4).unwrap();
        pm.fill(SkColor::from_rgba8(12, 34, 56, 255));
        assert_eq!(
            color_at(&pm, Point::new(1, 1)),
            Some(Color::rgb(12, 34, 56))
        );
        assert_eq!(color_at(&pm, Point::new(-1, 1)), None);
        assert_eq!(color_at(&pm, Point::new(4, 1)), None);
    }

    #[test]
    fn lens_flips_near_the_bottom_right() {
        let mut shot = Pixmap::new(400, 300).unwrap();
        shot.fill(SkColor::from_rgba8(200, 0, 0, 255));
        let mut canvas = Pixmap::new(400, 300).unwrap();
        draw_lens(
            &mut canvas,
            &shot,
            Point::new(390, 290),
            Point::new(0, 0),
            1.0,
            ColorFormat::Hex,
        );
        // Flipped to x - 310 / y - 160: the zoomed red sits up-left.
        let p = canvas.pixel(390 - 310 + 75, 290 - 160 + 75).unwrap();
        assert_eq!((p.red(), p.green()), (200, 0));
        assert_eq!(canvas.pixel(395, 295).unwrap().alpha(), 0);
    }
}
