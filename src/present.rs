//! Copies a tiny-skia frame into a window's softbuffer surface.
//!
//! Shared by the overlay and pin windows. Where the platform keeps the last
//! frame (`platform::PRESENT_DAMAGE_ONLY`) and the buffer still holds it,
//! only changed pixels are written and only their bounding box is sent to
//! the window: a pointer move then costs a small rectangle, not a monitor.

use std::num::NonZeroU32;
use std::sync::Arc;

use softbuffer::{Rect, Surface};
use tiny_skia::{Pixmap, PremultipliedColorU8};
use winit::window::Window;

use crate::platform;

/// A software surface for one window.
pub(crate) type WindowSurface = Surface<Arc<Window>, Arc<Window>>;

/// Creates the surface of `window`.
pub(crate) fn surface(window: &Arc<Window>) -> Result<WindowSurface, String> {
    let context = softbuffer::Context::new(window.clone())
        .map_err(|e| format!("cannot create the softbuffer context: {e}"))?;
    Surface::new(&context, window.clone())
        .map_err(|e| format!("cannot create the softbuffer surface: {e}"))
}

/// Presents `canvas` (opaque) in the window; `whole` sends every pixel even
/// where the platform would take the changed area only. When the window has
/// another size than the canvas (compositor scaling), it is scaled with
/// nearest neighbour.
pub(crate) fn present(
    surface: &mut WindowSurface,
    canvas: &Pixmap,
    whole: bool,
) -> Result<(), String> {
    let size = surface.window().inner_size();
    let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
        return Ok(());
    };
    surface
        .resize(w, h)
        .map_err(|e| format!("cannot resize the surface: {e}"))?;
    let mut buffer = surface
        .buffer_mut()
        .map_err(|e| format!("cannot get the surface buffer: {e}"))?;
    let (cw, ch) = (canvas.width(), canvas.height());
    let src = canvas.pixels();
    let (w, h) = (w.get(), h.get());
    if (w, h) == (cw, ch) {
        // Age 1: the buffer holds the frame presented last.
        if platform::PRESENT_DAMAGE_ONLY && !whole && buffer.age() == 1 {
            if let Some(damage) = copy_changed(&mut buffer, src, cw as usize) {
                return buffer
                    .present_with_damage(&[damage])
                    .map_err(|e| format!("cannot present the frame: {e}"));
            }
            // Nothing changed: a repaint asked by the system, sent whole.
        } else {
            for (dst, p) in buffer.iter_mut().zip(src) {
                *dst = pack(*p);
            }
        }
    } else {
        for y in 0..h {
            let sy = (u64::from(y) * u64::from(ch) / u64::from(h)) as u32;
            for x in 0..w {
                let sx = (u64::from(x) * u64::from(cw) / u64::from(w)) as u32;
                if let Some(dst) = buffer.get_mut((y * w + x) as usize) {
                    *dst = src.get((sy * cw + sx) as usize).map_or(0, |p| pack(*p));
                }
            }
        }
    }
    buffer
        .present()
        .map_err(|e| format!("cannot present the frame: {e}"))
}

/// The surface's `0RGB` value of an opaque pixel (premultiplied equals
/// straight RGB).
fn pack(p: PremultipliedColorU8) -> u32 {
    (u32::from(p.red()) << 16) | (u32::from(p.green()) << 8) | u32::from(p.blue())
}

/// Writes the pixels of `src` that differ from `dst` (both `width` wide)
/// and returns the bounding box of the changes, `None` if nothing changed.
fn copy_changed(dst: &mut [u32], src: &[PremultipliedColorU8], width: usize) -> Option<Rect> {
    if width == 0 {
        return None;
    }
    let mut changed: Option<(usize, usize, usize, usize)> = None;
    for (y, (d_row, s_row)) in dst.chunks_mut(width).zip(src.chunks(width)).enumerate() {
        let mut first = None;
        let mut last = 0;
        for (x, (d, s)) in d_row.iter_mut().zip(s_row).enumerate() {
            let v = pack(*s);
            if *d != v {
                *d = v;
                first.get_or_insert(x);
                last = x;
            }
        }
        if let Some(first) = first {
            changed = Some(match changed {
                None => (first, y, last, y),
                Some((x0, y0, x1, _)) => (x0.min(first), y0, x1.max(last), y),
            });
        }
    }
    let (x0, y0, x1, y1) = changed?;
    Some(Rect {
        x: u32::try_from(x0).ok()?,
        y: u32::try_from(y0).ok()?,
        width: NonZeroU32::new(u32::try_from(x1 - x0 + 1).ok()?)?,
        height: NonZeroU32::new(u32::try_from(y1 - y0 + 1).ok()?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(v: u8) -> PremultipliedColorU8 {
        PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap_or(PremultipliedColorU8::TRANSPARENT)
    }

    #[test]
    fn only_changed_pixels_are_written_and_boxed() {
        let src: Vec<_> = (0..12u8).map(px).collect();
        let mut dst: Vec<u32> = src.iter().map(|p| pack(*p)).collect();
        assert!(copy_changed(&mut dst, &src, 4).is_none());
        let mut moved = src.clone();
        moved[5] = px(200); // (1, 1)
        moved[10] = px(201); // (2, 2)
        let damage = copy_changed(&mut dst, &moved, 4).unwrap();
        assert_eq!((damage.x, damage.y), (1, 1));
        assert_eq!((damage.width.get(), damage.height.get()), (2, 2));
        assert_eq!(dst, moved.iter().map(|p| pack(*p)).collect::<Vec<_>>());
    }
}
