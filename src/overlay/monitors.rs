//! Pairs captured monitors with the windowing system's monitors.
//!
//! Capture backends and winit enumerate monitors independently. They are
//! matched by name first, then by position relative to the desktop origin,
//! then by order (Wayland may report every output at 0,0).

use cloudshot::capture::Monitor;

/// What winit tells about a monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OsMonitor {
    pub(crate) name: Option<String>,
    pub(crate) x: i32,
    pub(crate) y: i32,
}

/// For each captured monitor, the index of its winit monitor. `None` when
/// no candidate is left.
pub(crate) fn pair(captured: &[Monitor], os: &[OsMonitor]) -> Vec<Option<usize>> {
    let mut used = vec![false; os.len()];
    let mut result = vec![None; captured.len()];

    let take = |result: &mut [Option<usize>], i: usize, j: usize, used: &mut [bool]| {
        result[i] = Some(j);
        used[j] = true;
    };

    // 1. Same name, when it is unique on both sides.
    for (i, m) in captured.iter().enumerate() {
        let same: Vec<usize> = os
            .iter()
            .enumerate()
            .filter(|(j, o)| !used[*j] && o.name.as_deref() == Some(m.name.as_str()))
            .map(|(j, _)| j)
            .collect();
        let unique_here = captured.iter().filter(|c| c.name == m.name).count() == 1;
        if let ([j], true) = (same.as_slice(), unique_here) {
            take(&mut result, i, *j, &mut used);
        }
    }

    // 2. Same position relative to the top-left of the desktop.
    let (ox, oy) = (
        os.iter().map(|o| o.x).min().unwrap_or(0),
        os.iter().map(|o| o.y).min().unwrap_or(0),
    );
    let distinct = {
        let mut p: Vec<(i32, i32)> = os.iter().map(|o| (o.x, o.y)).collect();
        p.sort_unstable();
        p.dedup();
        p.len() == os.len()
    };
    if distinct {
        for (i, m) in captured.iter().enumerate() {
            if result[i].is_some() {
                continue;
            }
            let hit = os
                .iter()
                .enumerate()
                .find(|(j, o)| !used[*j] && o.x - ox == m.rect.x && o.y - oy == m.rect.y);
            if let Some((j, _)) = hit {
                take(&mut result, i, j, &mut used);
            }
        }
    }

    // 3. Whatever is left, in top-to-bottom, left-to-right order.
    let mut free: Vec<usize> = (0..os.len()).filter(|j| !used[*j]).collect();
    free.sort_by_key(|j| (os[*j].y, os[*j].x));
    let mut free = free.into_iter();
    for slot in result.iter_mut().filter(|s| s.is_none()) {
        *slot = free.next();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use cloudshot::geom::Rect;

    fn cap(name: &str, x: i32, y: i32) -> Monitor {
        Monitor {
            name: name.into(),
            rect: Rect::new(x, y, 1920, 1080),
            scale: 1.0,
            primary: false,
        }
    }

    fn os(name: Option<&str>, x: i32, y: i32) -> OsMonitor {
        OsMonitor {
            name: name.map(String::from),
            x,
            y,
        }
    }

    #[test]
    fn names_win() {
        let c = [cap("DP-1", 0, 0), cap("HDMI-1", 1920, 0)];
        let o = [os(Some("HDMI-1"), 0, 0), os(Some("DP-1"), 1920, 0)];
        assert_eq!(pair(&c, &o), vec![Some(1), Some(0)]);
    }

    #[test]
    fn positions_are_relative_to_the_desktop_origin() {
        // A monitor left of the primary has negative OS coordinates.
        let c = [cap("a", 0, 0), cap("b", 1920, 0)];
        let o = [os(None, 0, 0), os(None, -1920, 0)];
        assert_eq!(pair(&c, &o), vec![Some(1), Some(0)]);
    }

    #[test]
    fn falls_back_to_order() {
        let c = [cap("x", 0, 0), cap("y", 1920, 0)];
        let o = [os(None, 0, 0), os(None, 0, 0)];
        assert_eq!(pair(&c, &o), vec![Some(0), Some(1)]);
    }

    #[test]
    fn missing_monitors_get_none() {
        let c = [cap("x", 0, 0), cap("y", 1920, 0)];
        let o = [os(Some("x"), 0, 0)];
        assert_eq!(pair(&c, &o), vec![Some(0), None]);
    }
}
