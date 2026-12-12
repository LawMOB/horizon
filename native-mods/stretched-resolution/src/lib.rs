//! Source-linked global viewport mod. GPU targets retain the device resolution;
//! world projection and GUI share the selected virtual aspect. Touch controls
//! are drawn and hit-tested in native coordinates by the client integration.

use mod_api::client::widgets::{Outcome, Widgets};
use mod_api::{
    ClientHost, ClientTickPreEvent, ConfigFileError, ConfigKind, ConfigLoadingEvent,
    ConfigPath, ConfigReloadingEvent, DrawContext, Flow, Hooks, HostSide,
    KeyRegistration, RegisterConfigsEvent, Registrar, RegistrationContext,
    ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent, ScreenRenderPostEvent,
};
use std::sync::{Mutex, atomic::{AtomicU32, Ordering}};

mod animation;
mod draw;
mod gui;
mod settings;
use gui::{Action, Screen};
use settings::Config;

const MOD_ID: &str = "horizon_stretched_resolution";
const OPEN_KEY: &str = "open";
const CONFIG_FILE: &str = "horizon_stretched_resolution/settings.json";
static ASPECT: AtomicU32 = AtomicU32::new(0);

/// Called by the renderer without holding any mod or GUI locks. The installed
/// mod switch is checked here too, so disabling it from Mods restores Native
/// even though disabled mods no longer receive ticks.
pub(super) fn requested_aspect(native: f32) -> f32 {
    if !mod_api::__private::mod_index(MOD_ID).is_some_and(mod_api::__private::mod_index_on) {
        return native;
    }
    let aspect = f32::from_bits(ASPECT.load(Ordering::Relaxed));
    if aspect.is_finite() && (0.5..=4.0).contains(&aspect) { aspect } else { native }
}

fn publish(config: Config) {
    ASPECT.store(config.aspect().unwrap_or(0.0).to_bits(), Ordering::Relaxed);
}

#[derive(Default)]
struct State {
    loaded: bool,
    config: Config,
    draft: Config,
    screen: Option<Screen>,
    status: String,
    pending_error: Option<&'static str>,
    animation: animation::WindowAnimation,
    transform: animation::Transform,
}

#[derive(Default)]
pub struct StretchedResolutionMod {
    state: Mutex<State>,
}

impl StretchedResolutionMod {
    fn config_result(&self, result: Result<Config, String>, reloading: bool) {
        let mut state = self.state.lock().unwrap();
        state.loaded = true;
        match result {
            Ok(config) => {
                state.config = config;
                if state.screen.is_none() { state.draft = config; }
                state.pending_error = None;
                state.status.clear();
            }
            Err(error) => {
                log::warn!("{MOD_ID}: cannot use saved settings: {error}");
                state.pending_error = Some(if reloading { "error_reload" } else { "error_load" });
            }
        }
        // A bad reload keeps the last valid value; bad startup data stays Native.
        publish(state.config);
    }

    fn load_text(&self, text: &str, reloading: bool) {
        let result = serde_json::from_str::<Config>(text)
            .map_err(|error| error.to_string())
            .and_then(|config| {
                config.validate().map_err(|error| format!("invalid settings: {error:?}"))?;
                Ok(config)
            });
        self.config_result(result, reloading);
    }

    fn load(&self, host: &dyn ClientHost) {
        // The registered Client config normally loads before the first title
        // frame. A mod enabled later may have missed that event; recover here
        // in the World phase, when config_files is available.
        if !self.state.lock().unwrap().loaded {
            let path = ConfigPath::new(CONFIG_FILE).expect("fixed settings path");
            let result = match host.config_files().read(&path) {
                Ok(bytes) => serde_json::from_slice::<Config>(&bytes)
                    .map_err(|error| error.to_string())
                    .and_then(|config| {
                        config.validate().map_err(|error| format!("invalid settings: {error:?}"))?;
                        Ok(config)
                    }),
                Err(ConfigFileError::NotFound) => Ok(Config::default()),
                Err(error) => Err(error.to_string()),
            };
            self.config_result(result, false);
        }
        let mut state = self.state.lock().unwrap();
        if let Some(key) = state.pending_error.take() { state.status = tr(host, key); }
    }

    fn apply(&self, host: &dyn ClientHost, action: Action) {
        let mut state = self.state.lock().unwrap();
        if state.animation.is_closing() { return; }
        let values = state.screen.as_ref().map(Screen::values)
            .unwrap_or_else(|| (state.draft.width.to_string(), state.draft.height.to_string()));
        state.status.clear();
        match action {
            Action::Close => {
                state.animation.request_close(host.millis());
                if let Some(screen) = &mut state.screen { screen.widgets.set_focus(host, None); }
                return;
            }
            Action::Preset(width, height) => state.draft = Config { enabled: true, width, height },
            Action::Native => state.draft.enabled = false,
            Action::Toggle => state.draft.enabled = !state.draft.enabled,
            Action::Apply | Action::Reset => {
                let config = if matches!(action, Action::Reset) {
                    Config::default()
                } else {
                    match Config::from_fields(state.draft.enabled, &values.0, &values.1) {
                        Ok(config) => config,
                        Err(error) => { state.status = tr(host, error.key()); return; }
                    }
                };
                let path = ConfigPath::new(CONFIG_FILE).expect("fixed settings path");
                let saved = serde_json::to_vec_pretty(&config)
                    .map_err(|error| error.to_string())
                    .and_then(|bytes| host.config_files().write(&path, &bytes).map_err(|error| error.to_string()));
                if let Err(error) = saved {
                    log::warn!("{MOD_ID}: cannot save settings: {error}");
                    state.status = tr(host, "error_save");
                    return;
                }
                state.config = config;
                state.draft = config;
                state.pending_error = None;
                publish(config);
                state.status = tr(host, "saved");
            }
        }
        // Preserve incomplete custom text when switching the enable/native
        // button; presets and Reset deliberately replace the number fields.
        if matches!(action, Action::Native | Action::Toggle) {
            if let Some(mut screen) = state.screen.take() {
                screen.widgets.set_focus(host, None);
                let mut next = Screen::new(host, screen.width, screen.height, &state.draft);
                next.set_values(&values.0, &values.1);
                state.screen = Some(next);
            }
        } else {
            if let Some(screen) = &mut state.screen { screen.widgets.set_focus(host, None); }
            state.screen = None;
        }
    }

    fn input(&self, host: &dyn ClientHost, input: impl FnOnce(&mut Widgets) -> Outcome) -> Flow {
        if host.mod_screen() != Some(MOD_ID) { return Flow::Continue; }
        let action = {
            let mut state = self.state.lock().unwrap();
            if state.animation.is_closing() { return Flow::Cancel; }
            let Some(screen) = state.screen.as_mut() else { return Flow::Cancel };
            match input(&mut screen.widgets) {
                Outcome::Pressed(id) => screen.action(id),
                Outcome::Submitted(_) => Some(Action::Apply),
                _ => None,
            }
        };
        if let Some(action) = action { self.apply(host, action); }
        // The mod owns its screen, including clicks on empty panel space.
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
    let mut fitted = text.to_owned();
    while !fitted.is_empty() {
        fitted.pop();
        let next = format!("{fitted}...");
        if draw.text_width(&next) <= width { return next; }
    }
    String::new()
}

#[mod_api::horizon_mod]
impl Hooks for StretchedResolutionMod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar.register_key_mapping(
            KeyRegistration::new(OPEN_KEY, "key.keyboard.f8")
                .label("key.horizon_stretched_resolution.open")
                .category("key.categories.horizon_stretched_resolution"),
        );
    }

    fn register_configs(&self, _: HostSide<'_>, event: &mut RegisterConfigsEvent<'_>) {
        // Client configs load after setup and before the first title frame.
        // Parse the supplied text; ordinary file APIs are unavailable in Setup.
        let default = serde_json::to_string_pretty(&Config::default()).expect("valid default settings");
        event.configs.push(
            mod_api::Config::new(MOD_ID, ConfigKind::Client, &default).file(CONFIG_FILE),
        );
    }

    fn config_loading(&self, _: HostSide<'_>, event: &mut ConfigLoadingEvent<'_>) {
        if event.config.mod_id == MOD_ID && event.config.kind == ConfigKind::Client
            && event.config.file == CONFIG_FILE
        {
            self.load_text(&event.config.text, false);
        }
    }

    fn config_reloading(&self, _: HostSide<'_>, event: &mut ConfigReloadingEvent<'_>) {
        if event.config.mod_id == MOD_ID && event.config.kind == ConfigKind::Client
            && event.config.file == CONFIG_FILE
        {
            self.load_text(&event.config.text, true);
        }
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        self.load(host);
        let now = host.millis();
        if self.state.lock().unwrap().animation.close_ready(now) && host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
        }
        if host.mod_screen() != Some(MOD_ID) {
            let mut state = self.state.lock().unwrap();
            state.animation.reset();
            state.transform = animation::Transform::default();
            state.screen = None;
            state.draft = state.config;
        }
        if host.mod_screen() == Some(MOD_ID) && host.consume_click(MOD_ID, OPEN_KEY) {
            self.apply(host, Action::Close);
        } else if host.playing() && host.mod_screen().is_none()
            && host.consume_click(MOD_ID, OPEN_KEY) && host.mod_screen_open(MOD_ID)
        {
            let mut state = self.state.lock().unwrap();
            state.draft = state.config;
            state.animation.open(now);
        }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(MOD_ID) { return; }
        let [width, height] = event.draw.size();
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 { return; }
        let viewport = [width, height];
        let scale = (width / 240.0).min(height / 180.0).min(1.0);
        let (width, height) = (width / scale, height / scale);
        let mut state = self.state.lock().unwrap();
        state.animation.ensure_open(host.millis());
        let frame = state.animation.frame(host.millis());
        let transform = animation::Transform::window(scale, viewport, frame);
        state.transform = transform;
        if state.screen.as_ref().is_none_or(|screen| screen.width != width || screen.height != height) {
            let values = state.screen.as_ref().map(Screen::values);
            let mut screen = Screen::new(host, width, height, &state.draft);
            if let Some((width, height)) = values { screen.set_values(&width, &height); }
            state.screen = Some(screen);
        }
        let status = state.status.clone();
        let closing = state.animation.is_closing();
        event.draw.fill([0.0, 0.0, viewport[0], viewport[1]], animation::fade(0x8c00_0000, frame.alpha));
        if let Some(screen) = state.screen.as_mut() {
            let mouse = if closing {
                screen.widgets.set_focus(host, None);
                [-1.0e6, -1.0e6]
            } else { transform.inverse(event.screen.mouse) };
            let mut draw = draw::ScaledDraw { draw: event.draw, transform };
            screen.draw(&mut draw, host, mouse, &status);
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
            self.apply(host, Action::Close);
            return Flow::Cancel;
        }
        self.input(host, |widgets| widgets.key_pressed(host, event.key, event.modifiers))
    }
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        self.input(host, |widgets| widgets.char_typed(host, event.c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_config_uses_supplied_text_and_invalid_reload_keeps_last_good_ratio() {
        // Config hooks run before world access is allowed. Loading the supplied
        // text needs no ClientHost, file reads or translation calls in that phase.
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::Config);
        let module = StretchedResolutionMod::default();
        module.load_text(r#"{"enabled":true,"width":1440,"height":1080}"#, false);
        {
            let state = module.state.lock().unwrap();
            assert!(state.loaded);
            assert_eq!(state.config.aspect(), Some(4.0 / 3.0));
            assert_eq!(state.pending_error, None);
        }
        module.load_text(r#"{"enabled":true,"width":0,"height":1080}"#, true);
        {
            let state = module.state.lock().unwrap();
            assert_eq!(state.config.aspect(), Some(4.0 / 3.0));
            assert_eq!(state.pending_error, Some("error_reload"));
        }
        let bad_startup = StretchedResolutionMod::default();
        bad_startup.load_text("invalid json", false);
        let state = bad_startup.state.lock().unwrap();
        assert_eq!(state.config.aspect(), None);
        assert_eq!(state.pending_error, Some("error_load"));
    }
}
