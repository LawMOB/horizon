//! A13 FIFO pacing. No sleeps, main-thread polling, or waits for callbacks.
//! Decisions use the same synchronous acquisition path during and outside capture.
use std::time::{Duration, Instant};

// This is a *floor* relative to the previous actual presentation, not an
// absolute deadline. Leave ~1.67 ms of margin on a 60 Hz panel so small
// variations in the scan interval cannot turn 60 Hz into a 30 FPS target.
pub(super) const FLOOR: Duration = Duration::from_millis(15);
const STEADY: u8 = 6;
const HOLD: u8 = 8;

// Snapshot at submission. Presentation callbacks and GPU samples arrive later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Pace {
    #[default]
    Paused,
    Loading,
    Warmup,
    Hinted,
    Resync,
    Hold,
    Backoff,
}

#[derive(Default)]
pub(super) struct Cadence {
    allowed: bool,
    loading: bool,
    resync: bool,
    last: Option<Instant>,
    steady: u8,
    // Associate a slow drawable with the hint TWO presents back, not the
    // current decision. Three misses in the last 32 hints latch a fallback.
    flight: u8,
    misses: u32,
    pressure: u8,
    alternating_misses: u8,
    relock_tried: bool,
    hint_resume_at: Option<Instant>,
}

impl Cadence {
    pub(super) fn pause(&mut self) {
        self.allowed = false;
        self.loading = false;
        self.resync = false;
        self.last = None;
        self.steady = 0;
        self.flight = 0;
        self.pressure = 0;
        self.alternating_misses = 0;
        self.relock_tried = false;
        self.hint_resume_at = None;
    }

    pub(super) fn enable(&mut self, playing: bool, loading: bool, hz: Option<u32>) {
        if !(playing || loading) || !matches!(hz, Some(59_000..=61_000)) {
            self.pause();
            return;
        }
        // During terrain arrival, observe stalls without requesting a floor.
        // Never carry a hint or an isolated-miss shortcut across a transition.
        if self.loading != loading {
            self.steady = 0;
            self.flight = 0;
            self.resync = false;
            self.alternating_misses = 0;
            self.relock_tried = false;
            self.hint_resume_at = None;
        }
        self.allowed = playing && !loading;
        self.loading = loading;
    }

    pub(super) fn state(&self) -> Pace {
        if self.loading {
            Pace::Loading
        } else if !self.allowed {
            Pace::Paused
        } else if self.backed_off() {
            Pace::Backoff
        } else if self.flight & 1 != 0 {
            Pace::Hinted
        } else if self.resync {
            Pace::Resync
        } else if self.under_pressure() {
            Pace::Hold
        } else {
            Pace::Warmup
        }
    }

    pub(super) fn backed_off(&self) -> bool {
        self.misses.count_ones() >= 3
    }

    // Only queued, automatic uploads use this limit. Ease off the cap as
    // the queue grows; under sustained load let the existing time budget
    // drain it. A single oversized nearest mesh must always make progress.
    pub(super) fn upload_budget(
        &self,
        arriving: bool,
        pending: usize,
        normal: Duration,
    ) -> (Duration, u64) {
        let scale: u64 = match pending {
            0..=255 => 1,
            256..=511 => 2,
            512..=1023 => 4,
            _ => return (normal, 0),
        };
        // Arrival can normally spend 6 ms in one frame. Bound time as well as
        // bytes: many small meshes can exhaust the former before the latter.
        let (us, mib) = if self.under_pressure() {
            (750, 1)
        } else if self.loading || (self.allowed && arriving) {
            (1_500, 2)
        } else {
            // Original byte guard before the first observation / outside play.
            return (normal, if arriving { (4 * scale) << 20 } else { 0 });
        };
        (normal.min(Duration::from_micros(us * scale)), (mib * scale) << 20)
    }

    pub(super) fn under_pressure(&self) -> bool {
        self.pressure != 0
    }

    // Called immediately before presenting a staged copy, never on a failed
    // acquisition. A late or nearly free drawable should catch up immediately.
    pub(super) fn present(
        &mut self,
        now: Instant,
        wait: Option<Duration>,
        held: Duration,
    ) -> bool {
        let was_quiet = !self.under_pressure();
        self.pressure = self.pressure.saturating_sub(1);
        if !self.allowed && !self.loading {
            return false;
        }
        let gap = self.last.replace(now).map(|at| now.saturating_duration_since(at));
        let Some((gap, wait)) = gap.zip(wait) else {
            self.steady = 0;
            self.flight = 0;
            self.resync = false;
            self.alternating_misses = 0;
            if wait.is_some_and(|w| w >= Duration::from_millis(22)) {
                self.pressure = HOLD;
            }
            return false;
        };
        let ms = Duration::from_millis;
        let delayed = gap >= ms(24) || wait >= ms(22);
        let miss = delayed && wait >= ms(20) && wait >= gap * 3 / 4;
        let lost_refresh = miss && (ms(30)..=ms(37)).contains(&gap) && held < ms(2);
        if delayed {
            // Distinguish an isolated lost refresh in the trace, but keep the
            // same recovery guard for it as for a cluster of late drawables.
            self.resync = was_quiet && self.flight == 3 && lost_refresh;
            self.pressure = HOLD;
        }
        if self.loading {
            return false;
        }
        if self.flight & 2 != 0 && !self.backed_off() {
            self.misses = (self.misses << 1) | u32::from(miss);
        }
        // A drawable-bound missed refresh arrived while a floor was in flight.
        // The upload guard still ends after eight presents, but give ordinary
        // FIFO a full second before rearming normal floors. Unhinted misses
        // do not keep extending this deadline; the cluster retry below is
        // still available. This is not a sleep or a render/upload throttle.
        if lost_refresh && self.flight & 2 != 0 {
            self.hint_resume_at = Some(now + Duration::from_secs(1));
        }
        let clean = (ms(13)..=ms(20)).contains(&gap) && wait >= ms(2) && held < ms(2);
        // Three drawable-bound misses, each separated by exactly one clean
        // present, identify the 33/16 ms loop seen in gameplay. A CPU stall,
        // catch-up burst or two clean intervals break this pattern.
        if lost_refresh {
            self.alternating_misses = if self.steady == 1 {
                self.alternating_misses.saturating_add(1)
            } else {
                1
            };
        } else if !clean || self.steady != 0 {
            self.alternating_misses = 0;
        }
        if clean {
            self.steady = self.steady.saturating_add(1);
        } else {
            self.steady = 0;
            if !delayed {
                self.resync = false;
            }
        }
        // Keep normal hints off while the recovery guard throttles work.
        // An isolated miss used to rearm after only three clean frames, before
        // this eight-present guard ended. Require the full guard and cadence;
        // normal hints also wait for any hint-related miss cooldown below.
        self.resync &= self.pressure != 0;
        self.relock_tried &= self.pressure != 0;
        // A repeating loop otherwise keeps restarting Hold indefinitely. Try
        // the existing floor once, on its late side, with no older hint in
        // flight. Do not shorten Hold or bypass the original miss/Backoff
        // accounting: a failed retry is observed two presents later too.
        let relock = lost_refresh
            && self.alternating_misses == 3
            && self.flight == 0
            && !self.relock_tried
            && !self.backed_off();
        self.relock_tried |= relock;
        let ready = self.steady >= STEADY
            && !self.under_pressure()
            && self.hint_resume_at.is_none_or(|at| now >= at);
        let pace = (ready || relock) && !self.backed_off();
        self.flight = ((self.flight & 1) << 1) | u8::from(pace);
        pace
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration as D;

    struct Replay {
        clock: Instant,
        cadence: Cadence,
    }

    impl Replay {
        fn open() -> Self {
            let mut cadence = Cadence::default();
            cadence.enable(true, false, Some(60_000));
            Self { clock: Instant::now(), cadence }
        }

        fn frame(&mut self, gap_us: u64, wait_us: u64) -> bool {
            self.clock += D::from_micros(gap_us);
            self.cadence.present(self.clock, Some(D::from_micros(wait_us)), D::from_micros(170))
        }

        fn stable(&mut self) {
            // Include quiet time for the cooldown when recovering from a miss.
            for _ in 0..70 {
                self.frame(16_667, 13_300);
            }
            assert!(self.frame(16_667, 13_300));
        }
    }

    #[test]
    fn unknown_rate_menus_and_output_changes_do_not_inherit_a_hint() {
        let mut r = Replay::open();
        assert!(FLOOR < D::from_secs_f64(1.0 / 61.0));
        for (playing, hz) in [(false, Some(60_000)), (true, None), (true, Some(120_000))] {
            r.stable();
            r.cadence.enable(playing, false, hz);
            for _ in 0..20 {
                assert!(!r.frame(16_667, 13_300));
            }
            r.cadence.enable(true, false, Some(59_940));
            assert!(!r.frame(16_667, 13_300));
        }
        r.stable();
        assert!(!r.frame(50_194, 46_552));
        assert!(r.cadence.under_pressure());
        r.cadence.pause();
        assert!(!r.cadence.under_pressure());
        assert!(!r.frame(16_667, 13_300));
    }

    #[test]
    fn late_wake_is_not_a_drawable_miss() {
        let mut r = Replay::open();
        for _ in 0..5 {
            r.stable();
            // Test 2, frame 14970: most of the gap was before submission.
            assert!(!r.frame(29_610, 17));
            assert!(!r.frame(3_860, 30));
        }
        r.stable();
    }

    #[test]
    fn a_single_late_drawable_recovers_but_persistent_half_rate_backs_off() {
        let mut r = Replay::open();
        r.stable();
        assert!(!r.frame(33_509, 30_207)); // test 1, #8189
        assert!(r.cadence.under_pressure());
        r.stable();
        assert!(!r.cadence.under_pressure());
        for _ in 0..64 {
            assert!(r.frame(16_667, 13_100));
        }
        // A bad implementation of minimum duration would turn each paced
        // submission into a missed scan two presents later. It must stop.
        let mut hints = [true, true];
        let mut failed_hints = 0;
        // Allow the cooldown between attempts, but keep the same three-miss
        // threshold even when those attempts are no longer consecutive.
        for i in 0..128 {
            hints[i % 2] = if hints[i % 2] {
                failed_hints += 1;
                r.frame(33_333, 30_000)
            } else {
                r.frame(16_667, 13_300)
            };
            if r.cadence.backed_off() {
                break;
            }
        }
        assert_eq!(failed_hints, 3);
        assert!(r.cadence.backed_off());
        r.cadence.pause();
        r.cadence.enable(true, false, Some(60_000));
        for _ in 0..90 {
            assert!(!r.frame(16_667, 13_300));
        }
    }

    #[test]
    fn isolated_miss_waits_before_rearming_normal_hints_without_extending_upload_hold() {
        let mut r = Replay::open();
        r.stable();
        assert_eq!(r.cadence.state(), Pace::Hinted);
        // New test 2: #13317 and #13368 were drawable stalls 0.866 s apart.
        // Only the first has a paced submission in flight in this replay.
        assert!(!r.frame(33_704, 30_538));
        let missed_at = r.clock;
        assert_eq!(r.cadence.state(), Pace::Resync);
        for _ in 0..7 {
            assert!(!r.frame(16_667, 13_300));
            assert!(r.cadence.under_pressure());
        }
        assert!(!r.frame(16_667, 13_300));
        assert_eq!(r.cadence.state(), Pace::Warmup);
        assert!(!r.cadence.under_pressure());
        let normal = D::from_millis(2);
        assert_eq!(r.cadence.upload_budget(false, 100, normal), (normal, 0));
        for _ in 0..42 {
            assert!(!r.frame(16_667, 13_300));
            assert!(!r.cadence.under_pressure());
        }
        assert!(!r.frame(33_464, 30_622));
        assert_eq!(r.cadence.state(), Pace::Hold);
        assert!(r.clock.duration_since(missed_at) < D::from_secs(1));
        for _ in 0..7 {
            assert!(!r.frame(16_667, 13_300));
        }
        assert!(r.frame(16_667, 13_300));
        assert!(r.clock.duration_since(missed_at) >= D::from_secs(1));
        assert!(!r.cadence.under_pressure());
        assert!(!r.cadence.backed_off());
    }

    #[test]
    fn normal_hint_cooldown_tracks_elapsed_time_at_different_clean_cadences() {
        for (gap, before_deadline) in [(13_333, 75), (16_667, 59), (19_999, 50)] {
            let mut r = Replay::open();
            r.stable();
            assert!(!r.frame(33_704, 30_538));
            let missed_at = r.clock;
            for _ in 0..before_deadline {
                assert!(!r.frame(gap, gap - 3_367));
            }
            assert!(r.clock.duration_since(missed_at) < D::from_secs(1));
            assert!(!r.cadence.under_pressure());
            assert!(r.frame(gap, gap - 3_367));
            assert!(r.clock.duration_since(missed_at) >= D::from_secs(1));
        }
    }

    #[test]
    fn menus_and_loading_clear_cooldown_and_keep_the_original_warmup() {
        // A fresh start needs the first timestamp, then six clean intervals.
        let mut r = Replay::open();
        for _ in 0..6 {
            assert!(!r.frame(16_667, 13_300));
        }
        assert!(r.frame(16_667, 13_300));
        for loading in [false, true] {
            let mut r = Replay::open();
            r.stable();
            assert!(!r.frame(33_704, 30_538));
            let missed_at = r.clock;
            r.cadence.enable(false, loading, Some(60_000));
            assert!(!r.frame(16_667, 13_300));
            r.cadence.enable(true, false, Some(60_000));
            // Pausing resets the timestamp; loading keeps it. Both must be
            // able to resume normal hints well before the old deadline.
            for _ in 0..6 {
                r.frame(16_667, 13_300);
            }
            assert!(r.frame(16_667, 13_300));
            assert!(r.clock.duration_since(missed_at) < D::from_secs(1));
        }
    }

    #[test]
    fn repeated_drawable_misses_allow_one_retry_and_keep_the_full_guard() {
        let mut r = Replay::open();
        r.stable();
        // Recorded slow drawable pairs at N+2, around t=464.4 s in capture 1,
        // with a nominal clean interval between each pair.
        for (i, (gap, wait)) in [
            (33_806, 30_826),
            (33_878, 30_761),
            (33_445, 29_857),
            (33_384, 30_231),
            (33_597, 30_568),
            (33_572, 30_286),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(r.frame(gap, wait), i == 2);
            assert!(!r.frame(16_667, 13_300));
            assert!(r.cadence.under_pressure());
        }
        // The clean frame above consumed only one slot of the final guard.
        for _ in 0..6 {
            assert!(!r.frame(16_667, 13_300));
        }
        assert!(!r.frame(16_667, 13_300));
        assert!(!r.cadence.under_pressure());
        r.stable();
    }

    #[test]
    fn recorded_gameplay_loop_retries_once_and_recovers_with_the_original_guard() {
        let mut r = Replay::open();
        r.stable();
        // Update test 2, Metal history #4906-#4914, t=82.010-82.210 s.
        // These are CPU present gaps / nextDrawable waits, not display gaps.
        for (gap, wait, retry) in [
            (33_582, 30_443, false),
            (16_194, 12_601, false),
            (33_319, 30_894, false),
            (16_720, 13_168, false),
            (33_849, 30_881, true),
            (16_103, 11_008, false),
            (34_252, 30_145, false),
            (16_654, 40, false),
            (32_655, 29_792, false),
        ] {
            assert_eq!(r.frame(gap, wait), retry);
            assert!(r.cadence.under_pressure());
        }
        assert!(!r.cadence.backed_off());
        for _ in 0..7 {
            assert!(!r.frame(16_667, 13_300));
            assert!(r.cadence.under_pressure());
        }
        assert!(!r.frame(16_667, 13_300));
        assert!(!r.cadence.under_pressure());
        r.stable();
    }

    #[test]
    fn late_cpu_work_and_oversize_gaps_do_not_trigger_the_drawable_retry() {
        for (gap, wait, held) in [
            (33_333, 60, 170),
            (33_333, 30_000, 3_000),
            (50_000, 45_000, 170),
        ] {
            let mut r = Replay::open();
            r.stable();
            for _ in 0..12 {
                r.clock += D::from_micros(gap);
                assert!(!r.cadence.present(
                    r.clock,
                    Some(D::from_micros(wait)),
                    D::from_micros(held),
                ));
                assert!(!r.frame(16_667, 13_300));
            }
        }
    }

    #[test]
    fn a_failed_retry_counts_toward_the_existing_backoff() {
        let mut r = Replay::open();
        r.stable();
        assert!(!r.frame(33_333, 30_000));
        for _ in 0..70 {
            r.frame(16_667, 13_300);
        }
        for i in 0..4 {
            assert_eq!(r.frame(33_333, 30_000), i == 2);
            if i < 3 {
                assert!(!r.frame(16_667, 13_300));
            }
        }
        assert!(r.cadence.backed_off());
        for _ in 0..64 {
            assert!(!r.frame(16_667, 13_300));
        }
    }

    #[test]
    fn fast_catchup_and_late_wake_do_not_shorten_the_guard() {
        for (gap, wait) in [(4_000, 60), (33_200, 3_000), (16_600, 800)] {
            let mut r = Replay::open();
            r.stable();
            assert!(!r.frame(33_333, 30_000));
            assert!(!r.frame(gap, wait));
            assert_eq!(r.cadence.state(), Pace::Hold);
            for _ in 0..5 {
                assert!(!r.frame(16_667, 13_300));
            }
            r.stable();
        }
    }

    #[test]
    fn terrain_arrival_observes_pressure_without_arming_a_floor_or_poisoning_backoff() {
        let mut r = Replay::open();
        r.stable();
        for (gap, wait) in [(66_412, 56_034), (16_689, 11_327), (33_619, 30_011), (83_422, 77_202)] {
            r.cadence.enable(false, true, Some(60_000));
            assert!(!r.frame(gap, wait));
            assert_eq!(r.cadence.state(), Pace::Loading);
            assert!(r.cadence.under_pressure());
        }
        r.cadence.enable(true, false, Some(60_000));
        assert!(!r.cadence.backed_off());
        assert!(!r.frame(16_667, 13_300));
        assert!(r.cadence.under_pressure());
        r.stable();
        r.cadence.enable(false, true, None);
        assert!(!r.frame(33_333, 30_000));
        assert_eq!(r.cadence.state(), Pace::Paused);
        assert!(!r.cadence.under_pressure());
    }

    #[test]
    fn mesh_bursts_have_an_escape_for_large_queues() {
        let mut r = Replay::open();
        let normal = D::from_millis(2);
        let join = D::from_millis(6);
        assert_eq!(r.cadence.upload_budget(false, 100, normal), (normal, 0));
        let entry = r.cadence.upload_budget(true, 100, join);
        assert!(entry.0 < join && entry.1 > 0);
        r.stable();
        r.frame(50_194, 46_552);
        let small = r.cadence.upload_budget(false, 100, normal);
        assert!(small.0 < entry.0 && small.1 < entry.1);
        assert!(small.1 > 0 && small.1 < r.cadence.upload_budget(false, 700, normal).1);
        assert_eq!(r.cadence.upload_budget(true, 1024, join), (join, 0));
        let short = D::from_micros(250);
        assert_eq!(r.cadence.upload_budget(false, 100, short).0, short);
        r.stable();
        assert_eq!(r.cadence.upload_budget(false, 100, normal), (normal, 0));
    }
}
