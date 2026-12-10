//! iOS touch glue. The renderer owns the Bedrock-style control layout and
//! gestures; this module only feeds its state into the existing game input
//! paths and translates menu touches to the normal mouse events.
use super::{Game, Screen};
use horizon_client::gamepad::PadState;
use winit::event::{Touch, TouchPhase, WindowEvent};

pub(super) const TOUCH_CONTROLS: bool = cfg!(target_os = "ios");

impl Game<'_> {
    fn touch_load(&mut self) {
        if !TOUCH_CONTROLS || self.pad.touch_loaded {
            return;
        }
        self.pad.touch_loaded = true;
        let path = horizon_client::logging::player_dir().join("touch-controls.json");
        self.pad.touch.settings = horizon_client_render::touch::Settings::load(&path);
    }

    fn touch_playing(&self) -> bool {
        TOUCH_CONTROLS
            && self.title.is_none()
            && self.screen == Screen::Playing
            && self.player.is_some()
            && !self.ui.hide_gui
    }

    fn touch_inventory(&self) -> bool {
        TOUCH_CONTROLS
            && self.title.is_none()
            && matches!(self.screen, Screen::Inventory | Screen::Creative)
            && !self.ui.hide_gui
    }

    /// Consume a native touch for the game, or translate it to a menu click.
    pub(super) fn touch_event(&mut self, touch: Touch) -> Vec<WindowEvent> {
        self.touch_load();
        let Some(window) = self.window.as_ref() else {
            return self.pad.touch_mouse.translate(WindowEvent::Touch(touch));
        };
        let size = window.inner_size();
        let width = size.width.max(1) as f32;
        let height = size.height.max(1) as f32;
        if self.touch_playing() {
            self.pad.touch.viewport(size.width, size.height);
            let point = [
                (touch.location.x as f32 / width).clamp(0.0, 1.0),
                (touch.location.y as f32 / height).clamp(0.0, 1.0),
            ];
            let delta = self.pad.touch.update(
                touch.id,
                point,
                touch.phase == TouchPhase::Started,
                matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled),
            );
            if delta != [0.0; 2] {
                let look = self.look_options();
                let scale = horizon_client::mouse::degrees_per_count(look) / 0.15;
                let flip = |inverted: bool| if inverted { -1.0 } else { 1.0 };
                self.look_turn(
                    f64::from(delta[0]) * f64::from(width) * scale * flip(look.invert_x),
                    f64::from(delta[1]) * f64::from(height) * scale * flip(look.invert_y),
                );
            }
            self.last_input = std::time::Instant::now();
            Vec::new()
        } else if self.touch_inventory() {
            self.pad.touch.viewport(size.width, size.height);
            self.pad.touch.inventory_mode = true;
            let point = [
                (touch.location.x as f32 / width).clamp(0.0, 1.0),
                (touch.location.y as f32 / height).clamp(0.0, 1.0),
            ];
            let owned = self.pad.touch.inventory_update(
                touch.id,
                point,
                touch.phase == TouchPhase::Started,
                matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled),
            );
            if owned {
                self.last_input = std::time::Instant::now();
                Vec::new()
            } else {
                self.pad.touch_mouse.translate(WindowEvent::Touch(touch))
            }
        } else {
            self.pad.touch_mouse.translate(WindowEvent::Touch(touch))
        }
    }

    pub(super) fn draw_touch_controls(&mut self, batch: &mut horizon_client::hud::HudBatch) {
        if !TOUCH_CONTROLS {
            return;
        }
        self.touch_load();
        if self.touch_playing() || self.touch_inventory() {
            self.pad.touch.inventory_mode = self.touch_inventory();
            self.pad.touch.draw(batch, &self.gui.atlas);
        }
    }

    pub(super) fn touch_frame(&mut self) {
        if TOUCH_CONTROLS {
            self.touch_load();
        } else {
            self.pad.touch_state = PadState::default();
        }
        for (token, down) in self.pad.touch.key_events() {
            if let Some(name) = token.strip_prefix("action:") {
                if let Some(route) = horizon_client::gamepad::route(name) {
                    match route {
                        horizon_client::gamepad::Route::Key(key) => {
                            let _ = self.mapped_key(key, down, false, key, horizon_client::held::Source::Pad);
                        }
                        horizon_client::gamepad::Route::Mouse(button) => {
                            let _ = self.mouse_mapping(button, down, horizon_client::held::Source::Pad);
                        }
                        _ => {}
                    }
                }
            } else if let Some(key) = horizon_client::keybinds::key_code(&token) {
                let _ = self.mapped_key_event(key, down, false);
            }
        }
        let (chat, settings, debug, perspective) = self.pad.touch.take_requests();
        if chat && self.screen == Screen::Playing {
            self.open_chat_method("");
        }
        if settings {
            self.open_options(false);
        }
        if debug {
            if let Some(key) = horizon_client::keybinds::key_code("key.keyboard.f3") {
                self.debug_key(key, horizon_client::debug_keys::KeyAction::Press);
            }
        }
        if perspective && self.screen == Screen::Playing {
            self.cycle_camera();
        }
    }
}
