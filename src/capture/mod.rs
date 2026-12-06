//! Screen capture contract.
//!
//! Each platform implements [`Capturer`] in `src/platform`. Backends report
//! raw per-monitor captures in whatever units their OS uses; the pure
//! functions in [`layout`] turn them into one [`Desktop`] in **image space**
//! (physical pixels, origin at the top-left of the union of all monitors).
//! Keeping that maths here makes it testable on any machine.

pub mod layout;

use std::fmt;

use crate::geom::Point;
pub use crate::geom::Rect;

/// Straight RGBA8 image, rows tightly packed (no padding).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

impl Image {
    /// Wraps an RGBA buffer. `None` if its length does not match the size.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        (rgba.len() == byte_len(width, height)?).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    /// Opaque black image (the colour of gaps between monitors). `None` if
    /// the size overflows.
    pub fn black(width: u32, height: u32) -> Option<Self> {
        let mut rgba = vec![0u8; byte_len(width, height)?];
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Some(Self {
            width,
            height,
            rgba,
        })
    }

    /// Copies `src` with its top-left corner at `at`, clipping whatever
    /// falls outside this image.
    pub fn blit(&mut self, src: &Image, at: Point) {
        let dst_w = i64::from(self.width);
        let dst_h = i64::from(self.height);
        let x0 = i64::from(at.x).max(0);
        let x1 = (i64::from(at.x) + i64::from(src.width)).min(dst_w);
        if x1 <= x0 {
            return;
        }
        let row_bytes = ((x1 - x0) * 4) as usize;
        for sy in 0..i64::from(src.height) {
            let dy = i64::from(at.y) + sy;
            if !(0..dst_h).contains(&dy) {
                continue;
            }
            let sx = x0 - i64::from(at.x);
            let s = ((sy * i64::from(src.width) + sx) * 4) as usize;
            let d = ((dy * dst_w + x0) * 4) as usize;
            self.rgba[d..d + row_bytes].copy_from_slice(&src.rgba[s..s + row_bytes]);
        }
    }
}

/// Buffer size for an RGBA image, `None` on overflow.
fn byte_len(width: u32, height: u32) -> Option<usize> {
    (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)
}

/// One monitor, positioned in image space.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// OS name of the output (e.g. `DISPLAY1`, `eDP-1`, `Built-in Retina Display`).
    pub name: String,
    /// Area of the desktop image covered by this monitor (physical pixels).
    pub rect: Rect,
    /// UI scale factor (1.0 = 96 DPI). Annotation sizes are multiplied by it.
    pub scale: f32,
    /// Whether the OS reports it as the primary monitor.
    pub primary: bool,
}

/// The whole virtual desktop captured at one instant.
#[derive(Debug, Clone, PartialEq)]
pub struct Desktop {
    /// All monitors composed into one image. Gaps are opaque black.
    pub image: Image,
    /// Monitors in image space, sorted top-to-bottom, then left-to-right.
    pub monitors: Vec<Monitor>,
}

impl Desktop {
    /// Monitor containing the image-space point `p`, if any.
    pub fn monitor_at(&self, p: Point) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.rect.contains(p))
    }

    /// Image bounds as a rectangle at the origin.
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.image.width as i32, self.image.height as i32)
    }
}

/// Why a capture failed. The UI maps each variant to a localised message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// The OS or the user denied screen capture (macOS Screen Recording,
    /// Wayland portal denial).
    PermissionDenied,
    /// The user dismissed the capture dialog (Wayland portal).
    Cancelled,
    /// No monitor was found.
    NoMonitors,
    /// The desktop is larger than the supported maximum
    /// ([`layout::MAX_SIDE`] per side).
    TooLarge {
        /// Requested width in pixels.
        width: i64,
        /// Requested height in pixels.
        height: i64,
    },
    /// No capture backend works in this session (e.g. Wayland without the
    /// screenshot portal and without X11).
    Unavailable(String),
    /// Error reported by the OS or the backend.
    Os(String),
}

impl fmt::Display for CaptureError {
    /// Developer-facing English text for logs (see CONVENTIONS § Errors).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied => write!(f, "screen capture permission denied"),
            Self::Cancelled => write!(f, "screen capture cancelled by the user"),
            Self::NoMonitors => write!(f, "no monitors found"),
            Self::TooLarge { width, height } => {
                write!(f, "desktop too large to capture: {width}x{height} px")
            }
            Self::Unavailable(why) => write!(f, "no capture backend available: {why}"),
            Self::Os(msg) => write!(f, "OS error: {msg}"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// A screen-capture backend.
pub trait Capturer {
    /// Short backend identifier for logs (e.g. `x11`, `wayland-portal`).
    fn name(&self) -> &'static str;

    /// Captures every monitor at once.
    fn capture_desktop(&self) -> Result<Desktop, CaptureError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, v: u8) -> Image {
        Image::from_rgba(w, h, vec![v; (w * h * 4) as usize]).unwrap()
    }

    #[test]
    fn from_rgba_checks_length() {
        assert!(Image::from_rgba(2, 2, vec![0; 16]).is_some());
        assert!(Image::from_rgba(2, 2, vec![0; 15]).is_none());
    }

    #[test]
    fn black_is_opaque() {
        let img = Image::black(2, 1).unwrap();
        assert_eq!(img.rgba, vec![0, 0, 0, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn blit_places_and_clips() {
        let mut dst = Image::black(4, 3).unwrap();
        dst.blit(&solid(2, 2, 9), Point::new(3, 2));
        let px = |x: usize, y: usize| dst.rgba[(y * 4 + x) * 4];
        assert_eq!(px(3, 2), 9, "visible corner copied");
        assert_eq!(px(2, 2), 0);
        assert_eq!(px(3, 1), 0);

        // Negative offsets clip on the left/top.
        let mut dst = Image::black(2, 2).unwrap();
        dst.blit(&solid(2, 2, 7), Point::new(-1, -1));
        assert_eq!(dst.rgba[0], 7);
        assert_eq!(dst.rgba[4], 0);

        // Fully outside: untouched.
        let mut dst = Image::black(2, 2).unwrap();
        dst.blit(&solid(2, 2, 7), Point::new(5, 0));
        assert_eq!(dst, Image::black(2, 2).unwrap());
    }

    #[test]
    fn monitor_lookup() {
        let d = Desktop {
            image: Image::black(30, 10).unwrap(),
            monitors: vec![
                Monitor {
                    name: "a".into(),
                    rect: Rect::new(0, 0, 10, 10),
                    scale: 1.0,
                    primary: true,
                },
                Monitor {
                    name: "b".into(),
                    rect: Rect::new(10, 0, 20, 10),
                    scale: 2.0,
                    primary: false,
                },
            ],
        };
        assert_eq!(d.monitor_at(Point::new(12, 5)).unwrap().name, "b");
        assert!(d.monitor_at(Point::new(40, 5)).is_none());
        assert_eq!(d.bounds(), Rect::new(0, 0, 30, 10));
    }
}
