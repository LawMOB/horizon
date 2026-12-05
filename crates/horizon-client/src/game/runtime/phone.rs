// Adapted from horizon-ios-source (MIT); Copyright (c) 2026 Ludovic Marie and contributors.
// See crates/horizon-ios/LICENSE and THIRD_PARTY_NOTICES.md.
//! The iPhone performance page at run time: heat, Low Power Mode and free memory sampled
//! once a second, frame caps bounded by the display, dynamic resolution and status reporting.
//! Only on iPhone and iPad.
use super::Game;
use horizon_client::hud::HudBatch;
use horizon_client::phone::Governor;
use std::time::Duration;

/// The governor runs on iPhone and iPad only: elsewhere the page isn't there.
pub(super) const ON: bool = cfg!(target_os = "ios");

/// A drawable wait is display pacing, not world work. GPU timestamps still expose a GPU
/// bottleneck when the CPU finishes quickly or spends that time waiting for presentation.
fn frame_work_ms(busy: Duration, present_wait: Duration, gpu: Option<f32>) -> f32 {
    let cpu_ms = busy.saturating_sub(present_wait).as_secs_f32() * 1000.0;
    cpu_ms.max(gpu.unwrap_or(0.0))
}

impl Game<'_> {
    /// The frame cap the iPhone page puts on `limit` (the game's own).
    pub(super) fn phone_frame_cap(&self, limit: i32) -> i32 {
        if !ON {
            return limit;
        }
        let in_world = self.title.is_none() && !self.pause;
        let limit = horizon_client::phone::ios::effective_frame_cap(limit);
        let cap = self.phone.frame_cap(&self.settings.phone, limit, in_world);
        if self.phone_idle() {
            cap.min(Governor::IDLE_FPS)
        } else {
            cap
        }
    }

    /// The Idle Battery Saver holds the game: a minute without input in a world.
    pub(super) fn phone_idle(&self) -> bool {
        let in_world = self.title.is_none() && self.player.is_some();
        let idle = self.last_input.elapsed().as_secs_f32();
        ON && Governor::idle(&self.settings.phone, idle, in_world)
    }

    /// The Idle Battery Saver's dimmed view, until the next touch.
    pub(super) fn draw_idle_dim(&self, batch: &mut HudBatch) {
        if !self.phone_idle() {
            return;
        }
        let a = (Governor::IDLE_DIM * 255.0) as u8;
        let (w, h) = (batch.width, batch.height);
        batch.fill(&self.gui.atlas, 0.0, 0.0, w, h, horizon_client::hud::rgba(0, 0, 0, a));
    }

    /// The world's resolution relative to the window: Resolution Scale, times what the iPhone
    /// page's governor takes off now.
    pub(super) fn world_scale(&self) -> f32 {
        let scale =
            super::frame_autotune::world_scale(&self.settings.horizon, &self.dynamic_resolution)
                as f32
                / 100.0;
        if ON {
            scale * self.phone.resolution(&self.settings.phone)
        } else {
            scale
        }
    }

    /// The iPhone page's settings that live in the renderer and the system: MetalFX, the
    /// Metal HUD and MetricKit's reports (`apply_ui_settings`).
    pub(super) fn apply_phone_settings(&mut self) {
        if !ON {
            return;
        }
        let phone = &self.settings.phone;
        if let Some(r) = self.renderer.as_mut() {
            r.set_phone(phone.metalfx, phone.metal_hud);
        }
        let reports = Self::options_path().with_file_name("diagnostics");
        horizon_client::phone::ios::set_diagnostics(phone.diagnostics.then_some(reports.as_path()));
    }

    /// After each frame: `elapsed` since the last, `busy` the frame's own time (its work and
    /// the wait for a drawable), `gpu` the GPU's time for it where measured.
    pub(super) fn phone_frame(&mut self, elapsed: Duration, busy: Duration, gpu: Option<f32>) {
        if !ON {
            return;
        }
        let dt = elapsed.as_secs_f32().min(1.0);
        let before = self.world_scale();
        if let Some(since) = self.phone.poll_due(dt) {
            let device = horizon_client::phone::ios::device_state();
            self.phone.observe(device, &self.settings.phone, since);
        }
        let cap = self.framerate_limit();
        let period = 1000.0 / cap as f32;
        let present_wait = self.renderer.as_ref().map_or(Duration::ZERO, |r| r.last_wait);
        let busy = frame_work_ms(busy, present_wait, gpu);
        self.phone.frame(&self.settings.phone, busy, period, dt);
        // The display refreshes as often as the game draws (ProMotion goes down to 10 Hz).
        horizon_client::phone::ios::set_frame_rate(cap as u32);
        if self.world_scale() != before {
            self.apply_world_post();
        }
        if self.phone_status_due(dt) {
            let line = self.phone.status(
                &self.settings.phone,
                cap,
                self.settings.horizon.resolution_scale,
            );
            horizon_client::phone::set_status(line);
        }
    }

    /// Once a second, the iPhone page's status line is written again.
    fn phone_status_due(&mut self, dt: f32) -> bool {
        self.phone_status_age += dt;
        if self.phone_status_age >= 1.0 {
            self.phone_status_age = 0.0;
            true
        } else {
            false
        }
    }

    /// Resolution Scale, anti-aliasing and the iPhone page's share of the resolution, to the
    /// renderer.
    pub(super) fn apply_world_post(&mut self) {
        let scale = self.world_scale();
        let g = &self.settings.horizon;
        if let Some(r) = self.renderer.as_mut() {
            r.set_world_post(
                scale,
                g.fxaa,
                g.taa,
                g.upscaling.ratio(),
                g.upscaling_sharpness as f32 / 100.0,
            );
        }
    }

    /// The throttle indicator: a small dot in the top right corner while playing, when heat
    /// or Low Power Mode holds the game back (`Governor::indicator`).
    pub(super) fn draw_phone_indicator(&self, batch: &mut HudBatch) {
        if !ON
            || self.title.is_some()
            || self.screen != super::Screen::Playing
            || self.ui.hide_gui
        {
            return;
        }
        let Some(color) = self.phone.indicator(&self.settings.phone) else {
            return;
        };
        let atlas = &self.gui.atlas;
        let (x, y) = (batch.width - 9.0, 4.0);
        batch.fill(atlas, x - 1.0, y - 1.0, 6.0, 6.0, horizon_client::hud::rgba(0, 0, 0, 0x90));
        batch.fill(atlas, x, y, 4.0, 4.0, color);
    }

}

impl Game<'_> {
    /// The app went to the background (home screen, app switcher, a call): a world in play
    /// pauses and saves at once, so it is safe if iOS closes the app there, and coming back
    /// lands on the pause menu instead of in the middle of a fight.
    pub(super) fn went_to_background(&mut self) {
        if !ON || self.title.is_some() || self.player.is_none() {
            return;
        }
        if self.screen == super::Screen::Playing && self.control.is_none() && !self.options.no_pause
        {
            self.pause_focus = None;
            self.screen = super::Screen::Paused;
            self.capture(false);
            self.mining = None;
        }
        if let Err(e) = self.save_game_with(false) {
            log::warn!("saving on going to the background failed: {e:#}");
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_resolution_ignores_presentation_wait_but_tracks_gpu_work() {
        let phone = horizon_client::phone::Phone {
            dynamic_resolution: true,
            ..Default::default()
        };
        let mut governor = Governor::default();
        let busy = Duration::from_millis(17);
        let wait = Duration::from_millis(14);
        // A 60 Hz present takes a full slot, while the CPU and GPU finish comfortably.
        for _ in 0..1000 {
            governor.frame(&phone, frame_work_ms(busy, wait, Some(7.0)), 16.667, 0.016667);
        }
        assert_eq!(governor.resolution(&phone), 1.0);
        // A real GPU overrun must still lower resolution even with a short CPU frame.
        for _ in 0..1000 {
            governor.frame(&phone, frame_work_ms(busy, wait, Some(24.0)), 16.667, 0.016667);
        }
        assert!(governor.resolution(&phone) < 1.0);
    }
}
