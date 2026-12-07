//! Floating window holding a pinned capture.
//!
//! Behaviour: docs/BEHAVIOUR.md § Actions, Pin. A normal, resizable window shown in the taskbar, always on top by
//! default, moved by dragging the image or the bar, closed with Esc.
//! Layout lives in `model::pin` and drawing in `render::pin`.

use std::sync::Arc;

use cloudshot::geom::Point;
use cloudshot::model::pin::{self, Press};
use cloudshot::render::pin::{draw_pin, label_width};
use tiny_skia::Pixmap;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::monitor::MonitorHandle;
use winit::window::{Icon, Window, WindowAttributes, WindowId, WindowLevel};

use crate::present::{self, WindowSurface};

/// Localised texts and icon of a pin window.
pub(crate) struct PinTexts {
    /// Window title ("Pinned capture").
    pub(crate) title: String,
    /// Check box label ("Always on top").
    pub(crate) on_top: String,
}

/// One pinned capture.
pub(crate) struct PinWindow {
    window: Arc<Window>,
    surface: WindowSurface,
    image: Pixmap,
    label: String,
    on_top: bool,
    /// A capture is in progress: stay below the overlay.
    suspended: bool,
    pointer: Option<PhysicalPosition<f64>>,
}

impl PinWindow {
    /// Opens a window for `image`, centred on `monitor`.
    pub(crate) fn open(
        event_loop: &ActiveEventLoop,
        image: Pixmap,
        monitor: Option<MonitorHandle>,
        texts: &PinTexts,
        icon: Option<Icon>,
    ) -> Result<Self, String> {
        let monitor = monitor
            .or_else(|| event_loop.primary_monitor())
            .or_else(|| event_loop.available_monitors().next());
        let scale = monitor.as_ref().map_or(1.0, |m| m.scale_factor() as f32);
        let area = monitor
            .as_ref()
            .map_or((1280, 720), |m| (m.size().width, m.size().height));
        let (w, h) = pin::initial_size((image.width(), image.height()), area, scale);
        let (min_w, min_h) = pin::min_size(scale);
        let mut attrs = WindowAttributes::default()
            .with_title(&texts.title)
            .with_inner_size(PhysicalSize::new(w, h))
            .with_min_inner_size(PhysicalSize::new(min_w, min_h))
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_window_icon(icon);
        // Sized and centred on the monitor of the selection, using its full
        // size: winit exposes neither the work area nor the global cursor
        // position.
        if let Some(m) = &monitor {
            let (mx, my) = (m.position().x, m.position().y);
            let x = mx + (area.0 as i32 - w as i32) / 2;
            let y = my + (area.1 as i32 - h as i32) / 2;
            attrs = attrs.with_position(PhysicalPosition::new(x, y));
        }
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| format!("cannot create the pin window: {e}"))?,
        );
        let surface = present::surface(&window)?;
        window.focus_window();
        window.request_redraw();
        Ok(Self {
            window,
            surface,
            image,
            label: texts.on_top.clone(),
            on_top: true,
            suspended: false,
            pointer: None,
        })
    }

    /// Window id.
    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    /// Pins drop "always on top" while a capture is in progress, so they
    /// do not cover the overlay, and get it back afterwards.
    pub(crate) fn set_capture_in_progress(&mut self, in_progress: bool) {
        self.suspended = in_progress;
        self.apply_level();
        tracing::info!(
            capture_in_progress = in_progress,
            on_top = self.on_top && !self.suspended,
            "pin level"
        );
    }

    fn apply_level(&self) {
        let level = if self.on_top && !self.suspended {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };
        self.window.set_window_level(level);
    }

    fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    /// Handles an event. Returns `true` when the window must close.
    pub(crate) fn window_event(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested => {
                tracing::info!(by = "window", "pin closed");
                return true;
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed()
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                tracing::info!(by = "escape", "pin closed");
                return true;
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => self.pointer = Some(position),
            WindowEvent::CursorLeft { .. } => self.pointer = None,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => self.press(),
            _ => {}
        }
        false
    }

    fn press(&mut self) {
        let Some(pos) = self.pointer else { return };
        let scale = self.scale();
        let p = Point::new(pos.x.floor() as i32, pos.y.floor() as i32);
        match pin::press(p, label_width(&self.label, scale), scale) {
            Press::ToggleOnTop => {
                self.on_top = !self.on_top;
                tracing::info!(on_top = self.on_top, "pin always on top changed");
                self.apply_level();
                self.window.request_redraw();
            }
            Press::Drag => {
                if let Err(e) = self.window.drag_window() {
                    tracing::debug!(error = %e, "cannot move the pin window");
                }
            }
        }
    }

    fn draw(&mut self) {
        let size = self.window.inner_size();
        let Some(mut canvas) = Pixmap::new(size.width.max(1), size.height.max(1)) else {
            return;
        };
        draw_pin(
            &mut canvas,
            &self.image,
            self.on_top,
            &self.label,
            self.scale(),
        );
        if let Err(e) = present::present(&mut self.surface, &canvas, false) {
            tracing::warn!(error = %e, "cannot draw the pin window");
        }
    }
}
