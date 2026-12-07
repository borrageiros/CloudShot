//! Toolbar icons, drawn in code.
//!
//! One outline style for every icon: shapes on a 24-unit grid (SVG path
//! data, centre at 12, 12) shown 18 px wide at scale 1.0, all stroked with
//! the same width, round caps and round joins. Fills are used only where
//! the meaning needs them (filled rectangle, pixelate cells, the current
//! colour). [`draw_icon`] applies the button centre and the monitor scale
//! through the transform.

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, Pixmap, Stroke, Transform};

use crate::model::annotation::Tool;
use crate::model::color::Color;
use crate::model::toolbar::ToolbarItem;
use crate::render::path_data;

/// Icon colour when the button is active.
pub const ACTIVE: Color = Color::WHITE;
/// Icon colour otherwise.
pub const NORMAL: Color = Color::rgb(210, 210, 210);

/// Size of the drawing grid of an icon.
const GRID: f32 = 24.0;
/// Width of an icon on screen at scale 1.0.
const SIZE: f32 = 18.0;
/// Stroke width in grid units (1.6875 px at scale 1.0).
const STROKE: f32 = 2.25;
/// Alpha of the soft fills (filled rectangle, pixelate cells).
const SOFT_FILL: u8 = 110;

/// What one icon draws, in grid units.
struct Shape {
    /// Outlines, stroked.
    strokes: &'static [&'static str],
    /// Areas filled with the icon colour at [`SOFT_FILL`], under the strokes.
    soft: &'static [&'static str],
}

const fn outline(strokes: &'static [&'static str]) -> Shape {
    Shape { strokes, soft: &[] }
}

/// The colour swatch circle of the Color button.
const SWATCH: &str = "M12 3.5 A8.5 8.5 0 0 1 12 20.5 A8.5 8.5 0 0 1 12 3.5 Z";

fn shape(item: ToolbarItem) -> Shape {
    match item {
        ToolbarItem::Tool(Tool::Pen) => outline(&[
            "M4 20 L5 15 L15.5 4.5 Q17.5 2.5 19.5 4.5 Q21.5 6.5 19.5 8.5 L9 19 Z",
            "M13.5 6.5 L17.5 10.5",
        ]),
        ToolbarItem::Tool(Tool::Eraser) => outline(&[
            "M7 20 L3.6 16.6 Q2.2 15.2 3.6 13.8 L13 4.4 Q14.4 3 15.8 4.4 \
             L20.6 9.2 Q22 10.6 20.6 12 L12.6 20 Z",
            "M8.5 8.9 L16.1 16.5",
            "M12.6 20 H21",
        ]),
        ToolbarItem::Tool(Tool::Rectangle) => outline(&[RECT]),
        ToolbarItem::Tool(Tool::FilledRectangle) => Shape {
            strokes: &[RECT],
            soft: &[RECT],
        },
        ToolbarItem::Tool(Tool::Pixelate) => Shape {
            strokes: &["M6 3 H18 Q21 3 21 6 V18 Q21 21 18 21 H6 Q3 21 3 18 V6 Q3 3 6 3 Z"],
            soft: &[
                "M9 3 H15 V9 H9 Z",
                "M3 9 H9 V15 H3 Z",
                "M15 9 H21 V15 H15 Z",
                "M9 15 H15 V21 H9 Z",
            ],
        },
        ToolbarItem::Tool(Tool::Arrow) => outline(&["M5 19 L19 5", "M9 5 H19 V15"]),
        ToolbarItem::Tool(Tool::Highlighter) => outline(&[
            "M9 11 L3 17 V20 H12 L15 17",
            "M21 11 L16.4 15.6 Q15 17 13.6 15.6 L8.4 10.4 Q7 9 8.4 7.6 L13 3",
        ]),
        ToolbarItem::Tool(Tool::Line) => outline(&[
            "M7.5 16.5 L16.5 7.5",
            "M3.5 18.5 A2 2 0 1 0 7.5 18.5 A2 2 0 1 0 3.5 18.5 Z",
            "M16.5 5.5 A2 2 0 1 0 20.5 5.5 A2 2 0 1 0 16.5 5.5 Z",
        ]),
        ToolbarItem::Tool(Tool::Steps) => outline(&[
            "M12 3 A9 9 0 0 1 12 21 A9 9 0 0 1 12 3 Z",
            "M9.75 9.5 L12.5 7.5 V16.5",
        ]),
        ToolbarItem::Tool(Tool::Text) => outline(&["M5 7.5 V5 H19 V7.5", "M12 5 V19", "M9 19 H15"]),
        ToolbarItem::Move => outline(&[
            "M12 3 V21",
            "M3 12 H21",
            "M9 6 L12 3 L15 6",
            "M9 18 L12 21 L15 18",
            "M6 9 L3 12 L6 15",
            "M18 9 L21 12 L18 15",
        ]),
        ToolbarItem::Color => outline(&[SWATCH]),
        ToolbarItem::Undo => outline(&["M9 14 L4 9 L9 4", "M4 9 H14.5 A5.5 5.5 0 0 1 14.5 20 H11"]),
        ToolbarItem::Copy => outline(&[
            "M10 8 H19 Q21 8 21 10 V19 Q21 21 19 21 H10 Q8 21 8 19 V10 Q8 8 10 8 Z",
            "M16 8 V5 Q16 3 14 3 H5 Q3 3 3 5 V14 Q3 16 5 16 H8",
        ]),
        ToolbarItem::Save => outline(&[
            "M5 3 H16 L21 8 V19 Q21 21 19 21 H5 Q3 21 3 19 V5 Q3 3 5 3 Z",
            "M7 3 V8 H14",
            "M7 21 V14 H17 V21",
        ]),
        ToolbarItem::Ocr => outline(&[
            "M3 8 V5 Q3 3 5 3 H8",
            "M16 3 H19 Q21 3 21 5 V8",
            "M21 16 V19 Q21 21 19 21 H16",
            "M8 21 H5 Q3 21 3 19 V16",
            "M8 9 H16",
            "M8 12 H16",
            "M8 15 H13",
        ]),
        ToolbarItem::Translate => outline(&[
            "M3 17 L7.25 5 L11.5 17",
            "M4.6 12.6 H9.9",
            "M15 9 H19 Q21 9 21 11 V16 Q21 18 19 18 H18.5 V21 L15.5 18 H15 Q13 18 13 16 V11 Q13 9 15 9 Z",
            "M16 13.5 H18",
        ]),
        ToolbarItem::Scp => outline(&[
            "M8 18 H7 A4.5 4.5 0 0 1 6.3 9.06 A6 6 0 0 1 17.7 9.5 A4.25 4.25 0 0 1 17 18 H16",
            "M12 12 V21",
            "M8.75 15.25 L12 12 L15.25 15.25",
        ]),
        ToolbarItem::Pin => outline(&[
            "M12 16 V21.5",
            "M8 3 H16",
            "M9.5 3 V9 L6 12.5 V16 H18 V12.5 L14.5 9 V3",
        ]),
        ToolbarItem::Close => outline(&["M6 6 L18 18", "M18 6 L6 18"]),
    }
}

/// The plain rectangle tools, rounded like the rest of the set.
const RECT: &str = "M5 5 H19 Q21 5 21 7 V17 Q21 19 19 19 H5 Q3 19 3 17 V7 Q3 5 5 5 Z";

fn paint(color: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(color.r, color.g, color.b, color.a);
    p.anti_alias = true;
    p
}

/// Draws the icon of `item` centred at (`cx`, `cy`) in canvas pixels.
/// `color` is the current drawing colour (Color button).
pub fn draw_icon(
    canvas: &mut Pixmap,
    item: ToolbarItem,
    cx: f32,
    cy: f32,
    scale: f32,
    active: bool,
    color: Color,
) {
    let icon = if active { ACTIVE } else { NORMAL };
    let unit = SIZE / GRID * scale;
    let t = Transform::from_translate(cx, cy)
        .pre_scale(unit, unit)
        .pre_translate(-GRID / 2.0, -GRID / 2.0);
    let fill = |canvas: &mut Pixmap, path: &Path, c: Color| {
        canvas.fill_path(path, &paint(c), FillRule::Winding, t, None);
    };
    let shape = shape(item);
    for d in shape.soft {
        if let Some(path) = path_data::parse(d) {
            fill(canvas, &path, icon.with_alpha(SOFT_FILL));
        }
    }
    if item == ToolbarItem::Color
        && let Some(path) = path_data::parse(SWATCH)
    {
        fill(canvas, &path, color.with_alpha(255));
    }
    let stroke = Stroke {
        width: STROKE,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    for d in shape.strokes {
        if let Some(path) = path_data::parse(d) {
            canvas.stroke_path(&path, &paint(icon), &stroke, t, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_path_parses_and_stays_on_the_grid() {
        for item in ToolbarItem::all() {
            let s = shape(item);
            assert!(!s.strokes.is_empty(), "{item:?} draws nothing");
            for d in s.strokes.iter().chain(s.soft) {
                let b = path_data::parse(d)
                    .unwrap_or_else(|| panic!("{item:?}: bad path {d}"))
                    .bounds();
                // Half a stroke of room on every side of the 24 grid.
                assert!(
                    b.left() >= 1.5 && b.top() >= 1.5 && b.right() <= 22.5 && b.bottom() <= 22.5,
                    "{item:?}: {d} leaves the grid ({b:?})"
                );
            }
        }
    }
}
