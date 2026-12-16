//! Source-linked client overlays. Entity/block extraction happens on ticks;
//! rendering submits only owned snapshots through Horizon's geometry API.
use mod_api::client::widgets::{Outcome, Widgets};
use mod_api::{
    ClientHost, ClientTickPostEvent, ClientTickPreEvent, DrawContext, Flow, Hooks,
    KeyRegistration, Registrar, RegistrationContext, ScreenCharTypedPreEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent,
    ScreenRenderPostEvent, SubmitCustomGeometryEvent,
};
use std::sync::Mutex;

mod animation;
mod catalog;
mod draw;
mod entities;
mod gui;
mod render;
mod scan;
mod settings;

use gui::{Exit, Menu, Screen};
use settings::{Config, XRAY};

const MOD_ID: &str = "horizon_spectra";
const OPEN_KEY: &str = "open";

#[derive(Default)]
struct State {
    loaded: bool,
    load_error: bool,
    config: Config,
    menu: Option<Menu>,
    animation: animation::WindowAnimation,
    transform: animation::Transform,
    entities: entities::Entities,
    scanner: scan::Scanner,
    renderer: render::Renderer,
}

#[derive(Default)]
pub struct SpectraMod {
    state: Mutex<State>,
}

impl SpectraMod {
    fn load(&self, host: &dyn ClientHost) {
        if self.state.lock().unwrap().loaded { return; }
        let result = Config::load(host);
        let mut state = self.state.lock().unwrap();
        state.loaded = true;
        match result {
            Ok(config) => state.config = config,
            Err(()) => state.load_error = true,
        }
    }

    fn close(state: &mut State, host: &dyn ClientHost) {
        state.animation.request_close(host.millis());
        if let Some(screen) = state.menu.as_mut().and_then(|menu| menu.screen.as_mut()) {
            screen.widgets.set_focus(host, None);
        }
    }

    fn finish(state: &mut State, host: &dyn ClientHost, exit: Exit) {
        match exit {
            Exit::Stay => {},
            Exit::Cancel => Self::close(state, host),
            Exit::Save => {
                let Some(menu) = state.menu.as_mut() else { return };
                if !menu.draft.save(host) {
                    menu.error = Some("error.save");
                    return;
                }
                let config = menu.draft.clone();
                state.config = config;
                state.load_error = false;
                // Changes to the selected block set must not show stale results.
                state.scanner.clear();
                state.entities.clear();
                Self::close(state, host);
            }
        }
    }

    fn input(&self, host: &dyn ClientHost, input: impl FnOnce(&mut Widgets) -> Outcome) -> Flow {
        if host.mod_screen() != Some(MOD_ID) { return Flow::Continue; }
        let mut state = self.state.lock().unwrap();
        if state.animation.is_closing() { return Flow::Cancel; }
        let Some(menu) = state.menu.as_mut() else { return Flow::Cancel };
        let exit = menu.input(host, input);
        Self::finish(&mut state, host, exit);
        // Blank space belongs to the modal too, including on a touch device.
        Flow::Cancel
    }
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    let key = format!("gui.{MOD_ID}.{key}");
    host.translate(&key).unwrap_or(key)
}

fn fit_text(draw: &dyn DrawContext, text: &str, width: f32) -> String {
    if width <= 0.0 { return String::new(); }
    if draw.text_width(text) <= width { return text.to_owned(); }
    let mut text = text.to_owned();
    while !text.is_empty() {
        text.pop();
        let fitted = format!("{text}...");
        if draw.text_width(&fitted) <= width { return fitted; }
    }
    String::new()
}

#[mod_api::horizon_mod]
impl Hooks for SpectraMod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar.register_key_mapping(
            KeyRegistration::new(OPEN_KEY, "key.keyboard.p")
                .label("key.horizon_spectra.open")
                .category("key.categories.horizon_spectra"),
        );
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        self.load(host);
        let now = host.millis();
        if self.state.lock().unwrap().animation.close_ready(now)
            && host.mod_screen() == Some(MOD_ID)
        {
            host.mod_screen_close(MOD_ID);
        }
        if host.mod_screen() == Some(MOD_ID) {
            let mut state = self.state.lock().unwrap();
            if state.menu.is_none() {
                let mut menu = Menu::new(&state.config);
                if state.load_error { menu.error = Some("error.load"); }
                state.menu = Some(menu);
                state.animation.open(now);
            }
            if host.consume_click(MOD_ID, OPEN_KEY) { Self::close(&mut state, host); }
        } else {
            let mut state = self.state.lock().unwrap();
            if let Some(screen) = state.menu.as_mut().and_then(|menu| menu.screen.as_mut()) {
                screen.widgets.set_focus(host, None);
            }
            state.menu = None;
            state.animation.reset();
            state.transform = animation::Transform::default();
            drop(state);
            if host.playing() && host.mod_screen().is_none()
                && host.consume_click(MOD_ID, OPEN_KEY) && host.mod_screen_open(MOD_ID)
            {
                let mut state = self.state.lock().unwrap();
                let mut menu = Menu::new(&state.config);
                if state.load_error { menu.error = Some("error.load"); }
                state.menu = Some(menu);
                state.animation.open(now);
            }
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let mut state = self.state.lock().unwrap();
        let State { entities, scanner, config, .. } = &mut *state;
        // Keep following the world while a menu is open. playing() is false
        // over every screen, so it cannot be used to test for a client level.
        entities.update(host, config);
        let center = host.local_player().and_then(|player| player.entity().position(host));
        if config.layers[XRAY].enabled && let Some(center) = center {
            scanner.update(host, center, config.range, &config.selected);
        } else {
            scanner.clear();
        }
    }

    fn client_level_unload(&self, _: &mut dyn ClientHost, _: &mut mod_api::ClientLevelUnloadEvent<'_>) {
        let mut state = self.state.lock().unwrap();
        state.entities.clear();
        state.scanner.clear();
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        let Some(camera) = host.camera() else { return };
        if host.local_player().is_none() { return; }
        let mut state = self.state.lock().unwrap();
        let State { renderer, entities, scanner, config, .. } = &mut *state;
        renderer.render(&camera, &event.view, event.draw, config, entities, scanner.positions());
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(MOD_ID) { return; }
        self.load(host);
        let viewport = event.draw.size();
        if !viewport.iter().all(|n| n.is_finite() && *n > 0.0) { return; }
        let scale = (viewport[0] / (gui::WIDTH + 12.0))
            .min(viewport[1] / (gui::HEIGHT + 12.0)).min(1.0);
        let size = viewport.map(|n| n / scale);
        let mut state = self.state.lock().unwrap();
        state.animation.ensure_open(host.millis());
        let frame = state.animation.frame(host.millis());
        let transform = animation::Transform::window(scale, viewport, frame);
        state.transform = transform;
        let closing = state.animation.is_closing();
        // Mods can open this screen before the next client tick (title menu).
        if state.menu.is_none() {
            let mut menu = Menu::new(&state.config);
            if state.load_error { menu.error = Some("error.load"); }
            state.menu = Some(menu);
        }
        let menu = state.menu.as_mut().unwrap();
        if menu.screen.as_ref().is_none_or(|screen| screen.size != size) {
            if let Some(screen) = menu.screen.as_mut() { screen.widgets.set_focus(host, None); }
            menu.screen = Some(Screen::new(host, size, menu));
        }
        let error = menu.error;
        event.draw.fill([0.0, 0.0, viewport[0], viewport[1]], animation::fade(0x8c00_0000, frame.alpha));
        if let Some(screen) = menu.screen.as_mut() {
            let mouse = if closing {
                screen.widgets.set_focus(host, None);
                [-1.0e6; 2]
            } else { transform.inverse(event.screen.mouse) };
            let mut draw = draw::ScaledDraw { draw: event.draw, transform };
            screen.draw(&mut draw, host, mouse, error);
        }
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        let at = self.state.lock().unwrap().transform.inverse(event.screen.mouse);
        self.input(host, |widgets| widgets.mouse_pressed(host, at, event.button, event.modifiers))
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        self.input(host, |widgets| widgets.mouse_released(event.button))
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        let at = self.state.lock().unwrap().transform.inverse(event.screen.mouse);
        self.input(host, |widgets| widgets.mouse_dragged(host, at, event.button))
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if host.mod_screen() == Some(MOD_ID) && event.key == "key.keyboard.escape" {
            let mut state = self.state.lock().unwrap();
            if !state.animation.is_closing() && let Some(menu) = state.menu.as_mut() {
                let exit = menu.back(host);
                Self::finish(&mut state, host, exit);
            }
            return Flow::Cancel;
        }
        self.input(host, |widgets| widgets.key_pressed(host, event.key, event.modifiers))
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        self.input(host, |widgets| widgets.char_typed(host, event.c))
    }
}
