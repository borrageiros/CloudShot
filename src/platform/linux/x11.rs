//! X11 capture with `x11rb` (pure Rust protocol implementation, no libxcb).
//!
//! Monitors come from RandR 1.5 `GetMonitors` in physical pixels. Each one is
//! grabbed with `GetImage` on the root window. The UI scale comes from
//! `Xft.dpi` (global on X11), defaulting to 1.0.

use cloudshot::capture::layout::{self, Shot};
use cloudshot::capture::{CaptureError, Desktop, Image, Rect};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, ImageFormat, ImageOrder, Screen};
use x11rb::rust_connection::RustConnection;

/// Captures every monitor of the default X display.
pub(super) fn capture() -> Result<Desktop, CaptureError> {
    let (conn, screen_num) = x11rb::connect(None)
        .map_err(|e| CaptureError::Unavailable(format!("cannot connect to X11: {e}")))?;
    let setup = conn.setup();
    let screen = setup
        .roots
        .get(screen_num)
        .ok_or_else(|| CaptureError::Os(format!("X11 screen {screen_num} not found")))?;

    let format = PixelFormat::of_root(&conn, screen)?;
    let scale = xft_scale(&conn, screen);

    let mut shots = Vec::new();
    for (name, rect, primary) in monitors(&conn, screen) {
        shots.push(Shot {
            name,
            reported: rect,
            scale,
            primary,
            image: grab(&conn, screen, rect, &format)?,
        });
    }
    layout::compose(shots)
}

/// `(name, physical rect, primary)` per monitor. Falls back to the whole root
/// window when RandR 1.5 is unavailable.
fn monitors(conn: &RustConnection, screen: &Screen) -> Vec<(String, Rect, bool)> {
    let listed = conn
        .randr_get_monitors(screen.root, true)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .map(|reply| {
            reply
                .monitors
                .into_iter()
                .map(|m| {
                    let name = conn
                        .get_atom_name(m.name)
                        .ok()
                        .and_then(|c| c.reply().ok())
                        .map(|r| String::from_utf8_lossy(&r.name).into_owned())
                        .unwrap_or_default();
                    let rect = Rect::new(
                        i32::from(m.x),
                        i32::from(m.y),
                        i32::from(m.width),
                        i32::from(m.height),
                    );
                    (name, rect, m.primary)
                })
                .filter(|(_, r, _)| !r.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if listed.is_empty() {
        let root = Rect::new(
            0,
            0,
            i32::from(screen.width_in_pixels),
            i32::from(screen.height_in_pixels),
        );
        vec![("screen".to_string(), root, true)]
    } else {
        listed
    }
}

/// How root-window pixels are laid out in a ZPixmap reply.
struct PixelFormat {
    little_endian: bool,
    red: Channel,
    green: Channel,
    blue: Channel,
}

impl PixelFormat {
    fn of_root(conn: &RustConnection, screen: &Screen) -> Result<Self, CaptureError> {
        let setup = conn.setup();
        let bpp = setup
            .pixmap_formats
            .iter()
            .find(|f| f.depth == screen.root_depth)
            .map(|f| f.bits_per_pixel);
        if bpp != Some(32) {
            return Err(CaptureError::Unavailable(format!(
                "unsupported X11 pixel format: depth {} with {:?} bits per pixel",
                screen.root_depth, bpp
            )));
        }
        let visual = screen
            .allowed_depths
            .iter()
            .flat_map(|d| d.visuals.iter())
            .find(|v| v.visual_id == screen.root_visual)
            .ok_or_else(|| CaptureError::Os("X11 root visual not found".into()))?;
        Ok(Self {
            little_endian: setup.image_byte_order == ImageOrder::LSB_FIRST,
            red: Channel::new(visual.red_mask),
            green: Channel::new(visual.green_mask),
            blue: Channel::new(visual.blue_mask),
        })
    }

    /// Converts 32-bit ZPixmap data to opaque RGBA.
    fn to_rgba(&self, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len());
        for &bytes in data.as_chunks::<4>().0 {
            let v = if self.little_endian {
                u32::from_le_bytes(bytes)
            } else {
                u32::from_be_bytes(bytes)
            };
            out.extend_from_slice(&[
                self.red.extract(v),
                self.green.extract(v),
                self.blue.extract(v),
                255,
            ]);
        }
        out
    }
}

/// One colour channel inside a packed pixel.
struct Channel {
    mask: u32,
    shift: u32,
    max: u32,
}

impl Channel {
    fn new(mask: u32) -> Self {
        let shift = mask.trailing_zeros().min(31);
        let max = (mask >> shift).max(1);
        Self { mask, shift, max }
    }

    fn extract(&self, pixel: u32) -> u8 {
        let v = (pixel & self.mask) >> self.shift;
        ((v * 255 + self.max / 2) / self.max).min(255) as u8
    }
}

fn grab(
    conn: &RustConnection,
    screen: &Screen,
    rect: Rect,
    format: &PixelFormat,
) -> Result<Image, CaptureError> {
    let os = |e: &dyn std::fmt::Display| CaptureError::Os(format!("X11 GetImage failed: {e}"));
    let (x, y) = (
        i16::try_from(rect.x).map_err(|e| os(&e))?,
        i16::try_from(rect.y).map_err(|e| os(&e))?,
    );
    let (w, h) = (
        u16::try_from(rect.width).map_err(|e| os(&e))?,
        u16::try_from(rect.height).map_err(|e| os(&e))?,
    );
    let reply = conn
        .get_image(ImageFormat::Z_PIXMAP, screen.root, x, y, w, h, u32::MAX)
        .map_err(|e| os(&e))?
        .reply()
        .map_err(|e| os(&e))?;
    let expected = usize::from(w) * usize::from(h) * 4;
    if reply.data.len() < expected {
        return Err(CaptureError::Os(format!(
            "X11 GetImage returned {} bytes, expected {expected}",
            reply.data.len()
        )));
    }
    Image::from_rgba(
        u32::from(w),
        u32::from(h),
        format.to_rgba(&reply.data[..expected]),
    )
    .ok_or_else(|| CaptureError::Os("X11 image size mismatch".into()))
}

/// `Xft.dpi / 96` from the root window's RESOURCE_MANAGER, or 1.0.
fn xft_scale(conn: &RustConnection, screen: &Screen) -> f32 {
    conn.get_property(
        false,
        screen.root,
        AtomEnum::RESOURCE_MANAGER,
        AtomEnum::STRING,
        0,
        1 << 16,
    )
    .ok()
    .and_then(|c| c.reply().ok())
    .and_then(|r| parse_xft_dpi(&String::from_utf8_lossy(&r.value)))
    .map_or(1.0, |dpi| dpi / 96.0)
}

fn parse_xft_dpi(resources: &str) -> Option<f32> {
    resources
        .lines()
        .find_map(|l| l.strip_prefix("Xft.dpi:"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|dpi| *dpi > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_extraction_handles_common_masks() {
        let fmt = PixelFormat {
            little_endian: true,
            red: Channel::new(0x00ff_0000),
            green: Channel::new(0x0000_ff00),
            blue: Channel::new(0x0000_00ff),
        };
        // BGRX little-endian: bytes B, G, R, X.
        assert_eq!(
            fmt.to_rgba(&[0x30, 0x20, 0x10, 0x00]),
            vec![0x10, 0x20, 0x30, 255]
        );

        // 10-bit channels (depth 30) scale down to 8 bits.
        let c = Channel::new(0x3ff0_0000);
        assert_eq!(c.extract(0x3ff0_0000), 255);
        assert_eq!(c.extract(0), 0);
    }

    #[test]
    fn xft_dpi_parsing() {
        assert_eq!(
            parse_xft_dpi("Xft.antialias:\t1\nXft.dpi:\t144\n"),
            Some(144.0)
        );
        assert_eq!(parse_xft_dpi("Xft.antialias:\t1\n"), None);
        assert_eq!(parse_xft_dpi("Xft.dpi:\tabc"), None);
    }

    /// Needs a running X server (`DISPLAY`). Run with:
    /// `cargo test -- --ignored x11_capture_smoke`
    #[test]
    #[ignore = "requires an X11 display"]
    fn x11_capture_smoke() {
        let d = capture().unwrap();
        assert!(!d.monitors.is_empty());
        assert!(d.image.width > 0 && d.image.height > 0);
    }
}
