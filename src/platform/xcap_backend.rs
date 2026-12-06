//! Capture backend for macOS, built on `xcap`.
//!
//! CoreGraphics positions are points and images are pixels, so Retina
//! displays come out at 2×. Without the Screen Recording permission macOS
//! returns the wallpaper only, with no error, so `macos_permission` checks
//! it before this runs.
//!
//! `capture::layout::compose` reconciles both unit systems.

use cloudshot::capture::layout::{self, Shot};
use cloudshot::capture::{CaptureError, Capturer, Desktop, Image, Rect};

/// Per-monitor capture through `xcap`.
pub(crate) struct XcapCapturer;

impl Capturer for XcapCapturer {
    fn name(&self) -> &'static str {
        "xcap"
    }

    fn capture_desktop(&self) -> Result<Desktop, CaptureError> {
        let monitors = xcap::Monitor::all().map_err(os_error)?;
        let mut shots = Vec::with_capacity(monitors.len());
        for monitor in monitors {
            let captured = monitor.capture_image().map_err(os_error)?;
            let (width, height) = captured.dimensions();
            let image = Image::from_rgba(width, height, captured.into_raw())
                .ok_or_else(|| CaptureError::Os("xcap returned a malformed image".into()))?;
            shots.push(Shot {
                name: monitor.name().unwrap_or_default(),
                reported: Rect::new(
                    monitor.x().map_err(os_error)?,
                    monitor.y().map_err(os_error)?,
                    to_i32(monitor.width().map_err(os_error)?),
                    to_i32(monitor.height().map_err(os_error)?),
                ),
                scale: monitor.scale_factor().unwrap_or(1.0),
                primary: monitor.is_primary().unwrap_or(false),
                image,
            });
        }
        layout::compose(shots)
    }
}

fn os_error(e: xcap::XCapError) -> CaptureError {
    CaptureError::Os(e.to_string())
}

fn to_i32(v: u32) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}
