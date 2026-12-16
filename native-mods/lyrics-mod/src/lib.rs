//! Overtone's iOS client. There are no world-space or mixin hooks.
#![cfg(target_os = "ios")]

use mod_api::client::widgets::{Outcome, Widgets};
use mod_api::{
    ClientHost, ClientStoppingEvent, ClientTickPreEvent, DrawContext, Flow, GuiRenderPostEvent,
    Hooks, KeyRegistration, Registrar, RegistrationContext, ScreenCharTypedPreEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenRenderPostEvent,
};
use serde_json::json;
use std::sync::{Mutex, mpsc};

mod animation;
mod audio;
mod draw;
mod gui;
mod hud;
mod layout;
mod lyrics;
mod media;
#[allow(unsafe_code)]
mod player;
mod queue;
mod timing;
mod youtube;

use gui::{Action, Screen};
use layout::Layout;
use player::Player;

const MOD_ID: &str = "overtone_lyrics";
const OPEN_KEY: &str = "open";
const MOVE_KEY: &str = "move_hud";

#[derive(Clone)]
struct Track {
    id: String,
    title: String,
    artist: String,
    duration: u64,
    cover: String,
}

// Keep the game thread independent of catalog, stream and lyric requests.
fn request<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<mpsc::Receiver<T>> {
    let (send, receive) = mpsc::channel();
    std::thread::Builder::new().name(MOD_ID.into()).spawn(move || {
        let _ = send.send(work());
    }).ok()?;
    Some(receive)
}

fn complete<T>(pending: &mut Option<mpsc::Receiver<T>>) -> Option<Result<T, ()>> {
    let result = match pending.as_ref()?.try_recv() {
        Ok(value) => Ok(value),
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(mpsc::TryRecvError::Disconnected) => Err(()),
    };
    *pending = None;
    Some(result)
}

struct Playback {
    track: Track,
    player: Player,
    generation: u64,
    suspended: bool,
    media: media::Media,
}

#[derive(Default)]
struct State {
    screen: Option<Screen>,
    animation: animation::WindowAnimation,
    transform: animation::Transform,
    query: String,
    tracks: Vec<Track>,
    page: usize,
    status: &'static str,
    search: Option<mpsc::Receiver<Result<Vec<Track>, ()>>>,
    current: Option<Playback>,
    queue: queue::Queue,
    layout: Layout,
    layout_loaded: bool,
    layout_dirty: bool,
    timing: timing::Timing,
    timing_dirty: bool,
    gui_hidden: bool,
}

impl State {
    fn invalidate(&mut self, host: &dyn ClientHost) {
        if let Some(mut screen) = self.screen.take() {
            self.query = screen.query();
            screen.widgets.set_focus(host, None);
        }
    }

    fn start(&mut self, host: &dyn ClientHost, track: Track, retry: bool) {
        let layout = self.layout;
        let playback = self.current.get_or_insert_with(|| Playback {
            player: Player::new(layout), track: track.clone(), generation: 0,
            suspended: false, media: media::Media::default(),
        });
        playback.generation += 1;
        playback.media.select(&track, retry);
        playback.track = track;
        let track = &playback.track;
        let labels: serde_json::Map<String, serde_json::Value> = [
            "loading", "unavailable", "play_hint", "no_lyrics", "play", "pause", "shuffle",
            "previous", "next", "repeat", "repeat_all", "repeat_one", "move", "smaller",
            "larger", "seek", "retry", "drag_hint",
        ].into_iter().map(|key| (key.to_owned(), tr(host, key).into())).collect();
        playback.player.send(json!({
            "type": "track", "gen": playback.generation, "title": track.title,
            "artist": track.artist, "cover": track.cover, "duration": track.duration,
            "shuffle": self.queue.shuffle(), "repeat": self.queue.repeat(), "labels": labels,
            "offset_ms": self.timing.offset(&track.id),
        }));
        self.invalidate(host);
    }

    fn adjust(&mut self, action: &str) {
        self.layout_dirty |= self.layout.change(action);
    }

    fn adjust_timing(&mut self, delta: i32) {
        let Some(playback) = &self.current else { return };
        let adjustment = if delta == 0 { None } else { Some(delta) };
        let Some(offset_ms) = self.timing.change(&playback.track.id, adjustment) else { return };
        self.timing_dirty = true;
        playback.player.send(json!({
            "type": "timing", "gen": playback.generation, "offset_ms": offset_ms,
        }));
    }

    fn hud_action(&mut self, host: &dyn ClientHost, generation: u64, action: &str) {
        if matches!(action, "refresh" | "retry") {
            if let Some(playback) = &mut self.current
                && generation == playback.generation
            {
                playback.media.refresh();
            }
            return;
        }
        let Some(playback) = &self.current else { return };
        match action {
            "move" | "smaller" | "larger" => self.adjust(action),
            "shuffle" | "repeat" => {
                if action == "shuffle" { self.queue.toggle_shuffle(); }
                else { self.queue.cycle_repeat(); }
                playback.player.send(json!({
                    "type": "modes", "shuffle": self.queue.shuffle(), "repeat": self.queue.repeat(),
                }));
            }
            // A late end from an older track must never interrupt the new one.
            "ended" if generation != playback.generation => {}
            "next" | "previous" | "ended" => {
                let direction = if action == "previous" { -1 } else { 1 };
                if let Some(track) = self.queue.step(direction, action == "ended") {
                    self.start(host, track, false);
                }
            }
            _ => {}
        }
    }

    fn update(&mut self, host: &dyn ClientHost) {
        if let Some(result) = complete(&mut self.search) {
            self.invalidate(host);
            self.page = 0;
            self.status = match result {
                Ok(Ok(tracks)) => {
                    self.tracks = tracks;
                    if self.tracks.is_empty() { "empty" } else { "" }
                }
                _ => "search_error",
            };
        }
        let Some(playback) = &mut self.current else { return };
        let searching = host.mod_screen() == Some(MOD_ID);
        let suspend = !host.playing() && !searching;
        if suspend && host.client_session().client_server().is_none() {
            self.current = None;
            return;
        }
        if playback.suspended != suspend {
            playback.suspended = suspend;
            playback.player.send(json!({ "type": "suspend", "value": suspend }));
        }
        let hidden = searching || suspend || self.gui_hidden;
        let Some((events, committed_layout)) = playback.player.update(self.layout, hidden) else {
            self.current = None;
            self.status = "unavailable";
            self.invalidate(host);
            return;
        };
        if let Some(layout) = committed_layout {
            self.layout = layout;
            self.layout_dirty = true;
        }
        for (generation, action) in events {
            self.hud_action(host, generation, &action);
        }
        let Some(playback) = &mut self.current else { return };
        let (url, lines) = playback.media.poll(self.queue.upcoming());
        if let Some(url) = url {
            playback.player.send(json!({ "type": "stream", "gen": playback.generation, "url": url }));
        }
        if let Some(lines) = lines {
            playback.player.lyrics(playback.generation, &lines);
        }
    }

    fn apply(&mut self, host: &dyn ClientHost, action: Action) {
        if self.animation.is_closing() { return; }
        if matches!(action, Action::Close) {
            if let Some(screen) = &mut self.screen { screen.widgets.set_focus(host, None); }
            self.animation.request_close(host.millis());
            return;
        }
        self.invalidate(host);
        match action {
            Action::Search => {
                if self.search.is_some() { return; }
                let query = self.query.trim().to_owned();
                self.tracks.clear();
                self.page = 0;
                self.status = "hint";
                if !query.is_empty() {
                    self.search = request(move || youtube::search(&query));
                    self.status = if self.search.is_some() { "searching" } else { "search_error" };
                }
            }
            Action::Select(index) => {
                let Some(track) = self.queue.select(&self.tracks, index) else { return };
                self.start(host, track, false);
                self.status = "";
                self.animation.request_close(host.millis());
            }
            Action::Page(page) => self.page = page,
            Action::Corner => self.adjust("move"),
            Action::Smaller => self.adjust("smaller"),
            Action::Larger => self.adjust("larger"),
            Action::Timing(delta) => self.adjust_timing(delta),
            Action::Stop => self.current = None,
            Action::Close => {}
        }
    }
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    let key = format!("gui.{MOD_ID}.{key}");
    host.translate(&key).unwrap_or(key)
}

fn fit_text(draw: &dyn DrawContext, text: &str, width: f32) -> String {
    if width <= 0.0 { return String::new(); }
    if draw.text_width(text) <= width { return text.to_owned(); }
    let mut end = 0;
    let mut used = draw.text_width("...");
    if used > width { return String::new(); }
    for (index, ch) in text.char_indices() {
        used += draw.text_width(ch.encode_utf8(&mut [0; 4]));
        if used > width { break; }
        end = index + ch.len_utf8();
    }
    format!("{}...", &text[..end])
}

#[derive(Default)]
pub struct LyricsMod {
    state: Mutex<State>,
}

impl LyricsMod {
    fn input(&self, host: &dyn ClientHost, input: impl FnOnce(&mut Widgets) -> Outcome) -> Flow {
        if host.mod_screen() != Some(MOD_ID) { return Flow::Continue; }
        let mut state = self.state.lock().unwrap();
        if state.animation.is_closing() { return Flow::Cancel; }
        let Some(screen) = &mut state.screen else { return Flow::Cancel };
        let action = match input(&mut screen.widgets) {
            Outcome::Pressed(id) => screen.action(id),
            Outcome::Submitted(_) => Some(Action::Search),
            _ => None,
        };
        if let Some(action) = action { state.apply(host, action); }
        Flow::Cancel
    }
}

#[mod_api::horizon_mod]
impl Hooks for LyricsMod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar.register_key_mapping(
            KeyRegistration::new(OPEN_KEY, "key.keyboard.m")
                .label("key.overtone_lyrics.open")
                .category("key.categories.overtone_lyrics"),
        );
        registrar.register_key_mapping(
            KeyRegistration::new(MOVE_KEY, "key.keyboard.h")
                .label("key.overtone_lyrics.move_hud")
                .category("key.categories.overtone_lyrics"),
        );
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        let now = host.millis();
        if host.mod_screen() == Some(MOD_ID) && self.state.lock().unwrap().animation.close_ready(now) {
            host.mod_screen_close(MOD_ID);
        }
        let in_world = host.playing() && host.mod_screen().is_none();
        let move_hud = in_world && host.consume_click(MOD_ID, MOVE_KEY);
        let open = in_world && host.consume_click(MOD_ID, OPEN_KEY) && host.mod_screen_open(MOD_ID);
        let mut state = self.state.lock().unwrap();
        if !state.layout_loaded {
            state.layout = Layout::load(host);
            state.timing = timing::Timing::load(host);
            state.layout_loaded = true;
        }
        if host.mod_screen() != Some(MOD_ID) {
            state.invalidate(host);
            state.animation.reset();
        } else if open {
            state.animation.open(now);
        }
        if move_hud { state.adjust("move"); }
        state.update(host);
        if state.layout_dirty {
            state.layout_dirty = false;
            if !state.layout.save(host) { state.status = "save_error"; }
        }
        if state.timing_dirty {
            state.timing_dirty = false;
            if !state.timing.save(host) { state.status = "sync_save_error"; }
        }
    }

    fn client_stopping(&self, _: &mut dyn ClientHost, _: &mut ClientStoppingEvent) {
        *self.state.lock().unwrap() = State::default();
    }

    fn gui_render_post(&self, _: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        self.state.lock().unwrap().gui_hidden = event.gui_hidden || !event.focused;
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(MOD_ID) { return; }
        let [width, height] = event.draw.size();
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 { return; }
        let mut state = self.state.lock().unwrap();
        let scale = (width / 240.0).min(height / 240.0).min(1.0);
        state.animation.ensure_open(host.millis());
        let frame = state.animation.frame(host.millis());
        let transform = animation::Transform::window(scale, [width, height], frame);
        state.transform = transform;
        let (w, h) = (width / scale, height / scale);
        if state.screen.as_ref().is_none_or(|s| s.width != w || s.height != h) {
            state.invalidate(host);
            state.screen = Some(Screen::new(
                host, w, h, &state.query, &state.tracks, state.page,
                (
                    state.current.as_ref().map(|p| p.track.id.as_str()),
                    state.layout,
                    state.current.as_ref().map_or(0, |p| state.timing.offset(&p.track.id)),
                ),
            ));
        }
        let status = if !state.status.is_empty() {
            tr(host, state.status)
        } else if let Some(playback) = &state.current {
            playback.track.title.clone()
        } else if state.tracks.is_empty() {
            tr(host, "hint")
        } else { String::new() };
        let closing = state.animation.is_closing();
        event.draw.fill([0.0, 0.0, width, height], animation::fade(0x8c00_0000, frame.alpha));
        if let Some(screen) = &mut state.screen {
            let mouse = if closing { [-1.0e6, -1.0e6] } else { transform.inverse(event.screen.mouse) };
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
            self.state.lock().unwrap().apply(host, Action::Close);
            return Flow::Cancel;
        }
        self.input(host, |widgets| widgets.key_pressed(host, event.key, event.modifiers))
    }
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        self.input(host, |widgets| widgets.char_typed(host, event.c))
    }
}
