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
static NEXT_FRAME: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

/// Reference deadline arithmetic, with the clock passed in for deterministic tests.
#[cfg(any(target_os = "ios", test))]
fn next_deadline(previous: Option<Instant>, limit: i32, now: Instant) -> Option<Instant> {
    (limit > 0 && limit < 260).then(|| {
        let period = Duration::from_nanos(1_000_000_000 / limit as u64);
        let base = previous.filter(|due| now.saturating_duration_since(*due) < period);
        base.unwrap_or(now) + period
    })
}

/// A frame just ended. UIKit handles input until the next frame's deadline.
#[cfg(target_os = "ios")]
pub(super) fn schedule_next_frame(limit: i32) {
    let mut next = NEXT_FRAME.lock().unwrap_or_else(|e| e.into_inner());
    *next = next_deadline(*next, limit, Instant::now());
}

#[cfg(target_os = "ios")]
pub(super) fn next_frame_due() -> Option<Instant> {
    NEXT_FRAME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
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
    fn ios_deadlines_follow_the_reference_grid_and_restart_when_late() {
        let now = Instant::now();
        let period = Duration::from_nanos(1_000_000_000 / 60);
        let first = next_deadline(None, 60, now).unwrap();
        assert_eq!(first, now + period);
        // Finishing work five milliseconds into a slot keeps the reference cadence.
        assert_eq!(
            next_deadline(Some(first), 60, first + Duration::from_millis(5)),
            Some(first + period),
        );
        // A missed slot starts again from now, without a burst of catch-up frames.
        let late = first + period * 2;
        assert_eq!(next_deadline(Some(first), 60, late), Some(late + period));
        for unlimited in [0, -1, 260, 1000] {
            assert_eq!(next_deadline(Some(first), unlimited, now), None);
        }
    }

    #[test]
    fn offscreen_keeps_polling_without_a_presented_frame() {
        assert_eq!(redraw_flow(&mut false, true, Instant::now()), ControlFlow::Poll);
    }
}
