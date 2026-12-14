//! Overtone's iOS client. There are no world-space or mixin hooks.
#![cfg(target_os = "ios")]

use mod_api::client::widgets::{Outcome, Widgets};
use mod_api::{
    ClientHost, ClientStoppingEvent, ClientTickPreEvent, DrawContext, Flow, GuiRenderPostEvent,
    Hooks, KeyRegistration, Registrar, RegistrationContext, ScreenCharTypedPreEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenRenderPostEvent,
};
use std::sync::{Mutex, mpsc};

mod animation;
mod draw;
mod gui;
mod lyrics;
#[allow(unsafe_code)]
mod player;
mod youtube;

use gui::{Action, Screen};
use player::Player;

const MOD_ID: &str = "overtone_lyrics";
const OPEN_KEY: &str = "open";

#[derive(Clone)]
struct Track {
    id: String,
    title: String,
    artist: String,
    duration: u64,
}

type Lines = Vec<(u64, String)>;

// At most one request of each kind is in flight. The renderer never blocks on
// network I/O, even if the player switches songs while LRCLIB is responding.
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
    lines: Lines,
    suspended: bool,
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
    lookup: Option<mpsc::Receiver<(String, Lines)>>,
    need_lyrics: bool,
    current: Option<Playback>,
    left: bool,
}

impl State {
    fn invalidate(&mut self, host: &dyn ClientHost) {
        if let Some(mut screen) = self.screen.take() {
            self.query = screen.query();
            screen.widgets.set_focus(host, None);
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
        if let Some(Ok((id, lines))) = complete(&mut self.lookup)
            && let Some(playback) = &mut self.current
            && id == playback.track.id
        {
            playback.lines = lines;
            self.need_lyrics = false;
        }
        if self.current.as_ref().is_some_and(|p| p.player.snapshot().status == "stopped") {
            self.current = None;
            self.invalidate(host);
        }
        let Some(playback) = &mut self.current else { return };
        let suspend = !host.playing() && host.mod_screen() != Some(MOD_ID);
        if playback.suspended != suspend {
            playback.player.set_suspended(suspend);
            playback.suspended = suspend;
        }
        if self.need_lyrics && self.lookup.is_none() {
            self.need_lyrics = false;
            let track = playback.track.clone();
            self.lookup = request(move || {
                let lines = lyrics::lookup(&track);
                (track.id, lines)
            });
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
                let Some(track) = self.tracks.get(index).cloned() else { return };
                let player = Player::play(track.id.clone(), self.left);
                self.current = Some(Playback { track, player, lines: Vec::new(), suspended: false });
                self.need_lyrics = true;
                self.status = "";
            }
            Action::Page(page) => self.page = page,
            Action::Corner => {
                self.left = !self.left;
                if let Some(playback) = &self.current { playback.player.set_left(self.left); }
            }
            Action::Stop => {
                self.current = None;
                self.need_lyrics = false;
            }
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

fn lyric_at(lines: &[(u64, String)], position: u64) -> Option<&str> {
    let end = lines.partition_point(|(ms, _)| *ms <= position);
    let text = &lines.get(end.checked_sub(1)?)?.1;
    (!text.is_empty()).then_some(text.as_str())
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
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        let now = host.millis();
        if host.mod_screen() == Some(MOD_ID) && self.state.lock().unwrap().animation.close_ready(now) {
            host.mod_screen_close(MOD_ID);
        }
        {
            let mut state = self.state.lock().unwrap();
            if host.mod_screen() != Some(MOD_ID) {
                state.invalidate(host);
                state.animation.reset();
            }
            if state.current.is_some() && !host.playing() && host.mod_screen() != Some(MOD_ID)
                && host.client_session().client_server().is_none() {
                state.current = None;
                state.need_lyrics = false;
            }
            state.update(host);
        }
        if host.playing() && host.mod_screen().is_none() && host.consume_click(MOD_ID, OPEN_KEY)
            && host.mod_screen_open(MOD_ID)
        {
            self.state.lock().unwrap().animation.open(now);
        }
    }

    fn client_stopping(&self, _: &mut dyn ClientHost, _: &mut ClientStoppingEvent) {
        *self.state.lock().unwrap() = State::default();
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        if event.gui_hidden || !event.focused || !host.playing() { return; }
        let state = self.state.lock().unwrap();
        let Some(playback) = &state.current else { return };
        let snapshot = playback.player.snapshot();
        if snapshot.status == "stopped" { return; }
        let [width, height] = event.batch.size();
        if !width.is_finite() || !height.is_finite() { return; }
        let margin = width * snapshot.reserved.clamp(0.0, 0.6);
        let w = (width - margin - 12.0).min(242.0);
        if w < 60.0 || height < 64.0 { return; }
        let x = (width - margin - w) * 0.5 + if state.left { margin } else { 0.0 };
        let y = 7.0;
        let track = &playback.track;
        let detail = if snapshot.status.is_empty() {
            lyric_at(&playback.lines, snapshot.position).unwrap_or(&track.artist).to_owned()
        } else { tr(host, snapshot.status) };
        let title = fit_text(event.batch, &track.title, w - 14.0);
        let detail = fit_text(event.batch, &detail, w - 14.0);
        draw::rounded(event.batch, [x, y, w, 28.0], 4.0, draw::PANEL);
        event.batch.text(&title, [x + 7.0, y + 4.0], draw::ACCENT, false);
        event.batch.text(&detail, [x + 7.0, y + 15.0], draw::INK, false);
        let duration = track.duration.saturating_mul(1000);
        if duration > 0 {
            let progress = snapshot.position.min(duration) as f32 / duration as f32;
            event.batch.fill([x + 6.0, y + 26.0, (w - 12.0) * progress, 1.0], draw::ACCENT);
        }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(MOD_ID) { return; }
        let [width, height] = event.draw.size();
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 { return; }
        let mut state = self.state.lock().unwrap();
        let snapshot = state.current.as_ref().map(|p| p.player.snapshot());
        let reserved = width * snapshot.map_or(0.0, |s| s.reserved.clamp(0.0, 0.6));
        let usable = width - reserved;
        let scale = (usable / 240.0).min(height / 180.0).min(1.0);
        state.animation.ensure_open(host.millis());
        let frame = state.animation.frame(host.millis());
        let mut transform = animation::Transform::window(scale, [usable, height], frame);
        if state.left { transform.offset[0] += reserved; }
        state.transform = transform;
        let (w, h) = (usable / scale, height / scale);
        if state.screen.as_ref().is_none_or(|s| s.width != w || s.height != h) {
            state.invalidate(host);
            state.screen = Some(Screen::new(
                host, w, h, &state.query, &state.tracks, state.page,
                state.current.as_ref().map(|p| p.track.id.as_str()),
            ));
        }
        let status = if !state.status.is_empty() {
            tr(host, state.status)
        } else if let (Some(playback), Some(now)) = (&state.current, snapshot) {
            if now.status.is_empty() { playback.track.title.clone() } else { tr(host, now.status) }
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

#[cfg(test)]
mod tests {
    use super::lyric_at;

    #[test]
    fn clock_handles_seeking_backwards_and_instrumental_sections() {
        let lines = vec![(500, "A".into()), (1_500, String::new()), (2_500, "B".into())];
        assert_eq!(lyric_at(&lines, 0), None);
        assert_eq!(lyric_at(&lines, 500), Some("A"));
        assert_eq!(lyric_at(&lines, 1_500), None);
        assert_eq!(lyric_at(&lines, 3_000), Some("B"));
        assert_eq!(lyric_at(&lines, 750), Some("A"));
    }
}
