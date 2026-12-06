//! Plain pixel copies between pixmaps, for layers that need no blending.
//!
//! tiny-skia's `draw_pixmap` sends every pixel through its blending
//! pipeline. Copying rows gives the same bytes when the source is opaque or
//! the destination is still transparent, several times faster: it is what
//! keeps a full-monitor overlay frame cheap.

use tiny_skia::Pixmap;

use crate::geom::Rect;

/// Copies `area` of `src` (`src` pixels) into `dst` with its top-left
/// corner at `at` (`dst` pixels). Parts outside either pixmap are skipped.
pub(crate) fn copy_area(dst: &mut Pixmap, src: &Pixmap, area: Rect, at: (i32, i32)) {
    let (dx, dy) = (at.0 - area.x, at.1 - area.y);
    let target = area
        .intersect(&bounds(src))
        .offset(dx, dy)
        .intersect(&bounds(dst));
    if target.is_empty() {
        return;
    }
    let source = target.offset(-dx, -dy);
    let (src_stride, dst_stride) = (src.width() as usize * 4, dst.width() as usize * 4);
    let row = target.width as usize * 4;
    let rows = target.height as usize;
    let src_at = source.y as usize * src_stride + source.x as usize * 4;
    let dst_at = target.y as usize * dst_stride + target.x as usize * 4;
    let (from, to) = (src.data(), dst.data_mut());
    if row == src_stride && row == dst_stride {
        // Whole rows on both sides: one contiguous block.
        let len = row * rows;
        if let (Some(s), Some(d)) = (
            from.get(src_at..src_at + len),
            to.get_mut(dst_at..dst_at + len),
        ) {
            d.copy_from_slice(s);
        }
        return;
    }
    for r in 0..rows {
        let (s, d) = (src_at + r * src_stride, dst_at + r * dst_stride);
        if let (Some(s), Some(d)) = (from.get(s..s + row), to.get_mut(d..d + row)) {
            d.copy_from_slice(s);
        }
    }
}

fn bounds(pm: &Pixmap) -> Rect {
    Rect::new(0, 0, pm.width() as i32, pm.height() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Point;

    fn gradient(w: u32, h: u32) -> Pixmap {
        let mut pm = Pixmap::new(w, h).unwrap();
        for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
            let v = (i * 7 % 256) as u8;
            *px = tiny_skia::PremultipliedColorU8::from_rgba(v, 255 - v, v / 2, 255).unwrap();
        }
        pm
    }

    /// Reference: pixel by pixel.
    fn expected(dst: &Pixmap, src: &Pixmap, area: Rect, at: (i32, i32)) -> Pixmap {
        let mut out = dst.clone();
        let (dx, dy) = (at.0 - area.x, at.1 - area.y);
        let area = area.intersect(&bounds(src));
        let w = out.width() as i32;
        for (i, px) in out.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let s = Point::new(x - dx, y - dy);
            if area.contains(s) {
                *px = src.pixel(s.x as u32, s.y as u32).unwrap();
            }
        }
        out
    }

    #[test]
    fn copies_only_the_clipped_area() {
        let src = gradient(40, 30);
        let dst = Pixmap::new(50, 20).unwrap();
        for (area, at) in [
            (Rect::new(0, 0, 40, 30), (0, 0)),
            (Rect::new(5, 4, 20, 10), (12, 3)),
            // Clipped by the source, then by the destination.
            (Rect::new(-5, -5, 20, 20), (0, 0)),
            (Rect::new(30, 20, 20, 20), (40, 15)),
            (Rect::new(0, 0, 40, 30), (-10, -5)),
        ] {
            let mut out = dst.clone();
            copy_area(&mut out, &src, area, at);
            assert!(
                out.data() == expected(&dst, &src, area, at).data(),
                "{area:?} at {at:?}"
            );
        }
    }

    #[test]
    fn full_frame_copy_is_exact() {
        let src = gradient(16, 9);
        let mut dst = Pixmap::new(16, 9).unwrap();
        copy_area(&mut dst, &src, bounds(&src), (0, 0));
        assert_eq!(dst.data(), src.data());
    }
}
