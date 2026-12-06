//! One overlay window: covers one monitor, maps its pointer to image space
//! and presents frames with softbuffer.

use std::sync::Arc;
use std::time::Instant;

use cloudshot::geom::{Point, Rect};
use cloudshot::model::overlay::Overlay;
use cloudshot::render::overlay::{self as frame, Base, Frame};
use tiny_skia::Pixmap;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;
use winit::window::{CustomCursor, Window, WindowAttributes, WindowId};

use super::stats::FrameTiming;
use crate::platform;
use crate::present::{self, WindowSurface};

/// A window over one monitor.
pub(crate) struct MonitorWindow {
    window: Arc<Window>,
    surface: WindowSurface,
    /// Area of the screenshot it shows (image space).
    viewport: Rect,
    /// Screenshot + committed annotations, and the model revision it shows.
    base: Option<(u64, Base)>,
    /// The frame being drawn; released while the window is parked.
    canvas: Option<Pixmap>,
    /// The first frame was presented and the window shown.
    revealed: bool,
    /// Position and size of the monitor it was made for.
    monitor: (PhysicalPosition<i32>, PhysicalSize<u32>),
}

impl MonitorWindow {
    /// Creates the window over `monitor`, showing `viewport`.
    pub(crate) fn open(
        event_loop: &ActiveEventLoop,
        monitor: &MonitorHandle,
        viewport: Rect,
        title: &str,
        cursor: &CustomCursor,
    ) -> Result<Self, String> {
        // The system cursor is invisible from the start: the overlay draws
        // its own inverted cursor.
        let attrs = WindowAttributes::default()
            .with_cursor(cursor.clone())
            .with_title(title)
            .with_decorations(false)
            .with_resizable(false);
        let attrs = platform::overlay_window_attributes(attrs, monitor);
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| format!("cannot create the overlay window: {e}"))?,
        );
        platform::prepare_overlay_window(&window);
        let surface = present::surface(&window)?;
        Ok(Self {
            window,
            surface,
            viewport,
            base: None,
            canvas: None,
            revealed: false,
            monitor: (monitor.position(), monitor.size()),
        })
    }

    /// Whether this parked window can show `viewport` on `monitor`: the
    /// monitor layout has not changed since it was made.
    pub(crate) fn fits(&self, monitor: &MonitorHandle, viewport: Rect) -> bool {
        self.viewport == viewport && self.monitor == (monitor.position(), monitor.size())
    }

    /// Takes a parked window back for a new overlay. Like a new one, it is
    /// shown once its first frame is presented.
    pub(crate) fn reuse(&mut self, cursor: &CustomCursor) {
        self.window.set_cursor(cursor.clone());
        self.window.set_ime_allowed(false);
        platform::prepare_overlay_window(&self.window);
    }

    /// Hides the window between captures and frees its frame buffers; the
    /// window and its surface stay, which is what makes the next overlay
    /// open faster.
    pub(crate) fn park(&mut self) {
        platform::hide_overlay_window(&self.window);
        self.base = None;
        self.canvas = None;
        self.revealed = false;
    }

    /// The winit window.
    pub(crate) fn window(&self) -> &Window {
        &self.window
    }

    /// Area of the screenshot it shows.
    pub(crate) fn viewport(&self) -> Rect {
        self.viewport
    }

    /// Window id.
    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    /// Image-space point under a window position. The window may not be
    /// exactly the viewport size (scaling compositors), so map
    /// proportionally. Positions outside the window (a drag captured by
    /// this window) map outside the viewport.
    pub(crate) fn to_image(&self, pos: PhysicalPosition<f64>) -> Point {
        let size = self.window.inner_size();
        let (w, h) = (size.width.max(1) as f64, size.height.max(1) as f64);
        let v = self.viewport;
        Point::new(
            v.x + (pos.x * v.width as f64 / w).floor() as i32,
            v.y + (pos.y * v.height as f64 / h).floor() as i32,
        )
    }

    /// Image-space point under a desktop position (physical pixels), if
    /// this window covers it.
    pub(crate) fn desktop_to_image(&self, (x, y): (i32, i32)) -> Option<Point> {
        let origin = self.window.inner_position().ok()?;
        let size = self.window.inner_size();
        let (dx, dy) = (x - origin.x, y - origin.y);
        let inside = (0..size.width as i32).contains(&dx) && (0..size.height as i32).contains(&dy);
        inside.then(|| self.to_image(PhysicalPosition::new(f64::from(dx), f64::from(dy))))
    }

    /// Renders and presents one frame, and says how long each part took.
    pub(crate) fn draw(
        &mut self,
        screenshot: &Pixmap,
        model: &Overlay,
        f: &Frame<'_>,
    ) -> Result<FrameTiming, String> {
        let started = Instant::now();
        let revision = model.revision();
        if let Some((shown, base)) = &mut self.base {
            if *shown != revision {
                base.update(screenshot, model.committed_elements());
                *shown = revision;
            }
        } else {
            let base = frame::render_base(screenshot, model.committed_elements(), self.viewport)
                .ok_or("the viewport is outside the screenshot")?;
            self.base = Some((revision, base));
        }
        if self.canvas.is_none() {
            let (w, h) = (self.viewport.width.max(1), self.viewport.height.max(1));
            self.canvas = Some(
                Pixmap::new(w as u32, h as u32)
                    .ok_or_else(|| format!("invalid viewport {:?}", self.viewport))?,
            );
        }
        let (Some((_, base)), Some(canvas)) = (&self.base, &mut self.canvas) else {
            return Err("no base layer".into());
        };
        frame::draw_frame(canvas, base, screenshot, model, f);
        let rendered = Instant::now();
        // The first frame of a shown window is sent whole: what the window
        // showed before (a parked window's last capture) is not on screen.
        present::present(&mut self.surface, canvas, !self.revealed)?;
        let timing = FrameTiming {
            render: rendered.duration_since(started),
            present: rendered.elapsed(),
        };
        if !self.revealed {
            // Shown only now, so it never appears empty (Windows).
            platform::reveal_overlay_window(&self.window);
            self.revealed = true;
        }
        Ok(timing)
    }
}
