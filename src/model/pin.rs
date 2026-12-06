//! Layout and input of the pinned-capture window.
//!
//! Values: docs/BEHAVIOUR.md § Actions, Pin. Sizes are logical pixels at scale 1.0, multiplied by the monitor scale;
//! the image is in physical pixels.

use crate::geom::{Point, Rect};

/// Logical sizes of the pin window.
pub mod metrics {
    /// Top bar height.
    pub const BAR_HEIGHT: f32 = 36.0;
    /// Smallest client width.
    pub const MIN_WIDTH: f32 = 320.0;
    /// Smallest client height.
    pub const MIN_HEIGHT: f32 = 180.0;
    /// Horizontal room left on the monitor by the initial size.
    pub const MARGIN_WIDTH: f32 = 80.0;
    /// Vertical room left on the monitor by the initial size.
    pub const MARGIN_HEIGHT: f32 = 140.0;
    /// Left edge of the "Always on top" check box.
    pub const CHECK_X: f32 = 12.0;
    /// Top of the check box control.
    pub const CHECK_Y: f32 = 8.0;
    /// Height of the check box control.
    pub const CHECK_HEIGHT: f32 = 20.0;
    /// Side of the box itself.
    pub const BOX: f32 = 13.0;
    /// Gap between the box and its label.
    pub const LABEL_GAP: f32 = 4.0;
    /// Label size in pixels (9 pt).
    pub const LABEL_PX: f32 = 9.0 * 96.0 / 72.0;
}

fn px(logical: f32, scale: f32) -> i32 {
    (logical * scale).round() as i32
}

/// Initial client size for an `image` on a monitor of size `area`
/// (physical pixels): the image at 1:1, shrunk to leave the margins,
/// never enlarged, plus the bar.
pub fn initial_size(image: (u32, u32), area: (u32, u32), scale: f32) -> (u32, u32) {
    use metrics::*;
    let (iw, ih) = (f64::from(image.0.max(1)), f64::from(image.1.max(1)));
    let min_w = px(MIN_WIDTH, scale).max(1);
    let min_h = px(MIN_HEIGHT, scale).max(1);
    let max_w = (area.0 as i32 - px(MARGIN_WIDTH, scale)).max(min_w);
    let max_h = (area.1 as i32 - px(MARGIN_HEIGHT, scale)).max(min_h);
    let fit = 1f64.min(f64::from(max_w) / iw).min(f64::from(max_h) / ih);
    let w = ((iw * fit).round() as i32).max(min_w);
    let h = ((ih * fit).round() as i32 + px(BAR_HEIGHT, scale)).max(min_h);
    (w as u32, h as u32)
}

/// Smallest client size.
pub fn min_size(scale: f32) -> (u32, u32) {
    (
        px(metrics::MIN_WIDTH, scale).max(1) as u32,
        px(metrics::MIN_HEIGHT, scale).max(1) as u32,
    )
}

/// The top bar of a client area `width` wide.
pub fn bar(width: u32, scale: f32) -> Rect {
    Rect::new(0, 0, width as i32, px(metrics::BAR_HEIGHT, scale))
}

/// Where the image is drawn: fitted in the area below the bar, keeping its
/// aspect ratio, centred. It grows with the window.
pub fn image_rect(image: (u32, u32), client: (u32, u32), scale: f32) -> Rect {
    let top = px(metrics::BAR_HEIGHT, scale);
    let (bw, bh) = (client.0 as i32, (client.1 as i32 - top).max(0));
    let (iw, ih) = (f64::from(image.0.max(1)), f64::from(image.1.max(1)));
    let fit = (f64::from(bw) / iw).min(f64::from(bh) / ih);
    let w = ((iw * fit).round() as i32).max(1);
    let h = ((ih * fit).round() as i32).max(1);
    Rect::new((bw - w) / 2, top + (bh - h) / 2, w, h)
}

/// The box of the "Always on top" check box.
pub fn check_box(scale: f32) -> Rect {
    use metrics::*;
    let side = px(BOX, scale);
    let y = px(CHECK_Y + (CHECK_HEIGHT - BOX) / 2.0, scale);
    Rect::new(px(CHECK_X, scale), y, side, side)
}

/// The clickable check box control: the box plus a label `label_width`
/// pixels wide.
pub fn check_control(label_width: f32, scale: f32) -> Rect {
    use metrics::*;
    Rect::new(
        px(CHECK_X, scale),
        px(CHECK_Y, scale),
        px(BOX + LABEL_GAP, scale) + label_width.ceil() as i32,
        px(CHECK_HEIGHT, scale),
    )
}

/// What a left press in the window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Toggle "Always on top".
    ToggleOnTop,
    /// Move the window (dragging the image or the bar).
    Drag,
}

/// The effect of a left press at `p` (client coordinates).
pub fn press(p: Point, label_width: f32, scale: f32) -> Press {
    if check_control(label_width, scale).contains(p) {
        Press::ToggleOnTop
    } else {
        Press::Drag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_images_keep_their_size_with_minimums() {
        assert_eq!(initial_size((800, 600), (1920, 1080), 1.0), (800, 636));
        assert_eq!(initial_size((100, 50), (1920, 1080), 1.0), (320, 180));
    }

    #[test]
    fn large_images_shrink_to_leave_the_margins() {
        // max 1840×940: limited by the height, 940 / 1080.
        let (w, h) = initial_size((1920, 1080), (1920, 1080), 1.0);
        assert_eq!((w, h), (1671, 940 + 36));
    }

    #[test]
    fn sizes_scale_with_the_monitor() {
        assert_eq!(initial_size((100, 50), (3840, 2160), 2.0), (640, 360));
        assert_eq!(bar(500, 1.5).height, 54);
    }

    #[test]
    fn image_is_fitted_and_centred_below_the_bar() {
        // 400×(236-36)=200 area, 200×100 image → 400×200.
        assert_eq!(
            image_rect((200, 100), (400, 236), 1.0),
            Rect::new(0, 36, 400, 200)
        );
        // Tall area: centred vertically.
        assert_eq!(
            image_rect((200, 100), (200, 336), 1.0),
            Rect::new(0, 136, 200, 100)
        );
    }

    #[test]
    fn the_check_box_toggles_and_the_rest_drags() {
        assert_eq!(press(Point::new(14, 18), 80.0, 1.0), Press::ToggleOnTop);
        assert_eq!(press(Point::new(100, 18), 80.0, 1.0), Press::ToggleOnTop);
        assert_eq!(press(Point::new(200, 18), 80.0, 1.0), Press::Drag);
        assert_eq!(press(Point::new(50, 200), 80.0, 1.0), Press::Drag);
        assert_eq!(check_box(1.0), Rect::new(12, 12, 13, 13));
    }
}
