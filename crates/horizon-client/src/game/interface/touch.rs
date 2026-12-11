//! The touch screen (iOS, which sends touches and no mouse). Over menus, the
//! first finger is the mouse; while playing, the on-screen controls
//! (`horizon_client_input::touch`) press the actions the controller settings
//! bind to their buttons and feed the left stick, but they are not a
//! controller: they never make the game think a pad is in use (no pad cursor
//! or glyphs in the menus they open). Sneak goes straight to the game's
//! Sneak option (Toggle or Hold). Dragging the view turns it like the mouse
//! does, at the Mouse Sensitivity option. Options, Controls, Custom
//! Controls opens the layout editor (over any screen, the title's too);
//! holding a finger down in it adds a button, copies one or binds a
//! keyboard key to one, which the game then presses as the keyboard does
//! (so a mod's keybind hears it). The layout is kept in
//! `touch-controls.txt` beside `options.txt`.
use super::*;
use horizon_client::actions::Action as Mapping;
use horizon_client::gamepad::{Button, PadState};
use horizon_client_input::touch::{
    Area, Bind, Control, EditorButton, EditorMenu, Layout, Picker, PickerHit, TouchButton,
    TouchSettings,
};
use horizon_client_render::touch::style;
use winit::event::{Touch, TouchPhase};
#[cfg(target_os = "ios")]
use winit::platform::ios::WindowExtIOS;

/// How far the view turns per GUI unit dragged, in mouse-movement units
/// (`look_turn`): a drag across a phone's screen turns about half a circle.
const LOOK_SPEED: f64 = 2.0;

/// Colours, as the HUD's `0xAARRGGBB`, at full opacity.
const EDGE: u32 = 0xffd0_d0d0;
const INK: u32 = 0xffff_ffff;
const BUTTON_INK: u32 = 0xff00_0000;
const INK_PRESSED: u32 = 0xffe6_e6e6;
const SELECTED: u32 = 0xffff_e040;
const HIDDEN_EDGE: u32 = 0xc0ff_5050;
/// Over the screen the editor was opened from.
const SHADE: u32 = 0xc000_0000;
const MENU_FACE: u32 = 0xffc6_c6c6;
const MENU_OFF: u32 = 0xff60_6060;

fn migrate_legacy_touch_layout(
    legacy: &horizon_client_render::touch::Settings,
    width: f32,
    height: f32,
    safe: Area,
) -> TouchSettings {
    use horizon_client_render::touch::layout::Control as OldControl;
    let defaults = TouchSettings::default();
    let base = Layout::new(width, height, safe, &defaults);
    let aspect = width / height.max(1.0);
    let mode = legacy.mode.index();
    let mut text = String::new();
    let mut add = |name: &str, old: OldControl, new: Control| {
        let placement = legacy.placement(old);
        let rect = placement.rect(aspect);
        let cx = (rect[0] + rect[2] / 2.0) * width;
        let cy = (rect[1] + rect[3] / 2.0) * height;
        let centre_x = ((cx - safe.x) / safe.w.max(1.0)).clamp(0.0, 1.0);
        let centre_y = ((cy - safe.y) / safe.h.max(1.0)).clamp(0.0, 1.0);
        let base_width = base.item(new).area.w.max(1.0);
        let size = (placement.size * height / base_width).clamp(0.5, 2.5);
        let hidden = u8::from(!legacy.visible(old));
        use std::fmt::Write as _;
        let _ = writeln!(text, "{name}={centre_x:.4},{centre_y:.4},{size:.2},{:.2},{hidden}", placement.opacity.clamp(0.2, 1.0));
    };
    for (old, new, name) in [
        (OldControl::Move, Control::Stick, "stick"),
        (OldControl::Jump, Control::Button(TouchButton::Jump), "jump"),
        (OldControl::Sneak, Control::Button(TouchButton::Sneak), "sneak"),
        (OldControl::Attack, Control::Button(TouchButton::Attack), "attack"),
        (OldControl::Use, Control::Button(TouchButton::Use), "use"),
        (OldControl::Chat, Control::Button(TouchButton::Chat), "chat"),
        (OldControl::Pause, Control::Button(TouchButton::Pause), "pause"),
        (OldControl::Inventory, Control::Button(TouchButton::Inventory), "inventory"),
        (OldControl::Debug, Control::Button(TouchButton::Debug), "debug"),
        (OldControl::Perspective, Control::Button(TouchButton::Perspective), "perspective"),
    ] {
        add(name, old, new);
    }
    drop(add);
    for (index, button) in legacy.custom_buttons.iter().take(24).enumerate() {
        let placement = button.layouts[mode];
        let rect = placement.rect(aspect);
        let cx = (rect[0] + rect[2] / 2.0) * width;
        let cy = (rect[1] + rect[3] / 2.0) * height;
        let centre_x = ((cx - safe.x) / safe.w.max(1.0)).clamp(0.0, 1.0);
        let centre_y = ((cy - safe.y) / safe.h.max(1.0)).clamp(0.0, 1.0);
        let size = (placement.size * height / 30.0).clamp(0.5, 2.5);
        let bind = match button.key.as_str() {
            "action:key.attack" => "button:attack",
            "action:key.use" => "button:use",
            "action:key.jump" => "button:jump",
            "action:key.sneak" => "button:sneak",
            "action:key.inventory" => "button:inventory",
            "action:key.chat" => "button:chat",
            "action:key.drop" => "button:drop",
            "action:key.togglePerspective" => "button:perspective",
            "key.keyboard.unknown" => "-",
            key if key.starts_with("key.keyboard.") => key,
            _ => continue,
        };
        use std::fmt::Write as _;
        let _ = writeln!(text, "custom{index}={bind},{centre_x:.4},{centre_y:.4},{size:.2},{:.2},0", placement.opacity.clamp(0.2, 1.0));
    }
    TouchSettings::parse(&text)
}

#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
impl Game<'_> {
    pub(super) fn touch_safe(&self, width: f32, height: f32, scale: f32) -> Area {
        let whole = Area {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        };
        let Some(window) = self.window.as_ref() else {
            return whole;
        };
        #[cfg(target_os = "ios")]
        {
            // UIKit reports the notch/home-indicator in physical points. Convert
            // those insets to the same GUI units as the touch coordinates.
            let device_scale = window.scale_factor() as f32;
            let gui_scale = scale.max(1.0);
            let [top, right, bottom, left] = window.safe_area_insets();
            let top = (top as f32 * device_scale / gui_scale).max(0.0);
            let right = (right as f32 * device_scale / gui_scale).max(0.0);
            let bottom = (bottom as f32 * device_scale / gui_scale).max(0.0);
            let left = (left as f32 * device_scale / gui_scale).max(0.0);
            return Area {
                x: left.min(width),
                y: top.min(height),
                w: (width - left - right).max(1.0),
                h: (height - top - bottom).max(1.0),
            };
        }
        #[cfg(not(target_os = "ios"))]
        {
            let (Ok(inner), Ok(outer)) = (window.inner_position(), window.outer_position()) else {
                return whole;
            };
            let size = window.inner_size();
            let safe = Area {
                x: (inner.x - outer.x) as f32 / scale,
                y: (inner.y - outer.y) as f32 / scale,
                w: size.width as f32 / scale,
                h: size.height as f32 / scale,
            };
            // A safe area that does not fit the window is no safe area.
            if safe.w <= 0.0
                || safe.h <= 0.0
                || safe.x + safe.w > width + 1.0
                || safe.y + safe.h > height + 1.0
            {
                return whole;
            }
            safe
        }
    }

    /// The controls' layout on this window, in GUI units, and the GUI scale.
    fn touch_layout(&self) -> Option<(Layout, f32)> {
        let batch = self.gui_batch()?;
        let safe = self.touch_safe(batch.width, batch.height, batch.scale);
        Some((
            self.pad.touch.layout(batch.width, batch.height, safe),
            batch.scale,
        ))
    }

    /// The layout for a finger that is already down (it moves or lifts): the
    /// one of the last frame, so a drag costs no window queries and no layout
    /// per event. A finger coming down always gets a fresh one.
    fn touch_layout_for(&mut self, phase: TouchPhase) -> Option<(Layout, f32)> {
        if phase != TouchPhase::Started
            && let Some(cached) = self.pad.touch_layout.clone()
        {
            return Some(cached);
        }
        let fresh = self.touch_layout()?;
        self.pad.touch_layout = Some(fresh.clone());
        Some(fresh)
    }

    /// The saved layout, read once.
    fn touch_load(&mut self) {
        if self.pad.touch_loaded {
            return;
        }
        self.pad.touch_loaded = true;
        let path = touch_settings_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => self.pad.touch.settings = TouchSettings::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // Convert the old renderer JSON once, preserving the old file as
                // a rollback copy while the new editor owns touch-controls.txt.
                let legacy_path = path.with_file_name("touch-controls.json");
                if !legacy_path.is_file() {
                    return;
                }
                let Some(batch) = self.gui_batch() else {
                    log::warn!("Horizon: touch controls: cannot migrate {} before the renderer is ready", legacy_path.display());
                    return;
                };
                let safe = self.touch_safe(batch.width, batch.height, batch.scale);
                let legacy = horizon_client_render::touch::Settings::load(&legacy_path);
                self.pad.touch.settings = migrate_legacy_touch_layout(
                    &legacy,
                    batch.width,
                    batch.height,
                    safe,
                );
                if let Err(write_error) = std::fs::write(&path, self.pad.touch.settings.to_text()) {
                    log::warn!("Horizon: touch controls: cannot write migrated {}: {write_error}", path.display());
                } else {
                    log::info!("Horizon: migrated legacy touch controls from {}", legacy_path.display());
                }
            }
            Err(e) => log::warn!(
                "Horizon: touch controls: cannot read {}: {e}",
                path.display()
            ),
        }
    }

    /// Options, Controls, Custom Controls: opens the layout editor over the
    /// screen it was opened from.
    pub(super) fn open_touch_editor(&mut self) {
        if !TOUCH_CONTROLS {
            return;
        }
        self.touch_load();
        self.pad.touch.open_editor();
    }

    /// Independent, editable Escape buttons for inventory and chat.
    fn touch_close_control(&self) -> Option<Control> {
        if !TOUCH_CONTROLS || self.title.is_some() || self.pad.touch.editing() {
            return None;
        }
        match self.screen {
            Screen::Inventory | Screen::Creative => Some(Control::Close),
            Screen::Chat => Some(Control::ChatClose),
            _ => None,
        }
    }

    fn touch_close_button(&self, batch: &HudBatch) -> Option<Area> {
        let control = self.touch_close_control()?;
        let mut safe = self.touch_safe(batch.width, batch.height, batch.scale);
        if control == Control::ChatClose {
            // The same area drives drawing and hit-testing, including saved
            // placements near the bottom while the software keyboard is up.
            let bottom = self.chat_height(batch.height, batch.scale);
            safe.h = safe.h.min((bottom - safe.y).max(1.0));
        }
        Some(if control == Control::ChatClose {
            self.pad.touch.settings.chat_close_button(safe).area
        } else {
            self.pad.touch.settings.close_button(safe).area
        })
    }

    pub(super) fn draw_touch_close(&self, batch: &mut HudBatch) {
        if let (Some(control), Some(area)) =
            (self.touch_close_control(), self.touch_close_button(batch))
        {
            let opacity = self.pad.touch.settings.placement(control).opacity;
            draw_inventory_close(batch, &self.gui.atlas, area, opacity);
        }
    }

    /// The world is being played, with no screen over it: the controls are up.
    fn touch_playing(&self) -> bool {
        !self.touch_input_blocked()
            && !self.pad_in_menu()
            && self.player.is_some()
            && !self.ui.hide_gui
    }

    /// These overlays take input before the underlying screen or world.
    fn touch_input_blocked(&self) -> bool {
        !self.focused
            || self.scripted_run()
            || self.pending_entry.is_some()
            || self.integrated_starting.is_some()
            || self.pack_reload.is_some()
            || self.pending_save.is_some()
            || self.loading_overlay_preview_active()
    }

    /// Drop held controls before focus or loading takes the touch surface.
    /// A menu pointer also emits its release through the normal window path.
    pub(super) fn cancel_touch_input(&mut self) -> Option<WindowEvent> {
        self.release_touch_controls();
        self.pad.touch_mouse.cancel(DeviceId::dummy())
    }

    fn release_touch_controls(&mut self) {
        self.pad.touch.release_all();
        self.pad.touch_layout = None;
        self.pad.touch_state = PadState::default();
        self.touch_sneak(false);
        self.touch_keys(&[]);
    }

    /// The mouse events `touch` stands for: a finger over a menu, or one that
    /// came down while a menu was open. A finger on the controls gives none.
    pub(super) fn touch_event(&mut self, touch: Touch) -> Vec<WindowEvent> {
        if self.touch_input_blocked() {
            // Do not start a new click behind loading, but always relinquish
            // the finger that opened it, even if UIKit cancels its touch.
            let upgrade_can_cancel = self.focused
                && !self.scripted_run()
                && self.pack_reload.is_none()
                && self.pending_save.is_none()
                && !self.loading_overlay_preview_active()
                && self.integrated_starting.as_ref().is_some_and(|starting| {
                    starting.handle.upgrade().is_file_fixing()
                });
            if upgrade_can_cancel {
                // FileFixerProgressScreen explicitly accepts its Cancel button.
                // Only its pointer is live; gameplay controls remain released.
                self.release_touch_controls();
                return self.pad.touch_mouse.translate(WindowEvent::Touch(touch));
            }
            return self.cancel_touch_input().into_iter().collect();
        }
        self.touch_load();
        let mouse = self.pad.touch_mouse.finger() == Some(touch.id);
        if !mouse && matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            // The finger belongs to its original controls, even if a menu
            // opened or the drawable/layout vanished before UIKit ended it.
            let cancelled = touch.phase == TouchPhase::Cancelled
                || (!self.pad.touch.editing() && !self.touch_playing());
            self.pad.touch.end_touch(touch.id, cancelled, Instant::now());
            return Vec::new();
        }
        // The layout editor takes every finger, over whatever screen it was
        // opened from.
        if !mouse
            && self.pad.touch.editing()
            && let Some((layout, scale)) = self.touch_layout_for(touch.phase)
        {
            let at = (
                touch.location.x as f32 / scale,
                touch.location.y as f32 / scale,
            );
            self.pad
                .touch
                .touch(&layout, touch.id, touch.phase, at, Instant::now());
            self.last_input = Instant::now();
            return Vec::new();
        }
        // The inventory close button uses the normal back action.
        if !mouse
            && touch.phase == TouchPhase::Started
            && let Some(batch) = self.gui_batch()
            && let Some(close) = self.touch_close_button(&batch)
            && close.contains((
                touch.location.x as f32 / batch.scale,
                touch.location.y as f32 / batch.scale,
            ))
        {
            if let Err(e) = self.pad_back() {
                log::warn!("Horizon: closing the menu: {e}");
            }
            return Vec::new();
        }
        if !mouse
            && self.touch_playing()
            && let Some((layout, scale)) = self.touch_layout_for(touch.phase)
        {
            let at = (
                touch.location.x as f32 / scale,
                touch.location.y as f32 / scale,
            );
            if touch.phase == TouchPhase::Started {
                // A finger on the controls is not a controller: a menu it opens
                // (the inventory, chat) is the finger's, not a pad's focus.
                self.pad.in_use = false;
            }
            self.pad
                .touch
                .touch(&layout, touch.id, touch.phase, at, Instant::now());
            self.last_input = Instant::now();
            return Vec::new();
        }
        self.pad.touch_mouse.translate(WindowEvent::Touch(touch))
    }

    /// Once per loop iteration, before the pads are read: the controls'
    /// buttons and stick as a virtual controller, the view's drag as a turn
    /// and a tapped slot as its number key.
    pub(super) fn touch_frame(&mut self) {
        if !TOUCH_CONTROLS {
            return;
        }
        self.touch_load();
        if let Some(settings) = self.pad.touch.take_saved() {
            let path = touch_settings_path();
            match std::fs::write(&path, settings.to_text()) {
                Ok(()) => log::info!("Horizon: touch controls saved to {}", path.display()),
                Err(e) => log::warn!(
                    "Horizon: touch controls: can't save {}: {e}",
                    path.display()
                ),
            }
        }
        if self.pad.touch.editing() {
            // The editor is open: no controls act, and its long press ticks.
            self.pad.touch.editor_tick(Instant::now());
            self.pad.touch_layout = self.touch_layout();
            self.pad.touch_state = PadState::default();
            self.touch_sneak(false);
            self.touch_keys(&[]);
            return;
        }
        let layout = self
            .touch_layout()
            .filter(|_| self.touch_playing())
            .map(|(layout, scale)| {
                self.pad.touch_layout = Some((layout.clone(), scale));
                layout
            });
        let Some(layout) = layout else {
            // A quick tap can leave a pulse after its last finger lifted.
            // Discard those too, so closing a menu cannot replay an old tap.
            self.pad.touch.release_all();
            self.pad.touch_layout = None;
            self.pad.touch_state = PadState::default();
            self.touch_sneak(false);
            self.touch_keys(&[]);
            return;
        };
        // Sneak follows the game's own Sneak option (Toggle or Hold), not the
        // controller's toggle sneak: the touch button is a key, not a pad.
        self.pad.touch.sneak_taps = self.settings.toggle_crouch;
        let frame = self.pad.touch.frame(&layout, Instant::now());
        self.touch_sneak(frame.held.contains(&TouchButton::Sneak));
        // The player's own buttons press their keys as the keyboard does.
        let mut keys: Vec<KeyCode> = frame
            .keys
            .iter()
            .filter_map(|name| horizon_client::keybinds::key_code(name))
            .collect();
        // Built-in and custom F3 share ownership: lifting one must not release
        // another finger's modifier, and menu/editor cleanup releases both.
        if frame.held.contains(&TouchButton::Debug) {
            keys.push(KeyCode::F3);
        }
        self.touch_keys(&keys);
        let mut state = PadState {
            left: frame.stick,
            ..PadState::default()
        };
        for held in frame.held {
            // Sneak went to the game above. With Toggle sprint the game flips
            // sprinting on each press, so a stick pushed forward again must
            // not press it while it is already on (that would switch it off).
            if held == TouchButton::Sneak
                || (held == TouchButton::Sprint
                    && self.settings.toggle_sprint
                    && self.keys.held(Mapping::Sprint))
            {
                continue;
            }
            let button = match held.action() {
                Some(action) => self.settings.controller.binding(action),
                None if held == TouchButton::Pause => Some(Button::Start),
                None => None,
            };
            match button {
                Some(Button::LeftTrigger) => state.triggers[0] = 1.0,
                Some(Button::RightTrigger) => state.triggers[1] = 1.0,
                Some(button) => state.set(button, true),
                None => {}
            }
        }
        self.pad.touch_state = state;
        if frame.look != (0.0, 0.0) {
            // Like the mouse: Mouse Sensitivity (and the spyglass's slower
            // turn) scale the drag, and Invert Mouse flips it.
            let look = self.look_options();
            let scale = horizon_client::mouse::degrees_per_count(look) / 0.15;
            let flip = |inverted: bool| if inverted { -1.0 } else { 1.0 };
            self.look_turn(
                f64::from(frame.look.0) * LOOK_SPEED * scale * flip(look.invert_x),
                f64::from(frame.look.1) * LOOK_SPEED * scale * flip(look.invert_y),
            );
        }
        if let Some(slot) = frame.slot
            && !self.spectator()
        {
            self.hotbar_presses.push(slot);
        }
    }

    /// The keys the player's buttons hold: those newly wanted are pressed,
    /// those no longer wanted released.
    fn touch_keys(&mut self, wanted: &[KeyCode]) {
        if wanted.is_empty() && self.pad.touch_keys.is_empty() {
            return;
        }
        let modifier = horizon_client::keybinds::key_code(
            self.settings.keys.get("key.debug.modifier"),
        );
        let mut wanted = wanted.to_vec();
        wanted.sort_by_key(|key| {
            let priority = if matches!(
                key,
                KeyCode::ShiftLeft | KeyCode::ShiftRight
                    | KeyCode::ControlLeft | KeyCode::ControlRight
                    | KeyCode::AltLeft | KeyCode::AltRight
                    | KeyCode::SuperLeft | KeyCode::SuperRight
            ) {
                0
            } else if Some(*key) == modifier || *key == KeyCode::F3 {
                1
            } else {
                2
            };
            (priority, *key)
        });
        wanted.dedup();
        let down = std::mem::take(&mut self.pad.touch_keys);
        // Modifiers go down first and up last, regardless of finger/hash-map order.
        for key in down.iter().rev() {
            if !wanted.contains(key) {
                self.touch_key(*key, false);
            }
        }
        for key in &wanted {
            if !down.contains(key) {
                self.touch_key(*key, true);
            }
        }
        self.pad.touch_keys = wanted;
    }

    /// A custom button's key, with the same user-input scope and post-handling
    /// mod key mappings and input hook as a window key.
    fn touch_key(&mut self, key: KeyCode, down: bool) {
        self.with_user_input(true, |game| {
            game.touch_key_action(key, down);
            game.socket_key_input(key, if down { "down" } else { "up" });
        });
    }

    /// The game's handling, before the mod input hook (`touch_key`).
    fn touch_key_action(&mut self, key: KeyCode, down: bool) {
        if down {
            self.physical_keys.insert(key);
        } else {
            self.physical_keys.remove(&key);
        }
        horizon_client_input::modifiers::set_key(
            &mut self.modifiers,
            &mut self.physical_keys,
            key,
            down,
        );
        use horizon_client::debug_keys::KeyAction;
        if down {
            if horizon_client::keybinds::key_name(key)
                == Some(self.settings.keys.get("key.fullscreen"))
            {
                self.toggle_fullscreen();
                return;
            }
            if self.screenshot_shortcut(key, false) {
                return;
            }
        }
        let action = if down { KeyAction::Press } else { KeyAction::Release };
        if self.debug_key(key, action) {
            return;
        }
        if self.key_press_canceled(key, down, false) {
            return;
        }
        self.native_panel_key_event(key, down, false);
        if down
            && horizon_client::keybinds::key_name(key)
                .is_some_and(|n| self.settings.keys.get("key.smoothCamera") == n)
        {
            self.smooth_camera_action();
        }
        if let Err(e) = self.mapped_key_event(key, down, false) {
            log::warn!("Horizon: touch key {key:?}: {e}");
        }
    }

    /// The Sneak button as the sneak key, pressed and released on its edges:
    /// the game's own Sneak option makes it a toggle or a hold
    /// (`ToggleKeyMapping`), as for the keyboard's Shift.
    fn touch_sneak(&mut self, down: bool) {
        if down == self.pad.touch_sneak {
            return;
        }
        self.pad.touch_sneak = down;
        if let Err(e) = self.mapped_key(
            KeyCode::ShiftLeft,
            down,
            false,
            KeyCode::ShiftLeft,
            Source::Pad,
        ) {
            log::warn!("Horizon: touch sneak: {e}");
        }
    }

    /// Moves what was drawn into `batch` since `from` (a vertex count) by the
    /// hotbar's offset in the touch layout: the hotbar, hearts, food and
    /// experience bar follow the hotbar wherever the player put it.
    pub(super) fn touch_follow_hotbar(&self, batch: &mut HudBatch, from: usize) {
        if !TOUCH_CONTROLS {
            return;
        }
        let safe = self.touch_safe(batch.width, batch.height, batch.scale);
        let layout = self.pad.touch.layout(batch.width, batch.height, safe);
        let (dx, dy) = layout.hotbar_offset();
        if (dx, dy) == (0.0, 0.0) {
            return;
        }
        for v in batch.vertices.iter_mut().skip(from) {
            v.pos[0] += dx;
            v.pos[1] += dy;
        }
    }

    /// The controls over the HUD while playing, or the layout editor.
    pub(super) fn draw_touch_controls(&self, batch: &mut HudBatch) {
        if !TOUCH_CONTROLS || !(self.pad.touch.editing() || self.touch_playing()) {
            return;
        }
        let atlas = &self.gui.atlas;
        let safe = self.touch_safe(batch.width, batch.height, batch.scale);
        let layout = self.pad.touch.layout(batch.width, batch.height, safe);
        if let Some(view) = self.pad.touch.editor() {
            self.draw_touch_editor(batch, &layout, view);
            return;
        }
        for item in layout.items.iter().filter(|i| !i.hidden) {
            match item.control {
                Control::Button(button) => {
                    let pressed = if button == TouchButton::Sneak {
                        // The game's state: lit while sneaking, with Toggle after
                        // the finger lifted too.
                        self.keys.held(Mapping::Sneak)
                    } else {
                        self.pad.touch.pressed(button)
                    };
                    draw_button(batch, atlas, button, item.area, item.opacity, pressed);
                }
                Control::Custom(id) => {
                    let pressed = self.pad.touch.pressed_custom(id);
                    self.draw_custom(batch, id, item.area, item.opacity, pressed);
                }
                Control::Stick => {
                    let r = layout.stick_radius;
                    let (origin, knob, k) = match self.pad.touch.stick(&layout) {
                        Some((origin, knob)) => (origin, knob, item.opacity),
                        // At rest it shows faintly where it sits.
                        None => (layout.stick_home, layout.stick_home, item.opacity * 0.6),
                    };
                    draw_stick(batch, atlas, origin, knob, r, k);
                }
                Control::Hotbar | Control::Close | Control::ChatClose => {}
            }
        }
    }

    /// The editor: every control (hidden ones dimmed with a red edge), the
    /// picked one outlined, the toolbar, and what is picked.
    fn draw_touch_editor(
        &self,
        batch: &mut HudBatch,
        layout: &Layout,
        view: horizon_client_input::touch::EditorView,
    ) {
        let atlas = &self.gui.atlas;
        batch.fill(atlas, 0.0, 0.0, batch.width, batch.height, SHADE);
        for item in &layout.items {
            let k = if item.hidden { 0.35 } else { item.opacity };
            let a = item.area;
            match item.control {
                Control::Button(button) => draw_button(batch, atlas, button, a, k, false),
                Control::Custom(id) => self.draw_custom(batch, id, a, k, false),
                Control::Stick => {
                    outline(batch, atlas, a, faded(EDGE, 0.5));
                    let home = layout.stick_home;
                    draw_stick(batch, atlas, home, home, layout.stick_radius, k);
                }
                Control::Hotbar => outline(batch, atlas, a, faded(EDGE, 0.8)),
                Control::Close | Control::ChatClose => draw_inventory_close(batch, atlas, a, k),
            }
            if item.hidden {
                outline(batch, atlas, a, HIDDEN_EDGE);
            }
            if view.selected == Some(item.control) {
                let grown = Area {
                    x: a.x - 2.0,
                    y: a.y - 2.0,
                    w: a.w + 4.0,
                    h: a.h + 4.0,
                };
                outline(batch, atlas, grown, SELECTED);
                outline(
                    batch,
                    atlas,
                    Area {
                        x: grown.x + 1.0,
                        y: grown.y + 1.0,
                        w: grown.w - 2.0,
                        h: grown.h - 2.0,
                    },
                    SELECTED,
                );
            }
        }
        draw_snap_guides(batch, atlas, view.guides);
        if view.dragging {
            return;
        }
        let mut bottom = layout.safe.y;
        for (button, a) in EditorButton::toolbar_for(layout, view.selected) {
            let done = button == EditorButton::Done;
            let active = done || (button == EditorButton::Snap && view.snap_enabled);
            let face = if active { 0xff3c_7025 } else { MENU_FACE };
            bevel(batch, atlas, a, face, false);
            let label =
                horizon_client::lang::get(button.label(view.placement.hidden, view.snap_enabled));
            centred_label(batch, atlas, &label, a, if active { INK } else { BUTTON_INK });
            bottom = bottom.max(a.y + a.h);
        }
        let caption = match view.selected {
            Some(control) => {
                let name = horizon_client::lang::get(control.label());
                let p = view.placement;
                if p.hidden {
                    horizon_client::lang::get("horizon.touch.edit.hidden").replace("{name}", &name)
                } else {
                    horizon_client::lang::get("horizon.touch.edit.caption")
                        .replace("{name}", &name)
                        .replace("{size}", &format!("{:.0}", p.size * 100.0))
                        .replace("{opacity}", &format!("{:.0}", p.opacity * 100.0))
                }
            }
            None => horizon_client::lang::get("horizon.touch.edit.hint"),
        };
        let caption = fit(atlas, &caption, layout.safe.w - 8.0);
        let width = HudBatch::text_width(atlas, &caption);
        batch.text(
            atlas,
            &caption,
            layout.safe.x + (layout.safe.w - width) / 2.0,
            bottom + 4.0,
            INK,
            true,
        );
        if let Some(menu) = view.menu {
            self.draw_touch_menu(batch, layout, menu);
        }
        if let Some(picker) = view.picker {
            self.draw_touch_picker(batch, layout, picker);
        }
    }

    /// One of the player's buttons: a copy of a built-in one looks like it;
    /// the rest show their key's name (a question mark while they have none).
    fn draw_custom(&self, batch: &mut HudBatch, id: u32, a: Area, k: f32, pressed: bool) {
        let atlas = &self.gui.atlas;
        let bind = self.pad.touch.custom(id).map(|c| &c.bind);
        if let Some(Bind::Button(button)) = bind {
            draw_button(batch, atlas, *button, a, k, pressed);
            return;
        }
        draw_plate(batch, atlas, a, k, pressed);
        let label = match bind {
            Some(Bind::Key(name)) => binding_label(name),
            _ => "?".to_owned(),
        };
        let ink = if pressed { INK_PRESSED } else { BUTTON_INK };
        let label_area = Area {
            x: a.x + a.w * 0.09,
            y: a.y + if pressed { a.h / 22.0 } else { -a.h / 22.0 },
            w: a.w * 0.82,
            h: a.h,
        };
        centred_label(batch, atlas, &label, label_area, faded(ink, k));
    }

    /// The long press's menu: its items, the ones that can't be used dimmed.
    fn draw_touch_menu(&self, batch: &mut HudBatch, layout: &Layout, menu: EditorMenu) {
        let atlas = &self.gui.atlas;
        for (item, a, usable) in menu.items(layout) {
            bevel(batch, atlas, a, MENU_FACE, false);
            let label = horizon_client::lang::get(item.label());
            centred_label(batch, atlas, &label, a, if usable { BUTTON_INK } else { MENU_OFF });
        }
    }

    /// The key picker: every key of the page, the bound one lit, and the
    /// page, unbind and cancel buttons.
    fn draw_touch_picker(&self, batch: &mut HudBatch, layout: &Layout, picker: Picker) {
        let atlas = &self.gui.atlas;
        batch.fill(atlas, 0.0, 0.0, batch.width, batch.height, 0xf000_0000);
        let grid = picker.grid(layout);
        let bound = match self.pad.touch.custom(picker.id).map(|c| &c.bind) {
            Some(Bind::Key(name)) => Some(name.as_str()),
            _ => None,
        };
        let title = horizon_client::lang::get("horizon.touch.key.title");
        let title = format!("{title} ({}/{})", grid.page + 1, grid.pages);
        let title = fit(atlas, &title, layout.safe.w - 8.0);
        let width = HudBatch::text_width(atlas, &title);
        batch.text(
            atlas,
            &title,
            layout.safe.x + (layout.safe.w - width) / 2.0,
            layout.safe.y + 5.0,
            INK,
            true,
        );
        for (hit, a) in grid.cells {
            let (label, face) = match hit {
                PickerHit::Key(name) => (
                    binding_label(name),
                    if bound == Some(name) {
                        0xff3c_7025
                    } else {
                        MENU_FACE
                    },
                ),
                PickerHit::Prev => ("<".to_owned(), MENU_FACE),
                PickerHit::Next => (">".to_owned(), MENU_FACE),
                PickerHit::Clear => (
                    horizon_client::lang::get("horizon.touch.key.clear"),
                    MENU_FACE,
                ),
                PickerHit::Cancel => (
                    horizon_client::lang::get("horizon.touch.key.cancel"),
                    MENU_FACE,
                ),
            };
            let selected = matches!(hit, PickerHit::Key(name) if bound == Some(name));
            bevel(batch, atlas, a, face, selected);
            centred_label(batch, atlas, &label, a, if selected { INK } else { BUTTON_INK });
        }
    }
}

/// `label` in `a`'s middle, cut to fit it.
fn centred_label(batch: &mut HudBatch, atlas: &HudAtlas, label: &str, a: Area, ink: u32) {
    let label = fit(atlas, label, a.w - 4.0);
    let width = HudBatch::text_width(atlas, &label);
    batch.text(
        atlas,
        &label,
        a.x + (a.w - width) / 2.0,
        a.y + (a.h - 8.0) / 2.0,
        ink,
        false,
    );
}

/// On iOS the touch controls are drawn and played.
pub(super) const TOUCH_CONTROLS: bool = cfg!(target_os = "ios");

/// Where the layout is kept: beside `options.txt`.
fn touch_settings_path() -> std::path::PathBuf {
    horizon_client::logging::player_dir().join("touch-controls.txt")
}

/// `colour` with its alpha scaled by `k`.
fn faded(colour: u32, k: f32) -> u32 {
    let alpha = ((colour >> 24) as f32 * k.clamp(0.0, 1.0)).round() as u32;
    (alpha << 24) | (colour & 0x00ff_ffff)
}

/// Draw the same inventory close button in the editor and over an open inventory.
fn draw_inventory_close(batch: &mut HudBatch, atlas: &HudAtlas, area: Area, opacity: f32) {
    draw_touch_sprite(batch, atlas, style::escape_sprite(false), area, opacity);
}

/// Overlay geometry only: guides register no controls and receive no pointer events.
fn draw_snap_guides(
    batch: &mut HudBatch,
    atlas: &HudAtlas,
    guides: horizon_client_input::touch::SnapGuides,
) {
    const CYAN: u32 = 0xff00_e5ff;
    let scale = batch.scale.max(1.0);
    let align = |value: f32| (value * scale).round() / scale;
    let thickness = 1.0;
    if let Some(line) = guides.vertical {
        let start = align(line.start);
        batch.fill(
            atlas,
            align(line.at).clamp(0.0, (batch.width - thickness).max(0.0)),
            start,
            thickness,
            (align(line.end) - start).max(thickness),
            CYAN,
        );
    }
    if let Some(line) = guides.horizontal {
        let start = align(line.start);
        batch.fill(
            atlas,
            start,
            align(line.at).clamp(0.0, (batch.height - thickness).max(0.0)),
            (align(line.end) - start).max(thickness),
            thickness,
            CYAN,
        );
    }
}

/// A button's PNG, including its held state, at opacity `k`.
fn draw_button(
    batch: &mut HudBatch,
    atlas: &HudAtlas,
    button: TouchButton,
    a: Area,
    k: f32,
    pressed: bool,
) {
    if button == TouchButton::Debug {
        draw_plate(batch, atlas, a, k, pressed);
        centred_label(batch, atlas, "F3", a, faded(BUTTON_INK, k));
    } else {
        draw_touch_sprite(batch, atlas, style::input_button_sprite(button, pressed), a, k);
    }
}

fn binding_label(binding: &str) -> String {
    binding.split('+')
        .map(|key| horizon_client::keybinds::display_name(key.trim()).plain())
        .collect::<Vec<_>>()
        .join("+")
}

/// The touch PNG, tinted only by the saved control opacity.
fn draw_touch_sprite(
    batch: &mut HudBatch,
    atlas: &HudAtlas,
    sprite: &str,
    a: Area,
    opacity: f32,
) {
    batch.sprite_scaled(atlas, sprite, a.x, a.y, a.w, a.h, faded(INK, opacity));
}

fn draw_plate(batch: &mut HudBatch, atlas: &HudAtlas, a: Area, k: f32, pressed: bool) {
    draw_touch_sprite(batch, atlas, style::plate_sprite(pressed), a, k);
}

fn bevel(batch: &mut HudBatch, atlas: &HudAtlas, a: Area, face: u32, pressed: bool) {
    let alpha = face & 0xff00_0000;
    let edge = (a.w.min(a.h) / 22.0).max(1.0);
    batch.fill(atlas, a.x, a.y, a.w, a.h, alpha | 0x151515);
    batch.fill(atlas, a.x + edge, a.y + edge, a.w - edge * 2.0, a.h - edge * 2.0, face);
    let top = if pressed { 0x484848 } else { 0xd6d6d6 };
    let bottom = if pressed { 0x9c9c9c } else { 0x454545 };
    batch.fill(atlas, a.x + edge, a.y + edge, a.w - edge * 2.0, edge, alpha | top);
    batch.fill(atlas, a.x + edge, a.y + edge, edge, a.h - edge * 2.0, alpha | top);
    batch.fill(atlas, a.x + edge, a.y + a.h - edge * 2.0, a.w - edge * 2.0, edge, alpha | bottom);
    batch.fill(atlas, a.x + a.w - edge * 2.0, a.y + edge, edge, a.h - edge * 2.0, alpha | bottom);
}

fn draw_stick(
    batch: &mut HudBatch,
    atlas: &HudAtlas,
    origin: (f32, f32),
    knob: (f32, f32),
    radius: f32,
    k: f32,
) {
    let base = Area {
        x: origin.0 - radius,
        y: origin.1 - radius,
        w: radius * 2.0,
        h: radius * 2.0,
    };
    let top = Area {
        x: knob.0 - radius * 0.5,
        y: knob.1 - radius * 0.5,
        w: radius,
        h: radius,
    };
    draw_touch_sprite(batch, atlas, style::STICK, base, k);
    draw_touch_sprite(batch, atlas, style::STICK_KNOB, top, k);
}

/// A one-unit frame round `a`.
fn outline(batch: &mut HudBatch, atlas: &HudAtlas, a: Area, c: u32) {
    batch.fill(atlas, a.x, a.y, a.w, 1.0, c);
    batch.fill(atlas, a.x, a.y + a.h - 1.0, a.w, 1.0, c);
    batch.fill(atlas, a.x, a.y + 1.0, 1.0, a.h - 2.0, c);
    batch.fill(atlas, a.x + a.w - 1.0, a.y + 1.0, 1.0, a.h - 2.0, c);
}

/// `text` cut to `width`, keeping whole characters.
fn fit(atlas: &HudAtlas, text: &str, width: f32) -> String {
    let mut out = String::new();
    for c in text.chars() {
        out.push(c);
        if HudBatch::text_width(atlas, &out) > width {
            out.pop();
            break;
        }
    }
    out
}

