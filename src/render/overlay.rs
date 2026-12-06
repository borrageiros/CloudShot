//! One frame of the capture overlay for one monitor.
//!
//! Everything is drawn into one frame, including the text box, toolbar,
//! tooltip and cursor. Layer order: base (screenshot + committed annotations), live element, dim,
//! selection border, handles, eraser preview, text editor, toolbar, palette,
//! tooltip, eyedropper lens and hint, inverted cursor.

use tiny_skia::{
    FillRule, Paint, PathBuilder, Pixmap, Rect as SkRect, Stroke, StrokeDash, Transform,
};

use crate::font;
use crate::geom::{Point, Rect};
use crate::model::annotation::{Element, Tool, metrics};
use crate::model::color::{Color, ColorFormat};
use crate::model::overlay::{Cursor, Overlay};
use crate::render::{
    blit, cursor, draw_element, draw_elements, lens, palette, render_selection, toolbar,
};

/// Dim outside the selection.
pub const DIM: Color = Color::rgba(0, 0, 0, 128);
/// Selection border colour.
pub const BORDER: Color = Color::RED;

/// What the binary adds to the model state for one frame.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    /// Area of the screenshot this canvas shows (image space).
    pub viewport: Rect,
    /// Tooltip text of the hovered toolbar button, once its delay passed.
    pub tooltip: Option<&'a str>,
    /// Eyedropper hint ("Click to copy to clipboard"), localised.
    pub hint: &'a str,
    /// Colour format of the eyedropper info box.
    pub color_format: ColorFormat,
}

/// The layers of one viewport that change only with [`Overlay::revision`]:
/// the screenshot with the committed annotations, plain and dimmed. A frame
/// starts from row copies of both instead of blending the dim again over
/// the whole monitor.
#[derive(Debug, Clone)]
pub struct Base {
    plain: Pixmap,
    dimmed: Pixmap,
    /// Part of the screenshot it shows (image space).
    area: Rect,
    /// See [`dim_table`].
    table: Option<[u8; 256]>,
}

impl Base {
    /// Screenshot + committed annotations, not dimmed.
    pub fn plain(&self) -> &Pixmap {
        &self.plain
    }

    /// Redraws it after the committed annotations changed. The buffers are
    /// reused: new monitor-sized ones cost more to map than to fill.
    pub fn update(&mut self, screenshot: &Pixmap, elements: &[Element]) {
        let a = self.area;
        blit::copy_area(&mut self.plain, screenshot, a, (0, 0));
        draw_elements(&mut self.plain, elements, screenshot, Point::new(a.x, a.y));
        self.dim();
    }

    /// `dimmed` = `plain` under [`DIM`]. Over an opaque pixel the blend
    /// works on each channel alone, so the table of the 256 possible values
    /// gives the same bytes without blending millions of pixels. Anything
    /// translucent is blended normally.
    fn dim(&mut self) {
        self.dimmed.data_mut().copy_from_slice(self.plain.data());
        let opaque = self.plain.pixels().iter().all(|p| p.alpha() == u8::MAX);
        match self.table.filter(|_| opaque) {
            Some(table) => {
                for [r, g, b, _] in self.dimmed.data_mut().as_chunks_mut::<4>().0 {
                    *r = table[usize::from(*r)];
                    *g = table[usize::from(*g)];
                    *b = table[usize::from(*b)];
                }
            }
            None => {
                let all = Rect::new(0, 0, self.plain.width() as i32, self.plain.height() as i32);
                fill(&mut self.dimmed, all, Point::new(0, 0), DIM);
            }
        }
    }
}

/// The [`Base`] of `viewport`. The binary caches it until
/// [`Overlay::revision`] changes.
pub fn render_base(screenshot: &Pixmap, elements: &[Element], viewport: Rect) -> Option<Base> {
    let plain = render_selection(screenshot, viewport, elements, true)?;
    let bounds = Rect::new(0, 0, screenshot.width() as i32, screenshot.height() as i32);
    let mut base = Base {
        dimmed: plain.clone(),
        plain,
        area: viewport.intersect(&bounds),
        table: dim_table(),
    };
    base.dim();
    Some(base)
}

/// Each opaque channel value under [`DIM`], as tiny-skia blends it. `None`
/// if the blend does not keep the pixel opaque with equal channels.
fn dim_table() -> Option<[u8; 256]> {
    let mut pm = Pixmap::new(256, 1)?;
    for (v, px) in (0..=u8::MAX).zip(pm.pixels_mut()) {
        *px = tiny_skia::PremultipliedColorU8::from_rgba(v, v, v, u8::MAX)?;
    }
    fill(&mut pm, Rect::new(0, 0, 256, 1), Point::new(0, 0), DIM);
    let mut table = [0; 256];
    for (t, px) in table.iter_mut().zip(pm.pixels()) {
        if px.alpha() != u8::MAX || px.green() != px.red() || px.blue() != px.red() {
            return None;
        }
        *t = px.red();
    }
    Some(table)
}

fn paint(c: Color, aa: bool) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = aa;
    p
}

fn sk(r: Rect, o: Point) -> Option<SkRect> {
    SkRect::from_xywh(
        (r.x - o.x) as f32,
        (r.y - o.y) as f32,
        r.width as f32,
        r.height as f32,
    )
}

fn fill(canvas: &mut Pixmap, r: Rect, o: Point, c: Color) {
    // tiny-skia rounds a zero-width rectangle out to one pixel: a selection
    // touching a monitor edge would leave a dimmed line inside it.
    if r.is_empty() {
        return;
    }
    if let Some(r) = sk(r, o) {
        canvas.fill_rect(r, &paint(c, false), Transform::identity(), None);
    }
}

/// Outline centred on the rectangle edge.
fn outline(canvas: &mut Pixmap, r: Rect, o: Point, c: Color, width: f32, dash: Option<StrokeDash>) {
    // Odd widths sit on pixel centres to stay crisp.
    let shift = if (width.round() as i32) % 2 == 1 {
        0.5
    } else {
        0.0
    };
    let Some(rect) = SkRect::from_xywh(
        (r.x - o.x) as f32 + shift,
        (r.y - o.y) as f32 + shift,
        r.width as f32,
        r.height as f32,
    ) else {
        return;
    };
    let s = Stroke {
        width,
        dash,
        ..Stroke::default()
    };
    canvas.stroke_path(
        &PathBuilder::from_rect(rect),
        &paint(c, false),
        &s,
        Transform::identity(),
        None,
    );
}

/// Dims `area` except the selection (image space).
fn draw_dim(canvas: &mut Pixmap, area: Rect, selection: Option<Rect>, o: Point) {
    let hole = selection
        .map(|s| s.intersect(&area))
        .filter(|s| !s.is_empty());
    let Some(h) = hole else {
        fill(canvas, area, o, DIM);
        return;
    };
    let v = area;
    fill(canvas, Rect::new(v.x, v.y, v.width, h.y - v.y), o, DIM);
    fill(
        canvas,
        Rect::new(v.x, h.bottom(), v.width, v.bottom() - h.bottom()),
        o,
        DIM,
    );
    fill(canvas, Rect::new(v.x, h.y, h.x - v.x, h.height), o, DIM);
    fill(
        canvas,
        Rect::new(h.right(), h.y, v.right() - h.right(), h.height),
        o,
        DIM,
    );
}

fn draw_eraser_preview(canvas: &mut Pixmap, center: Point, radius: f32, o: Point) {
    let (cx, cy) = ((center.x - o.x) as f32, (center.y - o.y) as f32);
    let Some(circle) = PathBuilder::from_circle(cx, cy, radius) else {
        return;
    };
    let t = Transform::identity();
    canvas.fill_path(
        &circle,
        &paint(Color::rgba(255, 255, 255, 56), true),
        FillRule::Winding,
        t,
        None,
    );
    let outer = Stroke {
        width: 2.0,
        ..Stroke::default()
    };
    canvas.stroke_path(
        &circle,
        &paint(Color::rgba(255, 255, 255, 220), true),
        &outer,
        t,
        None,
    );
    let inner = Stroke {
        width: 1.0,
        dash: StrokeDash::new(vec![1.0, 1.0], 0.0),
        ..Stroke::default()
    };
    canvas.stroke_path(
        &circle,
        &paint(Color::rgba(30, 30, 30, 200), true),
        &inner,
        t,
        None,
    );
}

/// The text is drawn exactly where it will be committed.
fn draw_text_editor(canvas: &mut Pixmap, overlay: &Overlay, o: Point) {
    let (Some(edit), Some(rect)) = (overlay.text_edit(), overlay.text_rect()) else {
        return;
    };
    fill(canvas, rect, o, Color::WHITE);
    outline(canvas, rect, o, Color::rgb(122, 122, 122), 1.0, None);
    let px = metrics::TEXT_FONT_PX * edit.scale;
    let (x, y) = ((edit.at.x - o.x) as f32, (edit.at.y - o.y) as f32);
    if let Some(path) = font::text_path(&edit.text, px, x, y) {
        canvas.fill_path(
            &path,
            &paint(edit.color, true),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let before = edit.text.get(..edit.caret).unwrap_or("");
    let caret_x = (x + font::measure(before, px).0 - font::leading_padding(px)).round();
    let caret_w = edit.scale.round().max(1.0);
    let margin = (3.0 * edit.scale).round();
    if let Some(r) = SkRect::from_xywh(
        caret_x,
        y + margin,
        caret_w,
        rect.height as f32 - 2.0 * margin,
    ) {
        canvas.fill_rect(r, &paint(Color::BLACK, false), Transform::identity(), None);
    }
}

/// The layers under the selection border: base, live element and dim,
/// exactly as if they were drawn in that order. Only what the selection
/// and the live element cover differs from the cached dimmed base.
fn draw_dimmed_base(
    canvas: &mut Pixmap,
    base: &Base,
    screenshot: &Pixmap,
    overlay: &Overlay,
    v: Rect,
) {
    let o = Point::new(v.x, v.y);
    let local = |r: Rect| r.offset(-o.x, -o.y);
    let plain = |canvas: &mut Pixmap, r: Rect| {
        let r = local(r);
        blit::copy_area(canvas, &base.plain, r, (r.x, r.y));
    };
    blit::copy_area(canvas, &base.dimmed, local(v), (0, 0));
    let selection = overlay.selection();
    if let Some(hole) = selection.map(|s| s.intersect(&v)).filter(|s| !s.is_empty()) {
        plain(canvas, hole);
    }
    if let Some(e) = overlay.live_element() {
        // Undimmed under the element, then dimmed again outside the
        // selection, so the element is dimmed like everything else.
        let area = reach(e).map_or(v, |r| r.intersect(&v));
        if !area.is_empty() {
            plain(canvas, area);
            draw_element(canvas, e, screenshot, o);
            draw_dim(canvas, area, selection, o);
        }
    }
}

/// Image-space area an element may paint, with room for stroke widths,
/// caps and arrow heads; `None` when it is not bounded by its points
/// (text, step markers).
fn reach(e: &Element) -> Option<Rect> {
    if matches!(e.tool, Tool::Text | Tool::Steps) {
        return None;
    }
    let first = *e.points.first()?;
    let bounds = e
        .points
        .iter()
        .fold(Rect::new(first.x, first.y, 1, 1), |r, p| {
            r.union(&Rect::new(p.x, p.y, 1, 1))
        });
    let room = metrics::HIGHLIGHTER_WIDTH + metrics::ARROW_HEAD_LENGTH + metrics::ARROW_HEAD_WIDTH;
    let margin = (room * e.scale).ceil() as i32 + 2;
    Some(bounds.inflate(margin, margin))
}

/// Paints the whole frame of `frame.viewport` onto `canvas` (the viewport
/// size). `base` comes from [`render_base`] for the same viewport.
pub fn draw_frame(
    canvas: &mut Pixmap,
    base: &Base,
    screenshot: &Pixmap,
    overlay: &Overlay,
    frame: &Frame<'_>,
) {
    let v = frame.viewport;
    let o = Point::new(v.x, v.y);

    if overlay.eyedropper() {
        // The eyedropper shows the plain screenshot, undimmed.
        let shot = Rect::new(0, 0, screenshot.width() as i32, screenshot.height() as i32);
        if v.intersect(&shot) != v {
            canvas.fill(tiny_skia::Color::BLACK);
        }
        blit::copy_area(canvas, screenshot, v, (0, 0));
    } else {
        draw_dimmed_base(canvas, base, screenshot, overlay, v);

        if let Some(sel) = overlay.selection().filter(|s| !s.is_empty()) {
            let sel = sel.intersect(&overlay.bounds());
            if overlay.move_mode() {
                outline(
                    canvas,
                    sel,
                    o,
                    Color::WHITE,
                    1.0,
                    StrokeDash::new(vec![1.0, 1.0], 0.0),
                );
            }
            outline(canvas, sel, o, BORDER, 2.0, None);
            for (_, h) in overlay.handles() {
                fill(canvas, h, o, Color::WHITE);
                outline(canvas, h, o, Color::BLACK, 1.0, None);
            }
        }
        if let Some((c, r)) = overlay.eraser_preview() {
            draw_eraser_preview(canvas, c, r, o);
        }
        draw_text_editor(canvas, overlay, o);

        if let Some(layout) = overlay
            .toolbar()
            .filter(|l| !l.rect.intersect(&v).is_empty())
        {
            toolbar::draw_toolbar(
                canvas,
                layout,
                o,
                overlay.hovered(),
                |i| overlay.is_active(i),
                overlay.color(),
            );
            if let Some(palette) = overlay.palette() {
                palette::draw_palette(canvas, palette, o, overlay.color());
            }
            let hovered = overlay
                .hovered()
                .and_then(|h| layout.buttons.iter().find(|(i, _)| *i == h));
            if let (Some(text), Some(&(_, r))) = (frame.tooltip, hovered) {
                toolbar::draw_tooltip(canvas, text, r, o, layout.scale);
            }
        }
    }

    let pointer = overlay.pointer().filter(|p| v.contains(*p));
    if let Some(p) = pointer {
        let scale = overlay.scale_at(p);
        if overlay.eyedropper() {
            lens::draw_lens(canvas, screenshot, p, o, scale, frame.color_format);
            // The hint sits at the bottom of the monitor under the pointer.
            lens::draw_hint(canvas, frame.hint, scale);
        }
        if let Cursor::Inverted(shape) = overlay.cursor() {
            let at = (p.x - o.x, p.y - o.y);
            if overlay.eyedropper() {
                cursor::draw_cursor(canvas, screenshot, (o.x, o.y), shape, at, scale);
            } else {
                cursor::draw_cursor(canvas, &base.plain, (0, 0), shape, at, scale);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::overlay::{Config, Screen};
    use crate::model::shortcuts::Bindings;
    use crate::model::toolbar::{ToolbarItem, ToolbarPosition};
    use tiny_skia::{PixmapPaint, PremultipliedColorU8};

    const MONITOR: Rect = Rect::new(300, 0, 300, 200);

    fn screenshot() -> Pixmap {
        let mut pm = Pixmap::new(600, 200).unwrap();
        for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
            let v = (i * 13 % 256) as u8;
            *px = PremultipliedColorU8::from_rgba(v, 255 - v, v / 3, 255).unwrap();
        }
        pm
    }

    fn model(tool: Tool) -> Overlay {
        let screen = |rect| Screen { rect, scale: 1.0 };
        Overlay::new(
            vec![screen(Rect::new(0, 0, 300, 200)), screen(MONITOR)],
            Config {
                reselect_on_outside_click: false,
                bindings: Bindings::default(),
                toolbar_items: ToolbarItem::all().collect(),
                toolbar_position: ToolbarPosition::Top,
                default_tool: tool,
                default_color: Color::RED,
                palette: crate::model::overlay::palette::DEFAULT_COLORS.to_vec(),
                max_history: 100,
            },
        )
    }

    /// The layers drawn one over another: what the frame must look like.
    fn layered(base: &Base, shot: &Pixmap, overlay: &Overlay) -> Pixmap {
        let o = Point::new(MONITOR.x, MONITOR.y);
        let mut c = Pixmap::new(MONITOR.width as u32, MONITOR.height as u32).unwrap();
        let t = Transform::identity();
        c.draw_pixmap(0, 0, base.plain.as_ref(), &PixmapPaint::default(), t, None);
        if let Some(e) = overlay.live_element() {
            draw_element(&mut c, e, shot, o);
        }
        draw_dim(&mut c, MONITOR, overlay.selection(), o);
        c
    }

    fn assert_same(overlay: &Overlay, case: &str) {
        let shot = screenshot();
        let base = render_base(&shot, overlay.committed_elements(), MONITOR).unwrap();
        let mut canvas = Pixmap::new(MONITOR.width as u32, MONITOR.height as u32).unwrap();
        draw_dimmed_base(&mut canvas, &base, &shot, overlay, MONITOR);
        let expected = layered(&base, &shot, overlay);
        let w = MONITOR.width as usize;
        let differing: Vec<(usize, usize)> = canvas
            .pixels()
            .iter()
            .zip(expected.pixels())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| (i % w, i / w))
            .take(5)
            .collect();
        assert!(
            differing.is_empty(),
            "{case}: the cached dim differs from drawing the layers at {differing:?} (selection {:?})",
            overlay.selection()
        );
    }

    #[test]
    fn dim_table_gives_the_blended_bytes() {
        let plain = screenshot();
        let mut blended = plain.clone();
        fill(
            &mut blended,
            Rect::new(0, 0, 600, 200),
            Point::new(0, 0),
            DIM,
        );
        let base = render_base(&plain, &[], Rect::new(0, 0, 600, 200)).unwrap();
        assert!(base.table.is_some());
        assert!(base.dimmed.data() == blended.data());
    }

    #[test]
    fn updating_a_base_equals_building_it_again() {
        let shot = screenshot();
        let mut o = model(Tool::Rectangle);
        let mut base = render_base(&shot, o.committed_elements(), MONITOR).unwrap();
        o.pointer_down(Point::new(310, 10));
        o.pointer_up(Point::new(590, 190));
        o.pointer_down(Point::new(320, 20));
        o.pointer_move(Point::new(500, 150));
        o.pointer_up(Point::new(500, 150));
        assert_eq!(o.committed_elements().len(), 1);
        base.update(&shot, o.committed_elements());
        let fresh = render_base(&shot, o.committed_elements(), MONITOR).unwrap();
        assert!(base.plain.data() == fresh.plain.data());
        assert!(base.dimmed.data() == fresh.dimmed.data());
    }

    #[test]
    fn cached_dim_matches_drawing_the_layers() {
        let mut o = model(Tool::Pen);
        assert_same(&o, "no selection");
        o.pointer_down(Point::new(250, 20));
        o.pointer_move(Point::new(420, 150));
        assert_same(&o, "selecting across monitors");
        o.pointer_up(Point::new(420, 150));
        assert_same(&o, "selected");
        for tool in [Tool::Pen, Tool::Highlighter, Tool::Arrow, Tool::Pixelate] {
            let mut o = model(tool);
            o.pointer_down(Point::new(320, 20));
            o.pointer_up(Point::new(420, 120));
            // Drawn from inside the selection to well outside it.
            o.pointer_down(Point::new(380, 60));
            o.pointer_move(Point::new(450, 90));
            o.pointer_move(Point::new(590, 190));
            assert!(o.live_element().is_some(), "{tool:?} draws");
            assert_same(&o, &format!("{tool:?} leaving the selection"));
        }
    }
}
