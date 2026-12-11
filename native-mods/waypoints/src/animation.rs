// Zoom/fade timing adapted from Overtone's ScreenStack. See NOTICE-Lyrics.txt.

const OPEN_MS: u64 = 340;
const CLOSE_MS: u64 = 220;

#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub alpha: f32,
    pub zoom: f32,
}

impl Default for Frame {
    fn default() -> Self {
        Self { alpha: 1.0, zoom: 1.0 }
    }
}

#[derive(Default)]
pub(super) struct WindowAnimation {
    opened: Option<u64>,
    closing: Option<(u64, Frame)>,
}

impl WindowAnimation {
    pub fn open(&mut self, now: u64) {
        self.opened = Some(now);
        self.closing = None;
    }

    pub fn ensure_open(&mut self, now: u64) {
        if self.opened.is_none() {
            self.open(now);
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn request_close(&mut self, now: u64) {
        if self.closing.is_none() {
            // Closing during the opening transition starts at the last visible
            // scale/opacity instead of snapping to a fully open window.
            self.closing = Some((now, self.frame(now)));
        }
    }

    pub fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    pub fn close_ready(&self, now: u64) -> bool {
        self.closing.is_some_and(|(at, _)| now.saturating_sub(at) >= CLOSE_MS)
    }

    pub fn frame(&self, now: u64) -> Frame {
        if let Some((at, from)) = self.closing {
            let t = (now.saturating_sub(at) as f32 / CLOSE_MS as f32).clamp(0.0, 1.0);
            let remaining = 1.0 - t * t * t;
            return Frame {
                alpha: from.alpha * remaining,
                zoom: 0.90 + (from.zoom - 0.90) * remaining,
            };
        }
        let Some(at) = self.opened else { return Frame::default() };
        let t = (now.saturating_sub(at) as f32 / OPEN_MS as f32).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        Frame { alpha: eased, zoom: 0.90 + 0.10 * eased }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Transform {
    pub scale: f32,
    pub offset: [f32; 2],
    pub alpha: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self { scale: 1.0, offset: [0.0; 2], alpha: 1.0 }
    }
}

impl Transform {
    pub fn window(base_scale: f32, viewport: [f32; 2], frame: Frame) -> Self {
        Self {
            scale: base_scale * frame.zoom,
            offset: viewport.map(|size| size * 0.5 * (1.0 - frame.zoom)),
            alpha: frame.alpha,
        }
    }

    pub fn point(self, at: [f32; 2]) -> [f32; 2] {
        [at[0] * self.scale + self.offset[0], at[1] * self.scale + self.offset[1]]
    }

    pub fn rect(self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [x, y] = self.point([x, y]);
        [x, y, w * self.scale, h * self.scale]
    }

    pub fn inverse(self, at: [f32; 2]) -> [f32; 2] {
        [(at[0] - self.offset[0]) / self.scale, (at[1] - self.offset[1]) / self.scale]
    }
}

pub(super) fn fade(color: u32, alpha: f32) -> u32 {
    let opacity = ((color >> 24) as f32 * alpha.clamp(0.0, 1.0)).round() as u32;
    (opacity << 24) | (color & 0x00ff_ffff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_and_close_follow_wall_time_and_keep_the_modal_until_fully_hidden() {
        let mut animation = WindowAnimation::default();
        animation.open(1000);
        assert_eq!(animation.frame(1000).alpha, 0.0);
        assert!((animation.frame(1170).alpha - 0.875).abs() < 0.0001);
        assert_eq!(animation.frame(1340).zoom, 1.0);
        animation.ensure_open(1400); // Drawing another layout must not restart it.
        assert_eq!(animation.frame(1400).alpha, 1.0);
        animation.request_close(1500);
        assert!(!animation.close_ready(1719));
        assert!((animation.frame(1610).alpha - 0.875).abs() < 0.0001);
        animation.request_close(1690); // Repeated close keys don't extend the exit.
        assert!(animation.close_ready(1720));
        assert_eq!(animation.frame(1720).alpha, 0.0);
        animation.reset();
        animation.ensure_open(2000);
        assert_eq!(animation.frame(2000).alpha, 0.0);
    }

    #[test]
    fn early_close_does_not_jump_and_drawn_buttons_keep_their_pointer_coordinates() {
        let mut animation = WindowAnimation::default();
        animation.open(100);
        let before = animation.frame(140);
        animation.request_close(140);
        assert_eq!(animation.frame(140).alpha, before.alpha);
        assert_eq!(animation.frame(140).zoom, before.zoom);
        for (viewport, base) in [([240.0, 180.0], 1.0), ([200.0, 150.0], 0.8), ([800.0, 400.0], 1.0)] {
            for now in [140, 200, 359, 360] {
                let transform = Transform::window(base, viewport, animation.frame(now));
                let button = [38.0, 62.0];
                let input = transform.inverse(transform.point(button));
                assert!((input[0] - button[0]).abs() < 0.001);
                assert!((input[1] - button[1]).abs() < 0.001);
            }
        }
    }
}
