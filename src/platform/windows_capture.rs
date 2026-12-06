//! Screen capture on Windows: one GDI copy of the whole virtual desktop.
//!
//! A single `BitBlt` into a DIB section, converted to RGBA in one pass,
//! replaces a capture, a pixel copy and a format conversion per monitor
//! plus composing them into one image. `xcap` still lists the monitors;
//! positions and sizes are physical pixels (the process is per-monitor DPI
//! aware through the manifest in `build.rs`), so the image and the monitors
//! share one space.

#![expect(
    unsafe_code,
    reason = "GetDC, CreateDIBSection and BitBlt have no safe wrapper in the dependency tree"
)]

use std::ptr::null_mut;

use cloudshot::capture::layout::{self, MAX_SIDE, Output};
use cloudshot::capture::{CaptureError, Capturer, Desktop, Image, Rect};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// Whole-desktop GDI capture.
pub(crate) struct GdiCapturer;

impl Capturer for GdiCapturer {
    fn name(&self) -> &'static str {
        "gdi"
    }

    fn capture_desktop(&self) -> Result<Desktop, CaptureError> {
        let outputs = monitors()?;
        let image = virtual_screen()?;
        layout::split(image, outputs)
    }
}

fn monitors() -> Result<Vec<Output>, CaptureError> {
    xcap::Monitor::all()
        .map_err(os_error)?
        .iter()
        .map(|m| {
            Ok(Output {
                name: m.name().unwrap_or_default(),
                logical: Rect::new(
                    m.x().map_err(os_error)?,
                    m.y().map_err(os_error)?,
                    to_i32(m.width().map_err(os_error)?),
                    to_i32(m.height().map_err(os_error)?),
                ),
                scale: m.scale_factor().unwrap_or(1.0),
                primary: m.is_primary().unwrap_or(false),
            })
        })
        .collect()
}

fn os_error(e: xcap::XCapError) -> CaptureError {
    CaptureError::Os(e.to_string())
}

fn to_i32(v: u32) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

/// The virtual desktop (every monitor) as RGBA, black between monitors.
fn virtual_screen() -> Result<Image, CaptureError> {
    // SAFETY: GetSystemMetrics only reads system values.
    let (x, y, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if w <= 0 || h <= 0 {
        return Err(CaptureError::NoMonitors);
    }
    if i64::from(w) > MAX_SIDE || i64::from(h) > MAX_SIDE {
        return Err(CaptureError::Os(format!("desktop too large: {w}x{h}")));
    }
    let len = w as usize * h as usize * 4;
    let failed = |what: &str| CaptureError::Os(format!("{what} failed"));

    // SAFETY: a null window asks for the DC of the whole screen.
    let screen = ScreenDc(unsafe { GetDC(null_mut()) });
    if screen.0.is_null() {
        return Err(failed("GetDC"));
    }
    // SAFETY: `screen.0` is a valid DC until `screen` drops.
    let memory = MemoryDc(unsafe { CreateCompatibleDC(screen.0) });
    if memory.0.is_null() {
        return Err(failed("CreateCompatibleDC"));
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Negative: rows top to bottom, like the image.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    // SAFETY: `info` describes a 32-bit top-down bitmap and outlives the
    // call; `bits` receives the pixel pointer; no file mapping is used.
    let bitmap = Bitmap(unsafe {
        CreateDIBSection(
            screen.0,
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            null_mut(),
            0,
        )
    });
    if bitmap.0.is_null() || bits.is_null() {
        return Err(failed("CreateDIBSection"));
    }
    // SAFETY: both handles are valid; the previous object is put back below
    // before the bitmap is deleted.
    let previous = unsafe { SelectObject(memory.0, bitmap.0) };
    // SAFETY: valid DCs; the bitmap is `w` x `h`, the source rectangle is
    // the virtual screen.
    let copied = unsafe { BitBlt(memory.0, 0, 0, w, h, screen.0, x, y, SRCCOPY) } != 0;
    // SAFETY: GdiFlush finishes pending drawing before the pixels are read;
    // SelectObject restores the DC's original bitmap.
    unsafe {
        GdiFlush();
        SelectObject(memory.0, previous);
    }
    if !copied {
        return Err(failed("BitBlt"));
    }
    // SAFETY: `bits` points to the `w` x `h` 32-bit pixels of the DIB
    // section, alive until `bitmap` drops at the end of this function, and
    // GDI finished writing them.
    let bgra = unsafe { std::slice::from_raw_parts(bits.cast::<u8>().cast_const(), len) };
    let mut rgba = vec![0; len];
    for (d, s) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(bgra.as_chunks::<4>().0)
    {
        // GDI leaves the alpha byte undefined: the screen is opaque.
        *d = [s[2], s[1], s[0], u8::MAX];
    }
    Image::from_rgba(w as u32, h as u32, rgba)
        .ok_or_else(|| CaptureError::Os("malformed desktop image".into()))
}

/// The screen DC, released on drop.
struct ScreenDc(HDC);

impl Drop for ScreenDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: obtained from GetDC(null) and released once.
            unsafe { ReleaseDC(null_mut(), self.0) };
        }
    }
}

/// A memory DC, deleted on drop.
struct MemoryDc(HDC);

impl Drop for MemoryDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: created by CreateCompatibleDC and deleted once.
            unsafe { DeleteDC(self.0) };
        }
    }
}

/// A GDI bitmap, deleted on drop (never while selected into a DC).
struct Bitmap(HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: created by CreateDIBSection, deselected, deleted once.
            unsafe { DeleteObject(self.0) };
        }
    }
}
