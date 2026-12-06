//! Screen Recording permission (macOS 10.15+).
//!
//! Without it, CoreGraphics returns only the wallpaper and no error, so the
//! capturer checks first and reports `CaptureError::PermissionDenied`; the
//! app then shows the localised explanation. A denied check also asks
//! macOS for its permission prompt, which macOS shows only the first time.
//!
//! The functions exist from 10.15 while CloudShot supports 10.13, so they are
//! looked up at run time; older systems have no such permission.

#![expect(
    unsafe_code,
    reason = "dlsym lookup and calls of two CoreGraphics C functions"
)]

use std::ffi::CStr;

use cloudshot::capture::{CaptureError, Capturer, Desktop};

/// `bool CGPreflightScreenCaptureAccess(void)` and
/// `bool CGRequestScreenCaptureAccess(void)`.
type AccessFn = unsafe extern "C" fn() -> bool;

/// Wraps a capturer with the permission check.
pub(crate) struct PermissionChecked<C>(pub(crate) C);

impl<C: Capturer> Capturer for PermissionChecked<C> {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn capture_desktop(&self) -> Result<Desktop, CaptureError> {
        if !has_access() {
            request_access();
            return Err(CaptureError::PermissionDenied);
        }
        self.0.capture_desktop()
    }
}

/// True when allowed, or when the system has no such permission (< 10.15).
fn has_access() -> bool {
    // SAFETY: the symbol, if present, has the `AccessFn` signature
    // (CoreGraphics, macOS 10.15+), takes no arguments and has no
    // preconditions.
    lookup(c"CGPreflightScreenCaptureAccess").is_none_or(|f| unsafe { f() })
}

fn request_access() {
    if let Some(f) = lookup(c"CGRequestScreenCaptureAccess") {
        // SAFETY: as in `has_access`; it shows the system prompt the first
        // time and returns the current state.
        let granted = unsafe { f() };
        tracing::info!(granted, "requested the Screen Recording permission");
    }
}

fn lookup(name: &CStr) -> Option<AccessFn> {
    // SAFETY: dlsym with RTLD_DEFAULT and a NUL-terminated name is always
    // valid; CoreGraphics is already loaded (xcap links it).
    let symbol = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if symbol.is_null() {
        return None;
    }
    // SAFETY: a non-null symbol of this name is the C function described
    // by `AccessFn`.
    Some(unsafe { std::mem::transmute::<*mut libc::c_void, AccessFn>(symbol) })
}
