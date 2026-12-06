//! Decides which overlay windows need a new frame after an input event.
//!
//! Every window shows the same model, but most pointer moves only change
//! what is drawn around the pointer (software cursor, eraser ring, lens,
//! hint). Repainting every monitor on each move is too slow with several
//! large monitors, so only the windows near the old and new pointer are
//! repainted unless something global changed.

use cloudshot::geom::{Point, Rect};
use cloudshot::model::annotation::{Element, Tool};
use cloudshot::model::color::Color;
use cloudshot::model::overlay::Overlay;
use cloudshot::model::overlay::palette::Palette;
use cloudshot::model::overlay::text::TextEdit;
use cloudshot::model::toolbar::{Layout, ToolbarItem};

/// Room around the pointer that pointer-local drawing may cover across a
/// monitor edge (cursor, eraser ring), in image pixels.
const POINTER_REACH: i32 = 96;

/// Everything a frame shows that does not follow the pointer.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Scene {
    revision: u64,
    selection: Option<Rect>,
    live: Option<Element>,
    tool: Tool,
    move_mode: bool,
    color: Color,
    text: Option<TextEdit>,
    eyedropper: bool,
    toolbar: Option<Layout>,
    palette: Option<Palette>,
    hovered: Option<ToolbarItem>,
}

impl Scene {
    /// Snapshot of the model.
    pub(crate) fn of(model: &Overlay) -> Self {
        Self {
            revision: model.revision(),
            selection: model.selection(),
            live: model.live_element().cloned(),
            tool: model.tool(),
            move_mode: model.move_mode(),
            color: model.color(),
            text: model.text_edit().cloned(),
            eyedropper: model.eyedropper(),
            toolbar: model.toolbar().cloned(),
            palette: model.palette().cloned(),
            hovered: model.hovered(),
        }
    }
}

/// Whether a window showing `viewport` needs a new frame when only the
/// pointer moved from `before` to `after`.
pub(crate) fn near_pointer(viewport: Rect, before: Option<Point>, after: Option<Point>) -> bool {
    let reach = viewport.inflate(POINTER_REACH, POINTER_REACH);
    [before, after]
        .into_iter()
        .flatten()
        .any(|p| reach.contains(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cloudshot::model::overlay::palette::DEFAULT_COLORS;
    use cloudshot::model::overlay::{Config, Screen};
    use cloudshot::model::shortcuts::Bindings;
    use cloudshot::model::toolbar::ToolbarPosition;

    fn model() -> Overlay {
        Overlay::new(
            vec![
                Screen {
                    rect: Rect::new(0, 0, 1920, 1080),
                    scale: 1.0,
                },
                Screen {
                    rect: Rect::new(1920, 0, 1920, 1080),
                    scale: 1.0,
                },
            ],
            Config {
                reselect_on_outside_click: true,
                bindings: Bindings::default(),
                toolbar_items: ToolbarItem::all().collect(),
                toolbar_position: ToolbarPosition::Top,
                default_tool: Tool::Pen,
                default_color: Color::RED,
                palette: DEFAULT_COLORS.to_vec(),
                max_history: 100,
            },
        )
    }

    #[test]
    fn moving_the_pointer_alone_keeps_the_scene() {
        let mut m = model();
        let before = Scene::of(&m);
        m.pointer_move(Point::new(100, 100));
        m.pointer_move(Point::new(2500, 300));
        assert_eq!(Scene::of(&m), before);
    }

    #[test]
    fn dragging_a_selection_changes_the_scene() {
        let mut m = model();
        let before = Scene::of(&m);
        m.pointer_move(Point::new(100, 100));
        m.pointer_down(Point::new(100, 100));
        m.pointer_move(Point::new(400, 300));
        assert_ne!(Scene::of(&m), before);
    }

    #[test]
    fn only_monitors_near_the_pointer_are_repainted() {
        let left = Rect::new(0, 0, 1920, 1080);
        let right = Rect::new(1920, 0, 1920, 1080);
        let (a, b) = (Some(Point::new(100, 100)), Some(Point::new(500, 100)));
        assert!(near_pointer(left, a, b));
        assert!(!near_pointer(right, a, b));
        // Crossing the edge repaints both.
        let edge = Some(Point::new(1900, 100));
        assert!(near_pointer(right, edge, None));
        assert!(!near_pointer(right, None, None));
    }
}
