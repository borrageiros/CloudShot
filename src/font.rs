//! Bundled font (Noto Sans Bold, OFL licence) so annotation text looks the
//! same on every OS.

use std::sync::OnceLock;

use ab_glyph::{Font, FontRef, GlyphId, OutlineCurve, PxScale, ScaleFont};
use tiny_skia::{Path, PathBuilder};

static FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/NotoSans-Bold.ttf");

/// The font file, for UIs that need it as a fallback (glyphs their own
/// fonts lack).
pub fn bytes() -> &'static [u8] {
    FONT_BYTES
}

#[expect(
    clippy::expect_used,
    reason = "the font is embedded at compile time and parsed by a unit test"
)]
fn font() -> &'static FontRef<'static> {
    static FONT: OnceLock<FontRef<'static>> = OnceLock::new();
    FONT.get_or_init(|| FontRef::try_from_slice(FONT_BYTES).expect("bundled font is valid"))
}

/// `em_px` is the font size in pixels (16 pt = 21.33 px at 96 DPI).
/// ab_glyph scales by line height (ascent - descent), so convert.
fn px_scale(em_px: f32) -> PxScale {
    let f = font();
    let upem = f.units_per_em().unwrap_or(1000.0);
    PxScale::from(em_px * f.height_unscaled() / upem)
}

/// Horizontal padding before the text (≈ 1/6 em), which keeps text clear
/// of the box edges and the click point.
pub fn leading_padding(em_px: f32) -> f32 {
    em_px / 6.0
}

/// Width and height (ascent - descent) of one line of text, including the
/// side padding on both ends.
pub fn measure(text: &str, em_px: f32) -> (f32, f32) {
    let f = font().as_scaled(px_scale(em_px));
    let width = advance(text, em_px) + 2.0 * leading_padding(em_px);
    (width, f.ascent() - f.descent())
}

fn advance(text: &str, em_px: f32) -> f32 {
    let f = font().as_scaled(px_scale(em_px));
    let mut w = 0.0;
    let mut prev: Option<GlyphId> = None;
    for c in text.chars() {
        let id = f.glyph_id(c);
        if let Some(p) = prev {
            w += f.kern(p, id);
        }
        w += f.h_advance(id);
        prev = Some(id);
    }
    w
}

/// Outline of one line of text whose line box starts at (`x`, `y`).
/// `None` if the text has no visible glyphs.
pub fn text_path(text: &str, em_px: f32, x: f32, y: f32) -> Option<Path> {
    let scale = px_scale(em_px);
    let f = font();
    let sf = f.as_scaled(scale);
    let (sx, sy) = (sf.h_scale_factor(), sf.v_scale_factor());
    let baseline = y + sf.ascent();

    let mut pb = PathBuilder::new();
    let mut pen_x = x + leading_padding(em_px);
    let mut prev: Option<GlyphId> = None;

    for c in text.chars() {
        let id = f.glyph_id(c);
        if let Some(p) = prev {
            pen_x += sf.kern(p, id);
        }
        if let Some(outline) = f.outline(id) {
            let map = |p: ab_glyph::Point| (pen_x + p.x * sx, baseline - p.y * sy);
            let mut last: Option<(f32, f32)> = None;
            for curve in &outline.curves {
                let (start, end) = match curve {
                    OutlineCurve::Line(a, b) => (*a, *b),
                    OutlineCurve::Quad(a, _, b) => (*a, *b),
                    OutlineCurve::Cubic(a, _, _, b) => (*a, *b),
                };
                let s = map(start);
                if last != Some(s) {
                    if last.is_some() {
                        pb.close();
                    }
                    pb.move_to(s.0, s.1);
                }
                match curve {
                    OutlineCurve::Line(_, b) => {
                        let e = map(*b);
                        pb.line_to(e.0, e.1);
                    }
                    OutlineCurve::Quad(_, c, b) => {
                        let (c, e) = (map(*c), map(*b));
                        pb.quad_to(c.0, c.1, e.0, e.1);
                    }
                    OutlineCurve::Cubic(_, c1, c2, b) => {
                        let (c1, c2, e) = (map(*c1), map(*c2), map(*b));
                        pb.cubic_to(c1.0, c1.1, c2.0, c2.1, e.0, e.1);
                    }
                }
                last = Some(map(end));
            }
            if last.is_some() {
                pb.close();
            }
        }
        pen_x += sf.h_advance(id);
        prev = Some(id);
    }
    pb.finish()
}

/// Outline of a text centred on (`cx`, `cy`), without side padding
/// (horizontally and vertically centred).
pub fn centered_text_path(text: &str, em_px: f32, cx: f32, cy: f32) -> Option<Path> {
    let sf = font().as_scaled(px_scale(em_px));
    let w = advance(text, em_px);
    let h = sf.ascent() - sf.descent();
    text_path(
        text,
        em_px,
        cx - w / 2.0 - leading_padding(em_px),
        cy - h / 2.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_grow_with_text_and_size() {
        let (w1, h1) = measure("Hola", 21.33);
        let (w2, _) = measure("Hola mundo", 21.33);
        let (w3, h3) = measure("Hola", 42.66);
        assert!(w1 > 20.0 && w2 > w1);
        assert!((w3 - 2.0 * w1).abs() < 1.0 && (h3 - 2.0 * h1).abs() < 1.0);
        // Line height ≈ 1.36 em in Noto Sans.
        assert!(h1 > 21.33 && h1 < 21.33 * 1.5, "height {h1}");
    }

    #[test]
    fn paths_exist_for_visible_text_only() {
        assert!(text_path("Añ€", 20.0, 0.0, 0.0).is_some());
        assert!(text_path("   ", 20.0, 0.0, 0.0).is_none());
        assert!(text_path("", 20.0, 0.0, 0.0).is_none());
    }

    #[test]
    fn centered_text_is_centered() {
        let p = centered_text_path("12", 13.33, 100.0, 50.0).unwrap();
        let b = p.bounds();
        let mid_x = (b.left() + b.right()) / 2.0;
        let mid_y = (b.top() + b.bottom()) / 2.0;
        assert!((mid_x - 100.0).abs() < 1.5, "x {mid_x}");
        assert!((mid_y - 50.0).abs() < 2.5, "y {mid_y}");
    }
}
