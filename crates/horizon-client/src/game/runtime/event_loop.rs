//! What the game asks of the loop that runs it.
//!
//! A window's game runs inside winit's event loop, and its methods used to take winit's
//! `ActiveEventLoop` only to stop the loop or to say when to wake next. A headless client
//! (#4951) has no display, so it cannot have that loop: it runs its own, and hands the same
//! methods this trait instead. winit's loop implements it, so a window's game is unchanged.

use std::time::{Duration, Instant};
use winit::event_loop::{ActiveEventLoop, ControlFlow};

/// A successful frame only permits polling until the next idle iteration. If
/// the compositor stops delivering redraws, the old result must not keep the
/// loop spinning indefinitely. Offscreen frames are driven by the loop itself.
pub(super) fn redraw_flow(frame_drawn: &mut bool, offscreen: bool, now: Instant) -> ControlFlow {
    let drew_frame = std::mem::take(frame_drawn);
    if offscreen || drew_frame {
        ControlFlow::Poll
    } else {
        ControlFlow::WaitUntil(now + Duration::from_millis(16))
    }
}

/// iOS's UIKit drawRect callback is a separate drawing schedule from Metal's drawable
/// availability. Drive one frame before the run loop waits, and use that frame's result
/// to choose the next wakeup. A refused surface backs off from the attempt's start,
/// including time already spent acquiring or limiting it; an inactive app draws nothing.
#[cfg(any(target_os = "ios", test))]
pub(super) fn draw_before_wait(active: bool, draw: impl FnOnce() -> bool) -> ControlFlow {
    draw_before_wait_with_clock(active, Instant::now, draw)
}

#[cfg(any(target_os = "ios", test))]
fn draw_before_wait_with_clock(
    active: bool,
    now: impl FnOnce() -> Instant,
    draw: impl FnOnce() -> bool,
) -> ControlFlow {
    if !active {
        return ControlFlow::Wait;
    }
    let attempted_at = now();
    let mut drawn = draw();
    redraw_flow(&mut drawn, false, attempted_at)
}

pub(super) trait EventLoopCtl {
    /// Ends the loop after the current iteration (`ActiveEventLoop::exit`).
    fn exit(&self);
    /// When the loop wakes next (`ActiveEventLoop::set_control_flow`).
    fn set_control_flow(&self, flow: ControlFlow);
}

impl EventLoopCtl for ActiveEventLoop {
    fn exit(&self) {
        ActiveEventLoop::exit(self);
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
    fn direct_redraw_draws_once_backs_off_and_stops_while_inactive() {
        use std::cell::Cell;

        let frames = Cell::new(0);
        let draw = |available| {
            frames.set(frames.get() + 1);
            available
        };
        // No UIKit redraw is needed to produce successive frames.
        for _ in 0..3 {
            assert_eq!(draw_before_wait(true, || draw(true)), ControlFlow::Poll);
        }
        assert_eq!(frames.get(), 3);
        // A timeout/lost surface must not become an unpaced polling loop.
        let before = Instant::now();
        let ControlFlow::WaitUntil(due) = draw_before_wait(true, || draw(false)) else {
            panic!("a refused frame must back off");
        };
        assert!(due >= before + Duration::from_millis(16));
        // Suspend prevents acquisition, including when an idle callback is already queued.
        for _ in 0..2 {
            assert_eq!(draw_before_wait(false, || draw(true)), ControlFlow::Wait);
        }
        assert_eq!(frames.get(), 4);
        // Resume immediately retries the frame without waiting for a UIKit invalidation.
        assert_eq!(draw_before_wait(true, || draw(true)), ControlFlow::Poll);
        assert_eq!(frames.get(), 5);
    }

    #[test]
    fn refused_draw_retry_counts_time_already_spent_in_the_attempt() {
        use std::cell::Cell;

        let started = Instant::now();
        for spent in [3, 16, 32].map(Duration::from_millis) {
            let now = Cell::new(started);
            let flow = draw_before_wait_with_clock(
                true,
                || now.get(),
                || {
                    now.set(started + spent);
                    false
                },
            );
            assert_eq!(
                flow,
                ControlFlow::WaitUntil(started + Duration::from_millis(16)),
            );
            let ControlFlow::WaitUntil(due) = flow else {
                panic!("a refused frame must keep its retry deadline");
            };
            assert_eq!(
                due.saturating_duration_since(now.get()),
                Duration::from_millis(16).saturating_sub(spent),
            );
        }
        assert_eq!(
            draw_before_wait_with_clock(
                false,
                || panic!("an inactive app must not start an attempt"),
                || panic!("an inactive app must not draw"),
            ),
            ControlFlow::Wait,
        );
    }

    #[test]
    fn offscreen_keeps_polling_without_a_presented_frame() {
        let mut frame_drawn = false;
        assert_eq!(
            redraw_flow(&mut frame_drawn, true, Instant::now()),
            ControlFlow::Poll
        );
    }
}
