//! Region pixelation: each `block`×`block` cell is filled with the
//! average colour of the **original screenshot** in that cell.

use tiny_skia::{Pixmap, PremultipliedColorU8};

use crate::geom::{Point, Rect};

/// Pixelates `region` (image space) of `screenshot` into `canvas`, whose
/// `(0, 0)` is the image-space point `origin`.
pub fn pixelate(canvas: &mut Pixmap, screenshot: &Pixmap, region: Rect, block: u32, origin: Point) {
    let src_bounds = Rect::new(0, 0, screenshot.width() as i32, screenshot.height() as i32);
    let region = region.intersect(&src_bounds);
    if region.is_empty() || block == 0 {
        return;
    }
    let block = block as i32;
    let (sw, cw, ch) = (
        screenshot.width() as i32,
        canvas.width() as i32,
        canvas.height() as i32,
    );
    let src = screenshot.pixels();

    let mut by = region.y;
    while by < region.bottom() {
        let bh = block.min(region.bottom() - by);
        let mut bx = region.x;
        while bx < region.right() {
            let bw = block.min(region.right() - bx);

            let (mut r, mut g, mut b, mut a) = (0u64, 0u64, 0u64, 0u64);
            for y in by..by + bh {
                let row = (y * sw) as usize;
                for x in bx..bx + bw {
                    let p = src[row + x as usize];
                    r += u64::from(p.red());
                    g += u64::from(p.green());
                    b += u64::from(p.blue());
                    a += u64::from(p.alpha());
                }
            }
            let n = (bw * bh) as u64;
            let avg = |v: u64| ((v + n / 2) / n) as u8;
            let (ra, ga, ba, aa) = (avg(r), avg(g), avg(b), avg(a));
            // Averaging premultiplied colours keeps every channel <= alpha;
            // `min` only guards against rounding.
            let color = PremultipliedColorU8::from_rgba(ra.min(aa), ga.min(aa), ba.min(aa), aa)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);

            let pixels = canvas.pixels_mut();
            for y in by..by + bh {
                let cy = y - origin.y;
                if !(0..ch).contains(&cy) {
                    continue;
                }
                for x in bx..bx + bw {
                    let cx = x - origin.x;
                    if (0..cw).contains(&cx) {
                        pixels[(cy * cw + cx) as usize] = color;
                    }
                }
            }
            bx += block;
        }
        by += block;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Color;

    #[test]
    fn blocks_are_uniform_averages() {
        let mut src = Pixmap::new(20, 10).unwrap();
        // Alternating black/white columns average to grey.
        for (i, p) in src.pixels_mut().iter_mut().enumerate() {
            let v = if i % 2 == 0 { 0 } else { 255 };
            *p = PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
        }
        let mut canvas = Pixmap::new(20, 10).unwrap();
        canvas.fill(Color::from_rgba8(255, 0, 0, 255));
        pixelate(
            &mut canvas,
            &src,
            Rect::new(0, 0, 10, 10),
            10,
            Point::new(0, 0),
        );
        let px = canvas.pixels();
        assert!(px[..10].iter().all(|p| p.red() == 128 && p.green() == 128));
        // Pixels outside the region are untouched.
        assert_eq!(px[15].red(), 255);
        assert_eq!(px[15].green(), 0);
    }

    #[test]
    fn region_is_clipped_and_offset() {
        let mut src = Pixmap::new(30, 30).unwrap();
        src.fill(Color::from_rgba8(10, 20, 30, 255));
        let mut canvas = Pixmap::new(10, 10).unwrap();
        // Region partly outside the capture, canvas offset to (20, 20).
        pixelate(
            &mut canvas,
            &src,
            Rect::new(15, 15, 40, 40),
            4,
            Point::new(20, 20),
        );
        assert!(
            canvas
                .pixels()
                .iter()
                .all(|p| p.red() == 10 && p.blue() == 30)
        );
    }
}
