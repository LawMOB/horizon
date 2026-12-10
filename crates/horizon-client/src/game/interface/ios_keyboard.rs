//! Native iOS keyboard state used by chat layout.
use super::{Game, Screen};

#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(super) struct SoftKeyboard {
    pub(super) away: bool,
    pub(super) row: Option<[i32; 4]>,
}

#[cfg_attr(target_os = "ios", allow(dead_code))]
impl Game<'_> {
    /// Whether the title's native text input owns the keyboard on iOS.
    pub(super) fn keyboard_title_input_active(&self) -> bool {
        #[cfg(target_os = "ios")]
        {
            super::control::title_owns_text(&self.screen, self.title.is_some())
        }
        #[cfg(not(target_os = "ios"))]
        {
            self.title_input_active()
        }
    }

    /// Height available above the native keyboard. UIKit reports points;
    /// convert them into the GUI pixels used by Horizon.
    pub(super) fn chat_height(&self, height: f32, scale: f32) -> f32 {
        let points = horizon_client::screen_keyboard::height_points();
        if self.screen != Screen::Chat || points <= 0.0 || scale <= 0.0 {
            return height;
        }
        let factor = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
        (height - (points * factor) as f32 / scale).floor().max(1.0)
    }
}
