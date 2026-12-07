//! Capture overlay state machine: selection, tools, toolbar, palette, text
//! editor and eyedropper. Pure: the binary feeds input in image space and
//! acts on the returned [`Command`]s; the renderer reads the state.
//!
//! Behaviour: docs/BEHAVIOUR.md § Overlay. Input handling is in [`input`].

pub mod input;
pub mod palette;
pub mod picker;
pub mod text;

use crate::geom::{Point, Rect};
use crate::model::annotation::{Element, Tool, metrics};
use crate::model::color::Color;
use crate::model::history::Annotations;
use crate::model::selection::{self, Handle, ResizeCursor};
use crate::model::shortcuts::Bindings;
use crate::model::toolbar::{Layout, ToolbarItem, ToolbarPosition};
use palette::Palette;
use picker::PickerPart;
use text::TextEdit;

/// One monitor of the captured desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Area of the screenshot it shows (image space).
    pub rect: Rect,
    /// UI scale factor.
    pub scale: f32,
}

/// Settings the overlay needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Clicking outside the selection starts a new one; tools only work
    /// inside it.
    pub reselect_on_outside_click: bool,
    /// Keyboard shortcuts.
    pub bindings: Bindings,
    /// Visible toolbar buttons, in toolbar order.
    pub toolbar_items: Vec<ToolbarItem>,
    /// Preferred toolbar side.
    pub toolbar_position: ToolbarPosition,
    /// Initial tool.
    pub default_tool: Tool,
    /// Initial colour.
    pub default_color: Color,
    /// Colours of the palette, in display order.
    pub palette: Vec<Color>,
    /// Undo depth.
    pub max_history: usize,
}

/// Something the binary must do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Close the overlay without output.
    Close,
    /// Copy the selection, then close.
    Copy,
    /// Save the selection; close only if saved.
    Save,
    /// Pin the selection.
    Pin,
    /// OCR the selection.
    Ocr,
    /// OCR the selection, then translate the text.
    Translate,
    /// Upload the selection over SCP.
    Scp,
    /// Eyedropper click: copy the colour at this point, then close.
    PickColor(Point),
}

/// Software cursor shapes (drawn inverted over the screenshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    /// Crosshair.
    Cross,
    /// Arrow.
    Arrow,
    /// Text I-beam.
    IBeam,
    /// Four-way move arrows.
    Move,
    /// Resize arrows.
    Resize(ResizeCursor),
}

/// Which cursor to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    /// The inverted software cursor.
    Inverted(CursorShape),
    /// The normal OS arrow (over the toolbar, palette or text box).
    System,
}

/// Pointer drag in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drag {
    None,
    Selecting { start: Point },
    Moving { offset: Point },
    Resizing { handle: Handle, last: Point },
    Drawing,
    Erasing { last: Point },
    Picking(PickerPart),
}

/// The overlay state.
#[derive(Debug, Clone)]
pub struct Overlay {
    screens: Vec<Screen>,
    bounds: Rect,
    config: Config,
    selection: Option<Rect>,
    drag: Drag,
    tool: Tool,
    move_mode: bool,
    color: Color,
    annotations: Annotations,
    text: Option<TextEdit>,
    eyedropper: bool,
    palette: Option<Palette>,
    toolbar: Option<Layout>,
    pointer: Option<Point>,
    revision: u64,
}

impl Overlay {
    /// A fresh overlay over `screens` (non-empty for a real capture).
    pub fn new(screens: Vec<Screen>, config: Config) -> Self {
        let bounds = screens
            .iter()
            .fold(Rect::default(), |acc, s| acc.union(&s.rect));
        Self {
            screens,
            bounds,
            tool: config.default_tool,
            color: config.default_color,
            annotations: Annotations::new(config.max_history),
            config,
            selection: None,
            drag: Drag::None,
            move_mode: false,
            text: None,
            eyedropper: false,
            palette: None,
            toolbar: None,
            pointer: None,
            revision: 0,
        }
    }

    // --- Queries for the renderer and the binary ------------------------

    /// Current selection.
    pub fn selection(&self) -> Option<Rect> {
        self.selection
    }

    /// Whether the user is dragging out a new selection.
    pub fn is_selecting(&self) -> bool {
        matches!(self.drag, Drag::Selecting { .. })
    }

    /// Every annotation, including the one being drawn (for export).
    pub fn elements(&self) -> &[Element] {
        self.annotations.elements()
    }

    /// Annotations that are finished. Their look only changes when
    /// [`Overlay::revision`] does, so the renderer can cache them.
    pub fn committed_elements(&self) -> &[Element] {
        let all = self.annotations.elements();
        match self.drag {
            Drag::Drawing => &all[..all.len().saturating_sub(1)],
            _ => all,
        }
    }

    /// The annotation being dragged out, drawn on top every frame.
    pub fn live_element(&self) -> Option<&Element> {
        match self.drag {
            Drag::Drawing => self.annotations.elements().last(),
            _ => None,
        }
    }

    /// Changes whenever [`Overlay::committed_elements`] changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Selected tool.
    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// Move-selection mode.
    pub fn move_mode(&self) -> bool {
        self.move_mode
    }

    /// Drawing colour.
    pub fn color(&self) -> Color {
        self.color
    }

    /// Open text editor.
    pub fn text_edit(&self) -> Option<&TextEdit> {
        self.text.as_ref()
    }

    /// Eyedropper mode (undimmed screenshot, lens).
    pub fn eyedropper(&self) -> bool {
        self.eyedropper
    }

    /// Visible toolbar.
    pub fn toolbar(&self) -> Option<&Layout> {
        self.toolbar.as_ref()
    }

    /// Open palette.
    pub fn palette(&self) -> Option<&Palette> {
        self.palette.as_ref()
    }

    /// Last pointer position, if inside the overlay.
    pub fn pointer(&self) -> Option<Point> {
        self.pointer
    }

    /// Toolbar button under the pointer.
    pub fn hovered(&self) -> Option<ToolbarItem> {
        let p = self.pointer?;
        self.toolbar.as_ref()?.hit(p)
    }

    /// Whether a toolbar button shows as active.
    pub fn is_active(&self, item: ToolbarItem) -> bool {
        match item {
            ToolbarItem::Tool(t) => !self.move_mode && t == self.tool,
            ToolbarItem::Move => self.move_mode,
            ToolbarItem::Color => self.palette.is_some(),
            _ => false,
        }
    }

    /// Screenshot bounds.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Resize handles to draw: hidden while selecting, in move mode and when
    /// the selection is too small.
    pub fn handles(&self) -> Vec<(Handle, Rect)> {
        match self.selection {
            Some(sel) if !self.is_selecting() && !self.move_mode && !self.eyedropper => {
                let size = scaled(selection::HANDLE_SIZE, self.scale_at(sel.center()));
                selection::handles(sel, self.bounds, size)
            }
            _ => Vec::new(),
        }
    }

    /// Eraser preview circle (centre, radius in px).
    pub fn eraser_preview(&self) -> Option<(Point, f32)> {
        let p = self.pointer?;
        let usable = self.tool == Tool::Eraser
            && !self.move_mode
            && !self.eyedropper
            && self.selection.is_some()
            && self.cursor() != Cursor::System
            && matches!(self.drag, Drag::None | Drag::Erasing { .. });
        usable.then(|| (p, metrics::ERASER_RADIUS * self.scale_at(p)))
    }

    /// Cursor for the current pointer position and mode.
    pub fn cursor(&self) -> Cursor {
        use CursorShape as S;
        let Some(p) = self.pointer else {
            return Cursor::Inverted(S::Cross);
        };
        if self.eyedropper {
            return Cursor::Inverted(S::Cross);
        }
        match self.drag {
            Drag::Moving { .. } => return Cursor::Inverted(S::Move),
            Drag::Resizing { handle, .. } => return Cursor::Inverted(S::Resize(handle.cursor())),
            Drag::Selecting { .. } | Drag::Drawing => return Cursor::Inverted(S::Cross),
            Drag::Erasing { .. } => return Cursor::Inverted(S::Arrow),
            // A picker drag keeps the system arrow even off the palette.
            Drag::Picking(_) => return Cursor::System,
            Drag::None => {}
        }
        if self.over_chrome(p) {
            return Cursor::System;
        }
        let Some(sel) = self.selection else {
            return Cursor::Inverted(S::Cross);
        };
        if self.move_mode {
            return Cursor::Inverted(if sel.contains(p) { S::Move } else { S::Cross });
        }
        if let Some(h) = selection::handle_at(&self.handles(), p) {
            return Cursor::Inverted(S::Resize(h.cursor()));
        }
        if self.config.reselect_on_outside_click && !sel.contains(p) {
            return Cursor::Inverted(S::Cross);
        }
        Cursor::Inverted(match self.tool {
            Tool::Text => S::IBeam,
            Tool::Eraser => S::Arrow,
            _ => S::Cross,
        })
    }

    /// Scale of the monitor containing `p` (the first one otherwise).
    pub fn scale_at(&self, p: Point) -> f32 {
        self.screen_at(p).map_or(1.0, |s| s.scale)
    }

    // --- Mode changes ----------------------------------------------------

    /// Selects a tool (toolbar or shortcut). Leaves move mode and cancels
    /// the text editor.
    pub fn set_tool(&mut self, tool: Tool) {
        self.cancel_text();
        self.palette = None;
        self.move_mode = false;
        self.tool = tool;
    }

    /// Enters move mode. The tool resets to Pen, so leaving move mode does
    /// not resume a half-forgotten tool.
    pub fn set_move_mode(&mut self) {
        self.cancel_text();
        self.palette = None;
        self.move_mode = true;
        self.tool = Tool::Pen;
    }

    /// Sets the drawing colour (palette).
    pub fn set_color(&mut self, color: Color) {
        self.color = color;
        self.palette = None;
    }

    /// Removes the last annotation.
    pub fn undo(&mut self) {
        self.cancel_text();
        if self.annotations.undo() {
            self.revision += 1;
        }
    }

    /// Runs a toolbar button.
    pub fn activate(&mut self, item: ToolbarItem) -> Option<Command> {
        let output = |c| self.selection.is_some().then_some(c);
        match item {
            ToolbarItem::Tool(t) => self.set_tool(t),
            ToolbarItem::Move => self.set_move_mode(),
            ToolbarItem::Color => self.toggle_palette(),
            ToolbarItem::Undo => self.undo(),
            ToolbarItem::Copy => return output(Command::Copy),
            ToolbarItem::Save => return output(Command::Save),
            ToolbarItem::Ocr => return output(Command::Ocr),
            ToolbarItem::Translate => return output(Command::Translate),
            ToolbarItem::Scp => return output(Command::Scp),
            ToolbarItem::Pin => return output(Command::Pin),
            ToolbarItem::Close => return Some(Command::Close),
        }
        None
    }

    fn toggle_palette(&mut self) {
        if self.palette.take().is_some() {
            return;
        }
        let Some(layout) = &self.toolbar else { return };
        let Some((_, anchor)) = layout
            .buttons
            .iter()
            .find(|(i, _)| *i == ToolbarItem::Color)
        else {
            return;
        };
        let bounds = self
            .screen_at(anchor.center())
            .map_or(self.bounds, |s| s.rect);
        self.palette = Some(Palette::place(
            *anchor,
            &self.config.palette,
            self.color,
            bounds,
            layout.scale,
        ));
    }

    // --- Helpers shared with `input` --------------------------------------

    fn screen_at(&self, p: Point) -> Option<&Screen> {
        self.screens
            .iter()
            .find(|s| s.rect.contains(p))
            .or_else(|| self.screens.first())
    }

    /// Pointer over the toolbar, palette or text box.
    fn over_chrome(&self, p: Point) -> bool {
        self.toolbar.as_ref().is_some_and(|t| t.contains(p))
            || self.palette.as_ref().is_some_and(|pal| pal.contains(p))
            || self.text_rect().is_some_and(|r| r.contains(p))
    }

    /// Box of the open text editor, grown to fit the text.
    pub fn text_rect(&self) -> Option<Rect> {
        let t = self.text.as_ref()?;
        let width = crate::font::measure(&t.text, metrics::TEXT_FONT_PX * t.scale).0;
        Some(t.rect(width.ceil() as i32))
    }

    fn show_toolbar(&mut self) {
        let Some(sel) = self.selection else {
            self.toolbar = None;
            return;
        };
        // The toolbar fits inside the monitor of the selection centre, so
        // it never straddles two monitors.
        let screen = self.screen_at(sel.center()).copied();
        let (bounds, scale) = screen.map_or((self.bounds, 1.0), |s| (s.rect, s.scale));
        self.toolbar = Some(Layout::place(
            &self.config.toolbar_items,
            sel,
            bounds,
            self.config.toolbar_position,
            scale,
        ));
    }

    fn hide_toolbar(&mut self) {
        self.toolbar = None;
        self.palette = None;
    }

    fn commit_text(&mut self) {
        let Some(t) = self.text.take() else { return };
        if let Some(text) = t.committed_text() {
            self.annotations
                .push(Element::text(t.at, text, t.color, t.scale));
            self.revision += 1;
        }
    }

    fn cancel_text(&mut self) {
        self.text = None;
    }
}

fn scaled(v: i32, scale: f32) -> i32 {
    (v as f32 * scale).round() as i32
}
