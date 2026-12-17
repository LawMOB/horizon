//! How long a frame spends uploading finished chunk meshes when the player set
//! no Chunk Updates or Upload Budget.
//!
//! A fixed `AUTO_UPLOAD_TIME` (2 ms) is a small part of a 60 FPS frame but
//! three times a frame at 1,000+ FPS: while flying, every frame that took a
//! burst of meshes stood out as a 3 ms hitch, which set the 1% lows (the ocean
//! at render distance 32 most of all: its water sections are many and all
//! meshed). The budget follows the frame instead: a quarter of the recent
//! frame time, at least `AUTO_UPLOAD_MIN`, growing with the backlog so a
//! teleport's or a world's terrain still arrives at the full 2 ms a frame.
use std::time::Duration;

/// The most a frame spends uploading meshes, and what it spends while a
/// level loads.
pub const AUTO_UPLOAD_TIME: Duration = Duration::from_millis(2);
/// `AUTO_UPLOAD_TIME` while the view's terrain is still arriving (a world's
/// open, a teleport).
pub const AUTO_UPLOAD_TIME_ARRIVING: Duration = Duration::from_millis(6);
/// The least: at least one mesh goes every frame in any case.
pub const AUTO_UPLOAD_MIN: Duration = Duration::from_micros(250);
/// Waiting meshes that double the budget: past a few of these, the frame
/// takes the whole `AUTO_UPLOAD_TIME`.
const BACKLOG_STEP: usize = 256;

/// The recent frame time, smoothed so one slow frame doesn't change the
/// budget of the next ones much.
#[derive(Default)]
pub struct UploadPace {
    frame: Option<Duration>,
    gpu: Option<Duration>,
}

impl UploadPace {
    /// Non-blocking readbacks from preceding frames. Missing/invalid batches keep the
    /// last estimate. Respond immediately to pressure and recover gradually.
    pub fn observe_gpu(&mut self, samples: &[f32]) {
        let mut total = 0.0f64;
        let mut count = 0u32;
        for &sample in samples {
            if sample.is_finite() && sample > 0.0 {
                total += f64::from(sample.min(100.0));
                count += 1;
            }
        }
        if count > 0 {
            let sample = Duration::from_secs_f64(total / f64::from(count) / 1000.0);
            self.gpu = Some(match self.gpu {
                Some(previous) if sample < previous => (previous * 7 + sample) / 8,
                _ => sample,
            });
        }
    }

    /// iOS at 60 FPS: reserve half the GPU headroom for uploads, capped at 2 ms
    /// even on world entry. A caller still admits at least one section each frame:
    /// an individual upload cannot be preempted by this admission budget.
    pub fn mobile_budget(&self, backlog: usize, arriving: bool) -> Duration {
        let base = self.budget(backlog, arriving).min(AUTO_UPLOAD_TIME);
        let Some(gpu) = self.gpu else {
            return base;
        };
        let headroom = Duration::from_secs_f64(1.0 / 60.0).saturating_sub(gpu);
        base.min((headroom / 2).max(AUTO_UPLOAD_MIN))
    }

    /// Bound staging bytes as well as CPU time, allowing one oversized section.
    pub fn mobile_bytes(time: Duration) -> u64 {
        (time.as_micros() as u64).saturating_mul(1024)
    }

    /// One frame's interval (start to start).
    pub fn frame(&mut self, elapsed: Duration) {
        // A frame longer than a tick (a hitch, the window hidden) says nothing of the pace.
        let elapsed = elapsed.min(Duration::from_millis(50));
        self.frame = Some(match self.frame {
            None => elapsed,
            Some(average) => (average * 15 + elapsed) / 16,
        });
    }

    /// This frame's upload time, with `backlog` meshes waiting; `arriving`: terrain arriving
    /// (world join, teleport) where uploads are prioritised.
    pub fn budget(&self, backlog: usize, arriving: bool) -> Duration {
        if arriving {
            return AUTO_UPLOAD_TIME_ARRIVING;
        }
        let Some(frame) = self.frame else {
            return AUTO_UPLOAD_TIME;
        };
        let scale = 1 + (backlog / BACKLOG_STEP) as u32;
        (frame / 4)
            .saturating_mul(scale)
            .clamp(AUTO_UPLOAD_MIN, AUTO_UPLOAD_TIME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paced(frame_us: u64) -> UploadPace {
        let mut pace = UploadPace::default();
        for _ in 0..64 {
            pace.frame(Duration::from_micros(frame_us));
        }
        pace
    }

    #[test]
    fn slow_frame_rates_keep_the_fixed_budget() {
        // 60 FPS: a quarter of the frame is past the 2 ms cap.
        assert_eq!(paced(16_667).budget(0, false), AUTO_UPLOAD_TIME);
        // Before any frame was timed, and on an arriving screen at any rate.
        assert_eq!(UploadPace::default().budget(0, false), AUTO_UPLOAD_TIME);
        assert_eq!(paced(800).budget(0, true), AUTO_UPLOAD_TIME_ARRIVING);
    }

    #[test]
    fn fast_frames_upload_a_quarter_of_a_frame_at_least_the_floor() {
        // 250 FPS: 1 ms of a 4 ms frame.
        assert_eq!(paced(4_000).budget(0, false), Duration::from_millis(1));
        // 1,250 FPS: a quarter would be 0.2 ms, under the floor.
        assert_eq!(paced(800).budget(10, false), AUTO_UPLOAD_MIN);
    }

    #[test]
    fn a_backlog_raises_the_budget_up_to_the_cap() {
        let pace = paced(2_000);
        assert_eq!(pace.budget(0, false), Duration::from_micros(500));
        assert_eq!(pace.budget(BACKLOG_STEP, false), Duration::from_millis(1));
        assert_eq!(
            pace.budget(2 * BACKLOG_STEP, false),
            Duration::from_micros(1500)
        );
        assert_eq!(pace.budget(100 * BACKLOG_STEP, false), AUTO_UPLOAD_TIME);
    }

    #[test]
    fn one_hitch_moves_the_pace_a_little() {
        let mut pace = paced(1_000);
        pace.frame(Duration::from_millis(40));
        // (15 x 1 ms + 40 ms) / 16 = 3.4375 ms: a quarter is 0.86 ms, not 10.
        assert_eq!(pace.budget(0, false), Duration::from_nanos(859_375));
    }

    #[test]
    fn mobile_uploads_leave_headroom_without_stopping_terrain_progress() {
        let mut pace = paced(16_667);
        assert_eq!(pace.mobile_budget(8192, true), Duration::from_millis(2));
        pace.observe_gpu(&[15.0]);
        let budget = pace.mobile_budget(8192, false);
        assert!((833_332..=833_334).contains(&budget.as_nanos()));
        pace.observe_gpu(&[20.0]);
        assert_eq!(pace.mobile_budget(8192, true), Duration::from_micros(250));
        pace.observe_gpu(&[f32::NAN, f32::INFINITY, 0.0, -1.0]);
        assert_eq!(pace.mobile_budget(8192, false), Duration::from_micros(250));
        pace.observe_gpu(&[]);
        assert_eq!(pace.mobile_budget(8192, false), Duration::from_micros(250));
        for _ in 0..64 {
            pace.observe_gpu(&[8.0]);
        }
        assert_eq!(pace.mobile_budget(8192, false), Duration::from_millis(2));
        assert_eq!(UploadPace::mobile_bytes(Duration::from_micros(250)), 256_000);
        // Explicit budgets and other platforms continue to use the existing path.
        assert_eq!(pace.budget(8192, true), Duration::from_millis(6));
    }
}
