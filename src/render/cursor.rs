//! Inverted software cursor.
//!
//! The system cursor is hidden and each cursor pixel is the inverse of the
//! pixel shown under it, or black / white where the inverse would be too
//! close to it, so it stays visible on any background.
//!
//! The masks are CloudShot's own (cross, arrow, I-beam, move and resize
//! arrows), so the cursor looks the same on every OS.

use tiny_skia::{FillRule, Mask, Path, PathBuilder, Pixmap, Rect as SkRect, Transform};

use crate::model::overlay::CursorShape;
use crate::model::selection::ResizeCursor;

/// Half the side of the square that contains every cursor at scale 1.0.
const EXTENT: f32 = 22.0;

fn push_rect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32) {
    if let Some(r) = SkRect::from_xywh(x, y, w, h) {
        pb.push_rect(r);
    }
}

fn push_polygon(pb: &mut PathBuilder, pts: &[(f32, f32)]) {
    let Some((first, rest)) = pts.split_first() else {
        return;
    };
    pb.move_to(first.0, first.1);
    for p in rest {
        pb.line_to(p.0, p.1);
    }
    pb.close();
}

/// Arrow heads of the move and resize cursors, as triangles pointing
/// away from the hotspot.
fn push_head(pb: &mut PathBuilder, tip: (f32, f32), dir: (f32, f32)) {
    let (w, l) = (4.5, 5.0);
    let base = (tip.0 - dir.0 * l, tip.1 - dir.1 * l);
    let perp = (-dir.1, dir.0);
    push_polygon(
        pb,
        &[
            tip,
            (base.0 + perp.0 * w, base.1 + perp.1 * w),
            (base.0 - perp.0 * w, base.1 - perp.1 * w),
        ],
    );
}

/// Outline of `shape` with the hotspot at (0, 0), in pixels at scale 1.0.
/// Pixel (x, y) is the square from (x, y) to (x + 1, y + 1).
fn shape_path(shape: CursorShape) -> Option<Path> {
    let mut pb = PathBuilder::new();
    match shape {
        CursorShape::Cross => {
            // Arms of 11 px, 2 px gap around the hotspot.
            push_rect(&mut pb, -11.0, 0.0, 10.0, 1.0);
            push_rect(&mut pb, 2.0, 0.0, 10.0, 1.0);
            push_rect(&mut pb, 0.0, -11.0, 1.0, 10.0);
            push_rect(&mut pb, 0.0, 2.0, 1.0, 10.0);
        }
        CursorShape::IBeam => {
            // 17 px tall, 7 px serifs.
            push_rect(&mut pb, 0.0, -8.0, 1.0, 17.0);
            push_rect(&mut pb, -3.0, -8.0, 7.0, 1.0);
            push_rect(&mut pb, -3.0, 8.0, 7.0, 1.0);
        }
        CursorShape::Arrow => push_polygon(
            &mut pb,
            &[
                (0.0, 0.0),
                (0.0, 16.0),
                (4.0, 12.0),
                (7.0, 19.0),
                (9.0, 18.0),
                (6.0, 11.0),
                (12.0, 11.0),
            ],
        ),
        CursorShape::Move => {
            push_rect(&mut pb, 0.0, -8.0, 1.0, 17.0);
            push_rect(&mut pb, -8.0, 0.0, 17.0, 1.0);
            push_head(&mut pb, (0.5, -11.0), (0.0, -1.0));
            push_head(&mut pb, (0.5, 12.0), (0.0, 1.0));
            push_head(&mut pb, (-11.0, 0.5), (-1.0, 0.0));
            push_head(&mut pb, (12.0, 0.5), (1.0, 0.0));
        }
        CursorShape::Resize(ResizeCursor::NS) => {
            push_rect(&mut pb, 0.0, -8.0, 1.0, 17.0);
            push_head(&mut pb, (0.5, -11.0), (0.0, -1.0));
            push_head(&mut pb, (0.5, 12.0), (0.0, 1.0));
        }
        CursorShape::Resize(ResizeCursor::WE) => {
            push_rect(&mut pb, -8.0, 0.0, 17.0, 1.0);
            push_head(&mut pb, (-11.0, 0.5), (-1.0, 0.0));
            push_head(&mut pb, (12.0, 0.5), (1.0, 0.0));
        }
        CursorShape::Resize(diagonal) => {
            // NwSe goes down-right; NeSw mirrors it horizontally.
            let sx = if diagonal == ResizeCursor::NwSe {
                1.0
            } else {
                -1.0
            };
            for i in -6..=6 {
                push_rect(&mut pb, sx * i as f32, i as f32, 1.0, 1.0);
            }
            let d = std::f32::consts::FRAC_1_SQRT_2;
            let c = |v: f32| v + 0.5;
            push_head(&mut pb, (c(sx * -9.0), c(-9.0)), (-sx * d, -d));
            push_head(&mut pb, (c(sx * 9.0), c(9.0)), (sx * d, d));
        }
    }
    pb.finish()
}

/// Below this luminance difference between a pixel and its inverse, the
/// cursor uses black or white instead: mid-tones (the 50 % dim over white
/// gives grey 127) invert to almost the same grey.
const MIN_CONTRAST: f32 = 96.0;

/// The cursor colour over the displayed colour `c` (opaque): its inverse,
/// or black / white where the inverse would not stand out.
fn cursor_color(c: [u8; 3]) -> [u8; 3] {
    // ITU-R BT.601 weights, as `Color::luminance`.
    let lum = 0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2]);
    // The inverse has luminance 255 - lum.
    if (255.0 - 2.0 * lum).abs() >= MIN_CONTRAST {
        [255 - c[0], 255 - c[1], 255 - c[2]]
    } else if lum >= 127.5 {
        [0, 0, 0]
    } else {
        [255, 255, 255]
    }
}

/// Draws the cursor with its hotspot at pixel `at` of `canvas`, over the
/// finished frame: each cursor pixel is the inverse of the pixel shown
/// there (dim, annotations and chrome included), or black / white where the
/// inverse would barely differ from it.
pub fn draw_cursor(canvas: &mut Pixmap, shape: CursorShape, at: (i32, i32), scale: f32) {
    // Integer scale keeps the 1 px lines crisp.
    let k = scale.round().max(1.0);
    let Some(path) = shape_path(shape) else {
        return;
    };
    let extent = (EXTENT * k).ceil() as i32;
    let (x0, y0) = (at.0 - extent, at.1 - extent);
    let side = (2 * extent) as u32;
    let Some(mut mask) = Mask::new(side, side) else {
        return;
    };
    let t = Transform::from_translate((at.0 - x0) as f32, (at.1 - y0) as f32).pre_scale(k, k);
    mask.fill_path(&path, FillRule::Winding, false, t);

    let (w, h) = (canvas.width() as i32, canvas.height() as i32);
    let mask_data = mask.data();
    let dst = canvas.pixels_mut();
    for my in 0..side as i32 {
        let y = y0 + my;
        if y < 0 || y >= h {
            continue;
        }
        for mx in 0..side as i32 {
            let x = x0 + mx;
            if x < 0 || x >= w || mask_data[(my * side as i32 + mx) as usize] == 0 {
                continue;
            }
            let i = (y * w + x) as usize;
            // Frames are opaque, so premultiplied equals straight colour.
            let c = dst[i];
            let [r, g, b] = cursor_color([c.red(), c.green(), c.blue()]);
            if let Some(px) = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255) {
                dst[i] = px;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Color as SkColor;

    /// Used by the tests to check every shape has pixels.
    fn shape_pixels(shape: CursorShape) -> usize {
        let Some(path) = shape_path(shape) else {
            return 0;
        };
        let Some(mut pm) = Pixmap::new(48, 48) else {
            return 0;
        };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        paint.anti_alias = false;
        pm.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::from_translate(24.0, 24.0),
            None,
        );
        pm.pixels().iter().filter(|p| p.alpha() > 0).count()
    }

    #[test]
    fn every_shape_has_pixels() {
        use ResizeCursor as R;
        for shape in [
            CursorShape::Cross,
            CursorShape::Arrow,
            CursorShape::IBeam,
            CursorShape::Move,
            CursorShape::Resize(R::NS),
            CursorShape::Resize(R::WE),
            CursorShape::Resize(R::NwSe),
            CursorShape::Resize(R::NeSw),
        ] {
            assert!(shape_pixels(shape) > 10, "{shape:?}");
        }
    }

    #[test]
    fn cross_keeps_a_gap_at_the_hotspot() {
        // Arms 2 × 10 px per axis, nothing at the hotspot.
        assert_eq!(shape_pixels(CursorShape::Cross), 40);
    }

    #[test]
    fn cursor_inverts_the_frame_and_leaves_the_hotspot_gap() {
        let mut canvas = Pixmap::new(64, 64).unwrap();
        canvas.fill(SkColor::from_rgba8(20, 40, 200, 255));
        draw_cursor(&mut canvas, CursorShape::Cross, (32, 32), 1.0);
        let at = |x: u32, y: u32| canvas.pixel(x, y).unwrap();
        assert_eq!((at(37, 32).red(), at(37, 32).green()), (235, 215));
        assert_eq!(at(32, 32).red(), 20);
    }

    #[test]
    fn mid_tones_get_black_or_white() {
        // White under the 50 % dim shows grey 127: its inverse would vanish.
        assert_eq!(cursor_color([127, 127, 127]), [255, 255, 255]);
        assert_eq!(cursor_color([128, 128, 128]), [0, 0, 0]);
        assert_eq!(cursor_color([170, 170, 170]), [0, 0, 0]);
        // Clear backgrounds keep the plain inverse.
        assert_eq!(cursor_color([255, 255, 255]), [0, 0, 0]);
        assert_eq!(cursor_color([20, 40, 200]), [235, 215, 55]);
        assert_eq!(cursor_color([10, 10, 10]), [245, 245, 245]);
    }

    #[test]
    fn cursor_near_the_edge_is_clipped() {
        let mut canvas = Pixmap::new(8, 8).unwrap();
        canvas.fill(SkColor::from_rgba8(0, 0, 0, 255));
        draw_cursor(&mut canvas, CursorShape::Move, (0, 7), 2.0);
        assert!(canvas.pixels().iter().any(|p| p.red() == 255));
    }
}
