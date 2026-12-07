//! Capture toolbar: buttons, groups, size and placement next to the
//! selection.
//!
//! Drawing lives in `render::toolbar`. Values: docs/BEHAVIOUR.md § Toolbar.

use crate::geom::{Point, Rect};
use crate::model::annotation::Tool;
use crate::model::shortcuts::Action;

/// Sizes at scale 1.0.
pub mod metrics {
    /// Diameter of a round button.
    pub const BUTTON: i32 = 36;
    /// Gap between buttons of one group.
    pub const SPACING: i32 = 4;
    /// Gap between groups.
    pub const GROUP_SPACING: i32 = 10;
    /// Padding along the toolbar.
    pub const PAD_LONG: i32 = 10;
    /// Padding across the toolbar.
    pub const PAD_SHORT: i32 = 8;
    /// Gap between the selection and the toolbar, and minimum distance to
    /// the screen edge.
    pub const MARGIN: i32 = 8;
    /// Corner radius of the container.
    pub const RADIUS: f32 = 10.0;
}

/// A toolbar button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolbarItem {
    /// Selects a drawing tool.
    Tool(Tool),
    /// Toggles move-selection mode.
    Move,
    /// Opens the colour palette (not the eyedropper).
    Color,
    /// Undo.
    Undo,
    /// Copy to clipboard.
    Copy,
    /// Save to file.
    Save,
    /// OCR.
    Ocr,
    /// OCR, then translate.
    Translate,
    /// SCP upload.
    Scp,
    /// Pin window.
    Pin,
    /// Close the overlay.
    Close,
}

impl ToolbarItem {
    /// All buttons in toolbar order.
    pub fn all() -> impl Iterator<Item = ToolbarItem> {
        Tool::ALL.into_iter().map(ToolbarItem::Tool).chain([
            Self::Move,
            Self::Color,
            Self::Undo,
            Self::Copy,
            Self::Save,
            Self::Ocr,
            Self::Translate,
            Self::Scp,
            Self::Pin,
            Self::Close,
        ])
    }

    /// Group index: tools, editing, output.
    pub const fn group(self) -> u8 {
        match self {
            Self::Tool(_) => 0,
            Self::Move | Self::Color | Self::Undo => 1,
            _ => 2,
        }
    }

    /// Stable identifier used in settings files (also the `Tool…Enabled`
    /// names of an imported `settings.xml`; the colour button is
    /// `ColorPicker` there).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Tool(t) => t.name(),
            Self::Move => "Move",
            Self::Color => "ColorPicker",
            Self::Undo => "Undo",
            Self::Copy => "Copy",
            Self::Save => "Save",
            Self::Ocr => "Ocr",
            Self::Translate => "Translate",
            Self::Scp => "Scp",
            Self::Pin => "Pin",
            Self::Close => "Close",
        }
    }

    /// Overlay action whose shortcut triggers this button, shown in its
    /// tooltip. The Color button has none: the eyedropper shortcut is a
    /// different feature.
    pub const fn action(self) -> Option<Action> {
        Some(match self {
            Self::Tool(t) => Action::Tool(t),
            Self::Move => Action::MoveSelection,
            Self::Color => return None,
            Self::Undo => Action::Undo,
            Self::Copy => Action::Copy,
            Self::Save => Action::Save,
            Self::Ocr => Action::Ocr,
            Self::Translate => Action::Translate,
            Self::Scp => Action::Scp,
            Self::Pin => Action::Pin,
            Self::Close => Action::Cancel,
        })
    }

    /// Inverse of [`ToolbarItem::name`], case-insensitive.
    pub fn from_name(s: &str) -> Option<Self> {
        Self::all().find(|i| i.name().eq_ignore_ascii_case(s.trim()))
    }
}

/// Side of the selection where the toolbar is tried first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolbarPosition {
    /// Above the selection.
    #[default]
    Top,
    /// Below the selection.
    Bottom,
    /// Left of the selection.
    Left,
    /// Right of the selection.
    Right,
}

impl ToolbarPosition {
    /// All positions, in fallback order.
    pub const ALL: [ToolbarPosition; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    /// Stable identifier used in settings files.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Bottom => "Bottom",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    /// Inverse of [`ToolbarPosition::name`], case-insensitive.
    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(s.trim()))
    }

    const fn orientation(self) -> Orientation {
        match self {
            Self::Top | Self::Bottom => Orientation::Horizontal,
            Self::Left | Self::Right => Orientation::Vertical,
        }
    }
}

/// Direction the buttons run in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// Left to right.
    Horizontal,
    /// Top to bottom.
    Vertical,
}

/// A placed toolbar, in image space.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Container rectangle.
    pub rect: Rect,
    /// Button direction.
    pub orientation: Orientation,
    /// Visible buttons and their square bounds.
    pub buttons: Vec<(ToolbarItem, Rect)>,
    /// Scale the sizes were computed at.
    pub scale: f32,
}

impl Layout {
    /// Places the toolbar for `selection`. `bounds` is the monitor that
    /// shows the selection; `scale` is that monitor's scale factor.
    ///
    /// Try `preferred`, then Top, Bottom, Left, Right,
    /// centred on that edge `MARGIN` away from the selection; the first that
    /// fits inside `bounds` wins, otherwise Bottom. The result is clamped
    /// `MARGIN` inside `bounds`.
    pub fn place(
        items: &[ToolbarItem],
        selection: Rect,
        bounds: Rect,
        preferred: ToolbarPosition,
        scale: f32,
    ) -> Self {
        let s = |v: i32| scaled(v, scale);
        let margin = s(metrics::MARGIN);
        let order = std::iter::once(preferred)
            .chain(ToolbarPosition::ALL.into_iter().filter(|p| *p != preferred));

        let mut chosen = None;
        for position in order {
            let orientation = position.orientation();
            let (w, h) = size(items, orientation, scale);
            let origin = location(position, selection, w, h, margin);
            let rect = Rect::new(origin.x, origin.y, w, h);
            if contains_rect(&bounds, &rect) {
                chosen = Some((orientation, rect));
                break;
            }
        }
        let (orientation, rect) = chosen.unwrap_or_else(|| {
            let (w, h) = size(items, Orientation::Horizontal, scale);
            let o = location(ToolbarPosition::Bottom, selection, w, h, margin);
            (Orientation::Horizontal, Rect::new(o.x, o.y, w, h))
        });
        let rect = clamp_inside(rect, bounds, margin);
        Self {
            rect,
            orientation,
            buttons: button_rects(items, rect, orientation, scale),
            scale,
        }
    }

    /// Button under `p`.
    pub fn hit(&self, p: Point) -> Option<ToolbarItem> {
        self.buttons
            .iter()
            .find(|(_, r)| r.contains(p))
            .map(|(item, _)| *item)
    }

    /// Whether `p` is over the container.
    pub fn contains(&self, p: Point) -> bool {
        self.rect.contains(p)
    }
}

fn scaled(v: i32, scale: f32) -> i32 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    (v as f32 * scale).round() as i32
}

fn groups(items: &[ToolbarItem]) -> i32 {
    if items.is_empty() {
        return 0;
    }
    1 + items
        .windows(2)
        .filter(|w| w[0].group() != w[1].group())
        .count() as i32
}

/// Width and height for an orientation.
fn size(items: &[ToolbarItem], orientation: Orientation, scale: f32) -> (i32, i32) {
    let s = |v: i32| scaled(v, scale);
    let n = items.len() as i32;
    let main = if n == 0 {
        0
    } else {
        let g = groups(items);
        n * s(metrics::BUTTON) + (n - g) * s(metrics::SPACING) + (g - 1) * s(metrics::GROUP_SPACING)
    };
    let long = 2 * s(metrics::PAD_LONG) + main;
    let short = 2 * s(metrics::PAD_SHORT) + s(metrics::BUTTON);
    match orientation {
        Orientation::Horizontal => (long, short),
        Orientation::Vertical => (short, long),
    }
}

fn location(position: ToolbarPosition, sel: Rect, w: i32, h: i32, margin: i32) -> Point {
    match position {
        ToolbarPosition::Top => {
            Point::new(sel.left() + (sel.width - w) / 2, sel.top() - h - margin)
        }
        ToolbarPosition::Bottom => {
            Point::new(sel.left() + (sel.width - w) / 2, sel.bottom() + margin)
        }
        ToolbarPosition::Left => {
            Point::new(sel.left() - w - margin, sel.top() + (sel.height - h) / 2)
        }
        ToolbarPosition::Right => {
            Point::new(sel.right() + margin, sel.top() + (sel.height - h) / 2)
        }
    }
}

fn contains_rect(outer: &Rect, inner: &Rect) -> bool {
    inner.left() >= outer.left()
        && inner.top() >= outer.top()
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

fn clamp_inside(r: Rect, bounds: Rect, margin: i32) -> Rect {
    let x =
        r.x.min(bounds.right() - r.width - margin)
            .max(bounds.x + margin);
    let y =
        r.y.min(bounds.bottom() - r.height - margin)
            .max(bounds.y + margin);
    Rect::new(x, y, r.width, r.height)
}

fn button_rects(
    items: &[ToolbarItem],
    rect: Rect,
    orientation: Orientation,
    scale: f32,
) -> Vec<(ToolbarItem, Rect)> {
    let s = |v: i32| scaled(v, scale);
    let button = s(metrics::BUTTON);
    let mut offset = 0;
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let r = match orientation {
            Orientation::Horizontal => Rect::new(
                rect.x + s(metrics::PAD_LONG) + offset,
                rect.y + s(metrics::PAD_SHORT),
                button,
                button,
            ),
            Orientation::Vertical => Rect::new(
                rect.x + s(metrics::PAD_SHORT),
                rect.y + s(metrics::PAD_LONG) + offset,
                button,
                button,
            ),
        };
        out.push((*item, r));
        offset += button + s(metrics::SPACING);
        if items
            .get(i + 1)
            .is_some_and(|next| next.group() != item.group())
        {
            offset += s(metrics::GROUP_SPACING) - s(metrics::SPACING);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_map_to_their_shortcut_actions() {
        assert_eq!(ToolbarItem::Close.action(), Some(Action::Cancel));
        assert_eq!(ToolbarItem::Move.action(), Some(Action::MoveSelection));
        assert_eq!(ToolbarItem::Color.action(), None);
        assert_eq!(ToolbarItem::Translate.action(), Some(Action::Translate));
        assert_eq!(
            ToolbarItem::Tool(Tool::Text).action(),
            Some(Action::Tool(Tool::Text))
        );
    }

    const SCREEN: Rect = Rect::new(0, 0, 1920, 1080);

    fn all() -> Vec<ToolbarItem> {
        ToolbarItem::all().collect()
    }

    #[test]
    fn full_toolbar_size_matches_the_specification() {
        // 20 buttons in 3 groups: 20*36 + 17*4 + 2*10 = 808, + 2*10 padding.
        let l = Layout::place(
            &all(),
            Rect::new(600, 500, 800, 300),
            SCREEN,
            ToolbarPosition::Top,
            1.0,
        );
        assert_eq!((l.rect.width, l.rect.height), (828, 52));
        assert_eq!(l.orientation, Orientation::Horizontal);
        // Centred above the selection, 8 px away.
        assert_eq!(
            l.rect,
            Rect::new(600 + (800 - 828) / 2, 500 - 52 - 8, 828, 52)
        );
    }

    #[test]
    fn group_gaps_are_wider() {
        let l = Layout::place(
            &all(),
            Rect::new(600, 500, 800, 300),
            SCREEN,
            ToolbarPosition::Top,
            1.0,
        );
        let x = |i: usize| l.buttons[i].1.x - l.rect.x;
        assert_eq!(x(0), 10);
        assert_eq!(x(1), 10 + 40);
        // Text (index 9) → Move (index 10): 36 + 10.
        assert_eq!(x(10) - x(9), 46);
    }

    #[test]
    fn falls_back_when_the_preferred_side_does_not_fit() {
        // Selection touching the top edge: Top fails, Bottom wins.
        let sel = Rect::new(600, 0, 800, 300);
        let l = Layout::place(&all(), sel, SCREEN, ToolbarPosition::Top, 1.0);
        assert_eq!(l.rect.y, 308);

        // Full-height selection: no side fits horizontally; Left is tried
        // after Bottom and is vertical.
        let sel = Rect::new(900, 0, 400, 1080);
        let few: Vec<_> = all().into_iter().take(5).collect();
        let l = Layout::place(&few, sel, SCREEN, ToolbarPosition::Top, 1.0);
        assert_eq!(l.orientation, Orientation::Vertical);
        assert!(l.rect.right() <= sel.left());
    }

    #[test]
    fn nothing_fits_gives_bottom_clamped_inside() {
        let l = Layout::place(&all(), SCREEN, SCREEN, ToolbarPosition::Right, 1.0);
        assert_eq!(l.orientation, Orientation::Horizontal);
        assert_eq!(l.rect.bottom(), 1080 - 8);
    }

    #[test]
    fn scale_multiplies_sizes() {
        let items = [ToolbarItem::Close];
        let l = Layout::place(
            &items,
            Rect::new(500, 500, 100, 100),
            SCREEN,
            ToolbarPosition::Top,
            2.0,
        );
        assert_eq!((l.rect.width, l.rect.height), (2 * (20 + 36), 2 * 52));
    }

    #[test]
    fn hit_testing() {
        let l = Layout::place(
            &all(),
            Rect::new(600, 500, 800, 300),
            SCREEN,
            ToolbarPosition::Top,
            1.0,
        );
        let (item, r) = l.buttons[3];
        assert_eq!(l.hit(Point::new(r.x + 5, r.y + 5)), Some(item));
        assert_eq!(l.hit(Point::new(l.rect.x + 1, l.rect.y + 1)), None);
        assert!(l.contains(Point::new(l.rect.x + 1, l.rect.y + 1)));
    }

    #[test]
    fn names_roundtrip() {
        let items = all();
        assert_eq!(items.len(), 20);
        for i in items {
            assert_eq!(ToolbarItem::from_name(i.name()), Some(i));
        }
        for p in ToolbarPosition::ALL {
            assert_eq!(ToolbarPosition::from_name(p.name()), Some(p));
        }
    }
}
