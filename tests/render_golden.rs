//! Golden-image tests for the renderer.
//!
//! Each scene is compared with `tests/golden/<name>.png` with a small
//! tolerance (anti-aliasing may differ slightly between architectures).
//!
//! After an intentional visual change, regenerate and review the PNGs before
//! committing them:
//!     UPDATE_GOLDEN=1 cargo test --test render_golden

use std::path::PathBuf;

use cloudshot::geom::{Point, Rect};
use cloudshot::model::annotation::{Element, Tool};
use cloudshot::model::color::Color;
use cloudshot::render;
use tiny_skia::{Pixmap, PremultipliedColorU8};

const W: u32 = 240;
const H: u32 = 160;

/// Synthetic screenshot: a gradient with a grid, so pixelation and
/// highlighter transparency are visible.
fn screenshot() -> Pixmap {
    let mut pm = Pixmap::new(W, H).unwrap();
    for (i, p) in pm.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i as u32) % W, (i as u32) / W);
        let grid = x % 20 == 0 || y % 20 == 0;
        let (r, g, b) = if grid {
            (40, 40, 40)
        } else {
            (
                (200 - x * 120 / W) as u8,
                (180 + y * 60 / H) as u8,
                (120 + (x + y) * 100 / (W + H)) as u8,
            )
        };
        *p = PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
    }
    pm
}

fn p(x: i32, y: i32) -> Point {
    Point::new(x, y)
}

const RED: Color = Color::RED;
const BLUE: Color = Color::rgb(30, 90, 230);
const YELLOW: Color = Color::rgb(255, 230, 0);

fn scene(elements: &[Element]) -> Pixmap {
    let shot = screenshot();
    render::render_selection(&shot, Rect::new(0, 0, W as i32, H as i32), elements, true).unwrap()
}

fn check(name: &str, actual: &Pixmap) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.png"));
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    if update || !path.exists() {
        actual.save_png(&path).unwrap();
        eprintln!("golden written: {}", path.display());
        return;
    }
    let expected = Pixmap::load_png(&path).unwrap();
    assert_eq!(
        (expected.width(), expected.height()),
        (actual.width(), actual.height()),
        "{name}: size differs"
    );
    let mut differing = 0usize;
    let mut max_diff = 0u8;
    for (a, b) in actual.data().iter().zip(expected.data()) {
        let d = a.abs_diff(*b);
        max_diff = max_diff.max(d);
        if d > 3 {
            differing += 1;
        }
    }
    let allowed = actual.data().len() / 200; // 0.5 % of the channels
    assert!(
        differing <= allowed,
        "{name}: {differing} channels differ by > 3 (max {max_diff}). \
         If the change is intended: UPDATE_GOLDEN=1 cargo test --test render_golden"
    );
}

#[test]
fn pen() {
    let pts = (0..40)
        .map(|i| {
            let t = i as f32 / 39.0;
            p(
                20 + (t * 200.0) as i32,
                80 + ((t * 12.0).sin() * 40.0) as i32,
            )
        })
        .collect();
    check("pen", &scene(&[Element::pen(pts, RED, 1.0)]));
}

#[test]
fn rectangle() {
    check(
        "rectangle",
        &scene(&[
            Element::two_point(Tool::Rectangle, p(30, 30), p(150, 110), RED, 1.0),
            Element::two_point(Tool::Rectangle, p(210, 140), p(120, 60), BLUE, 1.0),
        ]),
    );
}

#[test]
fn filled_rectangle() {
    check(
        "filled_rectangle",
        &scene(&[Element::two_point(
            Tool::FilledRectangle,
            p(40, 30),
            p(200, 120),
            BLUE,
            1.0,
        )]),
    );
}

#[test]
fn pixelate() {
    check(
        "pixelate",
        &scene(&[
            // Pixelate samples the original capture: the line below is not pixelated.
            Element::two_point(Tool::Line, p(10, 80), p(230, 80), RED, 1.0),
            Element::two_point(Tool::Pixelate, p(35, 25), p(205, 135), RED, 1.0),
        ]),
    );
}

#[test]
fn arrow() {
    check(
        "arrow",
        &scene(&[
            Element::two_point(Tool::Arrow, p(20, 140), p(220, 20), RED, 1.0),
            Element::two_point(Tool::Arrow, p(200, 140), p(60, 120), BLUE, 1.0),
            // Zero-length arrow: nothing is drawn.
            Element::two_point(Tool::Arrow, p(5, 5), p(5, 5), RED, 1.0),
        ]),
    );
}

#[test]
fn highlighter() {
    check(
        "highlighter",
        &scene(&[
            Element::two_point(Tool::Highlighter, p(20, 60), p(220, 60), YELLOW, 1.0),
            // Overlaps accumulate (SourceOver), like real highlighter ink.
            Element::two_point(Tool::Highlighter, p(120, 20), p(120, 140), YELLOW, 1.0),
        ]),
    );
}

#[test]
fn line() {
    check(
        "line",
        &scene(&[
            Element::two_point(Tool::Line, p(20, 20), p(220, 140), RED, 1.0),
            Element::two_point(Tool::Line, p(20, 140), p(220, 140), BLUE, 1.0),
        ]),
    );
}

#[test]
fn steps() {
    check(
        "steps",
        &scene(&[
            Element::step(p(40, 50), 1, RED, 1.0),
            Element::step(p(110, 50), 2, YELLOW, 1.0),
            Element::step(p(180, 50), 10, BLUE, 1.0),
            Element::step(p(110, 115), 3, RED, 1.5),
        ]),
    );
}

#[test]
fn text() {
    check(
        "text",
        &scene(&[
            Element::text(p(10, 20), "Hola, CloudShot", RED, 1.0),
            Element::text(p(10, 70), "Añadir ñ € 123", BLUE, 1.0),
            Element::text(p(10, 110), "x1.5", RED, 1.5),
        ]),
    );
}

#[test]
fn hidpi_scale() {
    // Same scene at scale 2: widths, arrow head and radii double.
    check(
        "hidpi_scale",
        &scene(&[
            Element::two_point(Tool::Arrow, p(20, 130), p(200, 40), RED, 2.0),
            Element::two_point(Tool::Rectangle, p(30, 20), p(110, 80), BLUE, 2.0),
            Element::step(p(190, 120), 7, YELLOW, 2.0),
        ]),
    );
}

#[test]
fn export_crops_and_clips_annotations() {
    let shot = screenshot();
    let elements = [
        Element::two_point(Tool::Rectangle, p(10, 10), p(230, 150), RED, 1.0),
        Element::step(p(60, 60), 1, BLUE, 1.0),
    ];
    // Selection overflowing right/bottom is clipped to the capture.
    let out =
        render::render_selection(&shot, Rect::new(50, 40, 400, 400), &elements, true).unwrap();
    assert_eq!((out.width(), out.height()), (W - 50, H - 40));
    check("export_crop", &out);

    // OCR exports without annotations: identical to the capture.
    let plain =
        render::render_selection(&shot, Rect::new(50, 40, 100, 50), &elements, false).unwrap();
    for y in 0..50 {
        for x in 0..100 {
            assert_eq!(plain.pixel(x, y), shot.pixel(x + 50, y + 40));
        }
    }

    // Selection entirely outside.
    assert!(
        render::render_selection(&shot, Rect::new(500, 500, 10, 10), &elements, true).is_none()
    );
}

#[test]
fn rgba_roundtrip() {
    let rgba: Vec<u8> = (0..4 * 4 * 4).map(|i| (i * 7 % 256) as u8).collect();
    let opaque: Vec<u8> = rgba
        .chunks(4)
        .flat_map(|c| [c[0], c[1], c[2], 255])
        .collect();
    let pm = render::pixmap_from_rgba(4, 4, &opaque).unwrap();
    assert_eq!(render::pixmap_to_rgba(&pm), opaque);
    assert!(render::pixmap_from_rgba(4, 4, &opaque[..10]).is_none());
}

#[test]
fn translucent_pixels_are_premultiplied_in_place() {
    let pm =
        render::pixmap_from_rgba_vec(2, 1, vec![200, 100, 50, 255, 200, 100, 50, 128]).unwrap();
    let expected = tiny_skia::ColorU8::from_rgba(200, 100, 50, 128).premultiply();
    assert_eq!(
        pm.pixels()[0],
        tiny_skia::ColorU8::from_rgba(200, 100, 50, 255).premultiply()
    );
    assert_eq!(pm.pixels()[1], expected);
    assert!(render::pixmap_from_rgba_vec(2, 2, vec![0; 8]).is_none());
}
