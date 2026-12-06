//! Places raw monitor captures into one image-space [`Desktop`].
//!
//! OSes disagree on units:
//! - Windows (per-monitor DPI aware) and X11 report physical pixels;
//! - macOS reports points, with per-display backing scale (Retina = 2×);
//! - Wayland reports logical coordinates, and the portal returns one image.
//!
//! The rule used here: the *captured pixels* are the truth for sizes, and
//! reported positions are multiplied by the largest pixels-per-unit factor
//! seen. With uniform scaling this is exact. With mixed scaling on macOS,
//! monitors can never overlap, though black gaps may appear between them.
//! Overlay windows are placed per monitor, so gaps are harmless.

use crate::capture::{CaptureError, Desktop, Image, Monitor};
use crate::geom::{Point, Rect};

/// Largest supported desktop side, in pixels (memory guard: 32768² RGBA is
/// 4 GiB).
pub const MAX_SIDE: i64 = 32_768;

/// One monitor as captured by a per-monitor backend.
#[derive(Debug, Clone)]
pub struct Shot {
    /// OS name of the output.
    pub name: String,
    /// Position and size as reported by the OS, in OS units.
    pub reported: Rect,
    /// UI scale factor (1.0 = 96 DPI).
    pub scale: f32,
    /// Primary monitor flag.
    pub primary: bool,
    /// Captured pixels.
    pub image: Image,
}

/// One output of a backend that captures the whole desktop as a single image
/// (Wayland portal).
#[derive(Debug, Clone)]
pub struct Output {
    /// OS name of the output.
    pub name: String,
    /// Position and size in logical (compositor) coordinates.
    pub logical: Rect,
    /// UI scale factor.
    pub scale: f32,
    /// Primary monitor flag.
    pub primary: bool,
}

/// Composes per-monitor captures into one desktop image.
pub fn compose(shots: Vec<Shot>) -> Result<Desktop, CaptureError> {
    if shots.is_empty() {
        return Err(CaptureError::NoMonitors);
    }

    let factor = shots
        .iter()
        .filter(|s| s.reported.width > 0)
        .map(|s| f64::from(s.image.width) / f64::from(s.reported.width))
        .fold(1.0_f64, f64::max);

    let placed: Vec<(Rect, Shot)> = shots
        .into_iter()
        .map(|s| {
            let rect = Rect::new(
                scale_coord(s.reported.x, factor),
                scale_coord(s.reported.y, factor),
                s.image.width as i32,
                s.image.height as i32,
            );
            (rect, s)
        })
        .collect();

    let union = placed
        .iter()
        .fold(Rect::default(), |acc, (r, _)| acc.union(r));
    let mut image = desktop_image(union)?;

    let mut monitors = Vec::with_capacity(placed.len());
    for (rect, shot) in placed {
        let local = Rect::new(rect.x - union.x, rect.y - union.y, rect.width, rect.height);
        image.blit(&shot.image, Point::new(local.x, local.y));
        monitors.push(Monitor {
            name: shot.name,
            rect: local,
            scale: positive_or_one(shot.scale),
            primary: shot.primary,
        });
    }
    sort_monitors(&mut monitors);
    Ok(Desktop { image, monitors })
}

/// Maps logical outputs onto a single whole-desktop image.
/// Without outputs, the image becomes one monitor at scale 1.0.
pub fn split(image: Image, outputs: Vec<Output>) -> Result<Desktop, CaptureError> {
    if image.width == 0 || image.height == 0 {
        return Err(CaptureError::NoMonitors);
    }
    let bounds = Rect::new(0, 0, image.width as i32, image.height as i32);
    if outputs.is_empty() {
        return Ok(Desktop {
            image,
            monitors: vec![Monitor {
                name: "screen".to_string(),
                rect: bounds,
                scale: 1.0,
                primary: true,
            }],
        });
    }

    let union = outputs
        .iter()
        .fold(Rect::default(), |acc, o| acc.union(&o.logical));
    let factor = if union.width > 0 {
        f64::from(image.width) / f64::from(union.width)
    } else {
        1.0
    };

    let mut monitors: Vec<Monitor> = outputs
        .into_iter()
        .map(|o| {
            let x = scale_coord(o.logical.x - union.x, factor);
            let y = scale_coord(o.logical.y - union.y, factor);
            let right = scale_coord(o.logical.right() - union.x, factor);
            let bottom = scale_coord(o.logical.bottom() - union.y, factor);
            Monitor {
                name: o.name,
                rect: Rect::new(x, y, right - x, bottom - y).intersect(&bounds),
                scale: positive_or_one(o.scale),
                primary: o.primary,
            }
        })
        .collect();
    sort_monitors(&mut monitors);
    Ok(Desktop { image, monitors })
}

fn desktop_image(union: Rect) -> Result<Image, CaptureError> {
    let (w, h) = (i64::from(union.width), i64::from(union.height));
    if w <= 0 || h <= 0 {
        return Err(CaptureError::NoMonitors);
    }
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err(CaptureError::TooLarge {
            width: w,
            height: h,
        });
    }
    Image::black(union.width as u32, union.height as u32).ok_or(CaptureError::TooLarge {
        width: w,
        height: h,
    })
}

fn scale_coord(v: i32, factor: f64) -> i32 {
    (f64::from(v) * factor).round() as i32
}

fn positive_or_one(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Top-to-bottom, then left-to-right.
fn sort_monitors(monitors: &mut [Monitor]) {
    monitors.sort_by_key(|m| (m.rect.y, m.rect.x));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: u32, h: u32, v: u8) -> Image {
        let mut rgba = vec![v; (w * h * 4) as usize];
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Image::from_rgba(w, h, rgba).unwrap()
    }

    fn shot(name: &str, reported: Rect, image: Image, scale: f32) -> Shot {
        Shot {
            name: name.into(),
            reported,
            scale,
            primary: false,
            image,
        }
    }

    fn red_at(d: &Desktop, x: u32, y: u32) -> u8 {
        d.image.rgba[((y * d.image.width + x) * 4) as usize]
    }

    #[test]
    fn windows_physical_layout_with_negative_origin() {
        // Secondary monitor left of the primary, physical coordinates.
        let d = compose(vec![
            shot(
                "main",
                Rect::new(0, 0, 1920, 1080),
                img(1920, 1080, 10),
                1.5,
            ),
            shot(
                "left",
                Rect::new(-1280, 200, 1280, 720),
                img(1280, 720, 20),
                1.0,
            ),
        ])
        .unwrap();
        assert_eq!((d.image.width, d.image.height), (3200, 1080));
        assert_eq!(d.monitors[0].name, "main");
        assert_eq!(d.monitors[0].rect, Rect::new(1280, 0, 1920, 1080));
        assert_eq!(d.monitors[1].rect, Rect::new(0, 200, 1280, 720));
        assert_eq!(d.monitors[0].scale, 1.5);
        assert_eq!(red_at(&d, 1280, 0), 10);
        assert_eq!(red_at(&d, 0, 200), 20);
        // Gap above the left monitor is opaque black.
        assert_eq!(red_at(&d, 0, 0), 0);
        assert_eq!(d.image.rgba[3], 255);
    }

    #[test]
    fn macos_points_with_retina_and_standard_display() {
        // Retina laptop 1440x900 pt (2880x1800 px) + external 1920x1080 at 1×
        // to its right at x = 1440 pt.
        let d = compose(vec![
            shot(
                "retina",
                Rect::new(0, 0, 1440, 900),
                img(2880, 1800, 1),
                2.0,
            ),
            shot(
                "ext",
                Rect::new(1440, 0, 1920, 1080),
                img(1920, 1080, 2),
                1.0,
            ),
        ])
        .unwrap();
        let retina = &d.monitors[0];
        let ext = &d.monitors[1];
        assert_eq!(retina.rect, Rect::new(0, 0, 2880, 1800));
        // Position scaled by the max factor (2): no overlap with the retina.
        assert_eq!(ext.rect, Rect::new(2880, 0, 1920, 1080));
        assert!(retina.rect.intersect(&ext.rect).is_empty());
    }

    #[test]
    fn linux_global_scale_is_exact() {
        // Logical coordinates at a global 2× scale.
        let d = compose(vec![
            shot("a", Rect::new(0, 0, 960, 540), img(1920, 1080, 1), 2.0),
            shot("b", Rect::new(960, 0, 960, 540), img(1920, 1080, 2), 2.0),
        ])
        .unwrap();
        assert_eq!(d.monitors[1].rect, Rect::new(1920, 0, 1920, 1080));
        assert_eq!((d.image.width, d.image.height), (3840, 1080));
    }

    #[test]
    fn errors() {
        assert_eq!(compose(vec![]).unwrap_err(), CaptureError::NoMonitors);
        let huge = shot("x", Rect::new(40_000, 0, 10, 10), img(10, 10, 0), 1.0);
        let small = shot("y", Rect::new(0, 0, 10, 10), img(10, 10, 0), 1.0);
        assert!(matches!(
            compose(vec![huge, small]),
            Err(CaptureError::TooLarge { .. })
        ));
    }

    #[test]
    fn invalid_scale_becomes_one() {
        let d = compose(vec![shot(
            "a",
            Rect::new(0, 0, 4, 4),
            img(4, 4, 0),
            f32::NAN,
        )])
        .unwrap();
        assert_eq!(d.monitors[0].scale, 1.0);
    }

    #[test]
    fn split_maps_logical_outputs_onto_portal_image() {
        // Two outputs at 1.5× fractional scaling; portal image is physical.
        let outputs = vec![
            Output {
                name: "DP-1".into(),
                logical: Rect::new(1280, 0, 1280, 720),
                scale: 1.5,
                primary: false,
            },
            Output {
                name: "eDP-1".into(),
                logical: Rect::new(0, 0, 1280, 720),
                scale: 1.5,
                primary: true,
            },
        ];
        let d = split(img(3840, 1080, 0), outputs).unwrap();
        assert_eq!(d.monitors[0].name, "eDP-1");
        assert_eq!(d.monitors[0].rect, Rect::new(0, 0, 1920, 1080));
        assert_eq!(d.monitors[1].rect, Rect::new(1920, 0, 1920, 1080));
    }

    #[test]
    fn split_without_outputs_is_one_monitor() {
        let d = split(img(100, 50, 0), vec![]).unwrap();
        assert_eq!(d.monitors.len(), 1);
        assert_eq!(d.monitors[0].rect, Rect::new(0, 0, 100, 50));
        assert!(split(img(0, 0, 0), vec![]).is_err());
    }
}
