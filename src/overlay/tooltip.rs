//! Toolbar tooltip timing: 300 ms initial delay, 4 s auto-hide.

use std::time::{Duration, Instant};

use cloudshot::model::toolbar::ToolbarItem;

const DELAY: Duration = Duration::from_millis(300);
const VISIBLE: Duration = Duration::from_millis(4000);

/// Which button's tooltip shows, and when.
#[derive(Debug, Default)]
pub(crate) struct Tooltip {
    hovered: Option<(ToolbarItem, Instant)>,
}

impl Tooltip {
    /// Records the hovered button. Returns whether it changed.
    pub(crate) fn hover(&mut self, item: Option<ToolbarItem>, now: Instant) -> bool {
        if self.hovered.map(|(i, _)| i) == item {
            return false;
        }
        self.hovered = item.map(|i| (i, now));
        true
    }

    /// The button whose tooltip is visible at `now`.
    pub(crate) fn visible(&self, now: Instant) -> Option<ToolbarItem> {
        let (item, since) = self.hovered?;
        let elapsed = now.saturating_duration_since(since);
        (DELAY..DELAY + VISIBLE).contains(&elapsed).then_some(item)
    }

    /// Next time the visibility changes.
    pub(crate) fn next_change(&self, now: Instant) -> Option<Instant> {
        let (_, since) = self.hovered?;
        [since + DELAY, since + DELAY + VISIBLE]
            .into_iter()
            .find(|t| *t > now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_after_the_delay_and_hides_after_four_seconds() {
        let t0 = Instant::now();
        let mut t = Tooltip::default();
        assert!(t.hover(Some(ToolbarItem::Copy), t0));
        assert_eq!(t.visible(t0 + Duration::from_millis(100)), None);
        assert_eq!(
            t.visible(t0 + Duration::from_millis(400)),
            Some(ToolbarItem::Copy)
        );
        assert_eq!(t.visible(t0 + Duration::from_millis(4400)), None);
        assert_eq!(t.next_change(t0), Some(t0 + DELAY));
        assert_eq!(
            t.next_change(t0 + Duration::from_secs(1)),
            Some(t0 + DELAY + VISIBLE)
        );
        assert_eq!(t.next_change(t0 + Duration::from_secs(5)), None);
    }

    #[test]
    fn moving_within_the_same_button_keeps_the_timer() {
        let t0 = Instant::now();
        let mut t = Tooltip::default();
        t.hover(Some(ToolbarItem::Save), t0);
        assert!(!t.hover(Some(ToolbarItem::Save), t0 + Duration::from_secs(1)));
        assert!(t.hover(None, t0 + Duration::from_secs(1)));
        assert_eq!(t.visible(t0 + Duration::from_secs(1)), None);
    }
}
