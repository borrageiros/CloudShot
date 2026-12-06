//! Win32 calls with no safe wrapper in the dependency tree.
//!
//! - DWM cloak: a new window shows an empty (white) client area until it
//!   paints. Cloaking keeps a window mapped (so GDI and softbuffer can draw
//!   into it) but invisible; uncloaking then shows the finished frame at
//!   once. DWM transitions are turned off so the overlay appears and goes
//!   without the system's fade.
//! - The global cursor position, so the overlay draws its cursor before the
//!   mouse moves.
//! - Generic credentials (Credential Manager), for the SCP key passphrase.
//!   The password is stored as UTF-16, like the Credential Manager and
//!   `cmdkey` do.

#![expect(
    unsafe_code,
    reason = "DwmSetWindowAttribute, GetCursorPos and the Cred* functions have no safe wrapper in the dependency tree"
)]

use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError, HWND, POINT};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows_sys::core::BOOL;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Cloaks (`true`) or uncloaks the window. Failures only cost the flash
/// this avoids, so they are logged.
pub(crate) fn set_cloaked(window: &Window, cloaked: bool) {
    set_dwm_flag(window, DWMWA_CLOAK, cloaked, "cloak");
}

/// Turns off the window's show / hide / close animations.
pub(crate) fn disable_transitions(window: &Window) {
    set_dwm_flag(window, DWMWA_TRANSITIONS_FORCEDISABLED, true, "transitions");
}

/// Sets a BOOL window attribute of DWM. Failures only cost a visual
/// effect, so they are logged.
fn set_dwm_flag(window: &Window, attribute: DWMWINDOWATTRIBUTE, on: bool, what: &str) {
    let Some(hwnd) = hwnd(window) else {
        tracing::debug!(what, "no Win32 handle for a DWM attribute");
        return;
    };
    let value: BOOL = on.into();
    // SAFETY: `hwnd` is the live window owned by `window`; the pointer and
    // size describe `value`, a BOOL that outlives the call, which is what
    // the BOOL attributes of DwmSetWindowAttribute expect.
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            (&raw const value).cast(),
            size_of::<BOOL>() as u32,
        )
    };
    if hr < 0 {
        tracing::debug!(hr, on, what, "cannot set a DWM window attribute");
    }
}

/// The cursor position in physical desktop pixels.
pub(crate) fn cursor_position() -> Option<(i32, i32)> {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` is a valid, writable POINT for the duration of the call.
    let ok = unsafe { GetCursorPos(&raw mut p) };
    (ok != 0).then_some((p.x, p.y))
}

fn hwnd(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

/// The password of the generic credential `target`, as stored by the
/// Credential Manager and `cmdkey` (UTF-16). `None` when it does not exist.
pub(crate) fn read_credential(target: &str) -> Result<Option<String>, String> {
    let wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: `wide` is NUL-terminated and outlives the call; `credential`
    // is a valid out pointer that receives a buffer freed below.
    let ok = unsafe { CredReadW(wide.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut credential) };
    if ok == 0 || credential.is_null() {
        // SAFETY: no preconditions; reads this thread's last error.
        let error = unsafe { GetLastError() };
        return if error == ERROR_NOT_FOUND {
            Ok(None)
        } else {
            Err(format!("CredReadW failed: {error}"))
        };
    }
    // SAFETY: on success `credential` points to a CREDENTIALW whose blob
    // holds `CredentialBlobSize` bytes (or is null when the size is 0).
    let bytes = unsafe {
        let c = &*credential;
        if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
        }
    };
    // SAFETY: `credential` came from CredReadW and is freed exactly once.
    unsafe { CredFree(credential.cast()) };
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    String::from_utf16(&units)
        .map(Some)
        .map_err(|_| "the credential is not UTF-16".to_string())
}

/// Creates or replaces the generic credential `target`.
pub(crate) fn write_credential(target: &str, label: &str, value: &str) -> Result<(), String> {
    let mut target_w: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut label_w: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
    let mut user_w: Vec<u16> = "cloudshot".encode_utf16().chain(Some(0)).collect();
    let mut blob: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let size = u32::try_from(blob.len()).map_err(|_| "secret too long".to_string())?;
    // SAFETY: CREDENTIALW is a plain C struct; all-zero is a valid empty
    // value that the fields below complete.
    let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
    credential.Type = CRED_TYPE_GENERIC;
    credential.TargetName = target_w.as_mut_ptr();
    credential.Comment = label_w.as_mut_ptr();
    credential.CredentialBlobSize = size;
    credential.CredentialBlob = blob.as_mut_ptr();
    credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
    credential.UserName = user_w.as_mut_ptr();
    // SAFETY: every pointer in `credential` points into a buffer above
    // that outlives the call; CredWriteW copies the data.
    let ok = unsafe { CredWriteW(&raw const credential, 0) };
    if ok == 0 {
        // SAFETY: no preconditions; reads this thread's last error.
        return Err(format!("CredWriteW failed: {}", unsafe { GetLastError() }));
    }
    Ok(())
}

/// Deletes the generic credential `target`; a missing one is not an error.
pub(crate) fn delete_credential(target: &str) -> Result<(), String> {
    let wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    let ok = unsafe { CredDeleteW(wide.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 {
        // SAFETY: no preconditions; reads this thread's last error.
        let error = unsafe { GetLastError() };
        if error != ERROR_NOT_FOUND {
            return Err(format!("CredDeleteW failed: {error}"));
        }
    }
    Ok(())
}
