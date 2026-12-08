//! What the game asks of the window or headless loop that runs it.
use std::time::{Duration, Instant};
use winit::event_loop::{ActiveEventLoop, ControlFlow};

/// A successful redraw permits polling until the next idle iteration.
pub(super) fn redraw_flow(frame_drawn: &mut bool, offscreen: bool, now: Instant) -> ControlFlow {
    let drew_frame = std::mem::take(frame_drawn);
    if offscreen || drew_frame {
        ControlFlow::Poll
    } else {
        ControlFlow::WaitUntil(now + Duration::from_millis(16))
    }
}

// iOS deadline pacing adapted from horizon-ios-source (MIT).
// Copyright (c) 2026 Ludovic Marie and the Horizon contributors.
// See crates/horizon-ios/LICENSE and THIRD_PARTY_NOTICES.md.
#[cfg(target_os = "ios")]
static NEXT_FRAME: std::sync::Mutex<Option<(i32, Instant)>> = std::sync::Mutex::new(None);

/// Keep the regular cadence, but do not add an idle interval after a missed slot.
#[cfg(any(target_os = "ios", test))]
fn next_deadline(previous: Option<Instant>, limit: i32, now: Instant) -> Option<Instant> {
    (limit > 0 && limit < 260).then(|| {
        let period = Duration::from_nanos(1_000_000_000 / limit as u64);
        // A drawable wait may already have consumed the next slot. Resume at
        // once, reanchoring the next deadline here instead of sleeping a second
        // full interval after the stall. Ordinary frames keep their prior grid.
        previous.map_or(now + period, |due| (due + period).max(now))
    })
}

/// Use the drawable as the clock when FIFO already holds the cap at the screen's maximum.
/// Lower caps keep a fixed grid; only its first slot is anchored to acquisition.
#[cfg(any(target_os = "ios", test))]
fn frame_deadline(
    previous: Option<(i32, Instant)>,
    limit: i32,
    acquired: Option<(Instant, i32)>,
    now: Instant,
) -> Option<Instant> {
    if !(1..260).contains(&limit) {
        return None;
    }
    if acquired.is_some_and(|(_, maximum)| maximum > 0 && limit >= maximum) {
        return None;
    }
    let previous = previous
        .filter(|(last_limit, _)| *last_limit == limit)
        .map(|(_, due)| due);
    if previous.is_none()
        && let Some((at, maximum)) = acquired
    {
        let period = Duration::from_nanos(1_000_000_000 / limit as u64);
        // Pocket's display_paced_wait leaves half a refresh to draw the next frame.
        // Use that headroom only for exact divisors, and only to seed the grid:
        // repeating the shorter wait could exceed the cap when acquisition is free.
        let headroom = if maximum > limit && maximum % limit == 0 {
            Duration::from_nanos(1_000_000_000 / maximum as u64) / 2
        } else {
            Duration::ZERO
        };
        return Some((at + period - headroom).max(now));
    }
    next_deadline(previous, limit, now)
}

/// A frame just ended. UIKit handles input until the next frame's deadline.
#[cfg(target_os = "ios")]
pub(super) fn schedule_next_frame(limit: i32, acquired: Option<(Instant, i32)>) {
    let mut next = NEXT_FRAME.lock().unwrap_or_else(|e| e.into_inner());
    *next = frame_deadline(*next, limit, acquired, Instant::now()).map(|due| (limit, due));
}

#[cfg(target_os = "ios")]
pub(super) fn next_frame_due() -> Option<Instant> {
    NEXT_FRAME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map(|(_, due)| due)
        .filter(|due| *due > Instant::now())
}

pub(super) trait EventLoopCtl {
    fn exit(&self);
    /// UIKit ignores exit(), so its owner must finish shutdown before ending the process.
    fn needs_manual_shutdown(&self) -> bool {
        false
    }
    /// Call only after the owner has saved its data and finished any required shutdown.
    fn exit_after_shutdown(&self) {
        self.exit();
    }
    fn set_control_flow(&self, flow: ControlFlow);
}

impl EventLoopCtl for ActiveEventLoop {
    fn exit(&self) {
        ActiveEventLoop::exit(self);
    }
    #[cfg(target_os = "ios")]
    fn needs_manual_shutdown(&self) -> bool {
        true
    }
    #[cfg(target_os = "ios")]
    fn exit_after_shutdown(&self) {
        // Match horizon-ios-source: UIKit does not support winit loop termination.
        horizon_client::logging::flush();
        std::process::exit(0);
    }
    fn set_control_flow(&self, flow: ControlFlow) {
        ActiveEventLoop::set_control_flow(self, flow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_redraw_waits_and_a_new_frame_resumes_polling() {
        let now = Instant::now();
        let mut frame_drawn = true;
        assert_eq!(redraw_flow(&mut frame_drawn, false, now), ControlFlow::Poll);
        assert_eq!(
            redraw_flow(&mut frame_drawn, false, now),
            ControlFlow::WaitUntil(now + Duration::from_millis(16))
        );
        frame_drawn = true;
        assert_eq!(redraw_flow(&mut frame_drawn, false, now), ControlFlow::Poll);
    }

    #[test]
    fn ios_deadlines_keep_the_grid_without_an_extra_idle_frame_after_a_stall() {
        let now = Instant::now();
        let period = Duration::from_nanos(1_000_000_000 / 60);
        let first = next_deadline(None, 60, now).unwrap();
        assert_eq!(first, now + period);
        // Finishing work five milliseconds into a slot keeps the reference cadence.
        assert_eq!(
            next_deadline(Some(first), 60, first + Duration::from_millis(5)),
            Some(first + period),
        );
        // Backpressure already consumed a slot: render once immediately, then
        // keep the reanchored cadence rather than replaying missed deadlines.
        let late = first + period * 2;
        let resumed = next_deadline(Some(first), 60, late).unwrap();
        assert_eq!(resumed, late);
        assert_eq!(
            next_deadline(Some(resumed), 60, late + Duration::from_millis(5)),
            Some(late + period),
        );
        // A tiny overrun must not add a full period either.
        let overrun = first + period + Duration::from_micros(100);
        assert_eq!(next_deadline(Some(first), 60, overrun), Some(overrun));
        // Long background pauses reanchor once, with no catch-up burst.
        let resumed = now + Duration::from_secs(10);
        assert_eq!(next_deadline(Some(first), 60, resumed), Some(resumed));
        assert_eq!(
            next_deadline(Some(resumed), 60, resumed + Duration::from_millis(3)),
            Some(resumed + period),
        );
        for unlimited in [0, -1, 260, 1000] {
            assert_eq!(next_deadline(Some(first), unlimited, now), None);
        }
    }

    #[test]
    fn ios_fifo_at_the_screen_maximum_needs_no_second_limiter() {
        let acquired = Instant::now();
        let now = acquired + Duration::from_millis(5);
        for (limit, maximum) in [(60, 60), (120, 120), (120, 60)] {
            assert_eq!(
                frame_deadline(None, limit, Some((acquired, maximum)), now),
                None,
            );
        }
        // No window image (frame generation, a skipped frame): keep the timer fallback.
        assert_eq!(
            frame_deadline(None, 60, None, now),
            next_deadline(None, 60, now),
        );
        for unlimited in [0, -1, 260, 1000] {
            assert_eq!(
                frame_deadline(None, unlimited, Some((acquired, 60)), now),
                None,
            );
        }
    }

    #[test]
    fn ios_lower_caps_keep_their_grid_after_acquisition_and_cap_changes() {
        let acquired = Instant::now();
        let now = acquired + Duration::from_millis(5);
        let period = Duration::from_nanos(1_000_000_000 / 30);
        let mut due = frame_deadline(None, 30, Some((acquired, 60)), now).unwrap();
        assert_eq!(due, acquired + Duration::from_millis(25));
        // Even with an immediately available drawable, every later slot is a full period.
        for _ in 0..120 {
            let next = frame_deadline(Some((30, due)), 30, Some((due, 60)), due).unwrap();
            assert_eq!(next.duration_since(due), period);
            due = next;
        }
        // The hardware maximum controls bypass, even when a display link requests 30 Hz.
        let first = frame_deadline(None, 30, Some((acquired, 120)), now).unwrap();
        assert_eq!(first, acquired + period - Duration::from_nanos(4_166_666));
        let period60 = Duration::from_nanos(1_000_000_000 / 60);
        let first60 = frame_deadline(None, 60, Some((acquired, 120)), now).unwrap();
        assert_eq!(first60, acquired + period60 - Duration::from_nanos(4_166_666));
        let period45 = Duration::from_nanos(1_000_000_000 / 45);
        assert_eq!(
            frame_deadline(None, 45, Some((acquired, 60)), now),
            Some(acquired + period45),
        );
        // A changed cap starts a fresh grid, including when no image was acquired.
        let old = Some((120, acquired + Duration::from_millis(8)));
        assert_eq!(
            frame_deadline(old, 30, Some((acquired, 60)), now),
            Some(acquired + Duration::from_millis(25)),
        );
        assert_eq!(frame_deadline(old, 30, None, now), Some(now + period));
        // Acquisition can consume several slots: resume once, without an extra idle slot.
        let resumed = acquired + Duration::from_secs(10);
        let late = resumed + Duration::from_millis(5);
        assert_eq!(
            frame_deadline(Some((30, first)), 30, Some((resumed, 120)), late),
            Some(late),
        );
        assert_eq!(
            frame_deadline(Some((30, late)), 30, Some((late, 120)), late),
            Some(late + period),
        );
    }

    #[test]
    fn offscreen_keeps_polling_without_a_presented_frame() {
        assert_eq!(redraw_flow(&mut false, true, Instant::now()), ControlFlow::Poll);
    }
}
