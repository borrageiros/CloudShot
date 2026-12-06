//! Frame timings of one overlay, written to the log when it closes, so a
//! slow overlay can be measured on the machine where it is slow.

use std::time::Duration;

/// Frames slower than this count as slow: under 30 frames per second.
const SLOW: Duration = Duration::from_millis(33);

/// Time spent on one frame of one window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct FrameTiming {
    /// Drawing the frame, a rebuilt base layer included.
    pub(crate) render: Duration,
    /// Copying the frame into the window and presenting it.
    pub(crate) present: Duration,
}

impl FrameTiming {
    /// The whole frame.
    pub(crate) fn total(self) -> Duration {
        self.render.saturating_add(self.present)
    }
}

/// Sums of every frame of one overlay.
#[derive(Debug, Default)]
pub(crate) struct FrameStats {
    frames: u32,
    slow: u32,
    render: Duration,
    present: Duration,
    max: Duration,
}

impl FrameStats {
    /// Counts one frame.
    pub(crate) fn add(&mut self, t: FrameTiming) {
        self.frames = self.frames.saturating_add(1);
        if t.total() > SLOW {
            self.slow = self.slow.saturating_add(1);
        }
        self.render = self.render.saturating_add(t.render);
        self.present = self.present.saturating_add(t.present);
        self.max = self.max.max(t.total());
    }

    /// Writes the summary to the log.
    pub(crate) fn log(&self) {
        tracing::info!(
            frames = self.frames,
            slow = self.slow,
            render_avg_ms = average_ms(self.render, self.frames),
            present_avg_ms = average_ms(self.present, self.frames),
            max_ms = ms(self.max),
            "overlay frames"
        );
    }
}

/// Milliseconds with one decimal.
fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10_000.0).round() / 10.0
}

fn average_ms(total: Duration, frames: u32) -> f64 {
    if frames == 0 {
        return 0.0;
    }
    ms(total / frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(render_ms: u64, present_ms: u64) -> FrameTiming {
        FrameTiming {
            render: Duration::from_millis(render_ms),
            present: Duration::from_millis(present_ms),
        }
    }

    #[test]
    fn sums_count_slow_frames_and_keep_the_slowest() {
        let mut stats = FrameStats::default();
        stats.add(frame(10, 5));
        stats.add(frame(30, 10));
        assert_eq!(stats.frames, 2);
        assert_eq!(stats.slow, 1);
        assert_eq!(ms(stats.max), 40.0);
        assert_eq!(average_ms(stats.render, stats.frames), 20.0);
        assert_eq!(average_ms(stats.present, stats.frames), 7.5);
    }

    #[test]
    fn no_frames_average_zero() {
        assert_eq!(average_ms(Duration::from_secs(1), 0), 0.0);
    }
}
