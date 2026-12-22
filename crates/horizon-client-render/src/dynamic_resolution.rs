//! Dynamic Resolution: the world's resolution scale follows the GPU's frame time toward a target
//! frame rate, between the Resolution Scale setting (the floor) and 100%.
//!
//! The setting is the lowest scale the player accepts; where the GPU has room for more, the
//! scale rises toward 100% a step at a time, and falls back toward the floor where frames take
//! longer than the target allows. A verdict uses the median GPU time (the 80th percentile on
//! mobile at 60 FPS) to ignore isolated stalls. On mobile repeated late frames also
//! hold back increases and corroborate bursts of GPU overruns. A step up requires
//! enough headroom for the entire cost to grow with the pixel count.
//!
//! Each change has a price: new render targets, and history that starts over (TAA, and a
//! shader pack's own: its denoised light, reflections and accumulation). So a shader pack gets
//! the gentle pace (long windows, big steps, a long rest after each change): walking from a
//! heavy scene to a light one changes the scale once, not every few frames. Without a pack the
//! quick pace follows the scene within a second.
//!
//! Nothing here draws or reads the GPU: the caller feeds it the frames and applies the scale it
//! answers.

/// How fast the scale follows the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// A shader pack: its history is expensive to start over.
    Gentle,
    /// Horizon's own renderer.
    Quick,
    /// Built-in renderer on a 60 FPS mobile target, with delayed GPU timestamps.
    Mobile,
}

impl Pace {
    /// Milliseconds of frames in one verdict.
    fn window_ms(self) -> f64 {
        match self {
            Pace::Gentle => 3_000.0,
            Pace::Quick | Pace::Mobile => 500.0,
        }
    }
    /// Milliseconds of frames after a change before the next verdict counts, while the new
    /// targets and the restarted history settle.
    fn settle_ms(self) -> f64 {
        match self {
            Pace::Gentle => 8_000.0,
            Pace::Quick | Pace::Mobile => 1_000.0,
        }
    }
    /// Percentage points per change.
    fn step(self) -> u32 {
        match self {
            Pace::Gentle => 10,
            Pace::Quick | Pace::Mobile => 5,
        }
    }
}

/// The frame is too slow when its GPU time passes the target's frame time by this share.
const DOWN_ABOVE: f32 = 1.05;
/// A step up is taken when the frame, its cost grown with the pixels, stays under this share.
const UP_BELOW: f32 = 0.95;
/// Timed frames a window needs for a verdict (a GPU without timestamps gives none).
const MIN_TIMED: usize = 8;

/// The scale in use and what it has measured since the last verdict.
#[derive(Clone, Debug, Default)]
pub struct DynamicResolution {
    gpu: Vec<f32>,
    window_ms: f64,
    late_frames: usize,
    over_budget: usize,
    over_budget_batches: usize,
    since_change_ms: f64,
    /// The scale in use, in percent; `None` until the first change (the floor).
    scale: Option<u32>,
}

impl DynamicResolution {
    pub fn new() -> Self {
        Self::default()
    }

    /// Back to the floor, with nothing measured (turned off, or the world changed).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// The scale in use, in percent, for a Resolution Scale of `floor`: never below it, never
    /// above 100% unless the floor itself is (then it is the floor).
    pub fn scale(&self, floor: u32) -> u32 {
        self.scale.unwrap_or(floor).clamp(floor, floor.max(100))
    }

    /// One frame: its GPU time where its timestamps have arrived, and its whole time, in
    /// milliseconds. Answers the new scale, in percent, when this frame completed a window that
    /// changed it.
    pub fn observe(
        &mut self,
        gpu_ms: Option<f32>,
        frame_ms: f32,
        floor: u32,
        target_fps: u32,
        pace: Pace,
    ) -> Option<u32> {
        self.observe_batch(gpu_ms.as_slice(), frame_ms, floor, target_fps, pace)
    }

    fn clear_window(&mut self) {
        self.gpu.clear();
        self.window_ms = 0.0;
        self.late_frames = 0;
        self.over_budget = 0;
        self.over_budget_batches = 0;
    }

    /// Keep the current scale through menus and loading. The previous scene's
    /// partial window must not trigger a resize immediately on return.
    pub fn interrupt(&mut self) {
        self.clear_window();
        self.since_change_ms = 0.0;
    }

    /// All timestamps that arrived together count, but the display interval
    /// counts only once. A late GPU sample need not belong to this CPU frame.
    pub fn observe_batch(
        &mut self,
        samples: &[f32],
        frame_ms: f32,
        floor: u32,
        target_fps: u32,
        pace: Pace,
    ) -> Option<u32> {
        let mobile = pace == Pace::Mobile;
        if mobile && (!frame_ms.is_finite() || frame_ms <= 0.0 || frame_ms > 250.0) {
            self.interrupt();
            return None;
        }
        let target = 1000.0 / target_fps.max(1) as f32;
        self.window_ms += f64::from(frame_ms);
        self.since_change_ms += f64::from(frame_ms);
        let previous_samples = self.gpu.len();
        if mobile {
            // Hold increases during partial recovery too (for example, 46 FPS
            // on a 60 FPS target), even when an interval is shorter than 25 ms.
            self.late_frames += usize::from(frame_ms >= 1.25 * target);
            let previous_overruns = self.over_budget;
            for &gpu in samples {
                if gpu.is_finite() && gpu > 0.0 {
                    self.gpu.push(gpu);
                    self.over_budget += usize::from(gpu > target);
                }
            }
            self.over_budget_batches += usize::from(self.over_budget > previous_overruns);
            // Do not join a few stale readings across a long gap in timestamp delivery.
            if self.window_ms >= 1_000.0 && self.gpu.len() < MIN_TIMED {
                self.clear_window();
                return None;
            }
        } else if let Some(&last) = samples.last() {
            self.gpu.push(last);
        }
        let now = self.scale(floor);
        let missed = mobile && self.late_frames >= 2;
        // A bad FIFO interval on its own says nothing about pixel cost. Require
        // repeated GPU overruns too, with a faster response only to severe load.
        let burst = missed && self.over_budget >= 2 && self.over_budget * 10 >= self.gpu.len();
        // iOS normally times every other frame. At 40 FPS eight readings can
        // take 400 ms or longer. A short window may only lower the scale, and
        // only on fresh data: one delayed batch or FIFO waits alone never suffice.
        let confirmed = self.late_frames >= 3
            && self.over_budget_batches >= 2
            && self.gpu.len() >= 4
            && self.gpu.len() > previous_samples
            && self.over_budget * 5 >= self.gpu.len() * 2
            && self.window_ms <= 500.0;
        let severe = self.gpu.len() >= MIN_TIMED && self.over_budget * 2 >= self.gpu.len();
        let urgent = burst
            && (severe || confirmed)
            && self.window_ms >= 250.0
            && self.since_change_ms >= 500.0
            && now > floor;
        // Standard verdicts, including every increase, still need eight readings.
        if !urgent && (self.window_ms < pace.window_ms() || self.gpu.len() < MIN_TIMED) {
            return None;
        }
        // At or above 100% there is nothing to vary; a change still settling isn't judged yet.
        if floor >= 100 || (!urgent && self.since_change_ms < pace.settle_ms()) {
            self.clear_window();
            return None;
        }
        let (rank, down_above, up_below) = if mobile {
            ((self.gpu.len() * 4).div_ceil(5) - 1, 0.92, 0.80)
        } else {
            (self.gpu.len() / 2, DOWN_ABOVE, UP_BELOW)
        };
        let gpu = *self.gpu.select_nth_unstable_by(rank, f32::total_cmp).1;
        self.clear_window();
        let next = if (gpu > target * down_above || burst) && now > floor {
            now.saturating_sub(pace.step()).max(floor)
        } else if now < 100 && !missed && (!mobile || self.since_change_ms >= 2_000.0) {
            let up = (now + pace.step()).min(100);
            let grown = (up as f32 / now as f32).powi(2);
            if gpu * grown < target * up_below {
                up
            } else {
                now
            }
        } else {
            now
        };
        if next == now {
            return None;
        }
        self.scale = Some(next);
        self.since_change_ms = 0.0;
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ms` milliseconds of frames, each `gpu` long on the GPU and `frame` long in all; the last
    /// answer.
    fn run(
        d: &mut DynamicResolution,
        ms: f64,
        gpu: f32,
        frame: f32,
        floor: u32,
        pace: Pace,
    ) -> Option<u32> {
        let mut answer = None;
        let mut t = 0.0;
        while t < ms {
            if let Some(scale) = d.observe(Some(gpu), frame, floor, 60, pace) {
                answer = Some(scale);
            }
            t += f64::from(frame);
        }
        answer
    }

    #[test]
    fn it_starts_at_the_floor_and_climbs_while_there_is_room() {
        let mut d = DynamicResolution::new();
        assert_eq!(d.scale(70), 70);
        // 8 ms of a 16.7 ms budget: room to grow, one step per window and settle.
        assert_eq!(run(&mut d, 1_200.0, 8.0, 8.0, 70, Pace::Quick), Some(75));
        assert_eq!(run(&mut d, 30_000.0, 8.0, 8.0, 70, Pace::Quick), Some(100));
        assert_eq!(d.scale(70), 100);
    }

    #[test]
    fn a_slow_frame_steps_down_but_never_below_the_floor() {
        let mut d = DynamicResolution::new();
        run(&mut d, 30_000.0, 8.0, 8.0, 70, Pace::Quick);
        assert_eq!(d.scale(70), 100);
        // 25 ms against 16.7: down a step at a time, to the floor and no further.
        run(&mut d, 60_000.0, 25.0, 25.0, 70, Pace::Quick);
        assert_eq!(d.scale(70), 70);
    }

    #[test]
    fn a_slow_scene_still_steps_down() {
        let mut d = DynamicResolution::new();
        run(&mut d, 30_000.0, 8.0, 8.0, 70, Pace::Quick);
        assert_eq!(d.scale(70), 100);
        // 10 FPS: five frames in a 500 ms window, fewer than a verdict needs; the window keeps
        // gathering until it has them.
        run(&mut d, 60_000.0, 100.0, 100.0, 70, Pace::Quick);
        assert_eq!(d.scale(70), 70);
    }

    #[test]
    fn a_frame_near_the_target_stays_put() {
        let mut d = DynamicResolution::new();
        // 15 ms: under the target, but a step up (75 -> 80%) would make it 17 ms.
        assert_eq!(run(&mut d, 60_000.0, 15.0, 16.0, 75, Pace::Quick), None);
        assert_eq!(d.scale(75), 75);
    }

    #[test]
    fn mobile_leaves_headroom_for_repeated_peaks_and_ignores_isolated_stalls() {
        let mut dynamic = DynamicResolution::new();
        let mut sample = |delayed_every: usize, regular, delayed| {
            let mut answer = None;
            for frame in 1usize..=25 {
                let gpu = if frame.is_multiple_of(delayed_every) {
                    delayed
                } else {
                    regular
                };
                answer = dynamic.observe(Some(gpu), 20.0, 70, 60, Pace::Mobile);
            }
            answer
        };
        for _ in 0..3 {
            assert_eq!(sample(25, 8.0, 45.0), None);
        }
        assert_eq!(sample(25, 8.0, 45.0), Some(75));
        assert_eq!(sample(25, 14.0, 45.0), None);
        assert_eq!(sample(25, 14.0, 45.0), None);
        assert_eq!(sample(4, 14.0, 16.0), Some(70));
        assert_eq!(sample(4, 14.0, 16.0), None);
        assert_eq!(sample(4, 14.0, 16.0), None);
    }

    #[test]
    fn mobile_fifo_delays_alone_hold_the_current_scale() {
        let mut d = DynamicResolution::new();
        assert_eq!(run(&mut d, 2_000.0, 8.0, 20.0, 70, Pace::Mobile), Some(75));
        assert_eq!(run(&mut d, 4_000.0, 8.0, 22.0, 70, Pace::Mobile), None);
        assert_eq!(run(&mut d, 4_000.0, 8.0, 32.0, 70, Pace::Mobile), None);
        assert_eq!(d.scale(70), 75);
    }

    #[test]
    fn mobile_missed_refreshes_confirm_short_gpu_bursts_below_p80() {
        // Two out of twenty over budget. Each arrives alongside a newer, fast sample.
        for (interval, expected) in [(20.0, None), (25.0, Some(70))] {
            let mut d = DynamicResolution::new();
            run(&mut d, 3_000.0, 8.0, 20.0, 70, Pace::Mobile);
            let mut answer = None;
            for i in 0..(500.0 / interval) as usize {
                let batch: &[f32] = match i {
                    0 | 5 => &[19.0, 12.0],
                    1 | 6 | 20.. => &[],
                    _ => &[12.0],
                };
                answer = d.observe_batch(batch, interval, 70, 60, Pace::Mobile);
            }
            assert_eq!(answer, expected);
        }
    }

    #[test]
    fn mobile_severe_overload_can_act_after_a_quarter_second() {
        let mut d = DynamicResolution::new();
        run(&mut d, 2_500.0, 8.0, 20.0, 72, Pace::Mobile);
        assert_eq!(run(&mut d, 225.0, 19.0, 25.0, 72, Pace::Mobile), None);
        assert_eq!(d.observe(Some(19.0), 25.0, 72, 60, Pace::Mobile), Some(72));
        assert_eq!(run(&mut d, 1_000.0, 19.0, 25.0, 72, Pace::Mobile), None);
    }

    #[test]
    fn mobile_sparse_timestamps_respond_to_repeated_missed_refreshes() {
        // Ten frames in 250 ms, every other one timed. Two of five GPU
        // readings miss 60 Hz, in distinct batches or in one delayed readback.
        for separate in [false, true] {
            let mut d = DynamicResolution::new();
            run(&mut d, 2_500.0, 8.0, 20.0, 87, Pace::Mobile);
            assert_eq!(d.scale(87), 92);
            for i in 0..10 {
                let samples: &[f32] = match i {
                    1 if separate => &[18.0],
                    3 | 5 | 7 => &[14.0],
                    9 if separate => &[17.5],
                    9 => &[18.0, 17.5],
                    _ => &[],
                };
                let interval = if i % 2 == 0 { 17.0 } else { 33.0 };
                let next = d.observe_batch(samples, interval, 87, 60, Pace::Mobile);
                assert_eq!(next, (separate && i == 9).then_some(87));
            }
        }
    }

    #[test]
    fn mobile_stale_missing_and_invalid_samples_cannot_trigger_a_resize() {
        let mut d = DynamicResolution::new();
        run(&mut d, 3_000.0, 8.0, 20.0, 70, Pace::Mobile);
        for _ in 0..7 {
            d.observe(Some(21.0), 30.0, 70, 60, Pace::Mobile);
        }
        for _ in 0..30 {
            assert_eq!(
                d.observe_batch(&[f32::NAN, 0.0], 30.0, 70, 60, Pace::Mobile),
                None
            );
        }
        assert_eq!(d.observe(Some(20.0), 30.0, 70, 60, Pace::Mobile), None);
        d.interrupt();
        assert_eq!(run(&mut d, 250.0, 19.0, 25.0, 70, Pace::Mobile), None);
        assert_eq!(d.scale(70), 75);
    }

    #[test]
    fn the_gentle_pace_takes_big_steps_and_long_rests() {
        let mut d = DynamicResolution::new();
        // The first window (3 s) can't count yet: a change rests 8 s, and the first counts
        // from the start.
        assert_eq!(run(&mut d, 7_000.0, 8.0, 8.0, 70, Pace::Gentle), None);
        assert_eq!(run(&mut d, 3_000.0, 8.0, 8.0, 70, Pace::Gentle), Some(80));
        // Then nothing for the 8 s rest.
        assert_eq!(run(&mut d, 7_000.0, 8.0, 8.0, 70, Pace::Gentle), None);
        assert_eq!(d.scale(70), 80);
    }

    #[test]
    fn nothing_changes_at_or_above_100_or_without_gpu_times() {
        let mut d = DynamicResolution::new();
        assert_eq!(run(&mut d, 30_000.0, 30.0, 30.0, 100, Pace::Quick), None);
        assert_eq!(d.scale(120), 120);
        let mut d = DynamicResolution::new();
        for _ in 0..1_000 {
            assert_eq!(d.observe(None, 8.0, 70, 60, Pace::Quick), None);
        }
        assert_eq!(d.scale(70), 70);
    }

    #[test]
    fn reset_goes_back_to_the_floor() {
        let mut d = DynamicResolution::new();
        run(&mut d, 30_000.0, 8.0, 8.0, 70, Pace::Quick);
        d.reset();
        assert_eq!(d.scale(70), 70);
    }
}
