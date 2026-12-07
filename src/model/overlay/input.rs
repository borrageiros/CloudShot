//! Pointer and keyboard handling of the overlay.
//!
//! Priorities: docs/BEHAVIOUR.md § Overlay.

use super::palette::PaletteHit;
use super::picker::PickerPart;
use super::text::{EditKey, TextEdit};
use super::{Command, Drag, Overlay};
use crate::geom::Point;
use crate::model::annotation::{Element, Tool, metrics};
use crate::model::selection;
use crate::model::shortcuts::{Action, Shortcut};
use crate::model::toolbar::ToolbarItem;

/// Eraser re-applies only after the pointer moved more than this (px).
const ERASER_STEP: i32 = 2;

impl Overlay {
    /// Primary button pressed at `p` (image space).
    pub fn pointer_down(&mut self, p: Point) -> Option<Command> {
        self.pointer = Some(p);
        if self.eyedropper {
            return Some(Command::PickColor(p));
        }

        // Chrome first: palette, toolbar (actions fire on mouse-down), and
        // the text box itself.
        if let Some(pal) = &mut self.palette {
            match pal.hit(p) {
                Some(PaletteHit::Swatch(c)) => {
                    self.set_color(c);
                    return None;
                }
                Some(PaletteHit::Add) => {
                    pal.toggle_picker(self.color);
                    return None;
                }
                Some(PaletteHit::Picker(part)) => {
                    self.drag = Drag::Picking(part);
                    self.pick(part, p);
                    return None;
                }
                Some(PaletteHit::Panel) => return None,
                None => {}
            }
        }
        if let Some(item) = self.toolbar.as_ref().and_then(|t| t.hit(p)) {
            if item != ToolbarItem::Color {
                self.palette = None;
            }
            self.commit_text();
            return self.activate(item);
        }
        self.palette = None;
        if self.toolbar.as_ref().is_some_and(|t| t.contains(p)) {
            return None;
        }
        if self.text_rect().is_some_and(|r| r.contains(p)) {
            if let Some(t) = &mut self.text {
                t.caret = t.text.len();
            }
            return None;
        }

        let Some(sel) = self.selection else {
            self.start_selection(p);
            return None;
        };

        if self.move_mode {
            // In move mode a click outside does nothing: a stray click must
            // not discard the selection being positioned.
            if sel.contains(p) {
                self.commit_text();
                self.drag = Drag::Moving {
                    offset: Point::new(p.x - sel.x, p.y - sel.y),
                };
                self.hide_toolbar();
            }
            return None;
        }

        if let Some(handle) = selection::handle_at(&self.handles(), p) {
            self.commit_text();
            self.drag = Drag::Resizing { handle, last: p };
            self.hide_toolbar();
            return None;
        }

        if !self.config.reselect_on_outside_click || sel.contains(p) {
            self.commit_text();
            self.start_tool(p);
            return None;
        }

        self.start_selection(p);
        None
    }

    /// Pointer moved to `p`.
    pub fn pointer_move(&mut self, p: Point) {
        self.pointer = Some(p);
        match self.drag {
            Drag::None => {}
            Drag::Selecting { start } => {
                self.selection = Some(clamped(start, p, self.bounds));
            }
            Drag::Moving { offset } => {
                if let Some(sel) = self.selection {
                    let top_left = Point::new(p.x - offset.x, p.y - offset.y);
                    self.selection = Some(selection::move_to(sel, top_left, self.bounds));
                }
            }
            Drag::Resizing { handle, last } => {
                if let Some(sel) = self.selection {
                    let r = selection::resize(sel, handle, p.x - last.x, p.y - last.y, self.bounds);
                    self.selection = Some(r);
                }
                self.drag = Drag::Resizing { handle, last: p };
            }
            Drag::Erasing { last } => {
                if (p.x - last.x).abs() > ERASER_STEP || (p.y - last.y).abs() > ERASER_STEP {
                    self.erase(p);
                    self.drag = Drag::Erasing { last: p };
                }
            }
            Drag::Picking(part) => self.pick(part, p),
            Drag::Drawing => {
                if let Some(e) = self.annotations.last_mut() {
                    if e.tool == Tool::Pen {
                        e.push_pen_point(p);
                    } else {
                        e.set_end(p);
                    }
                }
            }
        }
    }

    /// Primary button released at `p`.
    pub fn pointer_up(&mut self, p: Point) {
        self.pointer = Some(p);
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Selecting { start } => {
                // A plain click gives a 10×10 selection, kept inside the image.
                let r = selection::from_drag(start, p);
                let r = selection::move_to(r, Point::new(r.x, r.y), self.bounds);
                self.selection = Some(selection::clamp_to(r, self.bounds));
                self.show_toolbar();
            }
            Drag::Moving { .. } | Drag::Resizing { .. } => self.show_toolbar(),
            Drag::Drawing => self.revision += 1,
            Drag::None | Drag::Erasing { .. } | Drag::Picking(_) => {}
        }
    }

    /// Drags a part of the open picker to `p`; the colour follows at once
    /// and the palette stays open.
    fn pick(&mut self, part: PickerPart, p: Point) {
        if let Some(picker) = self.palette.as_mut().and_then(|pal| pal.picker.as_mut()) {
            self.color = picker.drag(part, p);
        }
    }

    /// Pointer left every overlay window.
    pub fn pointer_left(&mut self) {
        self.pointer = None;
    }

    /// A key combination was pressed. Keys go to the text editor first.
    pub fn key(&mut self, pressed: &Shortcut) -> Option<Command> {
        if let Some(t) = &mut self.text {
            // While typing, the editor consumes every key, so Ctrl+C/V/Z do
            // not fire overlay actions.
            match pressed.key.as_str() {
                "Escape" => self.cancel_text(),
                "Enter" => self.commit_text(),
                key => {
                    if let Some(k) = EditKey::from_key(key) {
                        t.edit(k);
                    }
                }
            }
            return None;
        }

        let bindings = &self.config.bindings;
        let is = |a: Action| bindings.get(a) == Some(pressed);
        let has_selection = self.selection.is_some();

        if is(Action::ColorPicker) {
            self.eyedropper = true;
            self.hide_toolbar();
            return None;
        }
        if self.eyedropper && pressed.key == "Escape" && !pressed.has_modifiers() {
            return Some(Command::Close);
        }
        // Esc closes the palette first, as it would dismiss a colour dialog
        // without closing the overlay.
        if self.palette.is_some() && pressed.key == "Escape" && !pressed.has_modifiers() {
            self.palette = None;
            return None;
        }
        if is(Action::Cancel) {
            return Some(Command::Close);
        }
        if !self.eyedropper {
            for tool in Tool::ALL {
                if is(Action::Tool(tool)) {
                    if self.item_visible(ToolbarItem::Tool(tool)) {
                        self.set_tool(tool);
                    }
                    return None;
                }
            }
            if is(Action::MoveSelection) {
                if self.item_visible(ToolbarItem::Move) {
                    self.set_move_mode();
                }
                return None;
            }
        }
        for (action, command) in [
            (Action::Copy, Command::Copy),
            (Action::Save, Command::Save),
            (Action::Pin, Command::Pin),
        ] {
            if is(action) {
                return has_selection.then_some(command);
            }
        }
        if is(Action::Undo) {
            self.undo();
            return None;
        }
        for (action, command) in [
            (Action::Ocr, Command::Ocr),
            (Action::Translate, Command::Translate),
            (Action::Scp, Command::Scp),
        ] {
            if is(action) {
                return has_selection.then_some(command);
            }
        }
        None
    }

    /// Text typed (already composed by the OS / IME).
    pub fn text_input(&mut self, s: &str) {
        if let Some(t) = &mut self.text {
            t.insert(s);
        }
    }

    fn item_visible(&self, item: ToolbarItem) -> bool {
        self.config.toolbar_items.contains(&item)
    }

    /// Mouse-down outside everything: a new selection. The text editor is
    /// cancelled and the annotations are kept.
    fn start_selection(&mut self, p: Point) {
        self.cancel_text();
        self.hide_toolbar();
        self.selection = None;
        self.drag = Drag::Selecting { start: p };
    }

    fn start_tool(&mut self, p: Point) {
        let scale = self.scale_at(p);
        let color = self.color;
        match self.tool {
            Tool::Steps => {
                self.annotations.push(Element::step(p, 0, color, scale));
                self.revision += 1;
            }
            Tool::Text => self.text = Some(TextEdit::new(p, scale, color)),
            Tool::Eraser => {
                self.drag = Drag::Erasing { last: p };
                self.erase(p);
            }
            Tool::Pen => {
                self.annotations.push(Element::pen(vec![p], color, scale));
                self.drag = Drag::Drawing;
            }
            tool => {
                self.annotations
                    .push(Element::two_point(tool, p, p, color, scale));
                self.drag = Drag::Drawing;
            }
        }
    }

    fn erase(&mut self, p: Point) {
        let radius = metrics::ERASER_RADIUS * self.scale_at(p);
        if self.annotations.erase_at(p, f64::from(radius)) {
            self.revision += 1;
        }
    }
}

/// Live selection while dragging, clipped to the image.
fn clamped(a: Point, b: Point, bounds: crate::geom::Rect) -> crate::geom::Rect {
    crate::geom::Rect::from_points(a, b).intersect(&bounds)
}

#[cfg(test)]
mod tests {
    use super::super::{Config, Cursor, CursorShape, Screen};
    use super::*;
    use crate::geom::Rect;
    use crate::model::color::Color;
    use crate::model::overlay::palette::DEFAULT_COLORS;
    use crate::model::shortcuts::Bindings;
    use crate::model::toolbar::ToolbarPosition;

    fn overlay() -> Overlay {
        Overlay::new(
            vec![Screen {
                rect: Rect::new(0, 0, 1920, 1080),
                scale: 1.0,
            }],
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

    fn select(o: &mut Overlay, a: (i32, i32), b: (i32, i32)) {
        o.pointer_down(Point::new(a.0, a.1));
        o.pointer_move(Point::new(b.0, b.1));
        o.pointer_up(Point::new(b.0, b.1));
    }

    fn key(o: &mut Overlay, s: &str) -> Option<Command> {
        o.key(&s.parse().unwrap())
    }

    #[test]
    fn drag_selects_and_shows_toolbar() {
        let mut o = overlay();
        select(&mut o, (500, 400), (100, 100));
        assert_eq!(o.selection(), Some(Rect::new(100, 100, 400, 300)));
        assert!(o.toolbar().is_some());
        assert_eq!(o.handles().len(), 8);
    }

    #[test]
    fn click_gives_min_selection_inside_the_image() {
        let mut o = overlay();
        select(&mut o, (1915, 1078), (1915, 1078));
        assert_eq!(o.selection(), Some(Rect::new(1910, 1070, 10, 10)));
    }

    #[test]
    fn pen_draws_inside_and_outside_click_reselects() {
        let mut o = overlay();
        select(&mut o, (100, 100), (500, 400));
        o.pointer_down(Point::new(200, 200));
        o.pointer_move(Point::new(250, 260));
        o.pointer_up(Point::new(250, 260));
        assert_eq!(o.elements().len(), 1);
        assert_eq!(o.elements()[0].points.len(), 2);
        assert!(o.live_element().is_none());
        assert_eq!(o.committed_elements().len(), 1);

        o.pointer_down(Point::new(800, 800));
        assert!(o.toolbar().is_none());
        assert!(o.is_selecting());
        assert_eq!(o.elements().len(), 1, "annotations survive a new selection");
    }

    #[test]
    fn tools_work_anywhere_when_reselect_is_off() {
        let mut o = overlay();
        o.config.reselect_on_outside_click = false;
        select(&mut o, (100, 100), (500, 400));
        o.set_tool(Tool::Rectangle);
        o.pointer_down(Point::new(800, 800));
        o.pointer_move(Point::new(900, 900));
        o.pointer_up(Point::new(900, 900));
        assert_eq!(
            o.elements()[0].points,
            vec![Point::new(800, 800), Point::new(900, 900)]
        );
        assert_eq!(o.selection(), Some(Rect::new(100, 100, 400, 300)));
    }

    #[test]
    fn resize_handle_and_move_mode() {
        let mut o = overlay();
        select(&mut o, (100, 100), (500, 400));
        // Bottom-right handle.
        o.pointer_down(Point::new(500, 400));
        o.pointer_move(Point::new(600, 450));
        o.pointer_up(Point::new(600, 450));
        assert_eq!(o.selection(), Some(Rect::new(100, 100, 500, 350)));

        o.set_move_mode();
        assert!(o.handles().is_empty());
        o.pointer_down(Point::new(5, 5));
        assert!(!o.is_selecting(), "move mode ignores clicks outside");
        o.pointer_down(Point::new(200, 200));
        o.pointer_move(Point::new(250, 220));
        o.pointer_up(Point::new(250, 220));
        assert_eq!(o.selection(), Some(Rect::new(150, 120, 500, 350)));
        assert_eq!(o.tool(), Tool::Pen);
    }

    #[test]
    fn live_element_is_not_committed_until_release() {
        let mut o = overlay();
        select(&mut o, (100, 100), (500, 400));
        let r0 = o.revision();
        o.set_tool(Tool::Arrow);
        o.pointer_down(Point::new(200, 200));
        o.pointer_move(Point::new(300, 300));
        assert!(o.live_element().is_some());
        assert!(o.committed_elements().is_empty());
        assert_eq!(o.revision(), r0);
        o.pointer_up(Point::new(300, 300));
        assert_eq!(o.committed_elements().len(), 1);
        assert!(o.revision() > r0);
    }

    #[test]
    fn steps_number_themselves_and_undo() {
        let mut o = overlay();
        select(&mut o, (100, 100), (500, 400));
        o.set_tool(Tool::Steps);
        o.pointer_down(Point::new(200, 200));
        o.pointer_down(Point::new(300, 200));
        assert_eq!(o.elements()[1].step, 2);
        key(&mut o, "Ctrl+Z");
        assert_eq!(o.elements().len(), 1);
    }

    #[test]
    fn eraser_removes_touched_elements() {
        let mut o = overlay();
        select(&mut o, (100, 100), (500, 400));
        o.set_tool(Tool::Steps);
        o.pointer_down(Point::new(200, 200));
        o.set_tool(Tool::Eraser);
        o.pointer_move(Point::new(205, 205));
        assert_eq!(o.eraser_preview(), Some((Point::new(205, 205), 12.0)));
        o.pointer_down(Point::new(205, 205));
        o.pointer_up(Point::new(205, 205));
        assert!(o.elements().is_empty());
    }

    #[test]
    fn text_tool_types_commits_and_cancels() {
        let mut o = overlay();
        select(&mut o, (100, 100), (500, 400));
        o.set_tool(Tool::Text);
        o.pointer_down(Point::new(150, 150));
        o.text_input(" hola ");
        // While typing, overlay shortcuts are consumed.
        assert_eq!(key(&mut o, "Ctrl+C"), None);
        key(&mut o, "Backspace");
        key(&mut o, "Enter");
        assert_eq!(o.elements()[0].text, "hola");

        o.pointer_down(Point::new(160, 260));
        o.text_input("bye");
        key(&mut o, "Escape");
        assert!(o.text_edit().is_none());
        assert_eq!(o.elements().len(), 1);

        // Clicking again with the text tool commits the open editor.
        o.pointer_down(Point::new(160, 300));
        o.text_input("one");
        o.pointer_down(Point::new(160, 350));
        assert_eq!(o.elements().len(), 2);
        assert!(o.text_edit().is_some());
    }

    #[test]
    fn keyboard_priorities() {
        let mut o = overlay();
        // Copy needs a selection.
        assert_eq!(key(&mut o, "Ctrl+C"), None);
        assert_eq!(key(&mut o, "Escape"), Some(Command::Close));
        select(&mut o, (100, 100), (500, 400));
        assert_eq!(key(&mut o, "Ctrl+C"), Some(Command::Copy));
        assert_eq!(key(&mut o, "Ctrl+R"), Some(Command::Ocr));
        assert_eq!(key(&mut o, "Ctrl+T"), Some(Command::Translate));
        key(&mut o, "R");
        assert_eq!(o.tool(), Tool::Rectangle);
        key(&mut o, "M");
        assert!(o.move_mode());
        // Hidden tools ignore their shortcut.
        o.config
            .toolbar_items
            .retain(|i| *i != ToolbarItem::Tool(Tool::Arrow));
        key(&mut o, "A");
        assert_ne!(o.tool(), Tool::Arrow);
    }

    #[test]
    fn eyedropper_mode() {
        let mut o = overlay();
        assert_eq!(key(&mut o, "Ctrl+V"), None);
        assert!(o.eyedropper());
        // Tool keys are off in eyedropper mode.
        key(&mut o, "R");
        assert_eq!(o.tool(), Tool::Pen);
        assert_eq!(
            o.pointer_down(Point::new(10, 20)),
            Some(Command::PickColor(Point::new(10, 20)))
        );
        assert_eq!(key(&mut o, "Escape"), Some(Command::Close));
    }

    #[test]
    fn toolbar_clicks_fire_on_mouse_down() {
        let mut o = overlay();
        select(&mut o, (100, 300), (500, 600));
        let rect_of = |o: &Overlay, item| {
            o.toolbar()
                .unwrap()
                .buttons
                .iter()
                .find(|(i, _)| *i == item)
                .unwrap()
                .1
        };
        let r = rect_of(&o, ToolbarItem::Tool(Tool::Highlighter));
        assert_eq!(o.pointer_down(Point::new(r.x + 5, r.y + 5)), None);
        assert_eq!(o.tool(), Tool::Highlighter);
        assert!(o.is_active(ToolbarItem::Tool(Tool::Highlighter)));

        let r = rect_of(&o, ToolbarItem::Copy);
        assert_eq!(
            o.pointer_down(Point::new(r.x + 5, r.y + 5)),
            Some(Command::Copy)
        );
    }

    #[test]
    fn palette_picks_a_colour() {
        let mut o = overlay();
        select(&mut o, (100, 300), (500, 600));
        let r = o
            .toolbar()
            .unwrap()
            .buttons
            .iter()
            .find(|(i, _)| *i == ToolbarItem::Color)
            .unwrap()
            .1;
        o.pointer_down(Point::new(r.x + 5, r.y + 5));
        let (c, sw) = o.palette().unwrap().swatches[5];
        o.pointer_down(Point::new(sw.x + 2, sw.y + 2));
        assert_eq!(o.color(), c);
        assert!(o.palette().is_none());
    }

    #[test]
    fn the_picker_sets_the_colour_while_dragging_and_stays_open() {
        let mut o = overlay();
        select(&mut o, (100, 300), (500, 600));
        o.activate(ToolbarItem::Color);
        let add = o.palette().unwrap().add;
        o.pointer_down(add.center());
        let area = o.palette().unwrap().picker.unwrap().area;
        // Left edge: no saturation, so white at the top.
        o.pointer_down(Point::new(area.x, area.y));
        assert_eq!(o.color(), Color::WHITE);
        assert_eq!(o.cursor(), Cursor::System);
        o.pointer_move(Point::new(area.right() + 50, area.bottom() + 50));
        assert_eq!(o.color(), Color::BLACK, "dragged past the corner");
        o.pointer_up(Point::new(0, 0));
        o.pointer_move(Point::new(area.x, area.y));
        assert_eq!(o.color(), Color::BLACK, "the drag ended");
        assert!(o.palette().is_some_and(|p| p.picker.is_some()));
    }

    #[test]
    fn cursors() {
        let mut o = overlay();
        o.pointer_move(Point::new(10, 10));
        assert_eq!(o.cursor(), Cursor::Inverted(CursorShape::Cross));
        select(&mut o, (100, 300), (500, 600));
        o.set_tool(Tool::Text);
        o.pointer_move(Point::new(200, 400));
        assert_eq!(o.cursor(), Cursor::Inverted(CursorShape::IBeam));
        let t = o.toolbar().unwrap().rect;
        o.pointer_move(Point::new(t.x + 1, t.y + 1));
        assert_eq!(o.cursor(), Cursor::System);
    }
}
