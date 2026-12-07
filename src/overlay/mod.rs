//! The capture overlay: one borderless window per monitor over a frozen
//! screenshot, all driven by one [`Overlay`] model.
//!
//! The model (`model::overlay`) holds
//! the behaviour and `render::overlay` draws it; this module feeds winit
//! input into the model in image space, presents frames and reports the
//! resulting [`Command`]s to the app.

mod keys;
mod monitors;
mod scene;
mod stats;
mod tooltip;
mod window;

use std::collections::HashMap;
use std::time::Instant;

use cloudshot::capture::Desktop;
use cloudshot::geom::{Point, Rect};
use cloudshot::model::annotation::Tool;
use cloudshot::model::color::ColorFormat;
use cloudshot::model::overlay::{Command, Config, Cursor, Overlay, Screen};
use cloudshot::model::toolbar::ToolbarItem;
use cloudshot::render::overlay::Frame;
use cloudshot::settings::Settings;
use tiny_skia::Pixmap;
use winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::ModifiersState;
use winit::monitor::MonitorHandle;
use winit::window::{CursorIcon, CustomCursor, Window, WindowId};

use crate::i18n::Catalog;
use crate::platform;
use monitors::OsMonitor;
use scene::Scene;
use stats::FrameStats;
use tooltip::Tooltip;
use window::MonitorWindow;

/// Frames slower than this are logged (performance diagnostics).
const SLOW_FRAME_MS: u128 = 100;

/// Overlay windows kept hidden between captures, where the platform can
/// hide and show them again (`platform::KEEP_OVERLAY_WINDOWS`): creating
/// one window per monitor is a large part of opening an overlay.
#[derive(Default)]
pub(crate) struct SpareWindows(Vec<MonitorWindow>);

impl SpareWindows {
    /// A parked window for `viewport` on `monitor`, if one fits.
    fn take(&mut self, monitor: &MonitorHandle, viewport: Rect) -> Option<MonitorWindow> {
        let i = self.0.iter().position(|w| w.fits(monitor, viewport))?;
        Some(self.0.swap_remove(i))
    }
}

/// An open overlay.
pub(crate) struct Session {
    model: Overlay,
    screenshot: Pixmap,
    windows: Vec<MonitorWindow>,
    tooltips: HashMap<ToolbarItem, String>,
    hint: String,
    color_format: ColorFormat,
    tooltip: Tooltip,
    /// Tooltip shown in the last frame, to redraw when it changes.
    shown_tooltip: Option<ToolbarItem>,
    modifiers: ModifiersState,
    /// Text of the last key press. Some IMEs also commit the plain text of
    /// a key they did not compose; that commit is dropped.
    last_key_text: Option<String>,
    /// Whether IME input is enabled (while the text editor is open).
    ime_allowed: bool,
    /// Transparent cursor shown while the overlay draws its own.
    hidden_cursor: CustomCursor,
    /// Whether the system cursor is hidden (set on every window).
    cursor_hidden: Option<bool>,
    /// A dialog of this overlay is open: input is ignored.
    busy: bool,
    /// What the windows last showed, apart from pointer-local drawing.
    scene: Option<Scene>,
    /// Pointer position the windows last showed.
    last_pointer: Option<Point>,
    /// Frame timings, logged when the overlay closes.
    stats: FrameStats,
}

impl Session {
    /// Opens one window per captured monitor.
    pub(crate) fn open(
        event_loop: &ActiveEventLoop,
        desktop: Desktop,
        settings: &Settings,
        catalog: &Catalog,
        spare: &mut SpareWindows,
    ) -> Result<Self, String> {
        let started = Instant::now();
        let Desktop { image, monitors } = desktop;
        // Takes the capture's buffer: a desktop is tens of megabytes.
        let screenshot =
            cloudshot::render::pixmap_from_rgba_vec(image.width, image.height, image.rgba)
                .ok_or("the screenshot is empty or malformed")?;

        let handles: Vec<_> = event_loop.available_monitors().collect();
        let os: Vec<OsMonitor> = handles
            .iter()
            .map(|h| OsMonitor {
                name: h.name(),
                x: h.position().x,
                y: h.position().y,
            })
            .collect();
        let pairs = monitors::pair(&monitors, &os);

        let title = catalog.t("app.name");
        let hidden_cursor = event_loop.create_custom_cursor(
            CustomCursor::from_rgba(vec![0; 8 * 8 * 4], 8, 8, 0, 0)
                .map_err(|e| format!("cannot build the hidden cursor: {e}"))?,
        );
        let mut windows = Vec::new();
        let mut screens = Vec::new();
        let mut reused = 0;
        for (m, slot) in monitors.iter().zip(pairs) {
            let Some(handle) = slot.and_then(|j| handles.get(j)) else {
                tracing::warn!(monitor = %m.name, "no window-system monitor matches; skipped");
                continue;
            };
            let window = match spare.take(handle, m.rect) {
                Some(mut w) => {
                    w.reuse(&hidden_cursor);
                    reused += 1;
                    w
                }
                None => MonitorWindow::open(event_loop, handle, m.rect, &title, &hidden_cursor)?,
            };
            windows.push(window);
            screens.push(Screen {
                rect: m.rect,
                scale: m.scale,
            });
        }
        // Left over: the monitors changed since they were made.
        spare.0.clear();
        if windows.is_empty() {
            return Err("no monitor to show the overlay on".into());
        }
        tracing::info!(windows = windows.len(), reused, "overlay opened");

        let mut session = Self {
            model: Overlay::new(screens, config(settings)),
            screenshot,
            windows,
            tooltips: tooltips(settings, catalog),
            hint: catalog.t("overlay.eyedropper_hint"),
            color_format: settings.color_format,
            tooltip: Tooltip::default(),
            shown_tooltip: None,
            modifiers: ModifiersState::empty(),
            last_key_text: None,
            ime_allowed: false,
            hidden_cursor,
            // The windows start with the hidden cursor.
            cursor_hidden: Some(true),
            busy: false,
            scene: None,
            last_pointer: None,
            stats: FrameStats::default(),
        };
        // Draw the cursor before the mouse moves, where the OS can tell.
        if let Some(p) = platform::cursor_position()
            .and_then(|pos| session.windows.iter().find_map(|w| w.desktop_to_image(pos)))
        {
            session.model.pointer_move(p);
            session.last_pointer = Some(p);
        }
        // First frames right away: the windows are shown as they are drawn.
        for i in 0..session.windows.len() {
            session.draw(i);
        }
        if let Some(first) = session.windows.first() {
            first.window().focus_window();
        }
        tracing::info!(elapsed_ms = started.elapsed().as_millis(), "overlay shown");
        Ok(session)
    }

    /// Whether `id` is one of this overlay's windows.
    pub(crate) fn owns(&self, id: WindowId) -> bool {
        self.windows.iter().any(|w| w.id() == id)
    }

    /// Handles an event of one of its windows.
    pub(crate) fn window_event(&mut self, id: WindowId, event: WindowEvent) -> Option<Command> {
        let index = self.windows.iter().position(|w| w.id() == id)?;
        if self.busy && !matches!(event, WindowEvent::RedrawRequested) {
            return None;
        }
        let mut command = None;
        match event {
            WindowEvent::RedrawRequested => self.draw(index),
            WindowEvent::CloseRequested => command = Some(Command::Close),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let p = self.windows[index].to_image(position);
                self.model.pointer_move(p);
                self.changed();
            }
            WindowEvent::CursorLeft { .. } => {
                self.model.pointer_left();
                self.changed();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(p) = self.model.pointer() {
                    match state {
                        ElementState::Pressed => command = self.model.pointer_down(p),
                        ElementState::Released => self.model.pointer_up(p),
                    }
                    self.changed();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                if let Some(shortcut) = keys::shortcut(&event, self.modifiers) {
                    command = self.model.key(&shortcut);
                }
                self.last_key_text = event.text.as_ref().map(ToString::to_string);
                if self.model.text_edit().is_some()
                    && types_text(self.modifiers)
                    && let Some(text) = &event.text
                {
                    self.model.text_input(text);
                }
                self.changed();
            }
            WindowEvent::Ime(ime) => {
                if let Ime::Commit(text) = ime
                    && self.last_key_text.take().as_deref() != Some(text.as_str())
                {
                    self.model.text_input(&text);
                }
                self.changed();
            }
            _ => {}
        }
        command
    }

    /// Ignores input while a dialog or a worker of this overlay runs,
    /// showing the system `cursor` instead of the drawn one.
    pub(crate) fn begin_busy(&mut self, cursor: CursorIcon) {
        self.busy = true;
        for w in &self.windows {
            w.window().set_cursor(cursor);
        }
        self.cursor_hidden = Some(false);
        // No drawn cursor next to the system one.
        self.model.pointer_left();
        self.redraw_all();
    }

    /// Takes input again; the drawn cursor returns with the next move.
    pub(crate) fn end_busy(&mut self) {
        self.busy = false;
        self.cursor_hidden = None;
        self.changed();
    }

    /// The selection as an image, with or without annotations.
    pub(crate) fn export(&self, include_annotations: bool) -> Option<Pixmap> {
        let selection = self.model.selection()?;
        cloudshot::render::render_selection(
            &self.screenshot,
            selection,
            self.model.elements(),
            include_annotations,
        )
    }

    /// The colour at `p`, formatted as the settings ask: the format name
    /// and the value.
    pub(crate) fn color_text(&self, p: Point) -> Option<(&'static str, String)> {
        let color = cloudshot::render::lens::color_at(&self.screenshot, p)?;
        Some((self.color_format.as_str(), color.format(self.color_format)))
    }

    /// The window showing the selection (or the first one): parent of the
    /// overlay's dialogs.
    pub(crate) fn main_window(&self) -> Option<&Window> {
        let center = self.model.selection().map(|r| r.center());
        center
            .and_then(|c| self.windows.iter().find(|w| w.viewport().contains(c)))
            .or_else(|| self.windows.first())
            .map(MonitorWindow::window)
    }

    /// The monitor showing the selection.
    pub(crate) fn monitor(&self) -> Option<MonitorHandle> {
        self.main_window().and_then(Window::current_monitor)
    }

    /// When the overlay next needs a redraw on its own (tooltip timers).
    pub(crate) fn next_wakeup(&self) -> Option<Instant> {
        self.tooltip.next_change(Instant::now())
    }

    /// Called when [`Session::next_wakeup`] is reached.
    pub(crate) fn wake(&mut self) {
        if self.tooltip.visible(Instant::now()) != self.shown_tooltip {
            self.redraw_all();
        }
    }

    /// The model state changed: update the window state and redraw.
    fn changed(&mut self) {
        self.tooltip.hover(self.model.hovered(), Instant::now());
        let hidden = matches!(self.model.cursor(), Cursor::Inverted(_));
        if self.cursor_hidden != Some(hidden) {
            for w in &self.windows {
                if hidden {
                    w.window().set_cursor(self.hidden_cursor.clone());
                } else {
                    w.window().set_cursor(CursorIcon::Default);
                }
            }
            self.cursor_hidden = Some(hidden);
        }
        let editing = self.model.text_edit().is_some();
        if editing != self.ime_allowed {
            for w in &self.windows {
                w.window().set_ime_allowed(editing);
            }
            self.ime_allowed = editing;
        }
        let scene = Scene::of(&self.model);
        let pointer = self.model.pointer();
        if self.scene.as_ref() == Some(&scene) {
            for w in &self.windows {
                if scene::near_pointer(w.viewport(), self.last_pointer, pointer) {
                    w.window().request_redraw();
                }
            }
        } else {
            self.scene = Some(scene);
            self.redraw_all();
        }
        self.last_pointer = pointer;
    }

    fn redraw_all(&self) {
        for w in &self.windows {
            w.window().request_redraw();
        }
    }

    fn draw(&mut self, index: usize) {
        let visible = self.tooltip.visible(Instant::now());
        self.shown_tooltip = visible;
        let tooltip = visible
            .and_then(|i| self.tooltips.get(&i))
            .map(String::as_str);
        let Some(w) = self.windows.get_mut(index) else {
            return;
        };
        let frame = Frame {
            viewport: w.viewport(),
            tooltip,
            hint: &self.hint,
            color_format: self.color_format,
        };
        match w.draw(&self.screenshot, &self.model, &frame) {
            Ok(timing) => {
                self.stats.add(timing);
                let total = timing.total();
                if total.as_millis() > SLOW_FRAME_MS {
                    tracing::warn!(
                        window = index,
                        render_ms = timing.render.as_millis(),
                        present_ms = timing.present.as_millis(),
                        "slow overlay frame"
                    );
                }
            }
            Err(e) => tracing::warn!(error = %e, "cannot draw the overlay"),
        }
    }

    /// Closes the overlay: logs its frame timings and parks its windows in
    /// `spare` where the platform allows it, else destroys them.
    pub(crate) fn close(self, spare: &mut SpareWindows) {
        self.stats.log();
        if platform::KEEP_OVERLAY_WINDOWS {
            for mut w in self.windows {
                w.park();
                spare.0.push(w);
            }
        }
    }
}

/// Whether a key press with these modifiers types its text. Ctrl and Meta
/// combinations are commands (winit still reports their text); Ctrl+Alt is
/// AltGr on Windows and Alt alone is Option on macOS, both type characters.
fn types_text(m: ModifiersState) -> bool {
    !m.super_key() && (!m.control_key() || m.alt_key())
}

/// Overlay settings from the app settings.
fn config(s: &Settings) -> Config {
    Config {
        reselect_on_outside_click: s.reselect_on_outside_click,
        bindings: s.shortcuts.clone(),
        // Upload also needs a usable provider (SCP: a host).
        toolbar_items: ToolbarItem::all()
            .filter(|i| s.toolbar_item_visible(*i))
            .filter(|i| *i != ToolbarItem::Scp || s.upload_ready())
            .collect(),
        toolbar_position: s.toolbar_position,
        default_tool: s.default_tool,
        default_color: s.default_color,
        palette: s.palette.clone(),
        max_history: s.max_history,
    }
}

/// Localised `Label (Shortcut)` texts of every button.
fn tooltips(s: &Settings, catalog: &Catalog) -> HashMap<ToolbarItem, String> {
    ToolbarItem::all()
        .map(|item| {
            let label = catalog.t(label_key(item));
            let shortcut = item.action().and_then(|a| s.shortcuts.get(a));
            let text = match shortcut {
                Some(sc) => catalog.t_args(
                    "toolbar.tooltip",
                    &[
                        ("label", &label),
                        ("shortcut", &sc.label(platform::KEY_STYLE)),
                    ],
                ),
                None => label,
            };
            (item, text)
        })
        .collect()
}

fn label_key(item: ToolbarItem) -> &'static str {
    match item {
        ToolbarItem::Tool(Tool::Pen) => "toolbar.pen",
        ToolbarItem::Tool(Tool::Eraser) => "toolbar.eraser",
        ToolbarItem::Tool(Tool::Rectangle) => "toolbar.rectangle",
        ToolbarItem::Tool(Tool::FilledRectangle) => "toolbar.filled_rectangle",
        ToolbarItem::Tool(Tool::Pixelate) => "toolbar.pixelate",
        ToolbarItem::Tool(Tool::Arrow) => "toolbar.arrow",
        ToolbarItem::Tool(Tool::Highlighter) => "toolbar.highlighter",
        ToolbarItem::Tool(Tool::Line) => "toolbar.line",
        ToolbarItem::Tool(Tool::Steps) => "toolbar.steps",
        ToolbarItem::Tool(Tool::Text) => "toolbar.text",
        ToolbarItem::Move => "toolbar.move",
        ToolbarItem::Color => "toolbar.color",
        ToolbarItem::Undo => "toolbar.undo",
        ToolbarItem::Copy => "toolbar.copy",
        ToolbarItem::Save => "toolbar.save",
        ToolbarItem::Ocr => "toolbar.ocr",
        ToolbarItem::Translate => "toolbar.translate",
        ToolbarItem::Scp => "toolbar.scp",
        ToolbarItem::Pin => "toolbar.pin",
        ToolbarItem::Close => "toolbar.close",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_has_a_localised_label_and_tooltip() {
        let settings = Settings::default();
        for lang in ["en", "es"] {
            let catalog = Catalog::new(Some(lang), None);
            let tips = tooltips(&settings, &catalog);
            for item in ToolbarItem::all() {
                let label = catalog.t(label_key(item));
                assert_ne!(label, label_key(item), "{lang}: missing {item:?}");
                assert!(tips[&item].starts_with(&label));
            }
        }
        let en = Catalog::new(Some("en"), None);
        let tips = tooltips(&settings, &en);
        assert_eq!(tips[&ToolbarItem::Copy], "Copy (Ctrl+C)");
        assert_eq!(tips[&ToolbarItem::Color], "Color");
    }

    #[test]
    fn command_modifiers_do_not_type() {
        assert!(types_text(ModifiersState::empty()));
        assert!(types_text(ModifiersState::SHIFT));
        assert!(types_text(ModifiersState::CONTROL | ModifiersState::ALT));
        assert!(types_text(ModifiersState::ALT));
        assert!(!types_text(ModifiersState::CONTROL));
        assert!(!types_text(ModifiersState::SUPER));
    }

    #[test]
    fn upload_shows_with_quax_or_an_scp_host() {
        let mut s = Settings::default();
        assert!(config(&s).toolbar_items.contains(&ToolbarItem::Scp));
        s.upload_provider = cloudshot::settings::UploadProvider::Scp;
        assert!(!config(&s).toolbar_items.contains(&ToolbarItem::Scp));
        s.scp.host = "server".into();
        assert!(config(&s).toolbar_items.contains(&ToolbarItem::Scp));
        s.hidden_toolbar_items.push(ToolbarItem::Pin);
        assert!(!config(&s).toolbar_items.contains(&ToolbarItem::Pin));
    }
}
