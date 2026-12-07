//! Golden-image tests for the overlay frame (toolbar, icons, palette,
//! cursor, text editor, eyedropper), driven through the overlay model, and
//! for the pinned-capture window.
//!
//! After an intentional visual change, regenerate and review the PNGs:
//!     UPDATE_GOLDEN=1 cargo test --test overlay_golden

use std::path::PathBuf;

use cloudshot::geom::{Point, Rect};
use cloudshot::model::annotation::Tool;
use cloudshot::model::color::{Color, ColorFormat};
use cloudshot::model::overlay::palette::DEFAULT_COLORS;
use cloudshot::model::overlay::{Config, Overlay, Screen};
use cloudshot::model::shortcuts::{Bindings, Shortcut};
use cloudshot::model::toolbar::{ToolbarItem, ToolbarPosition};
use cloudshot::render::{icons, overlay};
use tiny_skia::{Pixmap, PremultipliedColorU8};

const W: u32 = 900;
const H: u32 = 560;

fn screenshot() -> Pixmap {
    let mut pm = Pixmap::new(W, H).unwrap();
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i as u32) % W, (i as u32) / W);
        let grid = x % 40 == 0 || y % 40 == 0;
        let (r, g, b) = if grid {
            (60, 60, 60)
        } else {
            (
                (230 - x * 160 / W) as u8,
                (170 + y * 70 / H) as u8,
                (110 + (x + y) * 120 / (W + H)) as u8,
            )
        };
        *px = PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
    }
    pm
}

fn p(x: i32, y: i32) -> Point {
    Point::new(x, y)
}

fn model() -> Overlay {
    Overlay::new(
        vec![Screen {
            rect: Rect::new(0, 0, W as i32, H as i32),
            scale: 1.0,
        }],
        Config {
            reselect_on_outside_click: true,
            bindings: Bindings::default(),
            toolbar_items: ToolbarItem::all().collect(),
            toolbar_position: ToolbarPosition::Top,
            default_tool: Tool::Pen,
            default_color: Color::RED,
            palette: DEFAULT_COLORS.to_vec(),
            max_history: 100,
        },
    )
}

fn select(o: &mut Overlay, a: Point, b: Point) {
    o.pointer_down(a);
    o.pointer_move(b);
    o.pointer_up(b);
}

fn frame(o: &Overlay, tooltip: Option<&str>) -> Pixmap {
    let shot = screenshot();
    let viewport = Rect::new(0, 0, W as i32, H as i32);
    let base = overlay::render_base(&shot, o.committed_elements(), viewport).unwrap();
    let mut canvas = Pixmap::new(W, H).unwrap();
    let f = overlay::Frame {
        viewport,
        tooltip,
        hint: "Click to copy to clipboard",
        color_format: ColorFormat::Hex,
    };
    overlay::draw_frame(&mut canvas, &base, &shot, o, &f);
    canvas
}

fn check(name: &str, actual: &Pixmap) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.png"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() || !path.exists() {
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
         If the change is intended: UPDATE_GOLDEN=1 cargo test --test overlay_golden"
    );
}

#[test]
fn toolbar_icons() {
    let count = ToolbarItem::all().count() as u32;
    let mut pm = Pixmap::new(count * 44 + 8, 3 * 44 + 8).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(33, 33, 33, 255));
    for (i, item) in ToolbarItem::all().enumerate() {
        let x = 4.0 + 44.0 * i as f32 + 22.0;
        icons::draw_icon(&mut pm, item, x, 26.0, 1.0, false, Color::RED);
        icons::draw_icon(&mut pm, item, x, 70.0, 1.0, true, Color::rgb(0, 120, 255));
    }
    // Scale 2 for a few icons with fine detail.
    let fine = [
        ToolbarItem::Tool(Tool::Pen),
        ToolbarItem::Tool(Tool::Eraser),
        ToolbarItem::Undo,
        ToolbarItem::Translate,
        ToolbarItem::Scp,
        ToolbarItem::Pin,
        ToolbarItem::Move,
    ];
    for (i, item) in fine.into_iter().enumerate() {
        let x = 4.0 + 88.0 * i as f32 + 44.0;
        icons::draw_icon(&mut pm, item, x, 114.0, 2.0, false, Color::RED);
    }
    check("overlay_icons", &pm);
}

#[test]
fn selection_toolbar_tooltip_and_cursor() {
    let mut o = model();
    select(&mut o, p(60, 120), p(840, 440));
    // A committed rectangle and a live line.
    o.set_tool(Tool::Rectangle);
    o.pointer_down(p(100, 160));
    o.pointer_move(p(300, 300));
    o.pointer_up(p(300, 300));
    o.set_tool(Tool::Line);
    o.pointer_down(p(400, 200));
    o.pointer_move(p(700, 380));
    // Hover the Save button for the tooltip, as the binary would after the
    // delay; the pointer then sits over the toolbar (system cursor).
    let save = o
        .toolbar()
        .unwrap()
        .buttons
        .iter()
        .find(|(i, _)| *i == ToolbarItem::Save)
        .map(|(_, r)| r.center())
        .unwrap();
    o.pointer_up(p(700, 380));
    o.pointer_move(save);
    check("overlay_selection", &frame(&o, Some("Save (Ctrl+S)")));
}

#[test]
fn eraser_preview_and_inverted_cursor() {
    let mut o = model();
    select(&mut o, p(60, 120), p(840, 440));
    o.set_tool(Tool::Pen);
    o.pointer_down(p(200, 250));
    o.pointer_move(p(500, 300));
    o.pointer_up(p(500, 300));
    o.set_tool(Tool::Eraser);
    o.pointer_move(p(350, 380));
    check("overlay_eraser", &frame(&o, None));
}

#[test]
fn cursor_stands_out_on_the_dimmed_screen() {
    // Before any selection the whole screen is dimmed: the cross must not
    // turn into the same grey as the dimmed background.
    let mut o = model();
    o.pointer_move(p(60, 60));
    let f = frame(&o, None);
    check(
        "overlay_cursor",
        &f.clone_rect(tiny_skia::IntRect::from_xywh(30, 30, 60, 60).unwrap())
            .unwrap(),
    );
}

#[test]
fn palette_marks_the_current_colour() {
    let mut o = model();
    select(&mut o, p(60, 120), p(840, 440));
    o.set_color(Color::rgb(0x29, 0x62, 0xFF));
    o.activate(ToolbarItem::Color);
    o.pointer_move(p(450, 300));
    check("overlay_palette", &frame(&o, None));
}

#[test]
fn palette_with_open_picker_and_extra_colour() {
    let mut o = model();
    select(&mut o, p(60, 120), p(840, 440));
    o.set_color(Color::rgb(0x8E, 0x24, 0xAA));
    o.activate(ToolbarItem::Color);
    let add = o.palette().unwrap().add;
    o.pointer_down(add.center());
    o.pointer_up(add.center());
    o.pointer_move(p(700, 400));
    check("overlay_picker", &frame(&o, None));
}

#[test]
fn move_mode_and_text_editor() {
    let mut o = model();
    select(&mut o, p(60, 120), p(840, 440));
    o.set_tool(Tool::Text);
    o.pointer_down(p(120, 200));
    o.text_input("Hola ñ");
    o.pointer_move(p(500, 400));
    check("overlay_text", &frame(&o, None));

    let mut o = model();
    select(&mut o, p(60, 120), p(840, 440));
    o.set_move_mode();
    o.pointer_move(p(450, 300));
    check("overlay_move_mode", &frame(&o, None));
}

#[test]
fn eyedropper_lens_and_hint() {
    let mut o = model();
    let picker: Shortcut = "Ctrl+V".parse().unwrap();
    o.key(&picker);
    assert!(o.eyedropper());
    o.pointer_move(p(830, 500));
    check("overlay_eyedropper", &frame(&o, None));
}

#[test]
fn committed_annotations_are_in_the_base_layer() {
    let mut o = model();
    select(&mut o, p(10, 10), p(300, 300));
    let shot = screenshot();
    let viewport = Rect::new(0, 0, W as i32, H as i32);
    let before = overlay::render_base(&shot, o.committed_elements(), viewport).unwrap();
    o.pointer_down(p(50, 50));
    o.pointer_move(p(150, 150));
    let live = overlay::render_base(&shot, o.committed_elements(), viewport).unwrap();
    assert_eq!(
        before.plain().data(),
        live.plain().data(),
        "a live stroke is not in the base"
    );
    o.pointer_up(p(150, 150));
    assert_eq!(o.committed_elements().len(), 1);
}

#[test]
fn pin_window_fits_and_centres_the_image() {
    let image = cloudshot::render::render_selection(
        &screenshot(),
        Rect::new(100, 80, 300, 200),
        &[],
        false,
    )
    .unwrap();
    // Wider than the image's aspect: centred horizontally, enlarged.
    let mut on = Pixmap::new(520, 336).unwrap();
    cloudshot::render::pin::draw_pin(&mut on, &image, true, "Always on top", 1.0);
    check("pin_on_top", &on);
    // HiDPI bar and check box (off); the image fills the area.
    let mut off = Pixmap::new(600, 472).unwrap();
    cloudshot::render::pin::draw_pin(&mut off, &image, false, "Siempre encima", 2.0);
    check("pin_hidpi_off", &off);
}
