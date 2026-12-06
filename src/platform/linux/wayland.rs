//! Wayland capture through the XDG desktop portal
//! (`org.freedesktop.portal.Screenshot`).
//!
//! The portal returns one PNG of the whole desktop. Output geometry is read
//! separately from the compositor (`wl_output` + `zxdg_output_v1`) so the
//! image can be split into monitors with [`layout::split`].

use std::path::PathBuf;

use ashpd::desktop::ResponseError;
use ashpd::desktop::screenshot::Screenshot;
use cloudshot::capture::layout::{self, Output};
use cloudshot::capture::{CaptureError, Desktop, Image, Rect};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};

/// Captures the whole desktop through the portal.
pub(super) fn capture() -> Result<Desktop, CaptureError> {
    let uri = request_screenshot()?;
    let path = file_uri_to_path(&uri)
        .ok_or_else(|| CaptureError::Os(format!("portal returned a non-file URI: {uri}")))?;
    let bytes = std::fs::read(&path);
    // The portal saved the file only because we asked; never leave it behind.
    let _ = std::fs::remove_file(&path);
    let bytes = bytes.map_err(|e| CaptureError::Os(format!("cannot read portal image: {e}")))?;
    let pixmap = tiny_skia::Pixmap::decode_png(&bytes)
        .map_err(|e| CaptureError::Os(format!("cannot decode portal image: {e}")))?;
    let image = Image::from_rgba(
        pixmap.width(),
        pixmap.height(),
        cloudshot::render::pixmap_to_rgba(&pixmap),
    )
    .ok_or_else(|| CaptureError::Os("portal image size mismatch".into()))?;

    // Missing geometry is not fatal: the desktop becomes one monitor.
    let outputs = outputs().unwrap_or_default();
    layout::split(image, outputs)
}

/// Asks the portal for a screenshot and returns its URI. Tries silently
/// first; some compositors (GNOME) refuse non-interactive requests from
/// unknown apps, in which case the interactive dialog is the only way.
fn request_screenshot() -> Result<String, CaptureError> {
    match portal_request(false) {
        Err(ashpd::Error::Response(ResponseError::Other)) => portal_request(true),
        other => other,
    }
    .map_err(map_portal_error)
}

fn portal_request(interactive: bool) -> Result<String, ashpd::Error> {
    pollster::block_on(async {
        let response = Screenshot::request()
            .interactive(interactive)
            .modal(false)
            .send()
            .await?
            .response()?;
        Ok(response.uri().as_str().to_owned())
    })
}

fn map_portal_error(e: ashpd::Error) -> CaptureError {
    match e {
        ashpd::Error::Response(ResponseError::Cancelled) => CaptureError::Cancelled,
        ashpd::Error::Response(ResponseError::Other)
        | ashpd::Error::Portal(ashpd::PortalError::NotAllowed(_)) => CaptureError::PermissionDenied,
        ashpd::Error::PortalNotFound(_)
        | ashpd::Error::Zbus(_)
        | ashpd::Error::Portal(ashpd::PortalError::ZBus(_)) => {
            CaptureError::Unavailable(format!("screenshot portal: {e}"))
        }
        other => CaptureError::Os(format!("screenshot portal: {other}")),
    }
}

/// Converts a `file://` URI to a path, decoding `%XX` escapes.
fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // Skip an optional authority (`file://localhost/...`).
    let path = &rest[rest.find('/')?..];
    let raw = path.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = std::str::from_utf8(raw.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from(
        String::from_utf8(out).ok()?,
    )))
}

// --- Output geometry -------------------------------------------------------

#[derive(Debug, Default)]
struct OutputInfo {
    name: String,
    int_scale: i32,
    position: (i32, i32),
    mode: Option<(i32, i32)>,
    logical_pos: Option<(i32, i32)>,
    logical_size: Option<(i32, i32)>,
}

impl OutputInfo {
    fn into_output(self) -> Option<Output> {
        let int_scale = self.int_scale.max(1);
        let (x, y) = self.logical_pos.unwrap_or(self.position);
        let (w, h) = self
            .logical_size
            .or_else(|| self.mode.map(|(w, h)| (w / int_scale, h / int_scale)))?;
        if w <= 0 || h <= 0 {
            return None;
        }
        // Fractional scale is visible only as mode width / logical width.
        let scale = self
            .mode
            .map_or(int_scale as f32, |(mw, _)| mw as f32 / w as f32);
        Some(Output {
            name: self.name,
            logical: Rect::new(x, y, w, h),
            scale,
            // Wayland has no primary output; the one at the origin is the
            // best stand-in.
            primary: x == 0 && y == 0,
        })
    }
}

#[derive(Default)]
struct State {
    outputs: Vec<OutputInfo>,
}

/// Reads the compositor's output layout in logical coordinates.
fn outputs() -> Option<Vec<Output>> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    let mut state = State::default();

    let mut wl_outputs = Vec::new();
    for g in globals
        .contents()
        .clone_list()
        .into_iter()
        .filter(|g| g.interface == "wl_output")
    {
        let index = state.outputs.len();
        state.outputs.push(OutputInfo {
            int_scale: 1,
            ..OutputInfo::default()
        });
        let output: wl_output::WlOutput =
            globals
                .registry()
                .bind(g.name, g.version.min(4), &qh, index);
        wl_outputs.push(output);
    }
    let manager = globals
        .bind::<zxdg_output_manager_v1::ZxdgOutputManagerV1, _, _>(&qh, 1..=3, ())
        .ok();
    if let Some(manager) = &manager {
        for (index, output) in wl_outputs.iter().enumerate() {
            manager.get_xdg_output(output, &qh, index);
        }
    }
    queue.roundtrip(&mut state).ok()?;
    queue.roundtrip(&mut state).ok()?;

    Some(
        state
            .outputs
            .into_iter()
            .filter_map(OutputInfo::into_output)
            .collect(),
    )
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, usize> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(info) = state.outputs.get_mut(*index) else {
            return;
        };
        match event {
            wl_output::Event::Geometry { x, y, .. } => info.position = (x, y),
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => info.mode = Some((width, height)),
            wl_output::Event::Scale { factor } => info.int_scale = factor,
            wl_output::Event::Name { name } => info.name = name,
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_manager_v1::ZxdgOutputManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &zxdg_output_manager_v1::ZxdgOutputManagerV1,
        _: zxdg_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for State {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(info) = state.outputs.get_mut(*index) else {
            return;
        };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => info.logical_pos = Some((x, y)),
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                info.logical_size = Some((width, height));
            }
            zxdg_output_v1::Event::Name { name } if info.name.is_empty() => info.name = name,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_is_decoded() {
        assert_eq!(
            file_uri_to_path("file:///home/a/Screenshot%20from%202026.png"),
            Some(PathBuf::from("/home/a/Screenshot from 2026.png"))
        );
        assert_eq!(
            file_uri_to_path("file://localhost/tmp/x.png"),
            Some(PathBuf::from("/tmp/x.png"))
        );
        assert_eq!(file_uri_to_path("https://x/y.png"), None);
        assert_eq!(file_uri_to_path("file:///bad%2"), None);
    }

    #[test]
    fn fractional_scale_comes_from_mode_and_logical_size() {
        let o = OutputInfo {
            name: "eDP-1".into(),
            int_scale: 2,
            position: (0, 0),
            mode: Some((2880, 1800)),
            logical_pos: Some((0, 0)),
            logical_size: Some((1920, 1200)),
        }
        .into_output()
        .unwrap();
        assert_eq!(o.logical, Rect::new(0, 0, 1920, 1200));
        assert!((o.scale - 1.5).abs() < f32::EPSILON);
        assert!(o.primary);
    }

    #[test]
    fn without_xdg_output_the_integer_scale_is_used() {
        let o = OutputInfo {
            name: "DP-1".into(),
            int_scale: 2,
            position: (1440, 0),
            mode: Some((3840, 2160)),
            ..OutputInfo::default()
        }
        .into_output()
        .unwrap();
        assert_eq!(o.logical, Rect::new(1440, 0, 1920, 1080));
        assert_eq!(o.scale, 2.0);
        assert!(!o.primary);
    }
}
